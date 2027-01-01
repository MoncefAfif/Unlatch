use super::{
    paths,
    windows::{self, Package, Signature},
};
use crate::{
    App, Dialog, Page, history,
    inventory::{self, Program},
    model::Job,
    preferences::Prefs,
    registry::registration::{self, Backup, Candidate, Report},
    style::*,
};
use egui::{Context, Label, RichText, ScrollArea, Sense, Ui, vec2};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

#[derive(Clone, Copy, Default, Eq, PartialEq, Hash)]
enum Pane {
    #[default]
    Store,
    Broken,
    Point,
    Inspect,
}

#[derive(Clone)]
enum Change {
    Remove(Package),
    Repair(Candidate),
    Restore(Backup),
    Point,
}

impl Change {
    fn action(&self) -> &'static str {
        match self {
            Self::Remove(_) => "Remove Store app",
            Self::Repair(_) => "Back up and remove entry",
            Self::Restore(_) => "Restore entry",
            Self::Point => "Create restore point",
        }
    }

    fn run(self) -> Result<Outcome, String> {
        // A second Unlatch window may have locked the app during review.
        if !matches!(self, Self::Point) && !self.allowed(&Prefs::local()?) {
            return Err("This app is protected. Unlock it before making changes.".into());
        }
        let (app, detail) = match &self {
            Self::Remove(p) => (&p.name[..], &p.full[..]),
            Self::Repair(c) => (&c.program.name[..], &c.program.id[..]),
            Self::Restore(b) => (&b.name[..], &b.registration[..]),
            Self::Point => ("Windows", "System Protection"),
        };
        let result = match &self {
            Self::Remove(p) => windows::remove(p).map(|()| Outcome::Removed(p.family.clone())),
            Self::Repair(c) => registration::remove(c)
                .map(|()| Outcome::Repaired(registration::scan()))
                .map_err(|e| e.to_string()),
            Self::Restore(b) => registration::restore(b)
                .map(|()| Outcome::Restored(registration::scan()))
                .map_err(|e| e.to_string()),
            Self::Point => windows::restore_point().map(Outcome::Point),
        };
        let logged = history::record(app, self.action(), detail, result.is_ok());
        if logged.is_err() {
            return result.map(|out| Outcome::Unlogged(Box::new(out)));
        }
        result
    }

    fn allowed(&self, prefs: &Prefs) -> bool {
        match self {
            Self::Remove(p) => !prefs.protected_id(&p.family),
            Self::Repair(c) => !prefs.protected(&c.program),
            Self::Restore(b) => !prefs.protected_id(&b.registration),
            Self::Point => true,
        }
    }
}

enum Outcome {
    Store(Vec<Package>),
    Scanned(Report),
    Identified(Program),
    Checked(Signature),
    Removed(String),
    Repaired(Report),
    Restored(Report),
    Point(String),
    Unlogged(Box<Self>),
}

#[derive(Default)]
enum SignatureState {
    #[default]
    Unchecked,
    Checking,
    Checked(Signature),
    Failed,
}

#[derive(Default)]
pub(crate) struct WindowsTools {
    pane: Pane,
    task: Option<Receiver<Result<Outcome, String>>>,
    confirm: Option<Change>,
    store: Option<Vec<Package>>,
    query: String,
    locked_only: bool,
    registration_query: String,
    report: Option<Report>,
    inspected: Option<Program>,
    signature: SignatureState,
    return_to: Option<Program>,
    estimate: Option<crate::guide::Baseline>,
    point: Option<String>,
}

fn text(ui: &mut Ui, line: &str) {
    ui.add(
        Label::new(RichText::new(line).color(ink()))
            .wrap()
            .selectable(true),
    );
}

fn filter_input(ui: &mut Ui, query: &mut String, label: &str, focus: bool) -> String {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let response = search_input(ui, rect, query, label, focus);
    // Ctrl+F must bring the field back into view after scrolling a long list.
    if focus || response.changed() {
        response.scroll_to_me(None);
    }
    let trimmed = query.trim();
    trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed)
        .replace('/', "\\")
        .to_lowercase()
}

