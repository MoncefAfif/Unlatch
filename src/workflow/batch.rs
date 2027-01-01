//! Last batch, encrypted locally. The cards are historical observations. Their
//! actions can request a new scan or rebuild a queue preview from fresh inventory.
use super::{App, Dialog, Done, Flow, Job, Pending, Prefs, Program, RichText, ScrollArea, Ui};
use crate::{Report, cleanup::FolderMode, history, model::human_bytes, style::*};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(PartialEq, Debug, Serialize, Deserialize)]
enum Outcome {
    Skipped,
    Completed,
    Review(Option<String>),
    Failed(String),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    target: Pending,
    outcome: Outcome,
    scan: Option<Snapshot>,
}

// Avoid retaining full file previews, launch commands or registry items for
// hundreds of programs. These paths can never be submitted for a move.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    parents: usize,
    folders: Vec<(PathBuf, u64, bool)>,
    keys: Vec<(String, String)>,
    warnings: Vec<String>,
    blocked: Option<String>,
}

const FILE: &str = "batch.dat";
const INVALID: &str = "Invalid saved batch results.";
const CHANGED: &str = "Batch results changed in another window. Reopen Unlatch.";

// A saved result has no launch command, quiet-mode flag, queued job or
// permission to move a folder. Retain a generation even after clearing it so
// an older window cannot silently resurrect a forgotten batch.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<R> {
    generation: u64,
    started: u64,
    rows: R,
}

impl Record<Vec<Row>> {
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let record: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if record.generation == 0
            || record.rows.is_empty() != (record.started == 0)
            || record.rows.iter().any(|row| {
                row.target.id.trim().is_empty()
                    || row.target.name.trim().is_empty()
                    || (!row.can_review() && row.scan.is_some())
            })
        {
            return Err(INVALID.into());
        }
        Ok(record)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Issues,
    Leftovers,
    Skipped,
}

impl Filter {
    fn includes(self, row: &Row) -> bool {
        match self {
            Self::All => true,
            Self::Issues => {
                matches!(row.outcome, Outcome::Review(_) | Outcome::Failed(_))
                    || row
                        .scan
                        .as_ref()
                        .is_some_and(|s| s.blocked.is_some() || !s.warnings.is_empty())
            }
            Self::Leftovers => row
                .scan
                .as_ref()
                .is_some_and(|s| s.parents != 0 || !s.keys.is_empty()),
            Self::Skipped => row.outcome == Outcome::Skipped,
        }
    }
}

enum SaveError {
    Results(String),
    Forget(String),
}

#[derive(Default)]
pub(super) struct Store {
    generation: u64,
    started: u64,
    error: Option<SaveError>,
    confirming: bool,
    query: String,
    filter: Filter,
}

impl Store {
    fn reset_view(&mut self) {
        self.confirming = false;
        self.query.clear();
        self.filter = Filter::All;
    }

    pub(super) fn begin(&mut self) {
        self.started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .max(1);
        self.reset_view();
    }

    pub(super) fn save_failed(&self) -> bool {
        self.error.is_some()
    }

    fn filtered<'a>(&mut self, ui: &mut Ui, rows: &'a [Row]) -> (Vec<&'a Row>, bool) {
        let mut changed = false;
        ui.horizontal(|ui| {
            changed = ui
                .add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text(tr("Search by app, publisher or ID"))
                        .desired_width(ui.available_width() - 95.),
                )
                .changed();
            if ui
                .add_enabled(
                    !self.query.is_empty() || self.filter != Filter::All,
                    egui::Button::new(tr("Clear")).small(),
                )
                .clicked()
            {
                self.reset_view();
                changed = true;
            }
        });
        let query = self.query.trim().to_lowercase();
        let mut matches: Vec<_> = rows.iter().filter(|r| r.matches(&query)).collect();
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (Filter::All, "All apps"),
                (Filter::Issues, "Issues"),
                (Filter::Leftovers, "Leftovers"),
                (Filter::Skipped, "Skipped"),
            ] {
                let count = matches.iter().filter(|row| filter.includes(row)).count();
                changed |= ui
                    .selectable_value(&mut self.filter, filter, format!("{} ({count})", tr(label)))
                    .changed();
            }
        });
        if changed {
            self.confirming = false;
        }
        matches.retain(|r| self.filter.includes(r));
        (matches, changed)
    }

    fn encode(&self, rows: &[Row], disk: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let generation = disk
            .map(Record::decode)
            .transpose()?
            .map_or(0, |r| r.generation);
        if generation != self.generation {
            return Err(CHANGED.into());
        }
        let record = Record {
            generation: generation.checked_add(1).ok_or(CHANGED)?,
            started: if rows.is_empty() { 0 } else { self.started },
            rows,
        };
        serde_json::to_vec(&record).map_err(|e| e.to_string())
    }

    fn save(&mut self, rows: &[Row]) -> bool {
        let write = if self.generation == u64::MAX {
            Err(std::io::Error::other(CHANGED))
        } else if cfg!(any(test, feature = "preview")) {
            Ok(())
        } else {
            history::update_local(FILE, |disk| {
                self.encode(rows, disk.as_deref())
                    .map_err(std::io::Error::other)
            })
        };
        if let Err(error) = write {
            self.error = Some(if rows.is_empty() {
                SaveError::Forget(error.to_string())
            } else {
                SaveError::Results(error.to_string())
            });
            return false;
        }
        self.generation += 1;
        self.error = None;
        true
    }
}

