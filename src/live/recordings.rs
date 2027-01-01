//! Recordings are private, read-only evidence. Only user-requested saves
//! persist them, with the same Windows account encryption as snapshots.
use super::*;
use crate::{Program, guide::utc, history};
use serde::{Deserialize, Serialize};
use std::thread::JoinHandle;

const FILE: &str = "recordings.dat";
const MAX: usize = 12;
const LIMIT: usize = 32 * 1024 * 1024;
const FULL: &str = "Recording storage is full. Export and remove an older recording first.";
const FAILED: &str = "Could not open recordings. Saved data was left unchanged.";
const STALE: &str = "This recording changed. Reload before removing it.";
const INVALID: &str = "Check the recording name, version and paths.";

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Origin {
    pub(super) path: String,
    pub(super) branch: String,
    pub(super) start: u64,
    pub(super) stop: Option<u64>,
}
impl Origin {
    pub(super) fn start(path: &str, branch: &str) -> Self {
        Self {
            path: path.to_owned(),
            branch: branch.to_owned(),
            start: now(),
            stop: None,
        }
    }
    pub(super) fn finish(&mut self) {
        self.stop = Some(now());
    }
    fn times(&self) -> String {
        let first = utc(self.start);
        self.stop
            .map(|last| format!("{first}  →  {}", utc(last)))
            .unwrap_or(first)
    }
    pub(super) fn show(&self, ui: &mut Ui) {
        ui.label(
            egui::RichText::new(format!("{}  ·  {}", tr("Recorded targets"), self.times()))
                .strong(),
        );
        ui.add(
            egui::Label::new(format!("{}   ·   {}", self.path, self.branch))
                .wrap()
                .selectable(true),
        );
    }
}

fn plain(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit && !text.chars().any(char::is_control)
}
fn folded(name: &str) -> String {
    cleanup::app_folder(name.trim()).to_lowercase()
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Association {
    pub(super) name: String,
    pub(super) version: String,
    registration: String,
}
impl Association {
    pub(super) fn folded_name(&self) -> String {
        folded(&self.name)
    }
    fn valid(&self) -> bool {
        plain(&self.name, 512)
            && plain(&self.version, 256)
            && plain(&self.registration, 2048)
            && (!folded(&self.name).is_empty()
                || (self.name.is_empty()
                    && self.version.is_empty()
                    && self.registration.is_empty()))
    }
    fn matches(&self, app: &Program) -> bool {
        !self.name.is_empty()
            && folded(&self.name) == folded(&app.name)
            && (self.registration.is_empty() || app.id.is_empty() || self.registration == app.id)
    }
    pub(super) fn title(&self) -> String {
        if self.name.is_empty() {
            return tr("Unlinked recording");
        }
        format!("{}  {}", self.name, self.version).trim().to_owned()
    }
    fn edit(&mut self, ui: &mut Ui, apps: &[Program]) {
        ui.horizontal_wrapped(|ui| {
            let edited_name = ui
                .add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text(tr("App name (optional)"))
                        .desired_width(185.),
                )
                .changed();
            let edited_version = ui
                .add(
                    egui::TextEdit::singleline(&mut self.version)
                        .hint_text(tr("Version"))
                        .desired_width(105.),
                )
                .changed();
            if edited_name || edited_version {
                self.registration.clear();
            }
            egui::ComboBox::from_id_salt("link-installation")
                .selected_text(tr("Choose installed app"))
                .show_ui(ui, |ui| {
                    let query = self.name.trim().to_lowercase();
                    for app in apps
                        .iter()
                        .filter(|p| !p.hidden && p.name.to_lowercase().contains(&query))
                    {
                        let title = format!(
                            "{}   {}  ·  {}  ·  {}",
                            app.name,
                            app.version,
                            app.publisher,
                            tr(if app.per_user {
                                "Per-user"
                            } else {
                                "System-wide"
                            })
                        );
                        if ui
                            .selectable_label(
                                !app.id.is_empty() && self.registration == app.id,
                                title,
                            )
                            .on_hover_text(&app.id)
                            .clicked()
                        {
                            *self = Self {
                                name: app.name.clone(),
                                version: app.version.clone(),
                                registration: app.id.clone(),
                            };
                        }
                    }
                });
            if !self.name.is_empty() && ui.small_button(tr("Unlink")).clicked() {
                *self = Self::default();
            }
        });
    }
}

