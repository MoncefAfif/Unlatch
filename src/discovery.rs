//! On-demand inspections. No hooks, idle polling, executable launches, or
//! persisted inventory. Changes stay in Windows and browser management UIs.
mod browsers;
mod packages;
mod windows;

use crate::{
    cleanup,
    inventory::Program,
    style::{
        accent, button, card, danger, green, heading, muted, note, raw_heading, search_input, tr,
    },
    windows_tools::paths,
};
use egui::{Label, RichText, ScrollArea, Sense, Ui, vec2};
use std::os::windows::fs::MetadataExt;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const ENTRY_LIMIT: usize = 20_000;
const ROW_LIMIT: usize = 2_000;
const PAGE_SIZE: usize = 20;

#[derive(Default, Clone, Copy, Eq, PartialEq, Hash)]
enum Tool {
    #[default]
    Startup,
    Extensions,
    Portable,
    Packages,
    Hunter,
}

impl Tool {
    fn card(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Startup => (
                "Startup manager",
                "Review Run keys and startup folders. Unknown means there is no readable Windows status. Use Startup settings to make changes, then press F5.",
                "Read startup entries",
            ),
            Self::Extensions => (
                "Browser extensions",
                "Check Chrome, Edge, Brave and Firefox profiles. Paste a manager address into the matching browser and profile to disable or remove an extension.",
                "Read extensions",
            ),
            Self::Portable => (
                "Find portable apps",
                "Choose a local folder. Unlatch checks up to five levels for unregistered Windows executables. Results are candidates and may include support tools.",
                "Scan folder",
            ),
            Self::Packages => (
                "Package managers",
                "Find local WinGet records and package folders for WinGet, Chocolatey and Scoop. Some installers omit package IDs. Copy a lookup command to check a package in your terminal.",
                "Read packages",
            ),
            Self::Hunter => (
                "Hunter mode",
                "Start the countdown and point at another window. Unlatch reads its executable path once and looks for a matching installed app.",
                "Identify in 3 seconds",
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StartupStatus {
    Enabled,
    Disabled,
    Unknown,
}

impl StartupStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Enabled => "Enabled",
            Self::Disabled => "Disabled",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Default)]
struct Row {
    title: String,
    startup: Option<StartupStatus>,
    source: String,
    detail: String,
    app_id: Option<String>,
    copy: Option<(&'static str, String)>,
}

impl Row {
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self
                .startup
                .is_some_and(|s| crate::i18n::matches_label(s.label(), query))
            || [&self.title, &self.source, &self.detail]
                .iter()
                .any(|s| s.to_lowercase().contains(query))
    }
}

#[derive(Default)]
struct Report {
    rows: Vec<Row>,
    skipped: usize,
    limited: bool,
}

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    count: AtomicUsize,
}

#[derive(Default)]
struct Scan {
    progress: Arc<Progress>,
    report: Report,
}

impl Scan {
    fn done(&self) -> bool {
        self.progress.stop.load(Ordering::Relaxed)
            || (self.report.limited && self.report.rows.len() >= ROW_LIMIT)
    }
    fn next(&mut self) -> bool {
        if self.done() || self.report.limited {
            return false;
        }
        if self.progress.count.fetch_add(1, Ordering::Relaxed) >= ENTRY_LIMIT {
            self.report.limited = true;
            return false;
        }
        true
    }
    fn push(&mut self, row: Row) {
        if self.report.rows.len() >= ROW_LIMIT {
            self.report.limited = true;
        } else {
            self.report.rows.push(row);
        }
    }
    fn optional<T>(&mut self, result: io::Result<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => {
                self.report.skipped += 1;
                None
            }
        }
    }

    // Re-pin the full directory chain on each descent. Entries collected
    // earlier can have changed; actual file reads always pin again.
    fn entries(&mut self, base: &Path) -> Vec<Entry> {
        let mut result = Vec::new();
        if self.done() || self.report.limited {
            return result;
        }
        let Some(_guard) =
            self.optional(paths::check_drive(base).and_then(|_| cleanup::guard_path(base)))
        else {
            return result;
        };
        let Some(dir) = self.optional(fs::read_dir(base)) else {
            return result;
        };
        for entry in dir {
            if !self.next() {
                break;
            }
            let Some(entry) = self.optional(entry) else {
                continue;
            };
            let Some(meta) = self.optional(entry.metadata()) else {
                continue;
            };
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            let Ok(name) = entry.file_name().into_string() else {
                self.report.skipped += 1;
                continue;
            };
            if !safe_text(&name) {
                self.report.skipped += 1;
                continue;
            }
            result.push(Entry {
                name,
                dir: meta.is_dir(),
                bytes: meta.len(),
            });
        }
        result
    }
}

