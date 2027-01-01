//! Optional, on-demand preview. Every write requires a second review of one
//! exact per-user directory and goes through the existing Recovery vault.
mod engine;
mod files;
mod references;
mod rules;
pub(crate) mod space;

use crate::{
    inventory::Program,
    model::human_bytes,
    preferences::Prefs,
    recovery_tools,
    style::{
        accent, bold, button, card, danger, green, heading, muted, note, pale, primary_fill,
        raw_heading, tr, warning_fill,
    },
};
use egui::{Context, Label, ProgressBar, RichText, ScrollArea, TextEdit, Ui};
use engine::{Access, Decision, Discovery, Plan, Review, Row, State};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    places: AtomicUsize,
    entries: AtomicUsize,
}

impl Progress {
    fn cancelled(&self) -> bool {
        self.stop.load(Relaxed)
    }

    fn check(&self) -> Result<(), String> {
        if self.cancelled() {
            Err("Scan cancelled. No items moved.".into())
        } else {
            Ok(())
        }
    }
}

enum ResultPage {
    Plan(Box<Plan>),
    Discovery(Discovery),
    References(references::Report),
    Review(Box<Review>),
    Moved(String),
}

struct Job {
    progress: Arc<Progress>,
    rx: Receiver<Result<ResultPage, String>>,
    operation: &'static str,
    writing: bool,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash)]
enum Tab {
    #[default]
    Preview,
    Privacy,
    Map,
    Orphans,
    References,
}

#[derive(Default)]
pub(crate) struct Deep {
    tab: Tab,
    name: String,
    selection: Option<Box<Program>>,
    former: bool,
    plan: Option<Box<Plan>>,
    orphans: Option<Discovery>,
    references: Option<references::Report>,
    review: Option<Box<Review>>,
    job: Option<Job>,
    message: Option<(bool, String)>,
    whole: bool,
    confirm: bool,
    offset: usize,
    orphan_query: String,
    reference_query: String,
    return_to_top: bool,
}

fn result_query(ui: &mut Ui, text: &mut String, focus: bool) -> String {
    ui.horizontal_wrapped(|ui| {
        let field = ui.add(
            TextEdit::singleline(text)
                .hint_text(tr("Search by name or path"))
                .char_limit(4096)
                .desired_width((ui.available_width() - 120.).clamp(140., 480.)),
        );
        if focus {
            field.request_focus();
            field.scroll_to_me(Some(egui::Align::Min));
        }
        if !text.is_empty() && ui.small_button(tr("Clear search")).clicked() {
            text.clear();
            field.request_focus();
        }
    });
    let value = text.trim();
    value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(value)
        .to_lowercase()
        .replace('/', "\\")
}

fn matches_result(query: &str, name: &str, path: &std::path::Path) -> bool {
    query.is_empty()
        || name.to_lowercase().replace('/', "\\").contains(query)
        || path
            .to_string_lossy()
            .to_lowercase()
            .replace('/', "\\")
            .contains(query)
}

impl Deep {
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn invalidate(&mut self) {
        // Uninstallers and recovery jobs can affect multiple locations,
        // including the orphan list, even when a job only partly succeeds.
        let had_results = self.plan.is_some()
            || self.orphans.is_some()
            || self.review.is_some()
            || self.references.is_some();
        self.clear_reports();
        self.selection = None;
        self.former = false;
        if had_results {
            self.message = Some((
                false,
                "The app list or files changed. Scan again for current results.".into(),
            ));
        }
    }

    pub fn select(&mut self, app: &Program) {
        if self.is_busy() {
            return;
        }
        self.former = false;
        self.name.clone_from(&app.name);
        self.selection = Some(Box::new(app.clone()));
        self.tab = Tab::Preview;
        self.reset();
    }