fn matches_fields(query: &str, fields: &[&str]) -> bool {
    if query.is_empty() {
        return true;
    }
    let data = fields.join("\n").to_lowercase().replace('/', "\\");
    query.split_whitespace().all(|word| data.contains(word))
}

fn matching_packages<'a>(
    apps: &'a [Package],
    prefs: &Prefs,
    query: &str,
    locked_only: bool,
) -> Vec<(&'a Package, bool)> {
    apps.iter()
        .filter_map(|app| {
            let locked = prefs.protected_id(&app.family);
            ((!locked_only || locked)
                && matches_fields(query, &[&app.full, &app.family, &app.name, &app.version]))
            .then_some((app, locked))
        })
        .collect()
}

#[test]
fn store_search_understands_family_ids_and_preserves_exact_lock_identity() {
    let packages = ["BlueWave.Notes", "BlueWave.NotesPro"].map(|name| Package {
        name: name.into(),
        version: "1.8.2.0".into(),
        full: format!("{name}_1.8.2.0_x64__Example"),
        family: format!("{name}_Example"),
    });
    let mut prefs = Prefs::default();
    prefs.locked.insert("bluewave.notes_example".into());
    assert_eq!(
        matching_packages(&packages, &prefs, "bluewave.notes_example", false),
        vec![(&packages[0], true)]
    );
    assert_eq!(
        matching_packages(&packages, &prefs, "notes x64 1.8", false).len(),
        2
    );
    assert_eq!(
        matching_packages(&packages, &prefs, "notes", true),
        vec![(&packages[0], true)]
    );
    assert!(matching_packages(&packages, &prefs, "notespro", true).is_empty());
}

#[test]
fn registration_search_matches_unicode_and_requires_all_words_on_the_same_row() {
    let fields = [
        "Café Photo",
        "Example Publisher",
        r"C:\Editors\Photo\remove.exe",
    ];
    assert!(matches_fields(r"café publisher editors\photo", &fields));
    assert!(!matches_fields("café missing", &fields));
}

#[cfg(all(test, not(feature = "preview")))]
impl WindowsTools {
    pub(crate) fn sample_store(&mut self) {
        self.store = Some(vec![Package {
            name: "Sample".into(),
            full: "Sample_1.0.0.0_x64__Example".into(),
            family: "Sample_Example".into(),
            version: "1.0.0.0".into(),
        }]);
    }
}

impl WindowsTools {
    pub(crate) fn reconcile(&mut self, apps: &[Program]) {
        if let Some(old) = &self.inspected {
            // Even an unchanged registration can now refer to replaced bytes.
            // A different vendor can reuse an uninstall key. Keep the
            // inspection across updates only while the identity still agrees.
            self.inspected = apps
                .iter()
                .find(|p| p.id == old.id && p.name == old.name && p.publisher == old.publisher)
                .cloned();
            self.signature = SignatureState::Unchecked;
        }
        if self.return_to.as_ref().is_some_and(|p| !apps.contains(p)) {
            self.return_to = None;
            self.estimate = None;
        }
    }
}

#[test]
fn inspection_does_not_follow_a_reused_registration() {
    let old = Program {
        name: "Viewer".into(),
        publisher: "First".into(),
        id: "slot".into(),
        ..Default::default()
    };
    for replacement in [
        Program {
            publisher: "Other".into(),
            ..old.clone()
        },
        Program {
            name: "Replacement".into(),
            ..old.clone()
        },
    ] {
        let mut win = WindowsTools {
            inspected: Some(old.clone()),
            signature: SignatureState::Checking,
            ..Default::default()
        };
        win.reconcile(&[replacement]);
        assert!(win.inspected.is_none());
        assert!(matches!(win.signature, SignatureState::Unchecked));
    }
}