impl Snapshot {
    fn from_scan(report: &Report, inventory: Option<&[String]>) -> Self {
        let mut warnings = report.warnings.clone();
        if let Some(notes) = inventory {
            warnings.extend_from_slice(notes);
        }
        Self {
            parents: report.found.len(),
            folders: report
                .folder_rows(FolderMode::KeepData)
                .map(|(f, cache)| (f.path.clone(), f.bytes, cache))
                .collect(),
            keys: report
                .registry
                .iter()
                .map(|key| (key.path(), key.exclusion_key()))
                .collect(),
            warnings,
            blocked: report.blocked.clone(),
        }
    }

    fn show(&self, ui: &mut Ui, prefs: &Prefs, locked: bool) {
        if let Some(reason) = &self.blocked {
            ui.colored_label(danger(), tr(reason));
        }
        if !self.warnings.is_empty() {
            ui.colored_label(
                danger(),
                format!("{} ({})", tr("Warnings"), self.warnings.len()),
            );
        }
        if self.blocked.is_some()
            && self.parents == 0
            && self.keys.is_empty()
            && self.warnings.is_empty()
        {
            return;
        }
        let summary = format!(
            "{} · {}    {} · {}",
            tr("Matched folders"),
            self.parents,
            tr("Registry matches"),
            self.keys.len()
        );
        if self.parents == 0 && self.keys.is_empty() && self.warnings.is_empty() {
            note(ui, summary);
            return;
        }
        egui::CollapsingHeader::new(summary)
            .id_salt("matches")
            .show(ui, |ui| {
                for warning in &self.warnings {
                    ui.colored_label(danger(), tr(warning));
                }
                for (path, bytes, cache) in &self.folders {
                    let label = if locked || prefs.excludes_path(path) {
                        "Protected"
                    } else if *cache {
                        "Cache"
                    } else {
                        "Kept by default"
                    };
                    ui.label(format!("{} · {}", tr(label), human_bytes(*bytes)));
                    ui.add(
                        egui::Label::new(path.display().to_string())
                            .wrap()
                            .selectable(true),
                    );
                }
                for (path, exclusion) in &self.keys {
                    if locked || prefs.excludes(exclusion) {
                        note(ui, "Protected by your settings");
                    }
                    ui.add(egui::Label::new(path).wrap().selectable(true));
                }
            });
    }
}

impl Row {
    pub(super) fn new(app: &Program) -> Self {
        Self {
            target: Pending::versioned(app),
            outcome: Outcome::Skipped,
            scan: None,
        }
    }

    fn can_review(&self) -> bool {
        matches!(self.outcome, Outcome::Completed | Outcome::Review(_))
    }

    fn matches(&self, query: &str) -> bool {
        let p = &self.target;
        query.is_empty()
            || [&p.name, &p.publisher, &p.id]
                .iter()
                .any(|s| s.to_lowercase().contains(query))
    }

    fn review_target(&self) -> Option<Program> {
        self.can_review().then(|| self.target.target())
    }