    pub(crate) fn start_for(&mut self, ctx: &Context, app: &Program, former: bool) {
        if self.is_busy() {
            return;
        }
        self.select(app);
        self.former = former;
        self.simulate(ctx, &[]);
    }
    pub(crate) fn former_target(&self) -> Option<&Program> {
        if self.is_busy() || self.review.is_some() || !self.former {
            return None;
        }
        self.selection.as_deref()
    }
    pub(crate) fn preview_paths(&self) -> Vec<String> {
        self.plan
            .iter()
            .flat_map(|p| p.rows.iter())
            .map(|r| format!("{} · {}", r.path.display(), r.reason))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn test_completed_move(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(Job {
            progress: Default::default(),
            rx,
            operation: "Fixture move",
            writing: true,
        });
        assert!(
            tx.send(Ok(ResultPage::Moved("Fixture moved".into())))
                .is_ok()
        );
    }

    #[cfg(test)]
    pub(crate) fn test_preview(&mut self, p: &Program) {
        self.select(p);
        self.plan = Some(Box::new(Plan {
            app: p.clone(),
            state: State::Installed,
            rows: vec![],
            dependencies: Default::default(),
            total: files::Stats::default(),
            skipped: 0,
            command: None,
            matched_rule: None,
        }));
    }
    pub(crate) fn installed_preview(&self) -> Option<(&Program, usize, u64)> {
        let plan = self.plan.as_ref()?;
        (!self.former
            && plan.state == State::Installed
            && !plan.app.id.is_empty()
            && self.tab == Tab::Preview
            && !self.is_busy())
        .then_some((&plan.app, plan.rows.len(), plan.total.bytes))
    }

    fn reset(&mut self) {
        self.review = None;
        self.plan = None;
        self.message = None;
        self.whole = false;
        self.confirm = false;
        self.offset = 0;
        self.return_to_top = true;
    }

    fn clear_reports(&mut self) {
        self.reset();
        self.orphans = None;
        self.references = None;
        self.orphan_query.clear();
        self.reference_query.clear();
    }

    fn start(
        &mut self,
        ctx: &Context,
        operation: &'static str,
        writing: bool,
        worker: impl FnOnce(&Progress) -> Result<ResultPage, String> + Send + 'static,
    ) {
        if self.is_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let counter = progress.clone();
        let ctx = ctx.clone();
        self.message = None;
        let result = std::thread::Builder::new()
            .name("deep-scan".into())
            .spawn(move || {
                let outcome = worker(&counter);
                let _ = tx.send(outcome);
                ctx.request_repaint();
            });
        match result {
            Ok(_) => {
                self.job = Some(Job {
                    progress,
                    rx,
                    operation,
                    writing,
                })
            }
            Err(e) => self.message = Some((false, e.to_string())),
        }
    }

    /// Invalidate other scan results after a completed or interrupted write.
    pub(crate) fn receive(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let result = match job.rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                Err("Worker interrupted. Check Recovery before trying again.".into())
            }
            Ok(_) if !job.writing && job.progress.cancelled() => {
                Err("Scan cancelled. No items moved.".into())
            }
            Ok(result) => result,
        };
        let writing = job.writing;
        self.job = None;
        // A failed move may already have affected the filesystem. Never
        // offer a second action from pre-move results or old consent.
        if writing {
            // Keep the former registration ID so guided rescans still
            // re-evaluate protection for the exact same app.
            self.clear_reports();
        }
        match result {
            Ok(ResultPage::Plan(plan)) => self.plan = Some(plan),
            Ok(ResultPage::Discovery(found)) => self.orphans = Some(found),
            Ok(ResultPage::References(found)) => self.references = Some(found),
            Ok(ResultPage::Review(review)) => {
                self.confirm = false;
                self.review = Some(review);
            }
            Ok(ResultPage::Moved(text)) => {
                self.message = Some((true, text));
            }
            Err(error) => self.message = Some((false, error)),
        }
        writing
    }

    fn simulate(&mut self, ctx: &Context, apps: &[Program]) {
        let name = self.name.trim();
        let lower = name.to_lowercase();
        let mut exact = apps.iter().filter(|a| a.name.to_lowercase() == lower);
        let first = exact.next();
        if self.selection.is_none() && exact.next().is_some() {
            self.reset();
            self.message = Some((
                false,
                "Several apps have this name. Choose the exact registration below.".into(),
            ));
            return;
        }
        let target = self
            .selection
            .as_deref()
            // Preserve the existing automatic registration match. A
            // non-ASCII case variant needs an explicit chip selection.
            .or_else(|| first.filter(|a| a.name.eq_ignore_ascii_case(name)))
            .cloned()
            .unwrap_or_else(|| Program {
                name: name.into(),
                ..Default::default()
            });
        self.reset();
        let former = self.former;
        self.start(
            ctx,
            "Scanning local folders and registry keys",
            false,
            move |progress| {
                engine::scan(target, former, progress)
                    .map(Box::new)
                    .map(ResultPage::Plan)
            },
        );
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        apps: &[Program],
        prefs: &Prefs,
        complete: bool,
        focus: bool,
    ) {
        if let Some(job) = &self.job {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    heading(ui, job.operation, 16.);
                });
                if !job.writing {
                    let places = job.progress.places.load(Relaxed);
                    let entries = job.progress.entries.load(Relaxed);
                    note(
                        ui,
                        format!("{places} locations checked    ·    {entries} entries inspected"),
                    );
                    if job.progress.cancelled() {
                        note(ui, "Stopping after the current check…");
                    } else if button(ui, "Cancel scan", false).clicked() {
                        job.progress.stop.store(true, Relaxed);
                    }
                } else {
                    note(ui, "Keep Unlatch open until the move finishes.");
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        if self.review.is_some() {
            self.confirmation(ui, prefs, complete);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (Tab::Preview, "Uninstall preview"),
                (Tab::Privacy, "Privacy"),
                (Tab::Map, "Dependencies"),
                (Tab::Orphans, "Orphan scan"),
                (Tab::References, "System references"),
            ] {
                if ui.selectable_value(&mut self.tab, tab, tr(label)).changed() {
                    self.offset = 0;
                    self.return_to_top = true;
                }
            }
        });
        if let Some((success, text)) = &self.message {
            ui.colored_label(if *success { green() } else { danger() }, tr(text));
        }
        let mut scroll = ScrollArea::vertical()
            .id_salt(("deep", self.tab))
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.return_to_top) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            ui.add_space(4.);
            if self.tab == Tab::Orphans {
                self.discovery(ui, apps, focus);
                return;
            }
            if self.tab == Tab::References {
                if references::show(
                    ui,
                    self.references.as_ref(),
                    &mut self.reference_query,
                    focus,
                ) {
                    self.references = None;
                    self.reference_query.clear();
                    self.return_to_top = true;
                    self.start(ui.ctx(), "Checking system references", false, |progress| {
                        references::scan(progress).map(ResultPage::References)
                    });
                }
                return;
            }
            self.search(ui, apps, focus);
            if self.is_busy() {
                return;
            }
            let Some(plan) = &self.plan else {
                intro(ui, self.tab);
                return;
            };
            let unlocked = complete && !prefs.protected(&plan.app);
            if !unlocked {
                ui.colored_label(
                    danger(),
                    tr("Read only. Check app protection and refresh the installed list."),
                );
            }
            if plan.skipped != 0 || plan.total.incomplete {
                ui.colored_label(
                    danger(),
                    format!(
                        "Partial results. {} locations unavailable. Some totals may be incomplete.",
                        plan.skipped
                    ),
                );
            }
            match self.tab {
                Tab::Map => dependencies(ui, plan),
                Tab::Privacy => privacy(ui, plan),
                Tab::Preview => {
                    if let Some(decision) = preview(ui, plan, &mut self.whole, unlocked, prefs) {
                        self.start(ui.ctx(), "Verifying this folder", false, move |progress| {
                            engine::review(decision, progress)
                                .map(Box::new)
                                .map(ResultPage::Review)
                        });
                    }
                }
                Tab::Orphans | Tab::References => {}
            }
        });
    }

    fn search(&mut self, ui: &mut Ui, apps: &[Program], focus: bool) {
        let mut launch = false;
        let mut choice = None;
        card().inner_margin(14).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let edit = ui.add(
                    TextEdit::singleline(&mut self.name)
                        .desired_width((ui.available_width() - 164.).max(160.))
                        .hint_text(tr("App name or exact former name"))
                        .char_limit(200),
                );
                if focus {
                    edit.request_focus();
                    edit.scroll_to_me(Some(egui::Align::Min));
                }
                if edit.changed() {
                    self.selection = None;
                    self.former = false;
                    self.reset();
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_enabled_ui(!self.name.trim().is_empty(), |ui| {
                    launch = button(ui, "Simulate", true).clicked() || (ui.is_enabled() && enter);
                });
            });
            if let Some(app) = self.selection.as_ref() {
                ui.add(
                    Label::new(
                        RichText::new(format!("{}    {}", app.publisher, app.version))
                            .color(muted()),
                    )
                    .truncate(),
                );
            } else if self.plan.is_none() {
                let query = self.name.trim().to_lowercase();
                let exact: Vec<_> = if query.is_empty() {
                    vec![]
                } else {
                    apps.iter()
                        .filter(|a| a.name.to_lowercase() == query)
                        .collect()
                };
                if !exact.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("deep-registrations")
                        .max_height(145.)
                        .show(ui, |ui| {
                            for app in exact {
                                let caption = format!(
                                    "{}   {}   {}   ·   {}",
                                    app.name, app.publisher, app.version, app.id
                                );
                                if ui.selectable_label(false, caption).clicked() {
                                    choice = Some(app);
                                }
                            }
                        });
                    return;
                }
                let matches = apps
                    .iter()
                    .filter(|a| query.is_empty() || a.name.to_lowercase().contains(&query));
                ui.horizontal_wrapped(|ui| {
                    for app in matches.take(4) {
                        ui.push_id(&app.id, |ui| {
                            let mut title: String = app.name.chars().take(34).collect();
                            if title.len() < app.name.len() {
                                title.push('…');
                            }
                            if ui
                                .small_button(title)
                                .on_hover_text(format!(
                                    "{}    {}    {}\n{}",
                                    app.name, app.publisher, app.version, app.id
                                ))
                                .clicked()
                            {
                                choice = Some(app);
                            }
                        });
                    }
                });
            }
        });
        if let Some(app) = choice {
            self.select(app);
        }
        if launch {
            self.simulate(ui.ctx(), apps);
        }
    }

    fn discovery(&mut self, ui: &mut Ui, apps: &[Program], focus: bool) {
        card().inner_margin(14).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            heading(ui, "Find unlisted AppData folders", 17.);
            note(ui, "Checks local and roaming folders against installed programs, hidden registrations and the community database. Portable and Store apps can still use these folders.");
            if button(ui, "Find possible orphans", true).clicked() {
                self.orphans = None;
                self.offset = 0;
                self.return_to_top = true;
                self.orphan_query.clear();
                self.start(ui.ctx(),"Checking unlisted folders",false,|p|engine::discover(p).map(ResultPage::Discovery));
            }
        });
        let Some(discovery) = &self.orphans else {
            return;
        };
        let all = discovery.orphans.len();
        let query = if all == 0 {
            String::new()
        } else {
            let previous = self.orphan_query.clone();
            let query = result_query(ui, &mut self.orphan_query, focus);
            if self.orphan_query != previous {
                self.offset = 0;
            }
            query
        };
        let matches: Vec<_> = discovery
            .orphans
            .iter()
            .filter(|item| matches_result(&query, &item.name, &item.path))
            .collect();
        let total = matches.len();
        heading(
            ui,
            format!("{}  ·  {total} / {all}", tr("Possible orphans")),
            16.,
        );
        if discovery.skipped > 0 {
            ui.colored_label(danger(), tr("Some folders could not be checked."));
        }
        let mut choice = None;
        if total == 0 && all != 0 {
            note(ui, "No matching items.");
        }
        for item in matches.into_iter().skip(self.offset).take(12) {
            ui.push_id(&item.path, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button(tr("Inspect")).clicked() {
                        choice = Some(item.name.clone());
                    }
                    ui.strong(&item.name);
                    tag(
                        ui,
                        if item.catalog {
                            "Rule match"
                        } else {
                            "Cache folder"
                        },
                        accent(),
                    );
                });
                ui.add(
                    Label::new(RichText::new(item.path.display().to_string()).color(muted()))
                        .wrap(),
                );
                ui.separator();
            });
        }
        ui.horizontal_wrapped(|ui| {
            if self.offset > 0 && ui.button(tr("Previous")).clicked() {
                self.offset = self.offset.saturating_sub(12);
                self.return_to_top = true;
            }
            if self.offset + 12 < total && ui.button(tr("Next")).clicked() {
                self.offset += 12;
                self.return_to_top = true;
            }
        });
        if let Some(name) = choice {
            self.name = name;
            self.selection = None;
            self.former = false;
            self.tab = Tab::Preview;
            self.simulate(ui.ctx(), apps);
        }
    }

    fn confirmation(&mut self, ui: &mut Ui, prefs: &Prefs, complete: bool) {
        let Some(review) = &self.review else {
            return;
        };
        let force = review.decision.row.access == Access::Force;
        let unlocked = complete
            && !prefs.protected(&review.decision.app)
            && !prefs.excludes_path(&review.finding.path);
        let mut cancel = false;
        let mut commit = false;
        ScrollArea::vertical().id_salt("review-deep").show(ui, |ui| {
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                heading(ui, if force {"Review forced removal"} else {"Review quarantine"}, 19.);
                raw_heading(ui,&review.decision.app.name,16.);
                ui.label(review.finding.path.display().to_string());
                tag(ui, &human_bytes(review.finding.bytes), accent());
                note(ui, "This moves the entire folder into Recovery. No space is freed until you permanently delete that copy.");
                if force {
                    ui.colored_label(danger(),tr("The per-user uninstaller is missing. Moving this installation can break shortcuts and leave services or other components behind. Try reinstalling first."));
                }
                if !review.decision.keep {
                    ui.colored_label(danger(),tr("Keep my data is off. This folder may include settings, saves and account data."));
                }
                recovery_tools::Tools::default().preview(ui, &review.finding);
                ui.checkbox(&mut self.confirm,tr("I reviewed this folder and want to move all its contents."));
                ui.horizontal_wrapped(|ui| {
                    if button(ui,"Cancel",false).clicked() {cancel=true;}
                    ui.add_enabled_ui(unlocked && self.confirm, |ui| {
                        commit = button(ui, "Move to Recovery", true).clicked();
                    });
                });
            });
        });
        if cancel {
            self.review = None;
        } else if commit && let Some(review) = self.review.take() {
            self.start(ui.ctx(), "Moving the verified folder", true, move |_| {
                engine::commit(*review).map(ResultPage::Moved)
            });
        }
    }
}