#[test]
fn failed_windows_read_invalidates_only_its_own_results() {
    for pane in [Pane::Store, Pane::Broken, Pane::Point] {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.task = None;
        app.windows_open(pane);
        app.win.store = Some(vec![]);
        app.win.query = "Studio".into();
        app.win.report = Some(Report::default());
        app.win.point = Some("Previous restore point".into());
        let (tx, rx) = mpsc::channel();
        app.win.task = Some(rx);
        tx.send(Err("Read failed".into())).unwrap();
        app.windows_receive(&ctx);
        assert!(matches!(app.dialog, Some(Dialog::Error(_))));
        assert_eq!(app.win.store.is_none(), pane == Pane::Store);
        assert_eq!(app.win.report.is_none(), pane == Pane::Broken);
        assert_eq!(app.win.point.is_none(), pane == Pane::Point);
        assert_eq!(app.win.query, "Studio");
    }
}

#[test]
fn restore_point_refresh_preserves_uninstall_review() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.task = None;
    let target = Program {
        id: "demo".into(),
        ..Default::default()
    };
    app.restore_point(&ctx, target.clone());
    app.select_windows_pane(Pane::Point);
    app.windows_refresh(&ctx);
    assert!(matches!(app.win.confirm, Some(Change::Point)));
    assert_eq!(app.win.return_to, Some(target));
    assert!(!app.windows_busy());
}

#[test]
fn windows_job_keeps_its_original_pane_until_the_result_arrives() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.task = None;
    app.windows_open(Pane::Store);
    let (tx, rx) = mpsc::channel();
    app.win.task = Some(rx);
    app.select_windows_pane(Pane::Point);
    assert!(app.win.pane == Pane::Store);
    tx.send(Ok(Outcome::Store(Vec::new()))).unwrap();
    app.windows_receive(&ctx);
    assert_eq!(app.win.store, Some(Vec::new()));
    app.select_windows_pane(Pane::Point);
    assert!(app.win.pane == Pane::Point);
}

#[test]
fn inspection_on_external_update() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.task = None;
    let mut p = Program {
        name: "Synthetic".into(),
        id: "example".into(),
        version: "1".into(),
        command: r"C:\demo\old.exe".into(),
        ..Default::default()
    };
    app.set_apps(&ctx, vec![p.clone()]);
    app.win.inspected = Some(p.clone());
    app.win.signature = SignatureState::Checking;
    app.windows_result(
        &ctx,
        Outcome::Checked(Signature {
            status: "Valid".into(),
            publisher: "Example".into(),
        }),
    );
    assert!(matches!(app.win.signature, SignatureState::Checked(_)));
    p.version = "2".into();
    p.command = r"C:\demo\new.exe".into();
    app.set_apps(&ctx, vec![p.clone()]);
    assert!(!app.nav.verified.contains_key(&p.id));
    assert!(matches!(app.win.signature, SignatureState::Unchecked));
    assert_eq!(app.win.inspected.as_ref(), Some(&p));
    app.set_apps(&ctx, vec![]);
    assert!(app.win.inspected.is_none());
}
#[test]
fn diagnostics_for_failed_signature() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.task = None;
    app.extras.last_operation = "Reading storage usage…";
    let (tx, rx) = mpsc::channel();
    app.win.task = Some(rx);
    app.inspect_program(
        &ctx,
        Program {
            name: "Fixture".into(),
            id: "mock".into(),
            ..Default::default()
        },
    );
    tx.send(Err("Cannot verify".into())).unwrap();
    app.windows_receive(&ctx);
    assert!(matches!(app.dialog, Some(Dialog::Error(_))));
    app.diagnostics(Some("Cannot verify"));
    let Some(Dialog::Diagnostic(s)) = app.dialog else {
        panic!()
    };
    assert!(
        s.contains("Checking uninstaller signature") && !s.contains("Reading storage usage"),
        "Report still blames a previous Disk usage operation"
    );
}

#[test]
fn interface_failed_signature_recheck_clears_the_previous_badge() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.task = None;
    let program = Program {
        id: "example".into(),
        name: "Example".into(),
        ..Default::default()
    };
    app.nav.verified.insert(program.id.clone(), true);
    // Substitute a controlled reply for the Windows signature task.
    let (tx, rx) = mpsc::channel();
    app.win.task = Some(rx);
    app.inspect_program(&ctx, program.clone());
    assert!(!app.nav.verified.contains_key(&program.id));
    tx.send(Err("The registration changed.".into())).unwrap();
    app.windows_receive(&ctx);
    assert!(matches!(app.dialog, Some(Dialog::Error(_))));
    assert!(matches!(app.win.signature, SignatureState::Failed));
    assert!(!app.nav.verified.contains_key(&program.id));
}

