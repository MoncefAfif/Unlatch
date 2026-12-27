#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleanup;
mod desktop;
mod history;
mod icon_cache;
mod icons;
mod inventory;
#[cfg(test)]
mod metrics;
mod model;
mod paint;
#[cfg(feature = "preview")]
mod preview;
mod registry;
mod style;
mod ui;
#[cfg(test)]
mod ui_tests;

use cleanup::Backup;
use egui::{Context, TextureHandle};
use inventory::Program;
use model::{Catalog, Done, Job, Report};
use std::{
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver},
    },
    thread,
    time::Instant,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::run()
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Installed,
    Leftovers,
    Recovery,
    History,
}

enum Dialog {
    Details(Program),
    Uninstall(Program),
    Move,
    Restore(Backup),
    Purge(Backup),
    RemoveKey(registry::Item),
    RestoreKey(registry::Backup),
    ClearHistory,
    InventoryWarnings,
    About,
    Error(String),
}

struct Task {
    result: Receiver<Result<Done, String>>,
    label: &'static str,
    wait: Option<(Arc<AtomicBool>, Instant)>,
    writing: bool,
    close_requested: bool,
}

struct App {
    page: Page,
    catalog: Catalog,
    logo: TextureHandle,
    icons: icon_cache::IconCache,
    task: Option<Task>,
    dialog: Option<Dialog>,
    notice: Option<String>,
    target: String,
    scan: Option<Report>,
    selected: Vec<bool>,
    recovery_items: model::Recovery,
    recovery_query: String,
    largest_first: bool,
    history: Vec<history::Event>,
    history_query: String,
    history_failed: bool,
    scan_stale: bool,
    acknowledged: bool,
    reset_scroll: bool,
    #[cfg(feature = "preview")]
    frame_count: u32,
}

impl App {
    fn new(ctx: &Context) -> Self {
        style::setup(ctx);
        let logo = ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([128, 128], style::LOGO),
            Default::default(),
        );
        let mut app = Self {
            logo,
            page: Page::default(),
            catalog: Catalog::default(),
            icons: Default::default(),
            task: None,
            dialog: None,
            notice: None,
            target: String::new(),
            scan: None,
            selected: vec![],
            recovery_items: model::Recovery::default(),
            recovery_query: String::new(),
            largest_first: false,
            history: vec![],
            history_query: String::new(),
            history_failed: false,
            scan_stale: false,
            acknowledged: false,
            reset_scroll: true,
            #[cfg(feature = "preview")]
            frame_count: 0,
        };
        #[cfg(feature = "preview")]
        {
            let mut samples = preview::samples();
            let removed = samples.remove(0);
            app.target = removed.name.clone();
            app.selected = vec![true];
            app.scan = Some(Report {
                app: removed,
                found: vec![cleanup::sample_finding()],
                registry: vec![registry::example().item],
                warnings: vec![],
                blocked: None,
            });
            app.set_apps(ctx, samples);
            app.recovery_items.folders.push(cleanup::sample_backup());
            app.recovery_items.registry.push(registry::example());
            app.history = preview::history();
        }
        #[cfg(not(feature = "preview"))]
        app.start(ctx, Job::Refresh);
        app
    }

    fn start(&mut self, ctx: &Context, job: Job) {
        if self.task.is_some() {
            return;
        }
        if cfg!(feature = "preview") {
            self.dialog = Some(Dialog::Error(
                "Sample mode cannot interact with installed programs.".into(),
            ));
            return;
        }
        self.notice = None;
        let writing = job.writing();
        let stop = Arc::new(AtomicBool::new(false));
        let wait = matches!(job, Job::Uninstall(_)).then(|| (stop.clone(), Instant::now()));
        if matches!(job, Job::History) {
            self.history.clear();
            self.history_failed = false;
        }
        let label = job.label();
        let (tx, result) = mpsc::channel();
        let repaint = ctx.clone();
        thread::spawn(move || {
            let outcome = std::panic::catch_unwind(|| job.run(&stop)).unwrap_or_else(|_| {
                Err(
                    "The background operation stopped unexpectedly. Refresh to check its status."
                        .into(),
                )
            });
            let _ = tx.send(outcome);
            repaint.request_repaint();
        });
        self.task = Some(Task {
            label,
            result,
            wait,
            writing,
            close_requested: false,
        });
    }

    fn set_apps(&mut self, _ctx: &Context, apps: Vec<Program>) {
        self.catalog.apps = apps;
        self.catalog.filter();
        self.reset_scroll = true;
        self.icons.clear();
    }

    fn receive(&mut self, ctx: &Context) {
        self.icons.receive(ctx);
        let Some(task) = &self.task else { return };
        let result = match task.result.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Background task disconnected.".into()),
        };
        let writing = task.writing;
        let refreshing_apps = self.page == Page::Installed && !writing && task.wait.is_none();
        self.task = None;
        match result {
            Err(e) => {
                if self.page == Page::History {
                    // Clear never pre-emptively removes visible rows. A failed
                    // clear must preserve both a readable list and an existing
                    // read error until the next successful refresh.
                    if writing {
                        self.dialog = Some(Dialog::Error(format!(
                            "Could not clear history. {e} Refresh to check the saved log."
                        )));
                        return;
                    }
                    self.history_failed = true;
                } else if writing && self.page == Page::Recovery {
                    self.start(ctx, Job::Recovery);
                } else if refreshing_apps {
                    self.catalog.warnings = vec![format!("Refresh failed. {e}")];
                }
                self.dialog = Some(Dialog::Error(e));
            }
            Ok(Done::List((apps, warnings))) => {
                self.set_apps(ctx, apps);
                self.catalog.warnings = warnings;
            }
            Ok(Done::Scanned(report, apps, status)) => {
                if let Some((apps, warnings)) = apps {
                    self.set_apps(ctx, apps);
                    self.catalog.warnings = warnings;
                }
                self.scan_stale = false;
                self.page = Page::Leftovers;
                self.selected = vec![false; report.found.len()];
                self.target.clone_from(&report.app.name);
                self.scan = Some(*report);
                self.notice = status;
            }
            Ok(Done::Backups(entries)) => self.recovery_items = entries,
            Ok(Done::History(events, notice)) => {
                self.history = events;
                self.history_failed = false;
                self.notice = notice;
            }
            Ok(Done::Changed(message)) => {
                self.page = Page::Recovery;
                self.scan_stale = self.scan.is_some();
                self.start(ctx, Job::Recovery);
                self.notice = Some(message);
            }
        }
    }

    fn update(&mut self, ctx: &Context) {
        self.receive(ctx);
        self.draw(ctx);
    }
}
