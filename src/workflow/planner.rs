//! Queue imports are read-only until the user chooses a merge or replacement.
//! The only program objects we enqueue come from the current inventory.
use super::*;
use crate::Page;
use std::sync::mpsc::{self, Receiver, TryRecvError};

type Inventory = (Vec<Program>, Vec<String>);

pub(crate) enum QueuePlan {
    Save {
        forget: bool,
    },
    Import {
        source: Vec<Pending>,
        resume: bool,
        waiting: Receiver<Result<Inventory, String>>,
        inventory: Option<Result<Inventory, String>>,
    },
}

fn resolve<'a>(saved: &Pending, apps: &'a [Program], prefs: &Prefs) -> Option<&'a Program> {
    apps.iter()
        .find(|p| saved.matches(p) && !p.hidden && !prefs.protected(p))
}

pub(super) fn resolved(source: &[Pending], apps: &[Program], prefs: &Prefs) -> Vec<Program> {
    let mut selected = vec![];
    for saved in source {
        if let Some(app) = resolve(saved, apps, prefs)
            && !selected.iter().any(|p: &Program| p.id == app.id)
        {
            selected.push(app.clone());
        }
    }
    selected
}

fn version_notice(saved: &Pending, app: &Program) -> Option<String> {
    let old = saved.version.as_deref().filter(|s| !s.trim().is_empty());
    match old {
        None => Some(tr("Previous version unknown")),
        Some(v) if v != app.version => Some(format!(
            "{} · {v} → {}",
            tr("Version changed"),
            version(app)
        )),
        _ => None,
    }
}

fn version(app: &Program) -> String {
    if app.version.trim().is_empty() {
        tr("Missing version")
    } else {
        app.version.clone()
    }
}

pub(super) fn identity(ui: &mut Ui, app: &Program, saved: Option<&Pending>) {
    let scope = if app.per_user {
        "Per-user"
    } else {
        "System-wide"
    };
    let publisher = if app.publisher.trim().is_empty() {
        tr("Unknown publisher")
    } else {
        app.publisher.clone()
    };
    let location = if app.location.trim().is_empty() {
        tr("Missing install path")
    } else {
        app.location.clone()
    };
    ui.add(
        egui::Label::new(format!(
            "{publisher}  ·  {}  ·  {}",
            version(app),
            tr(scope)
        ))
        .wrap(),
    );
    if let Some(msg) = saved.and_then(|p| version_notice(p, app)) {
        ui.colored_label(danger(), msg);
    }
    // Always show both values. Two registrations can share an install folder.
    ui.add(
        egui::Label::new(RichText::new(format!("{location}\n{}", app.id)).color(muted()))
            .wrap()
            .selectable(true),
    );
}

impl Flow {
    pub(super) fn apply_queue(
        &mut self,
        imported: Vec<Program>,
        source: Vec<Pending>,
        merge: bool,
    ) {
        if imported.is_empty() {
            return;
        }
        self.quiet = false;
        self.estimate = None;
        self.selecting = true;
        if !merge {
            self.selected.clear();
            self.loaded.clear();
        }
        for app in imported {
            if !self.selected.iter().any(|p| p.id == app.id) {
                self.selected.push(app);
            }
        }
        self.loaded.retain(|saved| {
            self.selected.iter().any(|p| saved.matches(p))
                && !source.iter().any(|current| current.id == saved.id)
        });
        self.loaded.extend(
            source
                .into_iter()
                .filter(|saved| self.selected.iter().any(|app| saved.matches(app))),
        );
        self.summary = Some(tr(
            "Queue prepared. Review the current commands before starting.",
        ));
    }
}

impl App {
    pub(super) fn confirm_saved_queue(&mut self, forget: bool) {
        self.dialog = Some(Dialog::BatchPlan(Box::new(QueuePlan::Save { forget })));
    }

    pub(super) fn commit_saved_queue(&mut self, forget: bool) {
        match self.flow.save_queue(forget) {
            Ok(()) => {
                self.flow.summary = Some(
                    if forget {
                        "Saved queue removed."
                    } else {
                        "Queue saved for manual review."
                    }
                    .into(),
                )
            }
            Err(error) => self.dialog = Some(Dialog::Error(error)),
        }
    }

    pub(super) fn preview_queue(&mut self, ctx: &Context, source: Vec<Pending>, resume: bool) {
        let (tx, waiting) = mpsc::channel();
        if cfg!(any(test, feature = "preview")) {
            let _ = tx.send(Ok((
                self.catalog.apps.clone(),
                self.catalog.warnings.clone(),
            )));
        } else {
            let redraw = ctx.clone();
            if let Err(e) = std::thread::Builder::new().spawn(move || {
                let _ = tx.send(inventory::list_with_warnings());
                redraw.request_repaint();
            }) {
                self.dialog = Some(Dialog::Error(e.to_string()));
                return;
            }
        }
        self.dialog = Some(Dialog::BatchPlan(Box::new(QueuePlan::Import {
            source,
            resume,
            waiting,
            inventory: None,
        })));
    }

