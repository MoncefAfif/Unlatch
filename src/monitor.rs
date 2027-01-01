//! On-demand inventory comparisons. Only registration identity, display name,
//! version and top-level names are persisted. A difference is never attributed
//! to a particular installer or used to select a cleanup target.
use crate::{cleanup, history, inventory, style::*};
use egui::{CollapsingHeader, Label, RichText, Ui};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    os::windows::fs::MetadataExt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    UI::Shell::{CSIDL_APPDATA, CSIDL_LOCAL_APPDATA},
};
use winreg::{RegKey, enums::*};

mod export;
pub(crate) use export::{Format, Preview};
mod sessions;
pub(crate) use sessions::{Selection, capture, clear, compare, historical, load, reload};

const FILE: &str = "snapshot.dat";
const LIMIT: usize = 4096;
const FIELD: usize = 1024;
const PAGE: usize = 32;
const TITLES: [&str; 6] = [
    "Installed apps",
    "Local AppData",
    "Roaming AppData",
    r"HKCU\Software",
    r"HKLM\Software (64-bit)",
    r"HKLM\Software (32-bit)",
];

#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Info {
    name: String,
    version: String,
}

impl Info {
    fn label(&self) -> String {
        if self.version.is_empty() {
            self.name.clone()
        } else {
            format!("{}  ·  {}", self.name, self.version)
        }
    }
}

// Do not silently truncate IDs or collapse duplicate names. Either case could
// be mistaken for a real addition or removal when doing a later comparison.
#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
struct Source {
    partial: bool,
    entries: BTreeMap<String, Info>,
}
fn safe(s: &str) -> bool {
    s.len() <= FIELD
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
impl Source {
    fn insert(&mut self, id: &str, name: String, version: String) {
        let key = id.to_lowercase();
        if self.entries.len() == LIMIT
            || key.is_empty()
            || name.is_empty()
            || !safe(&key)
            || !safe(&name)
            || !safe(&version)
            || self.entries.insert(key, Info { name, version }).is_some()
        {
            self.partial = true;
        }
    }
    fn names(&mut self, names: impl Iterator<Item = io::Result<String>>) {
        for (i, item) in names.take(LIMIT + 1).enumerate() {
            let Ok(name) = item else {
                self.partial = true;
                break;
            };
            if i >= LIMIT {
                self.partial = true;
                break;
            }
            self.insert(&name, name.clone(), String::new());
        }
    }
    fn valid(&self) -> bool {
        self.entries.len() <= LIMIT
            && self.entries.iter().all(|(key, info)| {
                !key.is_empty()
                    && !info.name.is_empty()
                    && safe(key)
                    && safe(&info.name)
                    && safe(&info.version)
            })
    }
}

fn programs() -> Source {
    let mut source = Source::default();
    match inventory::list_with_warnings() {
        Ok((programs, warnings)) => {
            source.partial = !warnings.is_empty() || programs.len() > LIMIT;
            for app in programs.into_iter().take(LIMIT) {
                source.insert(&app.id, app.name, app.version);
            }
        }
        Err(_) => source.partial = true,
    }
    source
}
fn folders_at(root: &Path, local: bool) -> io::Result<Source> {
    let _pins = cleanup::guard_path(root)?;
    let mut source = Source::default();
    for (i, item) in fs::read_dir(root)?.take(LIMIT + 1).enumerate() {
        if i >= LIMIT {
            source.partial = true;
            break;
        }
        let item = item?;
        // DirEntry::metadata uses the directory entry itself on Windows.
        // Never descend into or inspect the target of a link.
        let meta = item.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            continue;
        }
        let Ok(name) = item.file_name().into_string() else {
            source.partial = true;
            continue;
        };
        // Saving the before snapshot may itself create this folder.
        if !local || !name.eq_ignore_ascii_case("Unlatch") {
            source.insert(&name, name.clone(), String::new());
        }
    }
    Ok(source)
}

fn folder(id: u32) -> Source {
    cleanup::known_folder(id)
        .and_then(|p| folders_at(&p, id == CSIDL_LOCAL_APPDATA))
        .unwrap_or_else(|_| Source {
            partial: true,
            ..Default::default()
        })
}

