//! Review-only previews, measured storage changes and independent restores.
//! A grouped restore never merges trees or retries a completed operation.
use crate::{cleanup, history, model::Recovery, registry};
use serde::{Deserialize, Serialize};
use std::{
    io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Storage::FileSystem::GetDiskFreeSpaceExW, UI::Shell::CSIDL_LOCAL_APPDATA,
};

mod plan;
use plan::{Checked, Destination};
pub(crate) use plan::{current_session, set_session};
mod ui;
pub(crate) use ui::integrity_label;

const MAX_ITEMS: usize = 64;
const HINTS: [&str; 4] = [
    "Possible saves",
    "Possible profile",
    "Possible settings",
    "Possible personal data",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewEntry {
    relative: String,
    size: Option<u64>,
    hint: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Preview {
    entries: Vec<PreviewEntry>,
    samples: [usize; HINTS.len() + 1],
    total: usize,
}

// Privacy totals, cache eligibility and the final preview must agree, even
// when a save or profile appears after the preview sample has filled up.
pub(crate) fn personal_file_name(name: &str) -> bool {
    hint(name).is_some()
}

pub(crate) fn settings_name(name: &str) -> bool {
    hint(name) == Some(2)
}

fn hint(name: &str) -> Option<usize> {
    let lower;
    let name = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        lower = name.to_ascii_lowercase();
        lower.as_str()
    } else {
        name
    };
    let suffix = name.rsplit('.').next();
    if [
        "save",
        "saves",
        "savegames",
        "save games",
        "saved games",
        "savedgames",
        "savedata",
        "game saves",
    ]
    .contains(&name)
        || matches!(suffix, Some("sav" | "save" | "savegame" | "gamesave"))
    {
        Some(0)
    } else if [
        "profile",
        "profiles",
        "user data",
        "userdata",
        "bookmarks",
        "favorites",
        "profiles.ini",
        "login data",
        "user profiles",
    ]
    .contains(&name)
        || name.starts_with("profile ")
    {
        Some(1)
    } else if [
        "config",
        "configuration",
        "settings",
        "preferences",
        "prefs.js",
        "options",
        "local state",
    ]
    .contains(&name)
        || ["config.", "settings.", "preferences.", "options."]
            .iter()
            .any(|s| name.starts_with(s))
        || matches!(suffix, Some("ini" | "cfg" | "toml" | "conf"))
    {
        Some(2)
    } else if matches!(
        name,
        "cookies"
            | "documents"
            | "downloads"
            | "passwords"
            | "history"
            | "backups"
            | "wallet"
            | "session storage"
            | "local storage"
            | "indexeddb"
            | "persistent"
            | "user"
    ) || matches!(
        suffix,
        Some(
            "sqlite"
                | "db"
                | "kdbx"
                | "pem"
                | "pfx"
                | "docx"
                | "xlsx"
                | "pdf"
                | "jpg"
                | "jpeg"
                | "png"
                | "txt"
                | "mp4"
                | "zip"
                | "bak"
        )
    ) {
        Some(3)
    } else {
        None
    }
}

impl Preview {
    /// Samples have a reserved slot for every protected category, so late
    /// matches cannot be hidden by a large cache at the start of a scan.
    pub(crate) fn personal_data(&self) -> bool {
        self.samples[..HINTS.len()].iter().any(|&n| n != 0)
    }
    pub(crate) fn advice(&self, cache: bool) -> crate::advice::Advice {
        crate::advice::Advice::choose(
            false,
            self.samples[0] + self.samples[1] + self.samples[3] > 0,
            self.samples[2] > 0,
            cache,
        )
    }

    // Keep a fixed number of rows per category, even for very long names
    // and when many cache files sort before the user's saves or settings.
    pub(crate) fn observe(&mut self, path: &Path, directory: bool, bytes: u64) {
        self.total += 1;
        let hint = path
            .file_name()
            .and_then(|name| hint(&name.to_string_lossy()));
        let group = hint.unwrap_or(HINTS.len());
        let limit = if hint.is_some() { 8 } else { 24 };
        if self.samples[group] >= limit {
            return;
        }
        self.samples[group] += 1;
        let label = path.to_string_lossy();
        let safe = |c: char| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        };
        let mut display: Vec<_> = label.chars().rev().take(257).map(safe).collect();
        if display.len() > 256 {
            display[256] = '…';
        }
        self.entries.push(PreviewEntry {
            relative: display.into_iter().rev().collect(),
            size: (!directory).then_some(bytes),
            hint,
        })
    }

    #[cfg(any(test, feature = "preview"))]
    pub(crate) fn sample() -> Self {
        let mut preview = Self::default();
        preview.observe(Path::new("Profiles"), true, 0);
        preview.observe(Path::new("settings.json"), false, 4068);
        preview.observe(Path::new("Cache"), true, 0);
        preview
    }
}

