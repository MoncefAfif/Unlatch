#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleanup;
mod desktop;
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
    sync::mpsc::{self, Receiver},
    thread,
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
}

enum Dialog {
    Details(Program),
    Uninstall(Program),
    Move,
    Restore(Backup),
    Purge(Backup),
    RemoveKey(registry::Item),
    RestoreKey(registry::Backup),
    About,
    Error(String),
}

struct Task {
    result: Receiver<Result<Done, String>>,
    label: &'static str,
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
                installed: false,
            });
            app.set_apps(ctx, samples);
            app.recovery_items.folders.push(cleanup::sample_backup());
            app.recovery_items.registry.push(registry::example());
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
        let label = job.label();
        let (tx, result) = mpsc::channel();
        let repaint = ctx.clone();
        thread::spawn(move || {
            let outcome = std::panic::catch_unwind(|| job.run()).unwrap_or_else(|_| {
                Err(
                    "The background operation stopped unexpectedly. Refresh to check its status."
                        .into(),
                )
            });
            let _ = tx.send(outcome);
            repaint.request_repaint();
        });
        self.task = Some(Task { label, result });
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
        self.task = None;
        match result {
            Err(e) => self.dialog = Some(Dialog::Error(e)),
            Ok(Done::List(apps)) => self.set_apps(ctx, apps),
            Ok(Done::Scanned(report, apps, status)) => {
                self.set_apps(ctx, apps);
                self.page = Page::Leftovers;
                self.selected = vec![false; report.found.len()];
                self.target.clone_from(&report.app.name);
                self.scan = Some(*report);
                self.notice = status;
            }
            Ok(Done::Backups(entries)) => self.recovery_items = entries,
            Ok(Done::Changed(message)) => {
                self.page = Page::Recovery;
                self.scan = None;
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