fn software(user: bool, view: u32) -> Source {
    let root = RegKey::predef(if user {
        HKEY_CURRENT_USER
    } else {
        HKEY_LOCAL_MACHINE
    });
    let mut source = Source::default();
    match root.open_subkey_with_flags("Software", KEY_ENUMERATE_SUB_KEYS | view) {
        Ok(key) => source.names(key.enum_keys()),
        Err(_) => source.partial = true,
    }
    source
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: u8,
    taken: u64,
    sources: [Source; 6],
}
impl Snapshot {
    fn read() -> Result<Self, String> {
        let sources = [
            programs(),
            folder(CSIDL_LOCAL_APPDATA),
            folder(CSIDL_APPDATA),
            software(true, KEY_WOW64_64KEY),
            software(false, KEY_WOW64_64KEY),
            software(false, KEY_WOW64_32KEY),
        ];
        if sources.iter().all(|s| s.partial) {
            return Err("No inventory could be read.".into());
        }
        Ok(Self {
            format: 1,
            taken: now(),
            sources,
        })
    }
    fn decode(data: &[u8]) -> Result<Self, String> {
        const ERROR: &str = "Invalid snapshot data.";
        let snapshot: Self = serde_json::from_slice(data).map_err(|_| ERROR.to_owned())?;
        if !snapshot.valid() {
            return Err(ERROR.into());
        }
        Ok(snapshot)
    }
    fn valid(&self) -> bool {
        self.format == 1 && self.taken != 0 && self.sources.iter().all(Source::valid)
    }
    fn load() -> Result<Option<(Self, [u8; 32])>, String> {
        let data = history::read_local(FILE).map_err(|e| e.to_string())?;
        data.as_deref()
            .map(|bytes| Ok((Self::decode(bytes)?, Sha256::digest(bytes).into())))
            .transpose()
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Added,
    Removed,
    Changed,
}

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All changes",
            Self::Added => "Added",
            Self::Removed => "Removed",
            Self::Changed => "Changed",
        }
    }

    fn shows(self, kind: Self) -> bool {
        self == Self::All || self == kind
    }
}

#[derive(Debug, Default)]
struct Delta {
    before: usize,
    after: Option<usize>,
    before_partial: bool,
    after_partial: bool,
    added: Vec<String>,
    removed: Vec<String>,
    changed: Vec<(String, String)>,
}
impl Delta {
    fn partial(&self) -> bool {
        self.before_partial || self.after_partial
    }

    fn between(before: &Source, after: Option<&Source>) -> Self {
        let mut result = Self {
            before: before.entries.len(),
            after: after.map(|s| s.entries.len()),
            before_partial: before.partial,
            after_partial: after.is_some_and(|s| s.partial),
            ..Default::default()
        };
        let Some(after) = after.filter(|_| !result.partial()) else {
            return result;
        };
        for (key, entry) in &after.entries {
            match before.entries.get(key) {
                None => result.added.push(entry.label()),
                Some(old) if old != entry => result.changed.push((old.label(), entry.label())),
                _ => {}
            }
        }
        for (key, entry) in &before.entries {
            if !after.entries.contains_key(key) {
                result.removed.push(entry.label());
            }
        }
        result
    }
    fn count(&self) -> usize {
        self.added.len() + self.removed.len() + self.changed.len()
    }

