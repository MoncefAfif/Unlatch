#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleanup;
mod icons;
mod inventory;
#[cfg(test)]
mod metrics;
mod model;
#[cfg(feature = "preview")]
mod preview;
mod registry;
mod style;
mod ui;
#[cfg(test)]
mod ui_tests;

use cleanup::Backup;
use eframe::egui::{self, Context, TextureHandle};
use inventory::Program;
use model::{Catalog, Done, Job, Report};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver},
    thread,
};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1130., 752.])
            .with_min_inner_size([820., 550.])
            .with_icon(egui::IconData {
                rgba: style::LOGO.to_vec(),
                width: 128,
                height: 128,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Unlatch",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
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
    textures: HashMap<String, TextureHandle>,
    incoming: Option<Receiver<(String, egui::ColorImage)>>,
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
            textures: HashMap::new(),
            incoming: None,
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

    fn set_apps(&mut self, ctx: &Context, apps: Vec<Program>) {
        self.catalog.apps = apps;
        self.catalog.filter();
        self.reset_scroll = true;
        let apps = self.catalog.apps.clone();
        let repaint = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.textures.clear();
        self.incoming = Some(rx);
        thread::spawn(move || {
            for app in apps {
                if let Some(img) = icons::load(&app) {
                    if tx.send((app.id, img)).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            }
        });
    }

    fn receive(&mut self, ctx: &Context) {
        if let Some(images) = &self.incoming {
            for (id, img) in images.try_iter() {
                self.textures
                    .insert(id, ctx.load_texture("app-icon", img, Default::default()));
            }
        }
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
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        self.draw(ctx);
        #[cfg(feature = "preview")]
        preview::capture(ctx, &mut self.frame_count, &mut self.page);
    }
}