fn intro(ui: &mut Ui, tab: Tab) {
    let (title, body) = match tab {
        Tab::Privacy => (
            "Where does this app store personal data?",
            "See estimated cache, log and possible personal file sizes. Unlatch checks names and sizes locally.",
        ),
        Tab::Map => (
            "Which apps might share files?",
            "Inspect overlapping install locations, program references and publisher names before removing a folder.",
        ),
        _ => (
            "Preview an uninstall",
            "Choose an installed program or enter a former app name. Simulate checks local metadata without launching a vendor wizard or moving anything.",
        ),
    };
    ui.add_space(16.);
    heading(ui, title, 18.);
    note(ui, body);
    ui.add_space(8.);
    ui.horizontal_wrapped(|ui| {
        for label in [
            "AppData",
            "Program Files",
            "ProgramData",
            "Temp",
            "Shortcuts",
            "Registry",
        ] {
            tag(ui, label, accent());
        }
    });
    note(
        ui,
        format!(
            "{} community rules included. Machine-wide files, shortcuts, aliases and registry keys are view only here.",
            rules::all().len()
        ),
    );
    note(
        ui,
        "For a missing per-user uninstaller, select its installed entry. Forced removal requires an exact dedicated install location and a confirmed missing uninstaller inside it.",
    );
}