    fn visible(&self, filter: Filter) -> usize {
        match filter {
            Filter::All => self.count(),
            Filter::Added => self.added.len(),
            Filter::Removed => self.removed.len(),
            Filter::Changed => self.changed.len(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Comparison {
    pub(crate) selected: Selection,
    pub(crate) choices: Vec<String>,
    before: u64,
    after: Option<u64>,
    groups: Vec<Delta>,
    // Keep timestamps only. Reload an exact revision for a different pair
    // rather than keeping an entire decrypted archive resident in the UI.
    readings: Vec<u64>,
    span: (usize, usize),
}
impl Comparison {
    pub(crate) fn compared(&self) -> bool {
        self.after.is_some()
    }

    pub(crate) fn historical_span(&self) -> Option<(usize, usize)> {
        (self.readings.len() >= 3 && self.span != (0, self.readings.len() - 1)).then_some(self.span)
    }

    pub(crate) fn same_pair(&self, other: &Self) -> bool {
        // A legacy revision covers only the baseline, never the second reading.
        !self.selected.name.is_empty() && self.selected == other.selected && self.span == other.span
    }

    // A baseline can be replaced in another window, even within the same second.
    // Only keep an existing comparison if the saved snapshot is byte-identical.
    pub(crate) fn includes(&self, loaded: &Self) -> bool {
        self.compared() && !loaded.compared() && self.selected == loaded.selected
    }

    fn from_snapshots(before: &Snapshot, after: Option<&Snapshot>, baseline: [u8; 32]) -> Self {
        let groups = before
            .sources
            .iter()
            .enumerate()
            .map(|(i, b)| Delta::between(b, after.map(|s| &s.sources[i])))
            .collect();
        Self {
            selected: Selection::legacy(baseline),
            choices: vec![String::new()],
            before: before.taken,
            after: after.map(|s| s.taken),
            groups,
            readings: Vec::new(),
            span: (0, 0),
        }
    }

    pub(crate) fn choose_readings(&self, ui: &mut Ui) -> Option<(usize, usize)> {
        if self.readings.len() < 3 {
            return None;
        }
        let mut span = self.span;
        let label = |i: usize| format!("#{}  ·  {}", i + 1, crate::guide::utc(self.readings[i]));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Before"));
            egui::ComboBox::from_id_salt("before-reading")
                .selected_text(label(span.0))
                .width(230.)
                .show_ui(ui, |ui| {
                    for i in 0..self.readings.len() - 1 {
                        ui.selectable_value(&mut span.0, i, label(i));
                    }
                });
            span.1 = span.1.max(span.0 + 1);
            ui.label(tr("After"));
            egui::ComboBox::from_id_salt("after-reading")
                .selected_text(label(span.1))
                .width(230.)
                .show_ui(ui, |ui| {
                    for i in span.0 + 1..self.readings.len() {
                        ui.selectable_value(&mut span.1, i, label(i));
                    }
                });
        });
        (span != self.span).then_some(span)
    }

    pub(crate) fn choose_filter(&self, ui: &mut Ui, filter: &mut Filter) {
        ui.horizontal_wrapped(|ui| {
            for kind in [Filter::All, Filter::Added, Filter::Removed, Filter::Changed] {
                let count: usize = self.groups.iter().map(|g| g.visible(kind)).sum();
                ui.selectable_value(filter, kind, tr(&format!("{} ({count})", kind.label())));
            }
        });
        if *filter != Filter::All {
            note(
                ui,
                "Exports include only matching changes. Source totals stay unfiltered.",
            );
        }
    }

    pub(crate) fn render(&self, ui: &mut Ui, filter: Filter) {
        let age = |t| {
            let elapsed = now().saturating_sub(t);
            match elapsed {
                0..60 => tr("just now"),
                60..3600 => tr(&format!("{} min ago", elapsed / 60)),
                3600..86400 => tr(&format!("{} h ago", elapsed / 3600)),
                _ => tr(&format!("{} d ago", elapsed / 86400)),
            }
        };
        ui.horizontal_wrapped(|ui| {
            heading(
                ui,
                format!("{}  ·  {}", tr("Before"), age(self.before)),
                16.,
            );
            if let Some(t) = self.after {
                heading(ui, format!("{}  ·  {}", tr("After"), age(t)), 16.);
            }
        });
        if self.after.is_some() {
            note(ui, "Changes may also come from other apps or Windows.");
        }
        if self.groups.iter().any(Delta::partial) {
            note(
                ui,
                "Some names could not be read. Incomplete groups are excluded from comparisons.",
            );
        }
        for (i, (name, group)) in TITLES.iter().zip(&self.groups).enumerate() {
            let label = match group.after {
                Some(after) => format!("{}   ·   {}  →  {after}", tr(name), group.before),
                None => format!("{}   ·   {}", tr(name), group.before),
            };
            if group.partial() || group.visible(filter) == 0 {
                ui.horizontal_wrapped(|ui| {
                    raw_heading(ui, label, 15.);
                    if group.partial() {
                        note(ui, "Incomplete");
                    } else if group.count() != 0 {
                        note(ui, "No matching changes");
                    } else if self.after.is_some() {
                        note(ui, "No differences");
                    }
                });
                continue;
            }
            CollapsingHeader::new(RichText::new(label).font(bold(15.)).color(accent()))
                .id_salt((
                    "changes",
                    i,
                    self.before,
                    self.after,
                    &self.selected.name,
                    self.span,
                ))
                .default_open(true)
                .show(ui, |ui| {
                    for (kind, color) in [
                        (Filter::Added, green()),
                        (Filter::Removed, danger()),
                        (Filter::Changed, accent()),
                    ] {
                        let count = group.visible(kind);
                        if !filter.shows(kind) || count == 0 {
                            continue;
                        }
                        let key = ui.id().with((kind.label(), "page"));
                        let pages = count.div_ceil(PAGE);
                        let mut page = ui
                            .data(|d| d.get_temp::<usize>(key).unwrap_or(0))
                            .min(pages - 1);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{}   ·   {count}", tr(kind.label())))
                                    .color(color)
                                    .font(bold(14.)),
                            );
                            if pages > 1 {
                                if page > 0 && ui.small_button(tr("Earlier")).clicked() {
                                    page -= 1
                                }
                                note(ui, format!("{} / {pages}", page + 1));
                                if page + 1 < pages && ui.small_button(tr("Next")).clicked() {
                                    page += 1
                                }
                                ui.data_mut(|d| d.insert_temp(key, page));
                            }
                        });
                        for row in page * PAGE..((page + 1) * PAGE).min(count) {
                            let text = match kind {
                                Filter::Added => group.added[row].clone(),
                                Filter::Removed => group.removed[row].clone(),
                                Filter::Changed => {
                                    let (old, new) = &group.changed[row];
                                    format!("{old}   →   {new}")
                                }
                                Filter::All => unreachable!(),
                            };
                            ui.add(Label::new(text).wrap().selectable(true));
                        }
                    }
                });
        }
    }
}

