#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod advice;
mod cleanup;
mod cli;
mod deep;
mod desktop;
mod discovery;
mod exclusions;
mod extras;
mod guide;
mod history;
mod i18n;
mod icon_cache;
mod icons;
mod inventory;
mod library;
mod live;
#[cfg(test)]
mod metrics;
mod model;
mod monitor;
mod navigator;
mod paint;
mod preferences;
#[cfg(feature = "preview")]
mod preview;
mod recovery_tools;
mod registry;
mod style;
mod ui;
#[cfg(test)]
mod ui_tests;
mod updates;
mod windows_tools;
mod workflow;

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
    if std::env::args_os().len() > 1 {
        std::process::exit(cli::entry());
    }
    desktop::run()
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Installed,
    Leftovers,
    Recovery,
    History,
    Dashboard,
    Windows,
    Monitor,
    Deep,
    Discover,
    Settings,
}

enum Dialog {
    ChooseScan(Vec<Program>),
    Details(Program),
    Uninstall(Program),
    Move,
    Restore(Backup),
    RecoverFile,
    Purge(Backup),
    RemoveKey(registry::Item),
    RestoreKey(registry::Backup),
    ClearHistory,
    RestoreGroup,
    Batch,
    BatchPlan(Box<workflow::QueuePlan>),
    BatchResults,
    Diagnostic(String),
    Summary(guide::Summary),
    ClearSnapshot(monitor::Selection),
    ExportComparison(monitor::Preview),
    InventoryWarnings,
    About,
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    Refresh,
    History,
    ClearHistory,
    Other,
}

struct Task {
    kind: TaskKind,
    result: Receiver<Result<Done, String>>,
    label: &'static str,
    wait: Option<(Arc<AtomicBool>, Instant)>,
    writing: bool,
    close_requested: bool,
}