#[derive(Default, Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Totals {
    purged: u64,
    gained: u64,
    deletions: u64,
    measurements: u64,
}

impl Totals {
    fn decode(data: Option<Vec<u8>>) -> io::Result<Self> {
        Ok(data
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()?
            .unwrap_or_default())
    }

    fn add(&mut self, bytes: u64, before: Option<u64>, after: Option<u64>) {
        self.purged = self.purged.saturating_add(bytes);
        self.deletions = self.deletions.saturating_add(1);
        if let (Some(a), Some(b)) = (before, after) {
            self.measurements = self.measurements.saturating_add(1);
            self.gained = self.gained.saturating_add(b.saturating_sub(a));
        }
    }
}

#[derive(Clone, Copy)]
struct Drive {
    available: u64,
    total: u64,
}

fn drive() -> Option<Drive> {
    let folder = cleanup::known_folder(CSIDL_LOCAL_APPDATA).ok()?;
    let _pinned = cleanup::guard_path(&folder).ok()?;
    let name: Vec<_> = folder.as_os_str().encode_wide().chain([0]).collect();
    let (mut available, mut total) = (0u64, 0u64);
    // SAFETY: a guarded NUL-terminated Local AppData path and two valid
    // outputs. Both figures are relative to this Windows user's disk quota.
    let ok =
        unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut available, &mut total, ptr::null_mut()) };
    (ok != 0 && total > 0 && available <= total).then_some(Drive { available, total })
}

static METER_FAILED: AtomicBool = AtomicBool::new(false);

pub(crate) fn purge(backup: &cleanup::Backup) -> Result<Option<i128>, String> {
    let before = drive().map(|v| v.available);
    cleanup::purge(backup)?;
    let after = drive().map(|v| v.available);
    // An accounting failure must never report a successful deletion as
    // retryable. No other action (including quarantine) affects these numbers.
    if history::update_space(|data| {
        let mut totals = Totals::decode(data)?;
        totals.add(backup.bytes, before, after);
        Ok(serde_json::to_vec(&totals)?)
    })
    .is_err()
    {
        METER_FAILED.store(true, Ordering::Relaxed);
    }
    Ok(before
        .zip(after)
        .map(|(a, b)| i128::from(b) - i128::from(a)))
}

pub(crate) struct Disk {
    items: Recovery,
    drive: Option<Drive>,
    totals: Option<Totals>,
    incomplete: bool,
}

impl Disk {
    fn measure() -> Self {
        let totals = history::read_local("space.dat")
            .and_then(Totals::decode)
            .ok();
        Self {
            items: Recovery::load(),
            drive: drive(),
            incomplete: METER_FAILED.load(Ordering::Relaxed) || totals.is_none(),
            totals,
        }
    }