// A name somewhere in a path is an observation only. Do not treat substring
// matches or an event occurring during setup as proof of program ownership.
pub(super) fn hint(line: &str, app: &str) -> &'static str {
    let (kind, gap) = event_kind(line);
    if kind == "Status" {
        return "Status";
    }
    if gap {
        return "After gap";
    }
    if !app.is_empty()
        && line.split_once("   ").is_some_and(|(_, payload)| {
            payload.split(" → ").any(|side| {
                let value = side.split_once("  ").map_or(side, |(s, _)| s);
                value.split(['\\', '/']).any(|part| folded(part) == app)
            })
        })
    {
        "Name match"
    } else {
        "Unattributed"
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    origin: Origin,
    association: Association,
    coverage: Coverage,
    rows: VecDeque<(u64, String)>,
}
impl Recording {
    fn valid(&self) -> bool {
        self.origin.stop.is_some()
            && !self.origin.path.trim().is_empty()
            && plain(&self.origin.path, 32767)
            && branch_valid(&self.origin.branch)
            && self.association.valid()
            && self.coverage.subscriptions <= 3
            && self.rows.len() <= 2048
            && self.rows.iter().all(|(_, s)| plain(s, 1024))
            && self.rows.iter().map(|r| r.0).is_sorted()
    }
    fn title(&self) -> String {
        format!(
            "{}  ·  {}  ·  {} {}",
            self.association.title(),
            utc(self.origin.start),
            self.rows.len(),
            tr("Events")
        )
    }
    fn review(&self, ui: &mut Ui, app: &Program) {
        self.origin.show(ui);
        self.coverage.show(ui, false);
        if !app.version.is_empty()
            && !self.association.version.is_empty()
            && app.version != self.association.version
        {
            ui.colored_label(danger(), tr("Different app version. Check each entry."));
        }
        note(
            ui,
            "Event names are clues only. Unattributed activity may belong to other programs.",
        );
        let name = folded(&self.association.name);
        ScrollArea::vertical()
            .max_height(172.)
            .id_salt("recording-evidence")
            .show_rows(ui, 19., self.rows.len(), |ui, range| {
                for index in range {
                    let (t, line) = &self.rows[index];
                    let row = format!("+{t:04}s   {}  ·  {line}", tr(hint(line, &name)));
                    ui.add(egui::Label::new(&row).truncate().selectable(true))
                        .on_hover_text(row);
                }
            });
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    recordings: Vec<Recording>,
}
enum Change {
    Save(Recording),
    Delete(Recording),
}
impl Archive {
    fn decode(data: Option<Vec<u8>>) -> Result<Self, String> {
        let Some(data) = data else {
            return Ok(Self::default());
        };
        if data.len() > LIMIT {
            return Err(FAILED.into());
        }
        let archive: Self = serde_json::from_slice(&data).map_err(|_| FAILED)?;
        if archive.recordings.len() > MAX || !archive.recordings.iter().all(Recording::valid) {
            return Err(FAILED.into());
        }
        Ok(archive)
    }
    fn apply(&mut self, change: Change) -> Result<(), String> {
        match change {
            Change::Save(value) => {
                if !value.valid() {
                    return Err(INVALID.into());
                }
                if self.recordings.contains(&value) {
                    return Err("Recording already saved.".into());
                }
                if self.recordings.len() >= MAX {
                    return Err(FULL.into());
                }
                self.recordings.insert(0, value);
            }
            Change::Delete(value) => {
                let i = self
                    .recordings
                    .iter()
                    .position(|entry| *entry == value)
                    .ok_or(STALE)?;
                self.recordings.remove(i);
            }
        }
        Ok(())
    }
}

fn transact(change: Option<Change>) -> Result<Archive, String> {
    // Screenshots and automated tests never touch the user's archive.
    if cfg!(any(test, feature = "preview")) {
        return Ok(Archive::default());
    }
    let Some(change) = change else {
        return Archive::decode(history::read_local(FILE).map_err(|_| FAILED)?);
    };
    let mut result = None;
    history::update_local(FILE, |existing| {
        let mut archive = Archive::decode(existing).map_err(io::Error::other)?;
        archive.apply(change).map_err(io::Error::other)?;
        let bytes = serde_json::to_vec(&archive).map_err(io::Error::other)?;
        if bytes.len() > LIMIT {
            return Err(io::Error::other(FULL));
        }
        result = Some(archive);
        Ok(bytes)
    })
    .map_err(|e| e.to_string())?;
    result.ok_or_else(|| FAILED.into())
}

#[derive(Default)]
pub(super) struct Library {
    archive: Option<Archive>,
    operation: Option<JoinHandle<Result<Archive, String>>>,
    pending_delete: Option<usize>,
    error: Option<String>,
    status: Option<&'static str>,
    pub(super) binding: Association,
}
impl Library {
    pub(super) fn reset_binding(&mut self) {
        self.binding = Association::default();
        self.status = None;
        self.pending_delete = None;
    }
    pub(super) fn busy(&self) -> bool {
        self.operation.is_some()
    }
    fn request(&mut self, ui: &Ui, change: Option<Change>) {
        if self.busy() {
            return;
        }
        self.pending_delete = None;
        self.error = None;
        self.status = match &change {
            None => None,
            Some(Change::Save(_)) => Some("Recording saved."),
            Some(Change::Delete(_)) => Some("Recording removed."),
        };
        self.operation = Some(std::thread::spawn(move || transact(change)));
        ui.ctx().request_repaint();
    }
    pub(super) fn poll(&mut self, ui: &Ui) {
        if let Some(handle) = self.operation.take() {
            if !handle.is_finished() {
                self.operation = Some(handle);
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                return;
            }
            match handle.join().unwrap_or_else(|_| Err(FAILED.into())) {
                Ok(new) => self.archive = Some(new),
                Err(e) => {
                    self.archive = None;
                    self.error = Some(e);
                    self.status = None;
                }
            }
        }
    }
    fn view(&mut self, ui: &mut Ui) -> Option<&[Recording]> {
        if self.archive.is_none() && self.error.is_none() && !self.busy() {
            self.request(ui, None);
        }
        if self.busy() {
            note(ui, "Loading recordings…");
            return None;
        }
        if let Some(error) = &self.error {
            ui.colored_label(danger(), tr(error));
        }
        if ui.small_button(tr("Reload recordings")).clicked() {
            self.request(ui, None);
            return None;
        }
        self.archive.as_ref().map(|a| a.recordings.as_slice())
    }
}

impl Session {
    #[cfg(test)]
    pub(crate) fn sample_recording(&mut self, app: &Program) {
        self.sample_timeline();
        self.origin = Some(Origin {
            path: r"C:\Fixture".into(),
            branch: r"Software\Fixture".into(),
            start: 100,
            stop: Some(105),
        });
        self.library.binding = Association {
            name: app.name.clone(),
            version: app.version.clone(),
            registration: app.id.clone(),
        };
        self.library.archive = Some(Archive {
            recordings: vec![self.snapshot().unwrap()],
        });
        self.clear_timeline();
    }
    pub(super) fn clear_timeline(&mut self) {
        self.origin = None;
        self.rows = Rows::default();
        self.coverage = Default::default();
        self.started = None;
        self.filter.clear();
        self.scope = Scope::All;
        self.library.reset_binding();
    }
    fn snapshot(&self) -> Result<Recording, String> {
        if self.running() {
            return Err("Stop recording".into());
        }
        let recording = Recording {
            origin: self.origin.clone().ok_or(INVALID)?,
            association: self.library.binding.clone(),
            rows: self
                .rows
                .lock()
                .map_err(|_| "Timeline unavailable.")?
                .clone(),
            coverage: *self
                .coverage
                .lock()
                .map_err(|_| "Recording summary unavailable.")?,
        };
        if !recording.valid() {
            return Err(INVALID.into());
        }
        Ok(recording)
    }
    fn open_recording(&mut self, saved: Recording) {
        self.clear_timeline();
        self.origin = Some(saved.origin);
        self.library.binding = saved.association;
        self.rows = Arc::new(Mutex::new(saved.rows));
        self.coverage = Arc::new(Mutex::new(saved.coverage));
        self.started = Some(Instant::now());
    }
    pub(super) fn recording_controls(&mut self, ui: &mut Ui, apps: &[Program]) {
        if self.origin.is_some() {
            egui::CollapsingHeader::new(tr("Link and save")).id_salt("recording-save").show(ui,|ui|{
                note(ui,"Saves all retained events and paths locally, encrypted for your Windows account. Link an app to review this recording in a scan.");
                ui.add_enabled_ui(!self.library.busy(),|ui|{
                    self.library.binding.edit(ui,apps);
                    if !cfg!(feature="preview") && button(ui,"Save recording",true).clicked(){
                        match self.snapshot(){
                            Ok(value)=>self.library.request(ui,Some(Change::Save(value))),
                            Err(e)=>self.library.error=Some(e),
                        }
                    }
                });
            });
        }
        if self.library.busy() {
            note(ui, "Loading recordings…");
        } else if let Some(error) = &self.library.error {
            ui.colored_label(danger(), tr(error));
        } else if let Some(message) = self.library.status {
            ui.colored_label(green(), tr(message));
        }
        egui::CollapsingHeader::new(tr("Saved recordings"))
            .id_salt("recording-list")
            .show(ui, |ui| {
                let mut deleting = self.library.pending_delete;
                let Some(items) = self.library.view(ui) else {
                    return;
                };
                if items.is_empty() {
                    note(ui, "No saved recordings.");
                    return;
                }
                let mut open = None;
                let mut remove = None;
                if self.started.is_some() {
                    note(
                        ui,
                        "Clear the current timeline before opening another recording.",
                    );
                }
                for (i, item) in items.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(item.title());
                            if self.started.is_none()
                                && ui.small_button(tr("Open recording")).clicked()
                            {
                                open = Some(item.clone());
                            }
                            if deleting == Some(i) {
                                if ui.small_button(tr("Confirm removal")).clicked() {
                                    remove = Some(item.clone());
                                }
                                if ui.small_button(tr("Cancel")).clicked() {
                                    deleting = None;
                                }
                            } else if !cfg!(feature = "preview")
                                && ui.small_button(tr("Remove recording")).clicked()
                            {
                                deleting = Some(i);
                            }
                        });
                    });
                }
                self.library.pending_delete = deleting;
                if let Some(r) = open {
                    self.open_recording(r);
                }
                if let Some(r) = remove {
                    self.library.request(ui, Some(Change::Delete(r)));
                }
            });
    }
    pub(crate) fn evidence(&mut self, ui: &mut Ui, app: &Program) {
        self.library.poll(ui);
        egui::CollapsingHeader::new(tr("Installation evidence"))
            .id_salt(("scan-evidence", &app.id, &app.name))
            .show(ui, |ui| {
                note(
                    ui,
                    "Linked by app name. Recorded events never authorize removal.",
                );
                let Some(items) = self.library.view(ui) else {
                    return;
                };
                let mut any = false;
                for (i, item) in items
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.association.matches(app))
                {
                    any = true;
                    egui::CollapsingHeader::new(item.title())
                        .id_salt(("review-recording", i, item.origin.start))
                        .show(ui, |ui| {
                            item.review(ui, app);
                        });
                }
                if !any {
                    note(ui, "No linked recordings for this app.");
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Recording {
        Recording {
            origin: Origin {
                path: r"C:\Private folder".into(),
                branch: r"Software\Private branch".into(),
                start: 54321,
                stop: Some(54329),
            },
            association: Association {
                name: "Alpine Tools".into(),
                version: "34.9".into(),
                registration: "Private ID".into(),
            },
            rows: VecDeque::from([
                (2, "Added   Alpine Tools  34.9".to_owned()),
                (3, r"Created   Other\Notes.txt".to_owned()),
                (7, "After gap · Changed   Alpine Tools".to_owned()),
            ]),
            coverage: Coverage {
                gaps: 1,
                dropped: 3,
                ..Default::default()
            },
        }
    }
    #[test]
    fn recording_round_trip_preserves_original_targets_even_when_next_setup_changes() {
        let entry = fixture();
        let mut archive = Archive::default();
        archive.apply(Change::Save(entry.clone())).unwrap();
        assert!(archive.apply(Change::Save(entry.clone())).is_err());
        let bytes = serde_json::to_vec(&archive).unwrap();
        let mut stored = Archive::decode(Some(bytes)).unwrap();
        let mut session = Session::default();
        session.open_recording(stored.recordings.pop().unwrap());
        session.path = r"D:\New folder".into();
        session.branch = r"Software\New app".into();
        session.filter = "After gap".into();
        assert!(session.snapshot().unwrap() == entry);
        assert!(!session.running());
        session.clear_timeline();
        assert!(session.snapshot().is_err() && session.library.binding.name.is_empty());
    }
    #[test]
    fn saved_recordings_refuse_tampered_rows_and_stale_removal() {
        let entry = fixture();
        let mut other = entry.clone();
        other.rows.pop_back();
        let mut archive = Archive::default();
        archive.apply(Change::Save(other.clone())).unwrap();
        assert_eq!(archive.apply(Change::Delete(entry)), Err(STALE.into()));
        assert!(archive.recordings[0] == other);
        archive.apply(Change::Delete(other.clone())).unwrap();
        assert!(archive.recordings.is_empty());
        other.origin.stop = None;
        assert!(archive.apply(Change::Save(other)).is_err());
        assert!(Archive::decode(Some(br#"{"recordings":[],"unexpected":true}"#.to_vec())).is_err());
        let mut invalid = fixture();
        invalid.rows.push_back((0, "incorrect sequence".into()));
        assert!(!invalid.valid());
        invalid = fixture();
        invalid.rows[0].1.push('\n');
        assert!(!invalid.valid());
        let mut archive = Archive::default();
        for i in 0..MAX {
            let mut r = fixture();
            r.association.version = i.to_string();
            archive.apply(Change::Save(r)).unwrap();
        }
        assert_eq!(archive.apply(Change::Save(fixture())), Err(FULL.into()));
    }
    #[test]
    fn name_hints_and_linked_scans_never_merge_ambiguous_names_or_registrations() {
        let link = fixture().association;
        let mut app = Program {
            name: "Alpine Tools (x64)".into(),
            ..Default::default()
        };
        assert!(link.matches(&app));
        app.id = "other-id".into();
        assert!(!link.matches(&app));
        app.id = link.registration.clone();
        app.name = "Alpine Tools Plus".into();
        assert!(!link.matches(&app));
        assert!(!Association::default().matches(&app));
        for (line, label) in [
            (r"Created   Alpine Tools\config", "Name match"),
            (r"Created   Alpine Tools Plus\config", "Unattributed"),
            (r"Added   Alpine Tools  8.2", "Name match"),
            (r"Added   HKCU\Software\Alpine Tools   [ab]", "Name match"),
            (r"After gap · Added   Alpine Tools", "After gap"),
            (r"Registry timeline ready", "Status"),
        ] {
            assert_eq!(hint(line, &link.folded_name()), label);
        }
    }
}