    pub(crate) fn queue_plan_dialog(
        &mut self,
        ui: &mut Ui,
        limit: f32,
        plan: &mut QueuePlan,
    ) -> bool {
        let (source, resume, waiting, inventory) = match plan {
            QueuePlan::Save { forget } => {
                heading(
                    ui,
                    if *forget {
                        "Forget saved queue?"
                    } else {
                        "Replace saved queue?"
                    },
                    21.,
                );
                note(
                    ui,
                    "Your current selection and pending scans will stay in place.",
                );
                ScrollArea::vertical()
                    .id_salt("saved batch")
                    .max_height(limit)
                    .show(ui, |ui| {
                        for entry in &self.flow.saved {
                            ui.add(egui::Label::new(entry.label()).wrap())
                                .on_hover_text(&entry.id);
                        }
                    });
                return ui
                    .horizontal_wrapped(|ui| {
                        if button(ui, "Cancel", false).clicked() {
                            return true;
                        }
                        if button(ui, "Confirm", true).clicked() {
                            self.commit_saved_queue(*forget);
                            return true;
                        }
                        false
                    })
                    .inner;
            }
            QueuePlan::Import {
                source,
                resume,
                waiting,
                inventory,
            } => (source, *resume, waiting, inventory),
        };
        heading(
            ui,
            if resume {
                "Resume skipped apps"
            } else {
                "Load saved queue"
            },
            21.,
        );
        if inventory.is_none() {
            *inventory = match waiting.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(tr("Unable to refresh apps."))),
            };
        }
        let (apps, warnings) = match inventory.as_ref() {
            Some(Ok(listing)) => listing,
            Some(Err(message)) => {
                ui.colored_label(danger(), message);
                return button(ui, "Close", false).clicked();
            }
            None => {
                ui.spinner();
                return button(ui, "Cancel", false).clicked();
            }
        };
        let current = &self.flow.selected;
        let incoming = resolved(source, apps, &self.prefs);
        let merge_count = current.len()
            + incoming
                .iter()
                .filter(|p| !current.iter().any(|other| p.id == other.id))
                .count();
        let stale = current
            .iter()
            .any(|p| !apps.contains(p) || self.prefs.protected(p));
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} {}   ·   {} {} / {}",
                tr("Selected"),
                current.len(),
                tr("Available"),
                incoming.len(),
                source.len()
            ));
            if !warnings.is_empty() {
                ui.colored_label(danger(), format!("{} ({})", tr("Warnings"), warnings.len()));
            }
        });
        note(
            ui,
            "Merge keeps your selection first. Replace starts with only the available apps below. Neither runs an uninstaller.",
        );
        if stale && !incoming.is_empty() {
            ui.colored_label(danger(), tr("Selection changed. Refresh before merging."));
        }
        if incoming.len() > 500 || merge_count > 500 {
            ui.colored_label(danger(), tr("Choose up to 500 apps."));
        }
        ScrollArea::vertical()
            .id_salt("batch import")
            .max_height((limit - 65.).max(72.))
            .show(ui, |ui| {
                for saved in source.iter() {
                    ui.separator();
                    ui.add(egui::Label::new(RichText::new(&saved.name).strong()).wrap());
                    if let Some(app) = resolve(saved, apps, &self.prefs) {
                        identity(ui, app, Some(saved));
                    } else {
                        ui.label(&saved.id);
                        ui.colored_label(danger(), tr("Missing, changed or protected"));
                    }
                }
                for message in warnings {
                    ui.colored_label(danger(), message);
                }
            });
        let mut apply = None;
        let cancel = ui
            .horizontal_wrapped(|ui| {
                if button(ui, "Cancel", false).clicked() {
                    return true;
                }
                if !current.is_empty()
                    && ui
                        .add_enabled(
                            !incoming.is_empty() && merge_count <= 500 && !stale,
                            egui::Button::new(tr("Merge")),
                        )
                        .clicked()
                {
                    apply = Some(true);
                }
                let label = if current.is_empty() {
                    "Use this queue"
                } else {
                    "Replace"
                };
                if ui
                    .add_enabled(
                        !incoming.is_empty() && incoming.len() <= 500,
                        egui::Button::new(tr(label)),
                    )
                    .clicked()
                {
                    apply = Some(false);
                }
                false
            })
            .inner;
        if let Some(merge) = apply {
            // Use this exact fresh inventory, then still require the normal
            // command review and Windows-side preflight at launch.
            self.flow
                .apply_queue(incoming, std::mem::take(source), merge);
            if let Some(Ok((apps, warnings))) = inventory.take() {
                self.set_apps(ui.ctx(), apps);
                self.catalog.warnings = warnings;
            }
            self.page = Page::Installed;
            return true;
        }
        cancel
    }
}