fn tag(ui: &mut Ui, label: &str, color: egui::Color32) {
    ui.label(
        RichText::new(tr(label))
            .font(bold(13.))
            .color(color)
            .background_color(if color == danger() {
                warning_fill()
            } else {
                pale()
            }),
    );
}

fn preview(
    ui: &mut Ui,
    plan: &Plan,
    whole: &mut bool,
    unlocked: bool,
    prefs: &Prefs,
) -> Option<Decision> {
    let mut result = None;
    ui.horizontal_wrapped(|ui| {
        raw_heading(ui, &plan.app.name, 19.);
        tag(
            ui,
            &format!(
                "{} locations  ·  {}",
                plan.rows.len(),
                human_bytes(plan.total.bytes)
            ),
            accent(),
        );
        if let Some(rule) = plan.matched_rule {
            tag(ui, &format!("Rule · {rule}"), accent());
        }
    });
    match plan.state {
        State::Installed => {
            note(
                ui,
                "Simulation only. The vendor may change or keep these items. Review the uninstaller to continue.",
            );
            if let Some(command) = &plan.command {
                ui.collapsing(tr("Vendor command"), |ui| {
                    ui.monospace(command);
                });
            }
        }
        State::Broken => {
            ui.colored_label(danger(), tr("Missing uninstaller. Try reinstalling first. Forced removal can move only the dedicated per-user installation into Recovery."));
        }
        State::Unlisted => note(
            ui,
            "A missing registration does not prove a folder is unused. Close the app and check your data first.",
        ),
    }
    if plan.rows.is_empty() {
        note(ui, "No exact matches found within the scan scope.");
        return None;
    }
    let can_review = unlocked && plan.rows.iter().any(|row| row.access != Access::View);
    if can_review {
        let mut keep = !*whole;
        if ui.checkbox(&mut keep, tr("Keep my data")).changed() {
            *whole = !keep;
        }
        if keep {
            note(
                ui,
                "Only direct cache folders without detected personal files are eligible. Turn off to review entire folders.",
            );
        } else {
            ui.colored_label(
                danger(),
                tr("Full folder review enabled. Your data may move with the app."),
            );
        }
    }
    for row in &plan.rows {
        if row.subcache {
            ui.indent(&row.path, |ui| {
                if path_card(ui, row, !*whole, unlocked, prefs) {
                    result = Some(row);
                }
            });
        } else if path_card(ui, row, !*whole, unlocked, prefs) {
            result = Some(row);
        }
    }
    result.map(|row| Decision {
        app: plan.app.clone(),
        row: row.clone(),
        keep: !*whole,
    })
}

