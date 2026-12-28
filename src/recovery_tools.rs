//! Review-only previews, measured storage changes and independent restores.
//! A grouped restore never merges trees or retries a completed operation.
use crate::{cleanup, history, model::Recovery, registry};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Storage::FileSystem::GetDiskFreeSpaceExW, UI::Shell::CSIDL_LOCAL_APPDATA,
};

mod ui;

const MAX_ITEMS: usize = 64;
const HINTS: [&str; 3] = ["Possible saves", "Possible profile", "Possible settings"];

#[derive(Debug, Clone)]
struct PreviewEntry {
    relative: String,
    size: Option<u64>,
    hint: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Preview {
    entries: Vec<PreviewEntry>,
    samples: [usize; 4],
    total: usize,
}

fn hint(path: &Path) -> Option<usize> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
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
    .contains(&name.as_str())
        || [".sav", ".save", ".savegame", ".gamesave"]
            .iter()
            .any(|s| name.ends_with(s))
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
    .contains(&name.as_str())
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
    .contains(&name.as_str())
        || ["config.", "settings.", "preferences.", "options."]
            .iter()
            .any(|s| name.starts_with(s))
        || [".ini", ".cfg", ".toml", ".conf"]
            .iter()
            .any(|s| name.ends_with(s))
    {
        Some(2)
    } else {
        None
    }
}

impl Preview {
    /// Samples have a reserved slot for every protected category, so late
    /// matches cannot be hidden by a large cache at the start of a scan.
    pub(crate) fn personal_data(&self) -> bool {
        self.samples[..3].iter().any(|&n| n != 0)
    }

    // Keep a fixed number of rows per category, even for very long names
    // and when many cache files sort before the user's saves or settings.
    pub(crate) fn observe(&mut self, path: &Path, directory: bool, bytes: u64) {
        self.total += 1;
        let hint = hint(path);
        let group = hint.unwrap_or(3);
        if self.samples[group] >= [8, 8, 8, 24][group] {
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

pub(crate) fn purge(backup: &cleanup::Backup) -> Result<(), String> {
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
    Ok(())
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

    #[cfg(feature = "preview")]
    fn sample() -> Self {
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

fn valid_set(entries: &[Entry]) -> bool {
    let Some(first) = entries.first() else {
        return false;
    };
    let app = first.app().to_lowercase();
    let mut seen = HashSet::<std::path::PathBuf>::new();
    !app.is_empty()
        && entries.len() <= MAX_ITEMS
        && entries.iter().all(|e| {
            let path = std::path::PathBuf::from(e.destination().to_lowercase());
            e.app().to_lowercase() == app
                && !seen
                    .iter()
                    .any(|p| p.starts_with(&path) || path.starts_with(p))
                && seen.insert(path)
        })
}

#[derive(Default)]
pub(crate) struct Summary {
    successes: usize,
    failures: Vec<String>,
    log_failed: bool,
}

fn restore_each(
    entries: &[Entry],
    restore: impl Fn(&Entry) -> Result<(), String>,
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
    Restore(Vec<Entry>),
}

pub(crate) enum Outcome {
    Dashboard(Box<Disk>),
    Restored(Summary),
}

impl Action {
    pub(crate) fn writing(&self) -> bool {
        matches!(self, Self::Restore(_))
    }
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Dashboard => "Reading storage usage…",
            Self::Restore(_) => "Restoring selected backups…",
        }
    }
    pub(crate) fn run(self) -> Outcome {
        match self {
            Self::Dashboard => Outcome::Dashboard(Box::new(Disk::measure())),
            Self::Restore(entries) => {
                Outcome::Restored(restore_each(&entries, Entry::restore, Entry::record))
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Tools {
    disk: Option<Box<Disk>>,
    selection: Vec<Entry>,
    review: Option<Vec<Entry>>,
    requested: bool,
    summary: Option<Summary>,
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(p.samples, [1, 1, 1, 24]);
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
