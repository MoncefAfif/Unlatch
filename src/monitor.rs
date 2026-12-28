//! On-demand inventory comparisons. Only registration identity, display name,
//! version and top-level names are persisted. A difference is never attributed
//! to a particular installer or used to select a cleanup target.
use crate::{cleanup, history, inventory, style::*};
use egui::{CollapsingHeader, Label, RichText, Ui};
use serde::{Deserialize, Serialize};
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
        if snapshot.format != 1
            || snapshot.taken == 0
            || !snapshot.sources.iter().all(Source::valid)
        {
            return Err(ERROR.into());
        }
        Ok(snapshot)
    }
    fn load() -> Result<Option<Self>, String> {
        let data = history::read_local(FILE).map_err(|e| e.to_string())?;
        data.as_deref().map(Self::decode).transpose()
    }
}

#[derive(Debug, Default)]
struct Delta {
    before: usize,
    after: Option<usize>,
    partial: bool,
    added: Vec<String>,
    removed: Vec<String>,
    changed: Vec<String>,
}
impl Delta {
    fn between(before: &Source, after: Option<&Source>) -> Self {
        let mut result = Self {
            before: before.entries.len(),
            after: after.map(|s| s.entries.len()),
            partial: before.partial || after.is_some_and(|s| s.partial),
            ..Default::default()
        };
        let Some(after) = after.filter(|_| !result.partial) else {
            return result;
        };
        for (key, entry) in &after.entries {
            match before.entries.get(key) {
                None => result.added.push(entry.label()),
                Some(old) if old != entry => {
                    result
                        .changed
                        .push(format!("{}   →   {}", old.label(), entry.label()))
                }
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
}

#[derive(Debug)]
pub(crate) struct Comparison {
    before: u64,
    after: Option<u64>,
    groups: Vec<Delta>,
}
impl Comparison {
    fn from_snapshots(before: &Snapshot, after: Option<&Snapshot>) -> Self {
        let groups = before
            .sources
            .iter()
            .enumerate()
            .map(|(i, b)| Delta::between(b, after.map(|s| &s.sources[i])))
            .collect();
        Self {
            before: before.taken,
            after: after.map(|s| s.taken),
            groups,
        }
    }

    pub(crate) fn render(&self, ui: &mut Ui) {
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
        if self.groups.iter().any(|s| s.partial) {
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
            if group.partial || group.count() == 0 {
                ui.horizontal_wrapped(|ui| {
                    raw_heading(ui, label, 15.);
                    if group.partial {
                        note(ui, "Incomplete");
                    } else if self.after.is_some() {
                        note(ui, "No differences");
                    }
                });
                continue;
            }
            CollapsingHeader::new(RichText::new(label).font(bold(15.)).color(accent()))
                .id_salt(("changes", i, self.before, self.after))
                .default_open(true)
                .show(ui, |ui| {
                    for (kind, rows, color) in [
                        ("Added", &group.added, green()),
                        ("Removed", &group.removed, danger()),
                        ("Changed", &group.changed, accent()),
                    ] {
                        if rows.is_empty() {
                            continue;
                        }
                        let key = ui.id().with((kind, "page"));
                        let pages = rows.len().div_ceil(PAGE);
                        let mut page = ui
                            .data(|d| d.get_temp::<usize>(key).unwrap_or(0))
                            .min(pages - 1);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{}   ·   {}", tr(kind), rows.len()))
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
                        for text in rows.iter().skip(page * PAGE).take(PAGE) {
                            ui.add(Label::new(text.as_str()).wrap().selectable(true));
                        }
                    }
                });
        }
    }
}

pub(crate) fn capture() -> Result<Comparison, String> {
    if history::read_local(FILE)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err("Clear the saved snapshot before taking another.".into());
    }
    let before = Snapshot::read()?;
    let data = serde_json::to_vec(&before).map_err(|e| e.to_string())?;
    if data.len() > 10 * 1024 * 1024 {
        return Err("Save failed. The snapshot was too large.".into());
    }
    history::write_local(FILE, &data).map_err(|e| e.to_string())?;
    Ok(Comparison::from_snapshots(&before, None))
}

pub(crate) fn compare() -> Result<Comparison, String> {
    let before = Snapshot::load()?.ok_or("Take a snapshot before comparing.")?;
    let after = Snapshot::read()?;
    Ok(Comparison::from_snapshots(&before, Some(&after)))
}

pub(crate) fn load() -> Result<Option<Comparison>, String> {
    Ok(Snapshot::load()?.map(|before| Comparison::from_snapshots(&before, None)))
}

pub(crate) fn clear() -> Result<(), String> {
    history::clear_snapshot().map_err(|e| e.to_string())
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
        assert_eq!(delta.changed, ["Editor  ·  1.2   →   Editor Pro  ·  2"]);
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
            assert!(delta.partial);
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