fn path_card(ui: &mut Ui, row: &Row, keep: bool, unlocked: bool, prefs: &Prefs) -> bool {
    let excluded = row.path.is_absolute() && prefs.excludes_path(&row.path);
    let unlocked = unlocked && !excluded;
    let mut clicked = false;
    ui.push_id(&row.path, |ui| {
        card().inner_margin(12).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let can_move = unlocked && engine::eligible(row, keep);
                if excluded {
                    tag(ui, "Protected by exclusion", danger());
                } else if !row.owners.is_empty() {
                    tag(ui, "Shared · protected", danger());
                } else if row.stats.incomplete {
                    tag(ui, "Partial · protected", danger());
                } else if row.stats.hints > 0 {
                    tag(ui, "Possible personal data", danger());
                } else if can_move && row.access == Access::Cache {
                    tag(ui, "Cache", green());
                } else if can_move {
                    tag(ui, "Review carefully", danger());
                } else {
                    tag(ui, "Read only", muted());
                }
                if row.path.is_absolute() {
                    ui.strong(human_bytes(row.stats.bytes));
                }
                ui.label(
                    RichText::new(format!("{}  ·  {}", tr(row.confidence), tr(row.reason)))
                        .color(muted()),
                );
            });
            ui.add(Label::new(row.path.display().to_string()).wrap());
            if !excluded {
                crate::advice::Advice::choose(
                    !row.owners.is_empty(),
                    row.stats.other_hints,
                    row.stats.settings_hints > 0,
                    unlocked
                        && row.access == Access::Cache
                        && row.stats.hints == 0
                        && engine::eligible(row, keep),
                )
                .show(ui);
            }
            if !row.owners.is_empty() {
                note(ui, row.owners.join("  ·  "));
            }
            if unlocked && engine::eligible(row, keep) {
                let text = match row.access {
                    Access::Cache => "Review cache",
                    Access::Force => "Review forced removal",
                    _ => "Review folder",
                };
                clicked = ui.button(tr(text)).clicked();
            }
        });
    });
    clicked
}