#[cfg(all(feature = "preview", not(test)))]
pub(crate) fn sample() -> Comparison {
    let taken = now();
    let before = Snapshot {
        format: 1,
        taken: taken.saturating_sub(300),
        sources: Default::default(),
    };
    let mut after = Snapshot {
        format: 1,
        taken,
        sources: Default::default(),
    };
    after.sources[0].insert("example", "Alpine Studio".into(), "2.0".into());
    for i in [1, 3] {
        after.sources[i].insert("example", "Alpine Studio".into(), String::new());
    }
    Comparison::from_snapshots(&before, Some(&after), [0; 32])
}

#[cfg(test)]
pub(crate) fn history_fixture(span: (usize, usize)) -> Comparison {
    let mut view = fixture(1, true);
    view.selected.name = "Editor".into();
    view.choices = vec![view.selected.name.clone()];
    view.readings = vec![100, 200, 200];
    view.span = span;
    view
}

#[cfg(test)]
pub(crate) fn fixture(baseline: u8, compared: bool) -> Comparison {
    let mut before = Snapshot {
        format: 1,
        taken: 100,
        sources: Default::default(),
    };
    let mut after = Snapshot {
        format: 1,
        taken: 200,
        sources: Default::default(),
    };
    before.sources[0].insert("private-id", "Private → app".into(), "1".into());
    after.sources[0].insert("private-id", "Private app".into(), "2".into());
    before.sources[1].insert("old", "Private folder".into(), String::new());
    after.sources[2].insert("new", " =Private, \"name\"".into(), String::new());
    before.sources[3].partial = true;
    after.sources[3].insert("ghost", "Unconfirmed".into(), String::new());
    after.sources[4].partial = true;
    Comparison::from_snapshots(&before, compared.then_some(&after), [baseline; 32])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Source {
        let mut source = Source::default();
        source.names(names.iter().map(|s| Ok((*s).into())));
        source
    }

    #[test]
    fn compare_identity_independently_from_display_name_and_version() {
        let mut before = names(&["Old", "Unchanged"]);
        before.insert("registration-A", "Editor".into(), "1.2".into());
        let mut after = names(&["New", "Unchanged"]);
        after.insert("registration-a", "Editor Pro".into(), "2".into());
        let delta = Delta::between(&before, Some(&after));
        assert_eq!(delta.before, 3);
        assert_eq!(delta.after, Some(3));
        assert_eq!(
            delta.changed,
            [("Editor  ·  1.2".to_string(), "Editor Pro  ·  2".to_string())]
        );
        assert_eq!(delta.added, ["New"]);
        assert_eq!(delta.removed, ["Old"]);
    }

    #[test]
    fn incomplete_sources_never_create_phantom_additions_or_removals() {
        let full = names(&["A", "B"]);
        let mut failed = Source::default();
        failed.names([Ok("C".into()), Err(io::Error::other("denied"))].into_iter());
        for (a, b) in [(&full, &failed), (&failed, &full)] {
            let delta = Delta::between(a, Some(b));
            assert!(delta.partial());
            assert_eq!(delta.count(), 0);
        }
        assert!(names(&["A", "a"]).partial);
        assert!(names(&["Spoofed\u{202e}"]).partial);
        assert!(names(&[&"x".repeat(FIELD + 1)]).partial);
        let mut large = Source::default();
        large.names((0..).map(|i| Ok(i.to_string())));
        assert!(large.partial);
        assert_eq!(large.entries.len(), LIMIT);
    }

    #[test]
    fn snapshots_reject_unexpected_fields_and_formats() {
        let snapshot = Snapshot {
            format: 1,
            taken: 1,
            sources: Default::default(),
        };
        let data = serde_json::to_vec(&snapshot).unwrap();
        assert!(Snapshot::decode(&data).is_ok());
        let mut data = serde_json::to_value(snapshot).unwrap();
        data["format"] = 2.into();
        assert!(Snapshot::decode(&serde_json::to_vec(&data).unwrap()).is_err());
        data["format"] = 1.into();
        data["command"] = "unwanted".into();
        assert!(Snapshot::decode(&serde_json::to_vec(&data).unwrap()).is_err());
    }

    #[test]
    fn folder_snapshot_never_reads_descendants_or_captures_its_own_storage() {
        let root = std::env::temp_dir().join(format!(
            "unlatch-snapshot-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("Sample").join("private")).unwrap();
        fs::write(root.join("secret.txt"), b"unrelated").unwrap();
        fs::create_dir(root.join("Unlatch")).unwrap();
        let seen = folders_at(&root, true).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert!(!seen.partial);
        assert_eq!(seen.entries, names(&["Sample"]).entries);
    }
}
