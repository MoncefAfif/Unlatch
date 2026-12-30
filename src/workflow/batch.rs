//! Last batch, in memory only. The cards are historical observations. Their
//! only action can request a fresh, read-only scan for one exact identity.
use super::{App, Dialog, Done, Flow, Job, Pending, Prefs, Program, RichText, ScrollArea, Ui};
use crate::{Report, cleanup::FolderMode, model::human_bytes, style::*};
use std::path::PathBuf;

#[derive(PartialEq, Debug)]
enum Outcome {
    Skipped,
    Completed,
    Review(Option<String>),
    Failed(String),
}

pub(super) struct Row {
    target: Pending,
    outcome: Outcome,
    scan: Option<Snapshot>,
}

// Avoid retaining full file previews, launch commands or registry items for
// hundreds of programs. These paths can never be submitted for a move.
struct Snapshot {
    parents: usize,
    folders: Vec<(PathBuf, u64, bool)>,
    keys: Vec<(String, String)>,
    warnings: Vec<String>,
    blocked: Option<String>,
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
            target: Pending::from_app(app),
            outcome: Outcome::Skipped,
            scan: None,
        }
    }

    fn can_review(&self) -> bool {
        matches!(self.outcome, Outcome::Completed | Outcome::Review(_))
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
    pub(super) fn record_scan(&mut self, report: &Report, inventory: Option<&[String]>) {
        if self.results.is_empty() {
            return;
        }
        let target = Pending::from_app(&report.app);
        let row = if self.running {
            self.results.get_mut(self.index.saturating_sub(1))
        } else {
            // Subsequent scans and moves refresh the details, never rewrite
            // the outcome of the original queue or populate skipped rows.
            self.results
                .iter_mut()
                .find(|r| r.target == target && r.can_review())
        };
        if let Some(row) = row
            && row.target == target
        {
            row.scan = Some(Snapshot::from_scan(report, inventory));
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
            self.dialog = Some(Dialog::BatchResults);
        }
    }

    pub(crate) fn batch_results(&mut self, ui: &mut Ui, limit: f32) -> bool {
        let results = &self.flow.results;
        heading(ui, "Batch cleanup review", 21.);
        let completed = results
            .iter()
            .filter(|r| r.outcome == Outcome::Completed)
            .count();
        ui.label(
            RichText::new(format!(
                "{}   {completed} / {}",
                tr("Completed"),
                results.len()
            ))
            .color(accent())
            .strong(),
        );
        note(
            ui,
            "Latest scans by app. Scan again before choosing what to move. Nothing is selected automatically.",
        );
        let mut review = None;
        ScrollArea::vertical()
            .id_salt("batch results")
            .max_height(limit)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for row in results {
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
        button(ui, "Close", false).clicked()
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