    #[cfg(any(test, feature = "preview"))]
    pub(crate) fn sample() -> Self {
        const GIB: u64 = 1024 * 1024 * 1024;
        let mut items = Recovery::default();
        items.folders.push(cleanup::sample_backup());
        items.registry.push(registry::example());
        Self {
            items,
            drive: Some(Drive {
                available: 117 * GIB,
                total: 476 * GIB,
            }),
            totals: Some(Totals {
                purged: 4496 * 1024 * 1024,
                gained: 4454 * 1024 * 1024,
                deletions: 8,
                measurements: 8,
            }),
            incomplete: false,
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn older(items: &Recovery, days: u32, at: u64) -> (usize, u64) {
    if days == 0 {
        return (0, 0);
    }
    let limit = u64::from(days) * 86400;
    items
        .folders
        .iter()
        .filter(|b| at.saturating_sub(b.created) >= limit)
        .fold((0, 0u64), |(n, sum), b| {
            (n + 1, sum.saturating_add(b.bytes))
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Entry {
    Folder(cleanup::Backup),
    Key(registry::Backup),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum BackupKind {
    #[default]
    All,
    Folders,
    Registry,
}

/// Both recovery views and their selections operate on this same filtered list.
pub(crate) struct Visible<'a> {
    pub folders: Vec<&'a cleanup::Backup>,
    pub registry: Vec<&'a registry::Backup>,
    pub filtered: bool,
}

// Accept Explorer's "Copy as path" format and forward slashes when pasting a
// path. Only the search string is normalized, never the reviewed destination.
fn search_query(query: &str) -> String {
    let text = query.trim();
    text.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text)
        .replace('/', "\\")
        .to_lowercase()
}

// Only normalize the query. Preserve the registry view of each backup, and
// keep a pasted Wow6432Node path from matching a native 64-bit sibling.
fn registry_query(text: &str) -> (String, bool) {
    let mut query = text.trim_end_matches('\\');
    if let Some(tail) = query.strip_prefix("computer\\")
        && (tail.starts_with("hkey_") || tail.starts_with("hkcu\\") || tail.starts_with("hklm\\"))
    {
        query = tail;
    }
    let mut path = if let Some(tail) = query.strip_prefix("hkey_current_user\\") {
        format!("hkcu\\{tail}")
    } else if let Some(tail) = query.strip_prefix("hkey_local_machine\\") {
        format!("hklm\\{tail}")
    } else {
        query.to_owned()
    };
    if let Some(tail) = path.strip_prefix("hklm\\software\\wow6432node\\") {
        path = format!("hklm\\software\\{tail}");
        return (path, true);
    }
    (path, false)
}

impl<'a> Visible<'a> {
    pub(crate) fn new(items: &'a Recovery, query: &str, largest_first: bool) -> Self {
        let q = search_query(query);
        // Slashes in a group name are literal. Only path searches should
        // change them to Windows path separators.
        let literal = query.trim().to_lowercase();
        let exact = literal
            .strip_prefix("app:\"")
            .and_then(|s| s.strip_suffix('"'));
        let mut folders: Vec<_> = items
            .folders
            .iter()
            .filter(|b| match exact {
                Some(app) => cleanup::app_folder(&b.app).to_lowercase() == app,
                None => {
                    q.is_empty()
                        || b.app.to_lowercase().contains(&q)
                        || b.original.to_string_lossy().to_lowercase().contains(&q)
                }
            })
            .collect();
        if largest_first {
            folders.sort_by_key(|b| std::cmp::Reverse(b.bytes));
        }
        let (key, view32) = registry_query(&q);
        let registry = items
            .registry
            .iter()
            .filter(|b| match exact {
                Some(app) => b.item.name().to_lowercase() == app,
                None => {
                    let path = b.item.path().to_lowercase();
                    q.is_empty()
                        || (!key.is_empty()
                            && (!view32 || b.item.machine32())
                            && path.contains(&key))
                }
            })
            .collect();
        Self {
            folders,
            registry,
            filtered: !q.is_empty(),
        }
    }

    pub(crate) fn restrict(&mut self, kind: BackupKind) {
        match kind {
            BackupKind::All => return,
            BackupKind::Folders => self.registry.clear(),
            BackupKind::Registry => self.folders.clear(),
        }
        self.filtered = true;
    }

    fn contains(&self, entry: &Entry) -> bool {
        match entry {
            Entry::Folder(b) => self.folders.contains(&b),
            Entry::Key(b) => self.registry.contains(&b),
        }
    }
}

impl Entry {
    fn app(&self) -> &str {
        match self {
            Self::Folder(v) => cleanup::app_folder(&v.app),
            Self::Key(v) => v.item.name(),
        }
    }
    fn destination(&self) -> String {
        match self {
            Self::Folder(v) => v.original.to_string_lossy().into_owned(),
            Self::Key(v) => v.item.path(),
        }
    }
    fn destination_key(&self) -> PathBuf {
        PathBuf::from(self.destination().to_lowercase())
    }
    fn created(&self) -> u64 {
        match self {
            Self::Folder(v) => v.created,
            Self::Key(v) => v.created,
        }
    }
    fn restore(&self) -> Result<(), String> {
        match self {
            Self::Folder(v) => cleanup::restore(v),
            Self::Key(v) => registry::restore(v),
        }
    }
    fn record(&self, ok: bool) -> Result<(), String> {
        let action = match self {
            Self::Folder(_) => "Restore folder",
            Self::Key(_) => "Restore key",
        };
        history::record(self.app(), action, &self.destination(), ok)
    }
}

fn overlaps(selected: &[PathBuf], path: &Path) -> bool {
    selected
        .iter()
        .any(|p| p.starts_with(path) || path.starts_with(p))
}

fn valid_set(entries: &[Entry]) -> bool {
    let Some(first) = entries.first() else {
        return false;
    };
    let app = first.app().to_lowercase();
    let mut seen = Vec::new();
    !app.is_empty()
        && entries.len() <= MAX_ITEMS
        && entries.iter().all(|e| {
            let path = e.destination_key();
            if e.app().to_lowercase() != app || overlaps(&seen, &path) {
                return false;
            }
            seen.push(path);
            true
        })
}

#[derive(Default)]
pub(crate) struct Summary {
    successes: usize,
    failures: Vec<String>,
    log_failed: bool,
    alternate: Option<PathBuf>,
    restored_folders: Vec<PathBuf>,
    open_error: Option<String>,
}

fn restore_each(
    entries: &[Entry],
    mut restore: impl FnMut(&Entry) -> Result<(), String>,
    record: impl Fn(&Entry, bool) -> Result<(), String>,
) -> Summary {
    let mut report = Summary::default();
    if !valid_set(entries) {
        report
            .failures
            .push("Invalid recovery selection. Review the backups again.".into());
        return report;
    }
    for item in entries {
        let result = restore(item);
        report.log_failed |= record(item, result.is_ok()).is_err();
        match result {
            Ok(()) => report.successes += 1,
            Err(error) => report
                .failures
                .push(format!("{} — {error}", item.destination())),
        }
    }
    report
}

pub(crate) enum Action {
    Dashboard,
    Verify,
    Preview(Box<cleanup::Backup>),
    BrowseFiles(Box<cleanup::Backup>),
    RecoverFile(Box<cleanup::FileIndex>, usize),
    RecoverFiles(Box<cleanup::FileIndex>, Vec<usize>),
    RestoreAside(Box<cleanup::Backup>, PathBuf),
    Inspect(Vec<Entry>),
    Restore(Vec<Checked>),
}

pub(crate) enum Outcome {
    Dashboard(Box<Disk>, Vec<crate::inventory::Program>, Vec<String>),
    DashboardFailed(String),
    Verified(Box<Recovery>),
    Previewed(Result<Box<cleanup::RestorePreview>, String>),
    FileList(Result<Box<cleanup::FileIndex>, String>),
    Inspected(Vec<Checked>),
    Restored(Summary),
}

impl Action {
    pub(crate) fn writing(&self) -> bool {
        matches!(
            self,
            Self::Restore(_)
                | Self::RestoreAside(..)
                | Self::RecoverFile(..)
                | Self::RecoverFiles(..)
        )
    }
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Dashboard => "Reading storage usage…",
            Self::Verify => "Verifying backups…",
            Self::Preview(_) | Self::BrowseFiles(_) | Self::Inspect(_) => {
                "Checking backup contents and destination…"
            }
            Self::RecoverFile(..) => "Copying and verifying the file…",
            Self::RecoverFiles(..) => "Copying and verifying selected files…",
            Self::RestoreAside(..) => "Restoring to a new folder…",
            Self::Restore(_) => "Restoring selected backups…",
        }
    }
    pub(crate) fn run(self) -> Outcome {
        match self {
            // Deliver inventory, size rankings and storage in one UI update.
            // If the inventory fails, don't pair old sizes with a new disk reading.
            Self::Dashboard => match crate::inventory::list_with_warnings() {
                Ok((apps, warnings)) => {
                    Outcome::Dashboard(Box::new(Disk::measure()), apps, warnings)
                }
                Err(error) => Outcome::DashboardFailed(error),
            },
            Self::Verify => Outcome::Verified(Box::new(Recovery::read_backups(true))),
            Self::Preview(backup) => {
                Outcome::Previewed(cleanup::restore_preview(*backup).map(Box::new))
            }
            Self::BrowseFiles(backup) => {
                Outcome::FileList(cleanup::FileIndex::browse(*backup).map(Box::new))
            }
            Self::RecoverFile(index, i) => {
                let Some(path) = index.destination(i) else {
                    return Outcome::Restored(Summary {
                        failures: vec!["Choose a file again.".into()],
                        ..Default::default()
                    });
                };
                let result = index.recover(i);
                let folder = path.parent().map(Path::to_owned);
                recovery_report(&index.backup().app, "Recover a file", &path, folder, result)
            }
            Self::RecoverFiles(index, ids) => {
                let mut report = Summary::default();
                match index.recover_many(&ids) {
                    Err(reason) => report.failures.push(reason),
                    Ok(results) => {
                        for (i, result) in ids.into_iter().zip(results) {
                            let Some(path) = index.multi_destination(i) else {
                                continue;
                            };
                            report.alternate =
                                path.parent().and_then(Path::parent).map(Path::to_owned);
                            let detail = match &result {
                                Ok(()) => path.display().to_string(),
                                Err(error) => format!("{} — {error}", path.display()),
                            };
                            report.log_failed |= history::record(
                                &index.backup().app,
                                "Recover a file",
                                &detail,
                                result.is_ok(),
                            )
                            .is_err();
                            if result.is_ok() {
                                report.successes += 1;
                            } else {
                                report.failures.push(detail);
                            }
                        }
                    }
                }
                Outcome::Restored(report)
            }
            Self::RestoreAside(backup, path) => {
                let result = cleanup::restore_aside(&backup, &path);
                recovery_report(
                    &backup.app,
                    "Restore to new folder",
                    &path,
                    Some(path.clone()),
                    result,
                )
            }
            Self::Inspect(entries) => {
                Outcome::Inspected(entries.into_iter().map(Checked::new).collect())
            }
            Self::Restore(entries) => Outcome::Restored(plan::restore_group(entries)),
        }
    }
}

fn recovery_report(
    app: &str,
    action: &str,
    path: &Path,
    folder: Option<PathBuf>,
    result: Result<(), String>,
) -> Outcome {
    let detail = match &result {
        Ok(()) => path.display().to_string(),
        Err(e) => format!("{} — {e}", path.display()),
    };
    let mut report = Summary {
        log_failed: history::record(app, action, &detail, result.is_ok()).is_err(),
        ..Default::default()
    };
    if result.is_ok() {
        report.successes = 1;
        report.alternate = folder;
    } else {
        report.failures.push(detail);
    }
    Outcome::Restored(report)
}

#[derive(Default)]
pub(crate) struct Tools {
    pub(crate) kind: BackupKind,
    disk: Option<Box<Disk>>,
    picker: Option<Box<ui::FilePicker>>,
    restore: Option<Box<cleanup::RestorePreview>>,
    selection: Vec<Entry>,
    review: Option<Vec<Entry>>,
    checked: Option<Vec<Checked>>,
    session: Option<(String, String, u64)>,
    requested: bool,
    summary: Option<Summary>,
}

impl Tools {
    pub(crate) fn reset_filter(&mut self) {
        self.kind = BackupKind::All;
        self.selection.clear();
        self.requested = false;
        self.review = None;
        self.checked = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pasted_regedit_paths_find_backups_with_the_right_view() {
        let items = Recovery {
            registry: vec![registry::example()],
            ..Default::default()
        };
        for q in [
            r#""Computer\HKEY_CURRENT_USER\Software\Alpine Studio""#,
            "HKEY_CURRENT_USER/Software/ALPINE STUDIO/",
            r"HKCU\Software\Alpine Studio",
        ] {
            assert_eq!(Visible::new(&items, q, false).registry.len(), 1);
        }
        assert!(
            Visible::new(
                &items,
                r"Computer\HKEY_LOCAL_MACHINE\Software\Alpine Studio",
                false
            )
            .registry
            .is_empty()
        );
        let query = search_query(r"Computer\HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Alpine Studio");
        assert_eq!(
            registry_query(&query),
            (r"hklm\software\alpine studio".into(), true)
        );
    }
    #[test]
    fn preview_has_room_for_late_saves_and_bounds_untrusted_names() {
        let mut p = Preview::default();
        for i in 0..300 {
            p.observe(Path::new(&format!("cache-{i}")), false, i)
        }
        assert!(!p.personal_data());
        p.observe(Path::new("World.SAV"), false, 52);
        assert!(p.personal_data());
        p.observe(Path::new("Profiles"), true, 0);
        p.observe(Path::new("settings.ini"), false, 44);
        p.observe(
            Path::new(&format!("{}\u{202e}a.json", "x".repeat(620))),
            false,
            2,
        );
        assert_eq!(p.total, 304);
        assert_eq!(p.samples, [1, 1, 1, 0, 24]);
        assert_eq!(p.entries.len(), 27);
        assert_eq!(p.entries[24].hint, Some(0));
        let mut another = Preview::default();
        another.observe(
            Path::new(&format!("{}\u{202e}a.json", "x".repeat(620))),
            false,
            2,
        );
        assert!(!another.entries[0].relative.contains('\u{202e}'));
        assert!(another.entries[0].relative.chars().count() <= 257);
    }

    #[test]
    fn privacy_and_file_preview_share_the_same_personal_data_signals() {
        for name in [
            "slot.GAMESAVE",
            "prefs.js",
            "Profiles.ini",
            "Game Saves",
            "Downloads",
            "Login Data",
            "settings.yaml",
            "wallet",
            "scan.pdf",
            "account.sqlite",
        ] {
            let mut preview = Preview::default();
            preview.observe(&Path::new("Cache").join(name), false, 8);
            assert!(personal_file_name(name), "{name}");
            assert!(preview.personal_data(), "{name}");
        }
        assert!(!personal_file_name("cache-1.bin"));
    }

    #[test]
    fn dashboard_app_search_matches_whole_group_names_without_matching_paths() {
        let mut exact = cleanup::sample_backup();
        exact.app.push_str(" (x64)");
        let mut similar = exact.clone();
        similar.app = "Alpine Studio Pro".into();
        similar.original.push("Pro");
        let items = Recovery {
            folders: vec![exact.clone(), similar],
            registry: vec![registry::example()],
            ..Default::default()
        };
        let group = Visible::new(&items, r#" app:"alPINE STUDIO" "#, true);
        assert_eq!(group.folders, vec![&exact]);
        assert_eq!(group.registry.len(), 1);
        assert!(group.filtered);
        let partial = Visible::new(&items, r#"app:"Alpine""#, false);
        assert!(partial.folders.is_empty() && partial.registry.is_empty());
        let normal = Visible::new(&items, "Alpine", false);
        assert_eq!(normal.folders.len(), 2);
        let path = Visible::new(&items, r#""Local/Alpine Studio/Pro""#, false);
        assert_eq!(path.folders.len(), 1);
        assert_eq!(path.folders[0].app, "Alpine Studio Pro");
        let key = Visible::new(&items, "HKCU/Software", false);
        assert_eq!(key.registry.len(), 1);
        let mut items = items;
        items.folders[0].app = "A/B Editor".into();
        assert_eq!(
            Visible::new(&items, r#"app:"A/B Editor""#, false)
                .folders
                .len(),
            1
        );
    }

    #[test]
    fn filtering_by_app_or_path_never_restores_hidden_items() {
        let first = cleanup::sample_backup();
        let mut other = first.clone();
        other.app = "Different app".into();
        other.original = r"C:\Other\GPUCache".into();
        let key = registry::example();
        let items = Recovery {
            folders: vec![first.clone(), other],
            registry: vec![key.clone()],
            ..Default::default()
        };
        let mut tools = Tools {
            selection: vec![Entry::Folder(first), Entry::Key(key)],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        crate::style::setup(&ctx);
        let render = |tools: &mut Tools, query: &str| {
            let visible = Visible::new(&items, query, false);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| tools.groups(ui, &items, &visible, 0));
            });
        };
        let matches = Visible::new(&items, "  aLPinE  ", false);
        assert_eq!((matches.folders.len(), matches.registry.len()), (1, 1));
        render(&mut tools, "  aLPinE  ");
        assert_eq!(tools.selection.len(), 2);
        render(&mut tools, "HKCU");
        assert!(matches!(tools.selection.as_slice(), [Entry::Key(_)]));
        let by_folder = Visible::new(&items, "gpucache", true);
        assert_eq!(by_folder.folders[0].app, "Different app");
        render(&mut tools, "gpucache");
        render(&mut tools, "");
        assert!(tools.selection.is_empty());
    }

    #[test]
    fn group_detects_overlapping_destinations_in_both_directions_but_not_similar_names() {
        let root = PathBuf::from(r"c:\app");
        let selected = vec![root.join("cache")];
        assert!(overlaps(&selected, &root));
        assert!(overlaps(&selected, &root.join("cache")));
        assert!(overlaps(&selected, &root.join("cache").join("other")));
        assert!(!overlaps(&selected, &root.join("cache2")));
    }

    #[test]
    fn meter_separates_deletion_from_disk_changes_and_missing_measurements() {
        let mut totals = Totals::default();
        totals.add(12, Some(10), Some(18));
        totals.add(22, Some(18), Some(15));
        totals.add(3, None, Some(25));
        assert_eq!(totals.purged, 37);
        assert_eq!(totals.gained, 8);
        assert_eq!((totals.deletions, totals.measurements), (3, 2));
        assert!(Totals::decode(Some(vec![0; 64])).is_err());
    }

    #[test]
    fn reminders_obey_threshold_and_ignore_newer_and_future_items() {
        let at = 40 * 86400;
        let mut items = Recovery::default();
        for created in [at - 30 * 86400, at - 20 * 86400, at + 1] {
            let mut b = cleanup::sample_backup();
            b.created = created;
            items.folders.push(b)
        }
        assert_eq!(older(&items, 0, at), (0, 0));
        assert_eq!(older(&items, 30, at), (1, items.folders[0].bytes));
        assert_eq!(older(&items, 20, at).0, 2);
    }

    #[test]
    fn group_requires_one_app_and_distinct_destinations() {
        let a = cleanup::sample_backup();
        let mut b = a.clone();
        b.id = "other".into();
        assert!(!valid_set(&[]));
        assert!(!valid_set(&[
            Entry::Folder(a.clone()),
            Entry::Folder(b.clone())
        ]));
        b.original.push("GPUCache");
        assert!(!valid_set(&[
            Entry::Folder(b.clone()),
            Entry::Folder(a.clone())
        ]));
        b.original = r"C:\Other".into();
        b.app = "Unrelated".into();
        assert!(!valid_set(&[Entry::Folder(a), Entry::Folder(b)]));
    }

    #[test]
    fn mixed_restore_reports_each_conflict_and_logs_independent_results() {
        use std::cell::RefCell;
        let recorded = RefCell::new(vec![]);
        let entries = [
            Entry::Folder(cleanup::sample_backup()),
            Entry::Key(registry::example()),
        ];
        let result = restore_each(
            &entries,
            |v| {
                if matches!(v, Entry::Folder(_)) {
                    Err("Existing folder".into())
                } else {
                    Ok(())
                }
            },
            |_, ok| {
                recorded.borrow_mut().push(ok);
                if ok {
                    Err("Log unavailable".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(*recorded.borrow(), vec![false, true]);
        assert_eq!(result.successes, 1);
        assert_eq!(result.failures.len(), 1);
        assert!(result.failures[0].contains("Existing folder"));
        assert!(result.log_failed);
    }
}