fn privacy(ui: &mut Ui, plan: &Plan) {
    let summary = &plan.total;
    heading(
        ui,
        format!(
            "{}  ·  {} files  ·  {}",
            plan.app.name,
            summary.files,
            human_bytes(summary.bytes)
        ),
        17.,
    );
    note(
        ui,
        "Names and sizes are estimates. Personal files take priority over cache and log estimates. Other files can still be private.",
    );
    card().inner_margin(14).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let other = summary
            .bytes
            .saturating_sub(summary.personal)
            .saturating_sub(summary.cache)
            .saturating_sub(summary.logs);
        for (label, amount, fill) in [
            ("Possible personal files", summary.personal, danger()),
            ("Caches", summary.cache, green()),
            ("Logs", summary.logs, primary_fill()),
            ("Other files", other, muted()),
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr(label));
                ui.label(human_bytes(amount));
            });
            ui.add(
                ProgressBar::new(amount as f32 / summary.bytes.max(1) as f32)
                    .fill(fill)
                    .desired_height(8.),
            );
        }
    });
    for row in plan
        .rows
        .iter()
        .filter(|r| !r.subcache && r.stats.hints > 0)
    {
        ui.label(row.path.display().to_string());
        ui.colored_label(
            danger(),
            format!(
                "{} possible personal items or folders  ·  {}",
                row.stats.hints,
                human_bytes(row.stats.personal)
            ),
        );
    }
}