    fn show(&self, ui: &mut Ui, prefs: &Prefs) -> Option<Program> {
        let (label, color) = match self.outcome {
            Outcome::Completed => ("Completed", green()),
            Outcome::Review(_) => ("Review required", accent()),
            Outcome::Failed(_) => ("Failed", danger()),
            Outcome::Skipped => ("Skipped", muted()),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr(label)).color(color).strong());
            ui.add(egui::Label::new(RichText::new(&self.target.name).font(bold(15.))).wrap())
                .on_hover_text(&self.target.id);
            if !self.target.publisher.trim().is_empty() {
                ui.label(RichText::new(&self.target.publisher).color(muted()));
            }
        });
        if let Outcome::Failed(message) | Outcome::Review(Some(message)) = &self.outcome {
            ui.colored_label(danger(), tr(message));
        }
        if let Some(scan) = &self.scan {
            scan.show(ui, prefs, prefs.protected_id(&self.target.id));
        }
        if self.can_review() && ui.button(tr("Scan and review")).clicked() {
            return self.review_target();
        }
        None
    }
}

impl Flow {
    /// Show completed work separately from the running vendor and queued apps.
    pub(crate) fn dashboard(&mut self, ui: &mut Ui) {
        let done = self.index.saturating_sub(1);
        let waiting = self.queue.len();
        let matches = self
            .results
            .iter()
            .take(done)
            .filter(|row| Filter::Leftovers.includes(row))
            .count();
        heading(
            ui,
            format!(
                "{}   {} / {}",
                tr("Batch uninstall"),
                self.index,
                self.total
            ),
            18.,
        );
        if let Some(app) = self.selected.first() {
            ui.add(egui::Label::new(format!("{}  {}", app.name, app.version)).truncate())
                .on_hover_text(&app.id);
        }
        ui.add(egui::ProgressBar::new(
            done as f32 / self.total.max(1) as f32,
        ));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(green(), format!("{}  {done}", tr("Completed")));
            ui.label(format!("{}  {waiting}", tr("Waiting")));
            ui.label(format!("{}  {matches}", tr("Leftovers")));
        });
        if self.cancelled {
            note(ui, "No more uninstallers will start.");
        } else if let Some(next) = self.queue.front() {
            ui.add(
                egui::Label::new(format!("{}   {}  {}", tr("Next"), next.name, next.version))
                    .truncate(),
            )
            .on_hover_text(&next.id);
            if button(ui, "Cancel remaining", false).clicked() {
                self.cancelled = true;
            }
        }
    }

    pub(crate) fn load_results(&mut self) -> Result<(), String> {
        if let Some(bytes) = history::read_local(FILE).map_err(|e| e.to_string())? {
            self.accept_results(Record::decode(&bytes)?);
        }
        Ok(())
    }

    fn accept_results(&mut self, record: Record<Vec<Row>>) {
        self.batch_store = Store {
            generation: record.generation,
            started: record.started,
            ..Default::default()
        };
        self.results = record.rows;
    }

    pub(super) fn record_start(&mut self) -> bool {
        // Until the vendor wizard returns, an interrupted launch must
        // remain uncertain on disk. Never restart it on the user's behalf.
        if let Some(row) = self.results.get_mut(self.index.saturating_sub(1)) {
            row.outcome = Outcome::Review(None);
            return self.batch_store.save(&self.results);
        }
        false
    }

    pub(super) fn record_scan(&mut self, report: &Report, inventory: Option<&[String]>) {
        if self.results.is_empty() {
            return;
        }
        let row = if self.running {
            self.results.get_mut(self.index.saturating_sub(1))
        } else {
            // Subsequent scans and moves refresh the details, never rewrite
            // the outcome of the original queue or populate skipped rows.
            self.results
                .iter_mut()
                .find(|r| r.target.matches(&report.app) && r.can_review())
        };
        if let Some(row) = row
            && row.target.matches(&report.app)
        {
            row.scan = Some(Snapshot::from_scan(report, inventory));
            // A batch launch persists its scan and final outcome together.
            if !self.running {
                self.batch_store.save(&self.results);
            }
        }
    }

    pub(super) fn record_launch(&mut self, result: &Result<Done, String>, removed: bool) {
        if let Some(row) = self.results.get_mut(self.index.saturating_sub(1)) {
            row.outcome = match result {
                Ok(Done::LaunchRejected(reason)) => Outcome::Failed(reason.clone()),
                // A wait error can mean the vendor process is still running.
                Err(reason) => Outcome::Review(Some(reason.clone())),
                _ if removed => Outcome::Completed,
                _ => Outcome::Review(None),
            };
            self.batch_store.save(&self.results);
        }
    }
}

