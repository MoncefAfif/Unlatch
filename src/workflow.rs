//! Batch jobs keep commands only in memory. Resume records can initiate a fresh
//! read-only scan, never a vendor launch or an automatic cleanup.
use crate::{App, Dialog, Done, Job, Program, history, inventory, preferences::Prefs, style::*};
use egui::{Context, RichText, ScrollArea, Ui};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

mod batch;
mod estimate;
mod planner;
pub(crate) use planner::QueuePlan;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    id: String,
    name: String,
    publisher: String,
    // Old queues and scan-only checkpoints only have the registration identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
}
impl Pending {
    pub(crate) fn matches(&self, app: &Program) -> bool {
        self.id == app.id && self.name == app.name && self.publisher == app.publisher
    }
    fn label(&self) -> String {
        if self.publisher.trim().is_empty() {
            self.name.clone()
        } else {
            format!("{} · {}", self.name, self.publisher)
        }
    }
    fn from_app(p: &Program) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            publisher: p.publisher.clone(),
            version: None,
        }
    }
    fn versioned(p: &Program) -> Self {
        Self {
            version: Some(p.version.clone()),
            ..Self::from_app(p)
        }
    }
    pub(crate) fn target(&self) -> Program {
        Program {
            id: self.id.clone(),
            name: self.name.clone(),
            publisher: self.publisher.clone(),
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub(crate) struct Flow {
    pub selected: Vec<Program>,
    pub quiet: bool,
    saved: Vec<Pending>,
    before_current_launch: Option<Vec<Pending>>,
    pub pending: Vec<Pending>,
    pub read_error: bool,
    pub selecting: bool,
    pub queue: VecDeque<Program>,
    pub total: usize,
    pub index: usize,
    pub running: bool,
    pub cancelled: bool,
    pub active: String,
    pub summary: Option<String>,
    results: Vec<batch::Row>,
    batch_store: batch::Store,
    estimate: Option<estimate::Measurement>,
    loaded: Vec<Pending>,
}
impl Flow {
    pub fn load(&mut self) -> Result<(), String> {
        if let Some(data) = history::read_local("resume.dat").map_err(|e| e.to_string())? {
            let pending: Vec<Pending> =
                serde_json::from_slice(&data).map_err(|_| "Invalid pending scans.")?;
            if pending.len() > 500
                || pending
                    .iter()
                    .any(|p| p.id.is_empty() || p.name.trim().is_empty())
            {
                return Err("Invalid scan entries.".into());
            }
            self.pending = pending;
        }
        Ok(())
    }
    fn save(&self, previous: &[Pending]) -> Result<(), String> {
        if self.read_error {
            return Err("Saved scan list is unreadable.".into());
        }
        if self.pending.len() > 500 {
            return Err("Dismiss some saved scans first.".into());
        }
        if cfg!(any(test, feature = "preview")) {
            return Ok(());
        }
        history::update_local("resume.dat", |raw| {
            let disk: Vec<Pending> = raw
                .as_deref()
                .map(serde_json::from_slice)
                .transpose()?
                .unwrap_or_default();
            if disk != previous {
                return Err(std::io::Error::other(
                    "Pending scans changed in another window. Reopen Unlatch and retry.",
                ));
            }
            Ok(serde_json::to_vec(&self.pending)?)
        })
        .map_err(|e| e.to_string())
    }
    pub fn load_queue(&mut self) -> Result<(), String> {
        if let Some(raw) = history::read_local("queue.dat").map_err(|e| e.to_string())? {
            let saved: Vec<Pending> =
                serde_json::from_slice(&raw).map_err(|_| "Unreadable saved queue.")?;
            if saved.len() > 500
                || saved
                    .iter()
                    .any(|p| p.id.is_empty() || p.name.trim().is_empty())
            {
                return Err("Invalid saved queue.".into());
            }
            self.saved = saved;
        }
        Ok(())
    }
    fn save_queue(&mut self, clear: bool) -> Result<(), String> {
        if self.selected.len() > 500 && !clear {
            return Err("Choose up to 500 apps.".into());
        }
        let next: Vec<_> = if clear {
            vec![]
        } else {
            self.selected.iter().map(Pending::versioned).collect()
        };
        if !cfg!(any(test, feature = "preview")) {
            history::update_local("queue.dat", |old| {
                let disk: Vec<Pending> = old
                    .as_deref()
                    .map(serde_json::from_slice)
                    .transpose()?
                    .unwrap_or_default();
                if disk != self.saved {
                    return Err(std::io::Error::other("Queue changed. Reopen Unlatch."));
                }
                Ok(serde_json::to_vec(&next)?)
            })
            .map_err(|e| e.to_string())?;
        }
        self.saved = next;
        Ok(())
    }
    fn halt(&mut self) {
        if self.running {
            self.summary = Some(format!(
                "Queue paused at {} of {}. Review the remaining apps before continuing.",
                self.index, self.total
            ));
        }
        self.running = false;
        self.quiet = false;
        self.queue.clear();
    }
    fn ready(&self, prefs: &Prefs, current: &[Program]) -> bool {
        !self.selected.is_empty()
            && self.selected.len() <= 500
            && self.selected.iter().all(|p| {
                !prefs.protected(p) && current.contains(p) && inventory::preview(p).is_ok()
            })
    }
    pub(crate) fn begin(&mut self) -> Option<Program> {
        self.results = self.selected.iter().map(batch::Row::new).collect();
        self.batch_store.begin();
        self.queue = self.selected.iter().cloned().collect();
        self.total = self.queue.len();
        self.cancelled = false;
        self.running = self.total > 0;
        self.index = 1;
        self.summary = None;
        self.queue.pop_front()
    }
    fn next(&mut self, removed: bool) -> Option<Program> {
        if !self.running {
            return None;
        }
        if removed {
            self.selected.retain(|p| p.id != self.active);
        }
        // Don't open another vendor wizard while the last outcome is
        // missing from the journal. A save retry never resumes the queue.
        if !removed || self.cancelled || (!self.queue.is_empty() && self.batch_store.save_failed())
        {
            self.halt();
            return None;
        }
        if let Some(app) = self.queue.pop_front() {
            self.index += 1;
            return Some(app);
        }
        self.selecting = false;
        self.running = false;
        self.quiet = false;
        None
    }
    /// A resumed scan and the rescan after a cleanup can finish a checkpoint
    /// just as the initial scan can. Keep uncertain results available to retry.
    pub(crate) fn reconcile_scan(&mut self, result: &mut Result<Done, String>) {
        self.reconcile_checkpoint(result);
        if let Ok(Done::Scanned(report, listing, _)) = result {
            self.record_scan(
                report,
                listing.as_ref().map(|(_, warnings)| warnings.as_slice()),
            );
        }
    }
    fn reconcile_checkpoint(&mut self, result: &mut Result<Done, String>) {
        let Ok(Done::Scanned(report, Some((_, warnings)), _)) = result else {
            return;
        };
        if report.blocked.is_some()
            || !warnings.is_empty()
            || !report.warnings.is_empty()
            || !report.found.is_empty()
            || !report.registry.is_empty()
            || report.app.id.is_empty()
            || !self.pending.iter().any(|p| p.matches(&report.app))
        {
            return;
        }
        if let Err(e) = self.forget(&Pending::from_app(&report.app)) {
            report
                .warnings
                .push(format!("Could not clear the pending scan. {e}"));
            // Keep the current report visible instead of starting another job.
            if self.running {
                self.cancelled = true;
            }
        }
    }
    fn forget(&mut self, target: &Pending) -> Result<(), String> {
        let old = self.pending.clone();
        self.pending.retain(|x| x != target);
        if let Err(e) = self.save(&old) {
            self.pending = old;
            return Err(e);
        }
        Ok(())
    }

    fn finish_checkpoint(&mut self, result: &mut Result<Done, String>) {
        if let Ok(Done::LaunchRejected(reason)) = result {
            self.undo_checkpoint(reason);
        } else {
            self.before_current_launch = None;
        }
    }

    fn undo_checkpoint(&mut self, reason: &mut String) {
        if let Some(previous) = self.before_current_launch.take() {
            let checkpoint = std::mem::replace(&mut self.pending, previous);
            if let Err(e) = self.save(&checkpoint) {
                self.pending = checkpoint;
                reason.push_str(&format!(" Could not undo the pending scan. {e}"));
            }
        }
    }
}

impl App {
    pub(crate) fn before_launch(&mut self, p: &Program) -> Result<(), String> {
        if self.prefs.protected(p) || (!cfg!(test) && Prefs::local()?.protected(p)) {
            return Err("This app is protected. Unlock it before uninstalling.".into());
        }
        if p.id.trim().is_empty() || p.name.trim().is_empty() {
            return Err("Missing application identity.".into());
        }
        let old = self.flow.pending.clone();
        // A registration can be reused. The previous app may still have
        // unreviewed publisher-specific folders under that same ID.
        self.flow.pending.retain(|x| !x.matches(p));
        self.flow.pending.insert(0, Pending::from_app(p));
        self.flow.active = p.id.clone();
        if let Err(e) = self.flow.save(&old) {
            self.flow.pending = old;
            return Err(format!("Cannot save the restart checkpoint. {e}"));
        }
        self.flow.before_current_launch = Some(old);
        if self.flow.running {
            if !self.flow.record_start() {
                let mut reason = String::from("Could not save batch results.");
                self.flow.undo_checkpoint(&mut reason);
                return Err(reason);
            }
            // If the vendor process stops reporting its status there may
            // never be a final scan to replace a previous selection.
            self.scan_stale = self.scan.is_some();
            self.selected.clear();
            self.folder_mode = Default::default();
        }
        self.confirm_baseline(p);
        Ok(())
    }
    pub(crate) fn finish_launch(
        &mut self,
        ctx: &Context,
        result: &mut Result<Done, String>,
    ) -> bool {
        self.flow.finish_checkpoint(result);
        if matches!(result, Err(_) | Ok(Done::LaunchRejected(_))) {
            self.baseline = None;
        }
        if !self.flow.running {
            return false;
        }
        let removed = matches!(result, Ok(Done::Scanned(r, Some((_, warnings)), _))
            if r.blocked.is_none() && warnings.is_empty() && r.app.id == self.flow.active
            && self.flow.selected.first() == Some(&r.app));
        self.flow.record_launch(result, removed);
        if let Some(app) = self.flow.next(removed) {
            if let Ok(Done::Scanned(_, Some((apps, warnings)), _)) = result {
                self.set_apps(ctx, std::mem::take(apps));
                self.catalog.warnings = std::mem::take(warnings);
            }
            self.start(ctx, Job::BatchLaunch(app, self.flow.quiet));
            return true;
        }
        // Preserve the last scan in Leftovers. Launch failures are already
        // displayed alongside the interrupted queue and skipped programs.
        self.dialog = Some(Dialog::BatchResults);
        !matches!(result, Ok(Done::Scanned(..)))
    }
    pub(crate) fn pending_bar(&mut self, ui: &mut Ui) {
        if self.flow.selected.is_empty() {
            self.flow.loaded.clear();
        }
        self.batch_results_button(ui);
        if let Some(msg) = &self.flow.summary {
            let mut dismiss = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(msg)).color(accent()));
                dismiss = ui.small_button(tr("Dismiss")).clicked();
            });
            if dismiss {
                self.flow.summary = None
            }
        }
        if self.flow.selecting {
            ui.horizontal_wrapped(|ui| {
                if !self.flow.selected.is_empty() && ui.small_button(tr("Save queue")).clicked() {
                    if self.flow.saved.is_empty() {
                        self.commit_saved_queue(false);
                    } else {
                        self.confirm_saved_queue(false);
                    }
                }
                if !self.flow.saved.is_empty() {
                    if ui.small_button(tr("Load saved queue")).clicked() {
                        self.preview_queue(ui.ctx(), self.flow.saved.clone(), false);
                    }
                    if ui.small_button(tr("Forget saved queue")).clicked() {
                        self.confirm_saved_queue(true);
                    }
                }
            });
        }
        if self.flow.pending.is_empty() {
            return;
        }
        let mut resume = None;
        let mut forget = None;
        ui.horizontal(|ui| {
            let n = self.flow.pending.len();
            ui.label(
                RichText::new(format!("{} ({})", tr("Pending scans"), n))
                    .color(accent())
                    .strong(),
            );
            let p = &self.flow.pending[0];
            if n == 1 {
                ui.add_sized(
                    [(ui.available_width() - 232.).clamp(64., 280.), 22.],
                    egui::Label::new(&p.name).truncate(),
                )
                .on_hover_text(p.label());
                if ui.small_button(tr("Resume scan")).clicked() {
                    resume = Some(p.target())
                }
                if ui.small_button(tr("Dismiss")).clicked() {
                    forget = Some(p.clone())
                }
            } else {
                ui.menu_button(tr("Resume scan"), |ui| {
                    ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                        for p in &self.flow.pending {
                            ui.horizontal(|ui| {
                                if ui.button(p.label()).on_hover_text(&p.id).clicked() {
                                    resume = Some(p.target());
                                    ui.close_menu()
                                }
                                if ui.small_button(tr("Dismiss")).clicked() {
                                    forget = Some(p.clone());
                                    ui.close_menu()
                                }
                            });
                        }
                    });
                });
            }
        });
        if let Some(target) = forget
            && let Err(e) = self.flow.forget(&target)
        {
            self.dialog = Some(Dialog::Error(e))
        }
        if let Some(p) = resume {
            self.start(ui.ctx(), Job::Scan(p))
        }
        ui.add_space(4.);
    }
    pub(crate) fn batch_dialog(&mut self, ui: &mut Ui, limit: f32) -> bool {
        heading(ui, "Review uninstall queue", 21.);
        self.flow.estimate_bar(ui, &self.prefs);
        ui.checkbox(
            &mut self.flow.quiet,
            tr("Quiet MSI removal without restart"),
        );
        if self.flow.quiet {
            note(
                ui,
                "Only matching Windows Installer product codes use quiet mode. Other apps keep their normal commands.",
            );
        }
        let ready = self.flow.ready(&self.prefs, &self.catalog.apps) && !self.flow.measuring();
        let mut drop = None;
        ScrollArea::vertical()
            .id_salt("batch commands")
            .max_height((limit - 92.).max(78.))
            .show(ui, |ui| {
                note(
                    ui,
                    "Review every command. Wizards run one at a time. A restart, cancellation or incomplete removal stops the queue. Cleanup always needs separate approval.",
                );
                note(
                    ui,
                    "The latest batch results are encrypted for this Windows account. Starting a new queue replaces them.",
                );
                if self.flow.selected.len() > 500 {
                    ui.colored_label(danger(), tr("Choose up to 500 apps."));
                }
                for (i, app) in self.flow.selected.iter().enumerate() {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button(tr("Remove from queue")).clicked() {
                            drop = Some(i)
                        }
                        ui.add(egui::Label::new(RichText::new(format!("{}. {}", i + 1, app.name)).strong()).wrap());
                    });
                    planner::identity(ui, app, self.flow.loaded.iter().find(|p| p.matches(app)));
                    if self.prefs.protected(app) || !self.catalog.apps.contains(app) {
                        ui.colored_label(danger(), tr("Protected or changed. Remove from queue."));
                    } else {
                        match inventory::batch_command(app, self.flow.quiet) {
                            Ok(cmd) => {
                                ui.add(egui::Label::new(cmd).wrap().selectable(true));
                            }
                            Err(e) => {
                                ui.colored_label(danger(), tr(&e));
                            }
                        }
                    }
                }
            });
        if let Some(i) = drop {
            self.flow.selected.remove(i);
            self.flow.estimate = None;
        }
        let mut dismiss = self.flow.selected.is_empty();
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Cancel", false).clicked() {
                dismiss = true
            }
            ui.add_enabled_ui(ready && !dismiss, |ui| {
                if button(ui, "Start queue", true).clicked()
                    && let Some(app) = self.flow.begin()
                {
                    dismiss = true;
                    self.start(ui.ctx(), Job::BatchLaunch(app, self.flow.quiet));
                }
            });
        });
        if dismiss && !self.flow.running {
            self.flow.quiet = false;
        }
        dismiss
    }
}
pub(crate) fn timeline(ui: &mut Ui, current: usize) {
    ui.horizontal_wrapped(|ui| {
        for (i, label) in ["Review", "Uninstall", "Scan", "Recovery"]
            .iter()
            .enumerate()
        {
            if i > 0 {
                ui.colored_label(muted(), "›");
            }
            let color = match i.cmp(&current) {
                std::cmp::Ordering::Equal => accent(),
                std::cmp::Ordering::Less => green(),
                _ => muted(),
            };
            ui.label(RichText::new(tr(label)).color(color).strong());
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str) -> Program {
        Program {
            id: id.into(),
            name: id.into(),
            command: "private command".into(),
            icon: "private icon".into(),
            ..Default::default()
        }
    }
    #[test]
    fn resume_record_never_stores_commands() {
        let a = app("app");
        let p = Pending::from_app(&a);
        let body = serde_json::to_string(&p).unwrap();
        assert!(!body.contains("private"));
        assert!(p.target().command.is_empty());
        assert!(
            serde_json::from_str::<Pending>(
                r#"{"id":"x","name":"x","publisher":"","command":"no"}"#
            )
            .is_err()
        )
    }
    #[test]
    fn saved_queue_reopens_only_current_unlocked_entries_for_review() {
        let mut f = Flow {
            selected: vec![app("one"), app("two"), app("three")],
            quiet: true,
            ..Default::default()
        };
        f.save_queue(false).unwrap();
        let mut prefs = Prefs::default();
        prefs.locked.insert("two".into());
        let mut updated = app("one");
        updated.command = "updated".into();
        let loaded = planner::resolved(&f.saved, &[updated.clone(), app("two")], &prefs);
        f.apply_queue(loaded, f.saved.clone(), false);
        assert_eq!(f.selected, [updated]);
        assert!(!f.running && !f.quiet && f.queue.is_empty());
        f.save_queue(true).unwrap();
        assert!(f.saved.is_empty());
    }
    #[test]
    fn saved_queues_accept_legacy_entries_and_never_retain_commands() {
        let old: Pending = serde_json::from_str(r#"{"id":"x","name":"x","publisher":""}"#).unwrap();
        let mut current = app("x");
        current.version = "1".into();
        current.location = r"C:\private".into();
        let restored = planner::resolved(
            &[old.clone(), old.clone()],
            std::slice::from_ref(&current),
            &Prefs::default(),
        );
        assert_eq!(restored, [current.clone()]);
        assert_eq!(old.version, None);
        let serialized = serde_json::to_string(&Pending::versioned(&current)).unwrap();
        assert!(!serialized.contains("private"));
        assert!(serialized.contains(r#""version":"1""#));
        assert!(Pending::versioned(&current).target().command.is_empty());
    }

    #[test]
    fn batch_runs_in_review_order_and_pauses_on_restart() {
        let mut f = Flow {
            selected: vec![app("a"), app("b"), app("c")],
            ..Default::default()
        };
        f.active = f.begin().unwrap().id;
        assert_eq!(f.active, "a");
        f.active = f.next(true).unwrap().id;
        assert_eq!(f.active, "b");
        assert!(f.next(false).is_none());
        assert!(!f.running);
        assert_eq!(f.selected.len(), 2);
        assert!(f.queue.is_empty());
    }
    #[test]
    fn cancellation_does_not_start_the_next_app() {
        let mut f = Flow {
            selected: vec![app("one"), app("two")],
            ..Default::default()
        };
        f.active = f.begin().unwrap().id;
        f.cancelled = true;
        assert!(f.next(true).is_none());
        assert!(!f.running);
    }
    #[test]
    fn quiet_mode_covers_the_current_batch_only() {
        for completed in [false, true] {
            let mut f = Flow {
                selected: vec![app("one"), app("two")],
                quiet: true,
                ..Default::default()
            };
            f.active = f.begin().unwrap().id;
            f.active = f.next(true).unwrap().id;
            assert!(f.quiet);
            assert!(f.next(completed).is_none());
            assert!(!f.quiet);
        }
    }

    fn scan_result() -> Result<Done, String> {
        let report = crate::Report {
            app: app("one"),
            found: vec![],
            registry: vec![],
            warnings: vec![],
            blocked: None,
        };
        Ok(Done::Scanned(
            Box::new(report),
            Some((vec![], vec![])),
            None,
        ))
    }

    #[test]
    fn clean_scan_preserves_a_different_publisher_at_the_same_registration() {
        let target = app("one");
        let mut other = target.clone();
        other.publisher = "Another publisher".into();
        let mut flow = Flow {
            pending: vec![Pending::from_app(&target), Pending::from_app(&other)],
            ..Default::default()
        };
        flow.reconcile_scan(&mut scan_result());
        assert_eq!(flow.pending, [Pending::from_app(&other)]);
    }

    #[test]
    fn uncertain_unrelated_or_unresolved_scans_keep_their_checkpoint() {
        let mut f = Flow {
            pending: vec![Pending::from_app(&app("one"))],
            ..Default::default()
        };
        for case in 0..8 {
            let mut result = scan_result();
            let Ok(Done::Scanned(report, listing, _)) = &mut result else {
                unreachable!()
            };
            match case {
                0 => report.blocked = Some("Still installed".into()),
                1 => report.warnings.push("Incomplete scan".into()),
                2 => report.found.push(crate::cleanup::sample_finding()),
                3 => report.registry.push(crate::registry::example().item),
                4 => *listing = None,
                5 => listing.as_mut().unwrap().1.push("Inventory warning".into()),
                6 => report.app.name = "Different app".into(),
                _ => report.app.publisher = "New publisher".into(),
            }
            f.reconcile_scan(&mut result);
            assert_eq!(f.pending.len(), 1, "case {case}");
        }
    }

    #[test]
    fn checkpoint_rollback_failure_keeps_the_saved_state_and_reports_both_errors() {
        let mut flow = Flow {
            pending: vec![Pending::from_app(&app("new"))],
            before_current_launch: Some(vec![Pending::from_app(&app("old"))]),
            read_error: true,
            ..Default::default()
        };
        let mut result = Ok(Done::LaunchRejected("Cancelled.".into()));
        flow.finish_checkpoint(&mut result);
        assert_eq!(flow.pending, [Pending::from_app(&app("new"))]);
        assert!(flow.before_current_launch.is_none());
        let Ok(Done::LaunchRejected(message)) = result else {
            unreachable!()
        };
        assert!(message.contains("Cancelled.") && message.contains("pending scan"));
    }

    #[test]
    fn checkpoint_write_failure_preserves_record_and_pauses_queue_for_review() {
        let mut f = Flow {
            pending: vec![Pending::from_app(&app("one"))],
            running: true,
            read_error: true,
            ..Default::default()
        };
        let mut result = scan_result();
        f.reconcile_scan(&mut result);
        assert_eq!(f.pending.len(), 1);
        assert!(f.cancelled);
        let Ok(Done::Scanned(report, _, _)) = result else {
            unreachable!()
        };
        assert!(report.warnings[0].contains("Could not clear the pending scan"));
    }
}