fn dependencies(ui: &mut Ui, plan: &Plan) {
    heading(ui, "Shared locations and registrations", 17.);
    note(
        ui,
        "This map uses program names, publishers, install paths, command paths and icon paths. Runtime dependencies and unregistered software may be missing.",
    );
    if plan.dependencies.is_empty() {
        note(ui, "No overlapping registrations found.");
        return;
    }
    for owner in &plan.dependencies {
        card().inner_margin(14).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                raw_heading(ui, &plan.app.name, 15.);
                tag(ui, "↔  Shared", danger());
                raw_heading(ui, owner, 15.);
            });
            let mut listed = false;
            for row in plan
                .rows
                .iter()
                .filter(|r| !r.subcache && r.owners.contains(owner))
            {
                listed = true;
                ui.label(row.path.display().to_string());
            }
            if !listed {
                note(ui, "Overlapping installation details or app name");
            }
        });
    }
}

pub(crate) fn json(name: &str) -> Result<serde_json::Value, String> {
    let app = Program {
        name: name.into(),
        ..Default::default()
    };
    let plan = engine::scan(app, false, &Progress::default())?;
    let prefs = crate::exclusions::current()?;
    let rows=plan.rows.iter().map(|row|serde_json::json!({
        "path":row.path.to_string_lossy(),"reason":row.reason,"bytes":row.stats.bytes,
        "personal":row.stats.hints>0,"incomplete":row.stats.incomplete,
        "eligible_cache":row.access==Access::Cache && engine::eligible(row,true) && !prefs.excludes_path(&row.path)
    })).collect::<Vec<_>>();
    Ok(
        serde_json::json!({"rows":rows,"skipped":plan.skipped,"bytes":plan.total.bytes,"incomplete":plan.total.incomplete}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_name_requires_an_explicit_registration() {
        let apps: Vec<_> = ["first", "second"]
            .iter()
            .map(|id| Program {
                name: "MÉDIA Suite".into(),
                id: (*id).into(),
                ..Default::default()
            })
            .collect();
        let mut deep = Deep {
            name: " média suite ".into(),
            ..Default::default()
        };
        deep.simulate(&Context::default(), &apps);
        assert!(!deep.is_busy() && deep.plan.is_none());
        assert!(matches!(deep.message, Some((false, _))));
        deep.select(&apps[1]);
        assert_eq!(deep.selection.as_deref(), Some(&apps[1]));
        assert!(deep.message.is_none());
    }

    #[test]
    fn failed_write_clears_all_old_results_and_consent_but_retains_former_identity() {
        let mut deep = Deep::default();
        let app = Program {
            name: "Fixture".into(),
            id: "fixture-id".into(),
            ..Default::default()
        };
        deep.test_preview(&app);
        deep.former = true;
        deep.whole = true;
        deep.confirm = true;
        deep.orphans = Some(Discovery::default());
        deep.references = Some(references::Report::default());
        let (tx, rx) = mpsc::channel();
        deep.job = Some(Job {
            progress: Default::default(),
            rx,
            operation: "Fixture",
            writing: true,
        });
        assert!(tx.send(Err("Partial move".into())).is_ok());
        assert!(deep.receive());
        assert!(deep.plan.is_none() && deep.orphans.is_none() && deep.references.is_none());
        assert!(!deep.whole && !deep.confirm);
        assert_eq!(deep.former_target(), Some(&app));
        assert_eq!(deep.message, Some((false, "Partial move".into())));
    }

    #[test]
    fn ctrl_f_and_pasted_paths_start_orphan_results_on_the_first_page() {
        let ctx = Context::default();
        crate::style::setup(&ctx);
        let mut deep = Deep {
            tab: Tab::Orphans,
            orphans: Some(Discovery {
                orphans: (0..14)
                    .map(|n| engine::Orphan {
                        path: format!(r"C:\Apps\Éditeur{n}").into(),
                        name: format!("Éditeur{n}"),
                        catalog: false,
                    })
                    .collect(),
                skipped: 1,
            }),
            offset: 12,
            ..Default::default()
        };
        let mut frame = |focus, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .show(ctx, |ui| deep.show(ui, &[], &Prefs::default(), true, focus));
                },
            )
        };
        let _ = frame(false, vec![]);
        let _ = frame(true, vec![]);
        let _ = frame(
            false,
            vec![egui::Event::Paste(r#""C:/APPS/Éditeur4""#.into())],
        );
        let out = frame(false, vec![]);
        assert_eq!(deep.offset, 0);
        let has = |s: &str| {
            out.shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == s))
        };
        assert!(has("Éditeur4") && !has("Éditeur13"));
        assert!(has("Some folders could not be checked."));
        assert!(!deep.is_busy());
    }

    #[test]
    fn changing_the_target_resets_whole_folder_consent() {
        let mut deep = Deep {
            whole: true,
            confirm: true,
            ..Default::default()
        };
        deep.select(&Program {
            name: "Fixture".into(),
            ..Default::default()
        });
        assert_eq!(deep.name, "Fixture");
        assert!(!deep.whole && !deep.confirm);
    }

    #[test]
    fn preview_and_privacy_totals_are_renderable_in_a_compact_window() {
        let ctx = Context::default();
        crate::style::setup(&ctx);
        let mut deep = Deep {
            plan: Some(Box::new(Plan {
                app: Program {
                    name: "Fixture".into(),
                    ..Default::default()
                },
                state: State::Unlisted,
                rows: vec![Row {
                    path: r"C:\Local\Fixture\Cache".into(),
                    reason: "Cache",
                    confidence: "Likely",
                    owners: vec![],
                    stats: files::Stats::default(),
                    access: Access::Cache,
                    subcache: true,
                }],
                dependencies: ["Extension".into()].into(),
                total: files::Stats::default(),
                skipped: 0,
                command: None,
                matched_rule: None,
            })),
            ..Default::default()
        };
        for tab in [
            Tab::Preview,
            Tab::Privacy,
            Tab::Map,
            Tab::Orphans,
            Tab::References,
        ] {
            deep.tab = tab;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(500., 350.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| deep.show(ui, &[], &Prefs::default(), true, false));
            });
            assert!(!output.shapes.is_empty());
            assert!(!deep.is_busy());
        }
    }
}