impl App {
    pub(crate) fn launch_blocked(&mut self, reason: String) {
        if self.flow.running {
            self.flow
                .record_launch(&Ok(Done::LaunchRejected(reason)), false);
            self.flow.halt();
            self.dialog = Some(Dialog::BatchResults);
        } else {
            self.dialog = Some(Dialog::Error(reason));
        }
    }

    pub(crate) fn batch_results_button(&mut self, ui: &mut Ui) {
        if !self.flow.running
            && !self.flow.results.is_empty()
            && ui.small_button(tr("View batch results")).clicked()
        {
            self.flow.batch_store.reset_view();
            self.dialog = Some(Dialog::BatchResults);
        }
    }

    pub(crate) fn batch_results(&mut self, ui: &mut Ui, limit: f32) -> bool {
        let results = &self.flow.results;
        heading(ui, "Batch cleanup review", 21.);
        let store = &mut self.flow.batch_store;
        if let Some(SaveError::Results(error)) = &store.error {
            ui.colored_label(danger(), tr("Could not save batch results."));
            ui.label(tr(error));
            if !matches!(error.as_str(), CHANGED | INVALID)
                && ui.small_button(tr("Retry saving results")).clicked()
            {
                store.confirming = false;
                store.save(results);
            }
        } else if let Some(SaveError::Forget(error)) = &store.error {
            ui.colored_label(danger(), tr("Could not forget batch results."));
            ui.label(tr(error));
        }
        let completed = results
            .iter()
            .filter(|r| r.outcome == Outcome::Completed)
            .count();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}   {completed} / {}",
                    tr("Completed"),
                    results.len()
                ))
                .color(accent())
                .strong(),
            );
            if store.started != 0 {
                note(ui, crate::guide::utc(store.started));
            }
        });
        if !store.confirming && store.error.is_none() {
            note(
                ui,
                "Latest scans by app. Scan again before choosing what to move. Nothing is selected automatically.",
            );
        }
        let (rows, changed) = store.filtered(ui, results);
        let skipped: Vec<_> = rows
            .iter()
            .filter(|row| row.outcome == Outcome::Skipped)
            .map(|row| row.target.clone())
            .collect();
        let mut review = None;
        let mut scroll = ScrollArea::vertical()
            .id_salt("batch results")
            .max_height((limit - 120.).max(90.))
            .auto_shrink([false, true]);
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            if rows.is_empty() {
                note(ui, "No matches in the available entries.");
            }
            for row in rows {
                ui.push_id(&row.target.id, |ui| {
                    ui.separator();
                    if let Some(app) = row.show(ui, &self.prefs) {
                        review = Some(app);
                    }
                });
            }
        });
        ui.separator();
        if let Some(app) = review {
            self.start(ui.ctx(), Job::Scan(app));
            return true;
        }
        if store.confirming {
            if store.filter != Filter::All || !store.query.is_empty() {
                ui.strong(tr("Forget all results, including hidden apps?"));
            }
            note(ui, "Pending scans and backups will be kept.");
        }
        let mut resume = false;
        let dismiss = ui
            .horizontal_wrapped(|ui| {
                if button(ui, "Close", false).clicked() {
                    return true;
                }
                if store.confirming {
                    if button(ui, "Cancel", false).clicked() {
                        store.confirming = false;
                    }
                    if button(ui, "Confirm", true).clicked() && store.save(&[]) {
                        self.flow.results.clear();
                        store.reset_view();
                        return true;
                    }
                } else {
                    if !skipped.is_empty()
                        && store.error.is_none()
                        && ui.small_button(tr("Resume skipped apps")).clicked()
                    {
                        resume = true;
                        return true;
                    }
                    if ui.small_button(tr("Forget batch results")).clicked() {
                        store.confirming = true;
                    }
                }
                false
            })
            .inner;
        if resume {
            self.preview_queue(ui.ctx(), skipped, true);
        }
        dismiss
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> Program {
        Program {
            id: id.into(),
            name: "Same name".into(),
            publisher: "One publisher".into(),
            command: "command that must never run".into(),
            ..Default::default()
        }
    }

    fn scanned(id: &str) -> Result<Done, String> {
        let mut folder = crate::cleanup::sample_finding();
        let mut cache = folder.clone();
        cache.path.push("Cache");
        cache.preview = Default::default();
        folder.caches.push(cache);
        let report = Report {
            app: app(id),
            found: vec![folder],
            registry: vec![crate::registry::example().item],
            blocked: None,
            warnings: vec![],
        };
        Ok(Done::Scanned(
            Box::new(report),
            Some((vec![], vec![])),
            None,
        ))
    }

    #[test]
    fn stored_results_reopen_for_review_without_commands_or_active_jobs() {
        let original = app("A");
        let mut row = Row::new(&original);
        row.outcome = Outcome::Completed;
        let Ok(Done::Scanned(report, _, _)) = scanned("A") else {
            unreachable!()
        };
        row.scan = Some(Snapshot::from_scan(&report, None));
        let store = Store {
            started: 123,
            ..Default::default()
        };
        let rows = [row, Row::new(&app("B"))];
        let raw = store.encode(&rows, None).unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(!text.contains("command") && !text.contains("quiet"));
        let mut flow = Flow::default();
        flow.accept_results(Record::decode(&raw).unwrap());
        assert!(!flow.running && !flow.quiet && flow.queue.is_empty());
        assert!(flow.selected.is_empty() && flow.pending.is_empty());
        assert_eq!(flow.batch_store.started, 123);
        assert!(flow.results[0].review_target().unwrap().command.is_empty());
        assert_eq!(flow.results[0].scan.as_ref().unwrap().folders.len(), 2);
        assert_eq!(flow.results[0].scan.as_ref().unwrap().keys.len(), 1);
        assert!(flow.results[1].review_target().is_none());
        let mut value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        value["rows"][0]["target"]["command"] = "ignored".into();
        assert!(Record::decode(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    #[test]
    fn forgotten_results_are_not_resurrected_by_an_older_window() {
        let store = Store {
            started: 123,
            ..Default::default()
        };
        let rows = [Row::new(&app("A"))];
        let raw = store.encode(&rows, None).unwrap();
        assert!(store.encode(&rows, Some(&raw)).is_err());
        let store = Store {
            generation: 1,
            ..store
        };
        let cleared = store.encode(&[], Some(&raw)).unwrap();
        let saved = Record::decode(&cleared).unwrap();
        assert!(saved.rows.is_empty() && saved.started == 0);
        assert_eq!(saved.generation, 2);
        assert!(store.encode(&rows, Some(&cleared)).is_err());
        assert!(store.encode(&rows, Some(b"invalid")).is_err());
        assert!(Record::decode(br#"{"generation":1,"started":1,"rows":[]}"#).is_err());
    }

    #[test]
    fn issue_and_leftover_filters_include_completed_scans_with_followup() {
        let mut row = Row::new(&app("registration-A"));
        assert!(row.matches("registration-a"));
        assert!(row.matches("publisher"));
        assert!(row.matches("same name"));
        assert!(!row.matches("command"));
        assert!(Filter::Skipped.includes(&row));
        assert!(!Filter::Issues.includes(&row));
        row.outcome = Outcome::Review(None);
        assert!(Filter::Issues.includes(&row));
        assert!(!Filter::Leftovers.includes(&row));
        row.outcome = Outcome::Completed;
        let Ok(Done::Scanned(mut report, _, _)) = scanned("registration-A") else {
            unreachable!()
        };
        report.found.clear();
        row.scan = Some(Snapshot::from_scan(&report, None));
        assert!(!Filter::Issues.includes(&row));
        assert!(Filter::Leftovers.includes(&row), "registry-only result");
        report.warnings.push("Partial scan".into());
        row.scan = Some(Snapshot::from_scan(&report, None));
        assert!(Filter::Issues.includes(&row));
        assert!(Filter::Leftovers.includes(&row));
        report.warnings.clear();
        report.registry.clear();
        row.scan = Some(Snapshot::from_scan(&report, None));
        assert!(!Filter::Issues.includes(&row));
        assert!(!Filter::Leftovers.includes(&row));
    }

    #[test]
    fn unsaved_batch_results_pause_before_the_next_launch() {
        let mut f = Flow {
            selected: vec![app("A"), app("B")],
            quiet: true,
            ..Default::default()
        };
        f.active = f.begin().unwrap().id;
        f.record_launch(&scanned("A"), true);
        f.batch_store.error = Some(SaveError::Results("Could not write batch.dat".into()));
        assert!(f.next(true).is_none());
        assert_eq!(f.selected, [app("B")]);
        assert_eq!(f.results[0].outcome, Outcome::Completed);
        assert_eq!(f.results[1].outcome, Outcome::Skipped);
        assert!(!f.running && !f.quiet && f.queue.is_empty());
        assert!(f.batch_store.save(&f.results));
        assert!(f.batch_store.error.is_none() && !f.running);
    }

    #[test]
    fn unavailable_batch_journal_blocks_launch_and_rolls_back_only_the_new_checkpoint() {
        let ctx = egui::Context::default();
        let mut state = App::new(&ctx);
        state.task = None;
        let previous = Pending::from_app(&app("original"));
        state.flow.pending.push(previous.clone());
        state.flow.selected = vec![app("A"), app("B")];
        let next = state.flow.begin().unwrap();
        state.flow.batch_store.generation = u64::MAX;
        let reason = state.before_launch(&next).unwrap_err();
        assert_eq!(reason, "Could not save batch results.");
        state.launch_blocked(reason);
        assert_eq!(state.flow.pending, [previous]);
        assert!(state.flow.before_current_launch.is_none());
        assert!(state.task.is_none() && !state.flow.running);
        assert!(matches!(state.flow.results[0].outcome, Outcome::Failed(_)));
        assert_eq!(state.flow.results[1].outcome, Outcome::Skipped);
    }

    #[test]
    fn power_loss_during_launch_leaves_only_that_app_needing_review() {
        let mut f = Flow {
            selected: vec![app("A"), app("B")],
            ..Default::default()
        };
        f.begin().unwrap();
        f.record_start();
        assert_eq!(f.results[0].outcome, Outcome::Review(None));
        assert_eq!(f.results[1].outcome, Outcome::Skipped);
        f.record_launch(&scanned("A"), true);
        f.next(true).unwrap();
        f.record_start();
        assert_eq!(f.results[0].outcome, Outcome::Completed);
        assert_eq!(f.results[1].outcome, Outcome::Review(None));
    }

    #[test]
    fn grouped_scans_keep_separate_identities_and_never_replay_commands() {
        let mut f = Flow {
            selected: vec![app("a"), app("b"), app("c")],
            ..Default::default()
        };
        f.active = f.begin().unwrap().id;
        let mut result = scanned("a");
        f.reconcile_scan(&mut result);
        f.record_launch(&result, true);
        f.active = f.next(true).unwrap().id;
        let mut result = scanned("b");
        let Ok(Done::Scanned(r, _, _)) = &mut result else {
            unreachable!()
        };
        r.blocked = Some("Still installed".into());
        f.reconcile_scan(&mut result);
        f.record_launch(&result, false);
        assert!(f.next(false).is_none());
        assert_eq!(f.results[0].outcome, Outcome::Completed);
        let target = f.results[0].review_target().unwrap();
        assert_eq!(target.id, "a");
        assert!(target.command.is_empty());
        let first = f.results[0].scan.as_ref().unwrap();
        assert_eq!(first.parents, 1);
        assert_eq!(first.folders.len(), 2);
        assert!(!first.folders[0].2);
        assert!(first.folders[1].2);
        assert_eq!(first.keys.len(), 1);
        assert_eq!(f.results[1].outcome, Outcome::Review(None));
        assert_eq!(f.results[2].outcome, Outcome::Skipped);
        assert!(f.results[2].review_target().is_none());

        // A cleanup rescan refreshes only the matching row.
        let mut second_scan = scanned("b");
        let Ok(Done::Scanned(r, _, _)) = &mut second_scan else {
            unreachable!()
        };
        r.found.clear();
        r.registry.clear();
        r.app.publisher = "Different publisher".into();
        f.reconcile_scan(&mut second_scan);
        assert!(f.results[1].scan.as_ref().unwrap().blocked.is_some());
        let Ok(Done::Scanned(r, _, _)) = &mut second_scan else {
            unreachable!()
        };
        r.app = app("b");
        f.reconcile_scan(&mut second_scan);
        assert!(f.results[1].scan.as_ref().unwrap().folders.is_empty());
        assert_eq!(f.results[0].scan.as_ref().unwrap().parents, 1);
        assert_eq!(f.results[1].outcome, Outcome::Review(None));
        f.reconcile_scan(&mut scanned("c"));
        assert!(f.results[2].scan.is_none());
        f.begin().unwrap();
        assert!(f.results.iter().all(|r| r.scan.is_none()));
    }
}