struct App {
    page: Page,
    deep: deep::Deep,
    space: deep::space::Analyzer,
    library: library::Library,
    baseline: Option<guide::Baseline>,
    discovery: discovery::Discovery,
    live: live::Session,
    nav: navigator::Navigator,
    catalog: Catalog,
    logo: TextureHandle,
    icons: icon_cache::IconCache,
    task: Option<Task>,
    dialog: Option<Dialog>,
    notice: Option<String>,
    target: String,
    scan: Option<Report>,
    selected: Vec<bool>,
    folder_mode: cleanup::FolderMode,
    recovery_items: model::Recovery,
    recovery_query: String,
    largest_first: bool,
    history: Vec<history::Event>,
    history_query: String,
    history_status: Option<bool>,
    history_all: bool,
    history_private: bool,
    history_failed: bool,
    prefs: preferences::Prefs,
    flow: workflow::Flow,
    extras: extras::Tools,
    win: windows_tools::WindowsTools,
    recovery_tools: recovery_tools::Tools,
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
            deep: Default::default(),
            space: Default::default(),
            library: Default::default(),
            baseline: None,
            discovery: Default::default(),
            live: Default::default(),
            nav: Default::default(),
            catalog: Catalog::default(),
            icons: Default::default(),
            task: None,
            dialog: None,
            notice: None,
            target: String::new(),
            scan: None,
            selected: vec![],
            folder_mode: Default::default(),
            recovery_items: model::Recovery::default(),
            recovery_query: String::new(),
            largest_first: false,
            history: vec![],
            history_query: String::new(),
            history_status: None,
            history_all: false,
            history_private: false,
            history_failed: false,
            prefs: Default::default(),
            flow: Default::default(),
            win: Default::default(),
            recovery_tools: Default::default(),
            extras: Default::default(),
            scan_stale: false,
            acknowledged: false,
            reset_scroll: true,
            #[cfg(feature = "preview")]
            frame_count: 0,
        };
        #[cfg(feature = "preview")]
        {
            app.prefs.theme = style::Theme::Light;
            let mut samples = preview::samples();
            let removed = samples.remove(0);
            app.target = removed.name.clone();
            app.selected = vec![false, false];
            app.scan = Some(Report {
                app: removed,
                found: vec![cleanup::sample_with_cache()],
                registry: vec![registry::example().item],
                warnings: vec![],
                blocked: None,
            });
            app.set_apps(ctx, samples);
            app.recovery_items.folders.push(cleanup::sample_backup());
            app.recovery_items.registry.push(registry::example());
            app.recovery_items.folders[0].session = Some(1);
            app.recovery_items.registry[0].session = Some(1);
            app.history = preview::history();
        }
        if !cfg!(feature = "preview") {
            app.start(ctx, Job::Refresh);
            if !cfg!(test) {
                app.load_workspace();
                app.library.load();
            }
        }
        app
    }

    fn start(&mut self, ctx: &Context, job: Job) {
        if self.task.is_some() || self.windows_busy() || self.deep.is_busy() {
            return;
        }
        if cfg!(feature = "preview") {
            self.dialog = Some(Dialog::Error(
                "Sample mode cannot interact with installed programs.".into(),
            ));
            return;
        }
        if matches!(job, Job::Recovery) {
            self.recovery_tools.reset_filter();
        }
        if matches!(job, Job::Scan(_)) {
            // A failed refresh cannot leave the previous cleanup choices usable.
            self.scan_stale = self.scan.is_some();
            self.selected.clear();
            self.folder_mode = cleanup::FolderMode::KeepData;
        }
        if let Job::Uninstall(ref app) | Job::BatchLaunch(ref app, _) = job
            && let Err(reason) = self.before_launch(app)
        {
            self.launch_blocked(reason);
            return;
        }
        self.notice = None;
        let writing = job.writing();
        let stop = Arc::new(AtomicBool::new(false));
        let wait = matches!(job, Job::Uninstall(_) | Job::BatchLaunch(..))
            .then(|| (stop.clone(), Instant::now()));
        if matches!(job, Job::History) {
            self.history.clear();
            self.history_all = false;
            self.history_private = false;
            self.history_failed = false;
        }
        let kind = match &job {
            Job::History => TaskKind::History,
            Job::ClearHistory(_) => TaskKind::ClearHistory,
            Job::Refresh => TaskKind::Refresh,
            _ => TaskKind::Other,
        };
        let label = job.label();
        self.extras.last_operation = label;
        self.extras.auxiliary = matches!(job, Job::Extra(_));
        let cleanup_session = self.recovery_tools.session_for(&job);
        let (tx, result) = mpsc::channel();
        let repaint = ctx.clone();
        thread::spawn(move || {
            crate::recovery_tools::set_session(cleanup_session);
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
            kind,
            label,
            result,
            wait,
            writing,
            close_requested: false,
        });
    }

    fn set_apps(&mut self, _ctx: &Context, apps: Vec<Program>) {
        if self.catalog.apps != apps {
            self.deep.invalidate();
            self.space.clear();
        }
        // Never substitute a new registration or command into a reviewed
        // selection. The active queue owns its order and validates each launch.
        if !self.flow.running && !self.flow.selected.is_empty() {
            let before = self.flow.selected.len();
            self.flow
                .selected
                .retain(|p| apps.contains(p) && !self.prefs.protected(p));
            if self.flow.selected.len() != before {
                self.flow.quiet = false;
                self.flow.summary = Some(
                    "Some selected apps changed or are unavailable. Review the remaining queue."
                        .into(),
                );
            }
        }
        self.win.reconcile(&apps);
        self.catalog.apps = apps;
        self.catalog.filter();
        self.reset_scroll = true;
        self.icons.clear();
        self.nav.verified.clear();
    }

    fn receive(&mut self, ctx: &Context) {
        self.icons.receive(ctx);
        let Some(task) = &self.task else { return };
        let mut result = match task.result.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Background task disconnected.".into()),
        };
        let writing = task.writing;
        let uninstalling = task.wait.is_some();
        let kind = task.kind;
        if uninstalling || (writing && kind != TaskKind::ClearHistory && !self.extras.auxiliary) {
            self.deep.invalidate();
            self.space.clear();
        }
        let failed_job = task.label;
        self.task = None;
        if uninstalling && !matches!(result, Ok(Done::LaunchRejected(_))) {
            self.scan_stale = self.scan.is_some();
            self.selected.fill(false);
        }
        self.flow.reconcile_scan(&mut result);
        if uninstalling && self.finish_launch(ctx, &mut result) {
            return;
        }
        match result {
            Err(e) | Ok(Done::LaunchRejected(e)) => {
                if self.extras.auxiliary {
                    self.dialog = Some(Dialog::Error(e));
                    return;
                }
                if matches!(kind, TaskKind::History | TaskKind::ClearHistory) {
                    // Clear never pre-emptively removes visible rows. A failed
                    // clear must preserve both a readable list and an existing
                    // read error until the next successful refresh.
                    if kind == TaskKind::ClearHistory {
                        self.dialog = Some(Dialog::Error(format!(
                            "Could not clear history. {e} Refresh to check the saved log."
                        )));
                        return;
                    }
                    self.history_failed = true;
                } else if writing && self.page == Page::Recovery {
                    self.start(ctx, Job::Recovery);
                } else if kind == TaskKind::Refresh {
                    self.catalog.warnings = vec![format!("Refresh failed. {e}")];
                }
                self.extras.last_operation = failed_job;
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
                self.folder_mode = Default::default();
                self.selected = vec![false; report.found.len()];
                self.target.clone_from(&report.app.name);
                self.scan = Some(*report);
                self.notice = status;
            }
            Ok(Done::Backups(entries)) => self.recovery_items = entries,
            Ok(Done::RecoveryTool(outcome)) => self.recovery_result(ctx, outcome),
            Ok(Done::Extra(outcome)) => self.extra_result(*outcome),
            Ok(Done::History(events, notice)) => {
                if kind == TaskKind::ClearHistory {
                    self.history_query.clear();
                    self.history_status = None;
                }
                self.history_all = false;
                self.history_private = false;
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
        style::apply(ctx, self.prefs.theme, self.prefs.language);
        self.windows_receive(ctx);
        self.receive(ctx);
        if !cfg!(feature = "preview")
            && self.task.is_none()
            && self.dialog.is_none()
            && !self.windows_busy()
            && !self.deep.is_busy()
            && !self.nav.open
            && let Some(path) = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .first()
                    .and_then(|file| file.path.clone())
            })
        {
            self.dropped_executable(ctx, path);
        }
        self.check_updates_on_request(ctx);
        self.draw(ctx);
        self.dispatch_recovery_tool(ctx);
    }
}