impl App {
    pub(crate) fn windows_busy(&self) -> bool {
        self.win.task.is_some()
    }

    fn windows_start(
        &mut self,
        ctx: &Context,
        label: &'static str,
        op: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) {
        if self.windows_busy() || self.task.is_some() || cfg!(feature = "preview") {
            return;
        }
        self.notice = None;
        let (tx, rx) = mpsc::channel();
        self.extras.last_operation = label;
        self.win.task = Some(rx);
        let repaint = ctx.clone();
        thread::spawn(move || {
            let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(op))
                .unwrap_or_else(|_|Err("The background operation stopped unexpectedly. Refresh to check its status.".into()));
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    pub(crate) fn windows_receive(&mut self, ctx: &Context) {
        let Some(rx) = &self.win.task else { return };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Background task disconnected.".into()),
            Ok(result) => result,
        };
        self.win.task = None;
        match result {
            Err(e) => {
                // The previous inventory or restore-point label is no longer
                // reliable after a failed read or an unverified change.
                match self.win.pane {
                    Pane::Store => self.win.store = None,
                    Pane::Broken => self.win.report = None,
                    Pane::Point => self.win.point = None,
                    Pane::Inspect => (),
                }
                if matches!(self.win.signature, SignatureState::Checking) {
                    self.extras.last_operation = "Checking uninstaller signature";
                    self.win.signature = SignatureState::Failed;
                }
                self.dialog = Some(Dialog::Error(e));
            }
            Ok(out) => self.windows_result(ctx, out),
        }
    }

    fn windows_result(&mut self, ctx: &Context, out: Outcome) {
        match out {
            Outcome::Store(packages) => self.win.store = Some(packages),
            Outcome::Scanned(report) => self.win.report = Some(report),
            Outcome::Identified(app) => self.win.inspected = Some(app),
            Outcome::Checked(sig) => {
                if !matches!(self.win.signature, SignatureState::Checking)
                    || self.win.inspected.is_none()
                {
                    return;
                }
                if let Some(app) = &self.win.inspected
                    && inventory::executable(app)
                        .is_ok_and(|exe| !exe.to_lowercase().ends_with(r"\msiexec.exe"))
                {
                    self.nav
                        .verified
                        .insert(app.id.clone(), sig.status == "Valid");
                }
                self.win.signature = SignatureState::Checked(sig);
            }
            Outcome::Point(label) => {
                self.win.point = Some(label);
                self.notice = Some("Restore point created and verified.".into());
            }
            Outcome::Removed(family) => {
                if let Some(entries) = &mut self.win.store {
                    entries.retain(|p| p.family != family)
                }
                self.notice = Some("Store app removed for this user.".into());
            }
            Outcome::Unlogged(inner) => {
                self.windows_result(ctx, *inner);
                self.dialog = Some(Dialog::Error(
                    "Change completed, but the history entry could not be saved.".into(),
                ));
            }
            Outcome::Repaired(report) | Outcome::Restored(report) => {
                self.deep.invalidate();
                self.win.report = Some(report);
                self.win.inspected = None;
                self.win.signature = SignatureState::Unchecked;
                self.scan_stale = self.scan.is_some();
                self.start(ctx, Job::Refresh);
                self.notice = Some("Registration updated. The encrypted backup was kept.".into());
            }
        }
    }

    fn windows_open(&mut self, pane: Pane) {
        self.page = Page::Windows;
        self.dialog = None;
        self.notice = None;
        self.win.confirm = None;
        self.win.pane = pane;
        self.win.return_to = None;
        self.win.estimate = None;
    }

    fn select_windows_pane(&mut self, pane: Pane) {
        if self.win.pane != pane && !self.windows_busy() {
            self.windows_open(pane);
        }
    }

    pub(crate) fn windows_refresh(&mut self, ctx: &Context) {
        // The restore point page has no refresh job. F5 must not silently
        // dismiss the pending confirmation.
        if self.windows_busy() || self.task.is_some() || self.win.pane == Pane::Point {
            return;
        }
        self.win.confirm = None;
        match self.win.pane {
            Pane::Store => self.windows_start(ctx, "Listing Store apps", || {
                windows::packages().map(Outcome::Store)
            }),
            Pane::Broken => self.windows_start(ctx, "Checking broken entries", || {
                Ok(Outcome::Scanned(registration::scan()))
            }),
            Pane::Inspect => {
                if let Some(app) = self.win.inspected.clone() {
                    self.inspect_program(ctx, app)
                }
            }
            Pane::Point => (),
        }
    }

    pub(crate) fn restore_point(&mut self, _ctx: &Context, app: Program) {
        self.windows_open(Pane::Point);
        self.win.estimate = self
            .baseline
            .take()
            .filter(|estimate| estimate.pending_for(&app));
        self.win.return_to = Some(app);
        self.win.point = None;
        self.win.confirm = Some(Change::Point);
    }

    pub(crate) fn inspect_program(&mut self, ctx: &Context, app: Program) {
        self.windows_open(Pane::Inspect);
        self.nav.verified.remove(&app.id);
        self.win.inspected = Some(app.clone());
        self.win.signature = SignatureState::Checking;
        self.windows_start(ctx, "Checking uninstaller signature", move || {
            windows::signature(&app).map(Outcome::Checked)
        });
    }

    pub(crate) fn dropped_executable(&mut self, ctx: &Context, path: PathBuf) {
        self.windows_open(Pane::Inspect);
        self.win.inspected = None;
        self.win.signature = SignatureState::Unchecked;
        self.windows_start(ctx, "Identifying executable", move || {
            paths::identify(&path).map(Outcome::Identified)
        });
    }

    pub(crate) fn windows_page(&mut self, ctx: &Context, ui: &mut Ui, focus: bool) {
        ui.horizontal_wrapped(|ui| {
            if self.windows_busy() {
                ui.disable();
            }
            for (pane, label) in [
                (Pane::Store, "Store apps"),
                (Pane::Broken, "Broken entries"),
                (Pane::Point, "Restore point"),
                (Pane::Inspect, "Inspection"),
            ] {
                if button(ui, label, self.win.pane == pane).clicked() {
                    self.select_windows_pane(pane);
                }
            }
        });
        ui.add_space(12.);
        if self.windows_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                note(ui, "Checking Windows…");
            });
            return;
        }
        if cfg!(feature = "preview") {
            ui.disable()
        }
        ScrollArea::vertical()
            .id_salt(("windows", self.win.pane, self.win.confirm.is_some()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if let Some(change) = self.win.confirm.clone() {
                    self.windows_confirm(ctx, ui, change);
                    return;
                }
                match self.win.pane {
                    Pane::Store => self.store_page(ctx, ui, focus),
                    Pane::Broken => self.registrations_page(ctx, ui, focus),
                    Pane::Point => self.point_page(ui),
                    Pane::Inspect => self.inspect_page(ctx, ui),
                }
            });
    }

    fn windows_confirm(&mut self, ctx: &Context, ui: &mut Ui, change: Change) {
        card().show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            heading(ui,change.action(),20.);
            ui.add_space(8.);
            match &change{
                Change::Remove(p)=>{
                    text(ui,&p.full);
                    note(ui,"This removes the app and may delete its local data for this user. Unlatch cannot undo this.");
                },
                Change::Repair(c)=>{
                    text(ui,&c.program.name);
                    text(ui,&c.program.id);
                    text(ui,&c.missing);
                    note(ui,"Removing a listing does not uninstall the program or delete files.");
                    note(ui,"An encrypted backup will be saved first. Use Registration backups to restore this entry.");
                },
                Change::Restore(b)=>{
                    text(ui,&b.name);
                    text(ui,&b.registration);
                    text(ui,&b.id);
                    note(ui,"An existing entry will never be overwritten. This does not reinstall the program.");
                },
                Change::Point=>{
                    if let Some(p)=&self.win.return_to{text(ui,&p.name)}
                    note(ui,"Windows may require administrator access and System Protection. A restore point is not a file backup.");
                    note(ui,"Windows may limit restore points to one every 24 hours.");
                },
            }
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui|{
                if button(ui,"Cancel",false).clicked(){self.win.confirm=None}
                if change.allowed(&self.prefs) && button(ui,change.action(),true).clicked(){
                    self.win.confirm=None;
                    self.windows_start(ctx,change.action(),move ||change.run());
                }
            });
        });
    }

    fn store_page(&mut self, ctx: &Context, ui: &mut Ui, focus: bool) {
        #[cfg(feature = "preview")]
        self.win.store.get_or_insert_with(|| {
            [
                ("BlueCove.PhotoStudio", "3.2.5.0", "b1uec0ve5ampl"),
                ("Northwind.Notes", "1.8.2.0", "n0r7hwind5amp"),
                ("PineHarbor.Music", "4.0.1.0", "pineharb0r591"),
            ]
            .into_iter()
            .map(|(name, version, publisher)| Package {
                name: name.into(),
                version: version.into(),
                full: format!("{name}_{version}_x64__{publisher}"),
                family: format!("{name}_{publisher}"),
            })
            .collect()
        });
        note(
            ui,
            "Current user only. Frameworks, protected components and system packages are excluded.",
        );
        ui.add_space(8.);
        if button(ui, "Read Store apps", true).clicked() {
            self.windows_refresh(ctx)
        }
        let Some(apps) = &self.win.store else { return };
        ui.add_space(8.);
        let query = filter_input(ui, &mut self.win.query, "Search Store apps", focus);
        let matches = ui
            .horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.win.locked_only, tr("Locked only"));
                let matches = matching_packages(apps, &self.prefs, &query, self.win.locked_only);
                note(
                    ui,
                    format!(
                        "{}  ·  {} / {}",
                        tr("Store apps"),
                        matches.len(),
                        apps.len()
                    ),
                );
                matches
            })
            .inner;
        if matches.is_empty() {
            note(
                ui,
                if apps.is_empty() {
                    "No eligible Store apps found."
                } else {
                    "No matching Store apps."
                },
            );
        }
        let mut lock = None;
        for (app, locked) in matches {
            ui.add_space(8.);
            ui.push_id(&app.full, |ui| {
                card().inner_margin(12).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    raw_heading(ui, &app.name, 16.);
                    text(ui, &app.full);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .small_button(tr("Copy family ID"))
                            .on_hover_text(&app.family)
                            .clicked()
                        {
                            ui.ctx().copy_text(app.family.clone());
                        }
                        if button(ui, if locked { "Unlock" } else { "Lock" }, false).clicked() {
                            lock = Some(app.family.clone())
                        }
                        if !locked && button(ui, "Review removal", false).clicked() {
                            self.win.confirm = Some(Change::Remove(app.clone()))
                        }
                    });
                })
            });
        }
        if let Some(id) = lock {
            self.toggle_lock(&id)
        }
    }

    fn registrations_page(&mut self, ctx: &Context, ui: &mut Ui, focus: bool) {
        note(
            ui,
            "Only current-user registrations with a missing local uninstaller are eligible.",
        );
        ui.add_space(8.);
        if button(ui, "Scan registrations", true).clicked() {
            self.windows_refresh(ctx)
        }
        let Some(report) = &self.win.report else {
            return;
        };
        for warning in &report.warnings {
            ui.colored_label(danger(), warning);
        }
        ui.add_space(12.);
        let query = filter_input(
            ui,
            &mut self.win.registration_query,
            "Search entries and backups",
            focus,
        );
        let entries = report
            .entries
            .iter()
            .filter(|c| {
                let p = &c.program;
                matches_fields(
                    &query,
                    &[&p.name, &p.publisher, &p.id, &c.missing, &p.version],
                )
            })
            .collect::<Vec<_>>();
        let backups = report
            .backups
            .iter()
            .filter(|b| matches_fields(&query, &[&b.name, &b.registration, &b.id]))
            .collect::<Vec<_>>();
        heading(
            ui,
            format!(
                "{}  ·  {} / {}",
                tr("Missing uninstallers"),
                entries.len(),
                report.entries.len()
            ),
            18.,
        );
        if entries.is_empty() {
            note(
                ui,
                if report.entries.is_empty() {
                    "No eligible entries found."
                } else {
                    "No matching items."
                },
            )
        }
        for c in entries {
            ui.push_id(&c.program.id, |ui| {
                card().inner_margin(12).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    raw_heading(ui, &c.program.name, 16.);
                    text(ui, &c.missing);
                    if self.prefs.protected(&c.program) {
                        note(ui, "Locked")
                    } else if button(ui, "Review removal", false).clicked() {
                        self.win.confirm = Some(Change::Repair(c.clone()))
                    }
                })
            });
        }
        ui.add_space(12.);
        heading(
            ui,
            format!(
                "{}  ·  {} / {}",
                tr("Registration backups"),
                backups.len(),
                report.backups.len()
            ),
            18.,
        );
        if backups.is_empty() {
            note(
                ui,
                if report.backups.is_empty() {
                    "No registration backups."
                } else {
                    "No matching items."
                },
            )
        }
        for b in backups {
            ui.push_id(&b.id, |ui| {
                card().inner_margin(12).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    raw_heading(ui, &b.name, 16.);
                    text(ui, &b.registration);
                    text(ui, &b.id);
                    if self.prefs.protected_id(&b.registration) {
                        note(ui, "Locked")
                    } else if button(ui, "Review restore", false).clicked() {
                        self.win.confirm = Some(Change::Restore(b.clone()))
                    }
                })
            });
        }
    }

    fn point_page(&mut self, ui: &mut Ui) {
        card().show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            heading(ui,"Restore point",20.);
            note(ui,"Windows may require administrator access and System Protection. A restore point is not a file backup.");
            if let Some(label)=&self.win.point{text(ui,label)}
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui|{
                if button(ui,"Create restore point",true).clicked(){self.win.confirm=Some(Change::Point)}
                if self.win.return_to.is_some() && button(ui,"Back to uninstall",false).clicked(){
                    self.baseline=self.win.estimate.take();
                    self.dialog=self.win.return_to.take().map(Dialog::Uninstall);
                    self.page=Page::Installed;
                }
            });
        });
    }

    fn inspect_page(&mut self, ctx: &Context, ui: &mut Ui) {
        note(
            ui,
            "Drag a local .exe or .lnk here to find its installed desktop app.",
        );
        let Some(app) = self.win.inspected.clone() else {
            return;
        };
        ui.add_space(8.);
        card().show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            raw_heading(ui,&app.name,20.);
            text(ui,&app.id);
            ui.add_space(8.);
            heading(ui,"Uninstaller signature",16.);
            if let Ok(path)=inventory::executable(&app){
                text(ui,&path);
                if path.to_ascii_lowercase().ends_with(r"\msiexec.exe"){
                    note(ui,"This signature covers Windows Installer only. It does not verify the installed product.");
                }
            }
            if matches!(self.win.signature,SignatureState::Unchecked){
                note(ui,"Signature not checked. Choose Check signature to verify this file.");
            }
            if let SignatureState::Checked(sig)=&self.win.signature{
                let color=if sig.status=="Valid"{green()}else{danger()};
                ui.colored_label(color,&sig.status);
                if !sig.publisher.is_empty(){text(ui,&sig.publisher)}
                note(ui,"A valid signature does not guarantee that the file is safe.");
            } else if matches!(self.win.signature, SignatureState::Failed) {
                ui.colored_label(danger(), tr("Could not verify the signature. Try again."));
            }
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui|{
                if button(ui,"App details",false).clicked(){self.dialog=Some(Dialog::Details(app.clone()))}
                if button(ui,"Check signature",true).clicked(){self.inspect_program(ctx,app)}
            });
        });
    }
}