struct Entry {
    name: String,
    dir: bool,
    bytes: u64,
}

fn safe_text(s: &str) -> bool {
    !s.is_empty()
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn base(env: &str) -> Option<PathBuf> {
    std::env::var_os(env)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

struct Task {
    start: Instant,
    progress: Arc<Progress>,
    rx: Receiver<Result<Report, String>>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct Discovery {
    tool: Tool,
    folder: String,
    query: String,
    page: usize,
    report: Option<Report>,
    task: Option<Task>,
    error: Option<String>,
    copied: bool,
}

impl Discovery {
    #[cfg(feature = "preview")]
    fn sample_startup() -> Report {
        let rows = [
            (
                "BlueCove Sync",
                StartupStatus::Enabled,
                "HKCU  ·  Run",
                r"C:\Apps\BlueCove\Sync.exe",
            ),
            (
                "Northwind Notes",
                StartupStatus::Disabled,
                "HKLM  ·  Run  ·  64-bit",
                r"C:\Apps\Northwind\Notes.exe",
            ),
            (
                "PineHarbor Music.lnk",
                StartupStatus::Unknown,
                "Startup  ·  User",
                r"C:\Users\Sample\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup",
            ),
        ]
        .into_iter()
        .map(|(title, state, source, detail)| Row {
            title: title.into(),
            startup: Some(state),
            source: source.into(),
            detail: detail.into(),
            ..Default::default()
        })
        .collect();
        Report {
            rows,
            ..Default::default()
        }
    }

    pub(crate) fn refresh(&mut self, ctx: &egui::Context, apps: &[Program]) {
        // Only repeat an inspection the user already requested. Hunter always
        // needs an explicit countdown and a new folder needs a new confirmation.
        if self.tool != Tool::Hunter && self.report.is_some() {
            self.start(ctx, apps);
        }
    }

    fn start(&mut self, ctx: &egui::Context, apps: &[Program]) {
        if cfg!(feature = "preview") || self.task.is_some() {
            return;
        }
        let tool = self.tool;
        let folder = self.folder.trim().trim_matches('"').replace('/', "\\");
        let path = PathBuf::from(folder.trim_end_matches('\\'));
        let apps = if tool == Tool::Extensions {
            Vec::new()
        } else {
            apps.to_vec()
        };
        let (tx, rx) = mpsc::channel();
        let progress = Arc::<Progress>::default();
        self.task = Some(Task {
            start: Instant::now(),
            progress: progress.clone(),
            rx,
        });
        self.page = 0;
        self.report = None;
        self.error = None;
        self.copied = false;
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("discovery".into())
            .spawn(move || {
                let mut scan = Scan {
                    progress,
                    ..Default::default()
                };
                let result = match tool {
                    Tool::Startup => {
                        windows::startup(&mut scan, &apps);
                        Ok(())
                    }
                    Tool::Extensions => {
                        browsers::read(&mut scan);
                        Ok(())
                    }
                    Tool::Portable => windows::portable(&mut scan, &path, &apps),
                    Tool::Packages => {
                        packages::read(&mut scan, &apps);
                        Ok(())
                    }
                    Tool::Hunter => windows::hunter(&mut scan, &apps),
                };
                scan.report
                    .rows
                    .sort_by_cached_key(|r| r.title.to_lowercase());
                let _ = tx.send(result.map(|()| scan.report));
                ctx.request_repaint();
            });
        if worker.is_err() {
            self.task = None;
            self.error = Some("Could not start the inspection.".into());
        }
    }

    fn receive(&mut self) {
        let Some(task) = &self.task else { return };
        match task.rx.try_recv() {
            Ok(Ok(report)) => self.report = Some(report),
            Ok(Err(e)) => self.error = Some(e),
            Err(TryRecvError::Disconnected) => {
                self.error = Some("The inspection was interrupted.".into())
            }
            Err(TryRecvError::Empty) => return,
        }
        self.task = None;
    }

    pub(crate) fn cancel_pending(&mut self) {
        self.task = None;
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, apps: &[Program], focus: bool) -> Option<String> {
        self.receive();
        ui.horizontal_wrapped(|ui| {
            for (tool, label) in [
                (Tool::Startup, "Startup"),
                (Tool::Extensions, "Extensions"),
                (Tool::Portable, "Portable apps"),
                (Tool::Packages, "Packages"),
                (Tool::Hunter, "Hunter"),
            ] {
                if button(ui, label, self.tool == tool).clicked() && self.tool != tool {
                    *self = Self {
                        tool,
                        folder: std::mem::take(&mut self.folder),
                        ..Self::default()
                    };
                }
            }
        });
        #[cfg(feature = "preview")]
        if self.tool == Tool::Startup {
            self.report.get_or_insert_with(Self::sample_startup);
        }
        ui.add_space(10.);
        ScrollArea::vertical()
            .id_salt(("discovery", self.tool, self.page))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.controls(ui, apps);
                if let Some(e) = &self.error {
                    ui.colored_label(danger(), tr(e));
                }
                self.results(ui, focus)
            })
            .inner
    }

    fn controls(&mut self, ui: &mut Ui, apps: &[Program]) {
        let (title, description, action) = self.tool.card();
        card().inner_margin(16).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            heading(ui, title, 19.);
            note(ui, description);
            ui.add_space(6.);
            if let Some(task) = &self.task {
                let elapsed = task.start.elapsed().as_secs();
                let count = task.progress.count.load(Ordering::Relaxed).min(ENTRY_LIMIT);
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    if self.tool == Tool::Hunter {
                        note(
                            ui,
                            format!(
                                "{}  ·  {} s",
                                tr("Point at a window"),
                                3u64.saturating_sub(elapsed)
                            ),
                        );
                    } else {
                        note(ui, format!("{}  ·  {count}", tr("Entries checked")));
                    }
                    if button(ui, "Cancel", false).clicked() {
                        self.task = None;
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(120));
                return;
            }
            ui.add_enabled_ui(!cfg!(feature = "preview"), |ui| {
                if self.tool == Tool::Portable {
                    ui.horizontal(|ui| {
                        if button(ui, "Browse", false).clicked() {
                            match windows::browse() {
                                Ok(Some(folder)) => {
                                    self.folder = folder;
                                    self.report = None;
                                    self.error = None;
                                }
                                Ok(None) => (),
                                Err(e) => self.error = Some(e),
                            }
                        }
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.folder)
                                    .desired_width(ui.available_width())
                                    .hint_text(r"C:\PortableApps"),
                            )
                            .changed()
                        {
                            self.report = None;
                            self.error = None;
                        }
                    });
                    ui.add_space(6.);
                }
                ui.horizontal_wrapped(|ui| {
                    let mut run = button(ui, action, true);
                    if self.tool != Tool::Hunter && self.report.is_some() {
                        run = run.on_hover_text(tr("Refresh list  ·  F5"));
                    }
                    if run.clicked() {
                        self.start(ui.ctx(), apps);
                    }
                    if self.tool == Tool::Startup && button(ui, "Startup settings", false).clicked()
                    {
                        self.error = windows::startup_settings().err();
                    }
                });
            });
        });
    }

    fn results(&mut self, ui: &mut Ui, focus: bool) -> Option<String> {
        let report = self.report.as_ref()?;
        ui.add_space(10.);
        if report.limited {
            ui.colored_label(
                danger(),
                tr("Inspection limit reached. Results are partial."),
            );
        }
        if report.skipped != 0 {
            ui.colored_label(
                danger(),
                format!(
                    "{}  ·  {}",
                    tr("Unreadable or unsupported items"),
                    report.skipped
                ),
            );
        }
        if report.rows.is_empty() {
            note(ui, "No matching items found in the inspected locations.");
            return None;
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        if search_input(ui, rect, &mut self.query, "Filter results", focus).changed() {
            self.page = 0;
        }
        let q = self.query.trim().to_lowercase();
        let rows: Vec<_> = report.rows.iter().filter(|r| r.matches(&q)).collect();
        let pages = rows.len().div_ceil(PAGE_SIZE).max(1);
        self.page = self.page.min(pages - 1);
        ui.horizontal_wrapped(|ui| {
            note(ui, format!("{}  ·  {}", tr("Results"), rows.len()));
            if pages > 1 {
                if self.page > 0 && button(ui, "Previous", false).clicked() {
                    self.page -= 1;
                }
                note(ui, format!("{}/{}", self.page + 1, pages));
                if self.page + 1 < pages && button(ui, "Next", false).clicked() {
                    self.page += 1;
                }
            }
            if self.copied {
                note(ui, "Copied to clipboard");
            }
        });
        let mut selected = None;
        for row in rows.iter().skip(self.page * PAGE_SIZE).take(PAGE_SIZE) {
            ui.add_space(6.);
            card().inner_margin(12).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                raw_heading(ui, &row.title, 16.);
                if let Some(status) = row.startup {
                    let color = match status {
                        StartupStatus::Enabled => green(),
                        StartupStatus::Disabled => muted(),
                        StartupStatus::Unknown => accent(),
                    };
                    ui.label(RichText::new(tr(status.label())).strong().color(color));
                }
                for text in [&row.source, &row.detail] {
                    if !text.is_empty() {
                        ui.add(
                            Label::new(RichText::new(text).size(14.).color(muted()))
                                .wrap()
                                .selectable(true),
                        );
                    }
                }
                if row.copy.is_some() || row.app_id.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        if let Some((label, text)) = &row.copy
                            && button(ui, label, false).on_hover_text(text).clicked()
                        {
                            ui.ctx().copy_text(text.clone());
                            self.copied = true;
                        }
                        if let Some(id) = &row.app_id
                            && button(ui, "App details", false).clicked()
                        {
                            selected = Some(id.clone());
                        }
                    });
                }
            });
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) struct Sample {
        pub root: PathBuf,
        files: Vec<PathBuf>,
        folders: Vec<PathBuf>,
    }

    impl Sample {
        pub fn new() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir()
                .join(format!("Unlatch Discovery {}-{nonce}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self {
                root,
                files: vec![],
                folders: vec![],
            }
        }

        pub fn add(&mut self, relative: &str, contents: &[u8]) {
            use std::io::Write;
            let target = self.root.join(relative);
            assert!(
                Path::new(relative)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
            );
            let mut current = self.root.clone();
            for part in Path::new(relative).parent().unwrap() {
                current.push(part);
                if !self.folders.contains(&current) {
                    fs::create_dir(&current).unwrap();
                    self.folders.push(current.clone());
                }
            }
            let mut file = fs::File::create_new(&target).unwrap();
            self.files.push(target);
            file.write_all(contents).unwrap();
        }
    }

    impl Drop for Sample {
        fn drop(&mut self) {
            // Exact fixture paths only. Never recursively remove an arbitrary directory.
            for path in &self.files {
                let _ = fs::remove_file(path);
            }
            for path in self.folders.iter().rev() {
                let _ = fs::remove_dir(path);
            }
            let _ = fs::remove_dir(&self.root);
        }
    }

    #[test]
    #[cfg(not(feature = "preview"))]
    fn interface_f5_reloads_an_open_startup_list() {
        let ctx = egui::Context::default();
        let mut app = crate::App::new(&ctx);
        app.task = None;
        app.page = crate::Page::Discover;
        app.discovery.report = Some(Report {
            rows: vec![Row {
                title: "Previously loaded test item".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::F5,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.draw(ctx));
        assert!(
            !app.discovery.report.as_ref().is_some_and(|report| report
                .rows
                .iter()
                .any(|r| r.title == "Previously loaded test item")),
            "F5 left a stale startup list on screen"
        );
    }

    #[test]
    fn interface_startup_status_is_searchable_in_both_languages() {
        let row = Row {
            startup: Some(StartupStatus::Disabled),
            ..Default::default()
        };
        crate::i18n::select(crate::i18n::Language::French);
        assert!(row.matches("désactivé"));
        assert!(row.matches("disabled"));
        assert!(!row.matches("enabled"));
        crate::i18n::select(crate::i18n::Language::English);
    }

    #[test]
    fn interface_refresh_requires_an_existing_list_and_never_runs_hunter() {
        let ctx = egui::Context::default();
        let mut page = Discovery::default();
        page.refresh(&ctx, &[]);
        assert!(page.task.is_none());
        page.tool = Tool::Hunter;
        page.report = Some(Report::default());
        page.refresh(&ctx, &[]);
        assert!(page.task.is_none() && page.report.is_some());
    }

    #[test]
    fn navigating_away_cancels_pending_window_identification() {
        let (_tx, rx) = mpsc::channel();
        let progress = Arc::<Progress>::default();
        let mut discovery = Discovery {
            tool: Tool::Hunter,
            task: Some(Task {
                progress: progress.clone(),
                start: Instant::now(),
                rx,
            }),
            ..Default::default()
        };
        discovery.cancel_pending();
        assert!(discovery.task.is_none());
        assert!(progress.stop.load(Ordering::Relaxed));
    }

    #[test]
    fn render_every_tool_and_filter_on_a_compact_window() {
        let ctx = egui::Context::default();
        crate::style::setup(&ctx);
        for tool in [
            Tool::Startup,
            Tool::Extensions,
            Tool::Portable,
            Tool::Packages,
            Tool::Hunter,
        ] {
            let mut page = Discovery {
                tool,
                report: Some(Report {
                    rows: vec![Row {
                        title: "Example".into(),
                        source: "Test".into(),
                        detail: "Package".into(),
                        app_id: Some("fixture".into()),
                        copy: Some(("Copy path", "example".into())),
                        startup: (tool == Tool::Startup).then_some(StartupStatus::Enabled),
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(520., 400.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(page.show(ui, &[], true), None);
                });
            });
            assert!(frame.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==tool.card().0)
            ));
            assert!(page.task.is_none());
        }
    }

    #[test]
    fn scan_budget_and_cancellation_bound_work() {
        let mut scan = Scan::default();
        scan.progress
            .count
            .store(ENTRY_LIMIT - 1, Ordering::Relaxed);
        assert!(scan.next());
        assert!(!scan.next());
        assert!(scan.report.limited);
        let mut other = Scan::default();
        other.progress.stop.store(true, Ordering::Relaxed);
        assert!(!other.next());
        assert!(!other.report.limited);
    }

    #[test]
    fn reject_hidden_direction_changes_and_multiline_labels() {
        assert!(safe_text("Éditeur"));
        for text in ["", "\u{202e}exe", "\u{2066}exe", "\0", "Name\nOther"] {
            assert!(!safe_text(text));
        }
    }
}
