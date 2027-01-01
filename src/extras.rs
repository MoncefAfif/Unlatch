//! Settings, read-only exports and installation comparisons.
use crate::{App, Dialog, Job, cli, monitor, style::*, updates};
use egui::{Context, ScrollArea, Ui};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
};
const RELEASES: &str = "https://github.com/MoncefAfif/Unlatch/releases/latest";
type Check = Result<Option<String>, String>;

#[derive(Default)]
pub(crate) struct Tools {
    pub feedback: [String; 3],
    pub exclusions: crate::exclusions::Editor,
    pub last_operation: &'static str,
    pub update_due: bool,
    pub auxiliary: bool,
    checking: Option<Receiver<Check>>,
    auto: bool,
    result: Option<Check>,
    snapshot: Option<Arc<monitor::Comparison>>,
    change_filter: monitor::Filter,
    session_name: String,
    loaded: bool,
}
impl Tools {
    pub(crate) fn monitor_refresh(&self) -> Action {
        if let Some(s) = &self.snapshot
            && s.selected.name.is_empty()
            && s.compared()
        {
            Action::SnapshotDiff(s.selected.clone())
        } else {
            self.reload()
        }
    }
    fn reload(&self) -> Action {
        Action::SnapshotLoad(self.snapshot.as_ref().map(|s| s.selected.name.clone()))
    }

    fn monitor_navigation(&self) -> Action {
        if let Some(view) = &self.snapshot {
            if let Some((from, to)) = view.historical_span() {
                return Action::SnapshotReadings(view.selected.clone(), from, to);
            }
            return Action::SnapshotSelect(view.selected.name.clone());
        }
        self.reload()
    }

    fn accept_snapshot(&mut self, loaded: Option<monitor::Comparison>) {
        self.loaded = true;
        if let (Some(previous), Some(baseline)) = (&mut self.snapshot, &loaded)
            && previous.includes(baseline)
        {
            if let Some(view) = Arc::get_mut(previous) {
                view.choices.clone_from(&baseline.choices);
            }
            return;
        }
        if !matches!((&self.snapshot, &loaded), (Some(a), Some(b)) if a.same_pair(b)) {
            self.change_filter = monitor::Filter::All;
        }
        self.snapshot = loaded.map(Arc::new);
    }
}
pub(crate) enum Action {
    Report(crate::guide::Summary),
    SaveReport(PathBuf, String),
    SnapshotLoad(Option<String>),
    SnapshotSelect(String),
    SnapshotReadings(monitor::Selection, usize, usize),
    SnapshotSave(String),
    SnapshotDiff(monitor::Selection),
    SnapshotClear(monitor::Selection),
    PreviewComparison(
        Arc<monitor::Comparison>,
        monitor::Format,
        bool,
        monitor::Filter,
    ),
    SaveComparison(PathBuf, monitor::Preview),
    Export(PathBuf, Vec<crate::Program>),
}
pub(crate) enum Outcome {
    Snapshot(Option<monitor::Comparison>),
    Captured(Option<monitor::Comparison>),
    Preview(monitor::Preview),
    SavedComparison,
    SavedTimeline,
    Report(crate::guide::Summary),
    SavedReport,
    Exported,
}
impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Report(_) => "Preparing cleanup report…",
            Self::SaveReport(..) => "Saving cleanup report…",
            Self::SnapshotLoad(_) | Self::SnapshotSelect(_) | Self::SnapshotReadings(..) => {
                "Opening saved snapshot…"
            }
            Self::SnapshotSave(_) => "Capturing installation snapshot…",
            Self::SnapshotDiff(_) => "Comparing local snapshots…",
            Self::SnapshotClear(_) => "Clearing saved snapshot…",
            Self::PreviewComparison(..) => "Preparing comparison preview…",
            Self::SaveComparison(_, p) if p.timeline => "Saving timeline…",
            Self::SaveComparison(..) => "Saving comparison…",
            Self::Export(..) => "Exporting inventory…",
        }
    }
    pub fn writing(&self) -> bool {
        matches!(
            self,
            Self::SnapshotSave(_)
                | Self::SnapshotClear(_)
                | Self::SnapshotDiff(_)
                | Self::Export(..)
                | Self::SaveReport(..)
                | Self::SaveComparison(..)
        )
    }
    pub fn run(self) -> Result<Outcome, String> {
        Ok(Outcome::Snapshot(match self {
            Self::Report(mut report) => {
                report.build(&crate::history::load()?);
                return Ok(Outcome::Report(report));
            }
            Self::SaveReport(path, body) => {
                cli::save_report(&path, &body)?;
                return Ok(Outcome::SavedReport);
            }
            Self::SnapshotLoad(name) => monitor::reload(name.as_deref())?,
            Self::SnapshotSelect(name) => monitor::load(Some(&name))?,
            Self::SnapshotReadings(selection, from, to) => {
                Some(monitor::historical(selection, from, to)?)
            }
            Self::SnapshotSave(name) => return monitor::capture(name).map(Outcome::Captured),
            Self::SnapshotDiff(selected) => monitor::compare(selected)?,
            Self::PreviewComparison(snapshot, format, names, filter) => {
                return snapshot
                    .preview(format, names, filter)
                    .map(Outcome::Preview);
            }
            Self::SaveComparison(path, preview) => {
                preview.save(&path)?;
                return Ok(if preview.timeline {
                    Outcome::SavedTimeline
                } else {
                    Outcome::SavedComparison
                });
            }
            Self::SnapshotClear(selected) => monitor::clear(selected)?,
            Self::Export(path, apps) => {
                cli::export(&apps, &path)?;
                return Ok(Outcome::Exported);
            }
        }))
    }
}
impl App {
    pub(crate) fn extra_result(&mut self, result: Outcome) {
        match result {
            Outcome::Report(s) => self.dialog = Some(Dialog::Summary(s)),
            Outcome::SavedReport => self.notice = Some("Cleanup report saved.".into()),
            Outcome::Snapshot(s) => self.extras.accept_snapshot(s),
            Outcome::Captured(s) => {
                self.extras.session_name.clear();
                self.extras.accept_snapshot(s);
            }
            Outcome::Preview(preview) => self.dialog = Some(Dialog::ExportComparison(preview)),
            Outcome::SavedComparison => self.notice = Some("Comparison saved.".into()),
            Outcome::SavedTimeline => self.notice = Some("Timeline saved.".into()),
            Outcome::Exported => self.notice = Some("Inventory saved.".into()),
        }
    }
    pub(crate) fn refresh_on_navigation(&mut self, ctx: &Context) {
        if self.page == crate::Page::Monitor {
            if !cfg!(feature = "preview") {
                self.start(ctx, Job::Extra(self.extras.monitor_navigation()));
            }
        } else {
            self.refresh(ctx);
        }
    }

    fn preview_comparison(&mut self, ctx: &Context, format: monitor::Format, names: bool) {
        if let Some(snapshot) = self.extras.snapshot.clone() {
            let filter = self.extras.change_filter;
            if cfg!(feature = "preview") {
                self.dialog = Some(match snapshot.preview(format, names, filter) {
                    Ok(preview) => Dialog::ExportComparison(preview),
                    Err(message) => Dialog::Error(message),
                });
                return;
            }
            self.start(
                ctx,
                Job::Extra(Action::PreviewComparison(snapshot, format, names, filter)),
            );
        }
    }

    pub(crate) fn comparison_dialog(
        &mut self,
        ui: &mut Ui,
        limit: f32,
        preview: &monitor::Preview,
    ) -> bool {
        heading(
            ui,
            if preview.timeline {
                "Preview timeline"
            } else {
                "Preview comparison"
            },
            21.,
        );
        let mut include_names = preview.names;
        if ui
            .checkbox(
                &mut include_names,
                tr(if preview.timeline {
                    "Include event details and paths"
                } else {
                    "Include names and versions"
                }),
            )
            .changed()
        {
            if preview.timeline {
                self.dialog = Some(match self.live.preview(preview.format, include_names) {
                    Ok(value) => Dialog::ExportComparison(value),
                    Err(e) => Dialog::Error(e),
                });
            } else {
                self.preview_comparison(ui.ctx(), preview.format, include_names);
            }
            return true;
        }
        if include_names {
            ui.colored_label(
                danger(),
                tr("Names may reveal personal information. Review before sharing."),
            );
        } else {
            note(
                ui,
                "App, folder and registry names are hidden. Times and change counts are included.",
            );
        }
        preview.render(ui, (limit - 60.).max(88.));
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Cancel", false).clicked() {
                return true;
            }
            if !cfg!(feature = "preview") && button(ui, preview.format.label(), true).clicked() {
                match cli::choose_file(
                    preview.format.ext(),
                    if preview.timeline {
                        "Unlatch-timeline"
                    } else {
                        "Unlatch-comparison"
                    },
                ) {
                    Ok(Some(path)) => self.start(
                        ui.ctx(),
                        Job::Extra(Action::SaveComparison(path, preview.clone())),
                    ),
                    Ok(None) => return false,
                    Err(e) => self.dialog = Some(Dialog::Error(e)),
                }
                return true;
            }
            false
        })
        .inner
    }

    pub(crate) fn monitor_page(&mut self, ui: &mut Ui, focus: bool) {
        #[cfg(all(feature = "preview", not(test)))]
        if !self.extras.loaded {
            self.extras.accept_snapshot(Some(monitor::sample()));
        }
        ScrollArea::vertical().id_salt("snapshot").show(ui,|ui|{
            if let Some(result)=self.live.show(ui, focus, &self.catalog.apps) {
                self.dialog=Some(match result {Ok(p)=>Dialog::ExportComparison(p),Err(e)=>Dialog::Error(e)});
            }
            ui.add_space(8.);
            card().show(ui,|ui|{
                ui.set_width((ui.available_width()-2.).max(1.));
                if self.extras.snapshot.as_ref().is_some_and(|s| s.compared()) {
                    heading(ui, "Installation comparison",18.);
                    if self.extras.snapshot.as_ref().is_some_and(|s|s.selected.name.is_empty()) {
                        note(ui,"Compare again with F5. Preview the export before saving a new file.");
                    } else {
                        note(ui,"Compare now adds a reading. Each session keeps the baseline and the last 8 readings. F5 returns to the latest comparison.");
                    }
                } else {
                    heading(ui,"Before installing",18.);
                    note(ui,"Capture a baseline, run the installer yourself, then return here to compare. The baseline is encrypted for this Windows account and survives a restart.");
                }
                ui.add_space(6.);
                let loaded=self.extras.loaded||cfg!(feature="preview");
                if let Some(snapshot)=self.extras.snapshot.clone(){
                    ui.horizontal_wrapped(|ui|{
                        egui::ComboBox::from_id_salt("session-selector")
                            .selected_text(snapshot.selected.label()).width(160.).show_ui(ui,|ui|{
                                for name in &snapshot.choices {
                                    if ui.selectable_label(*name==snapshot.selected.name,monitor::Selection::title(name)).clicked(){
                                        self.start(ui.ctx(),Job::Extra(Action::SnapshotSelect(name.clone())));
                                    }
                                }
                            });
                        if button(ui,"Compare now",true).clicked(){self.start(ui.ctx(),Job::Extra(Action::SnapshotDiff(snapshot.selected.clone())))}
                        if snapshot.compared() {
                            for format in [monitor::Format::Csv, monitor::Format::Json] {
                                if button(ui,format.label(),false).clicked(){
                                    self.preview_comparison(ui.ctx(), format, false)
                                }
                            }
                        }
                        if button(ui,"Clear snapshot",false).clicked(){self.dialog=Some(Dialog::ClearSnapshot(snapshot.selected.clone()))}
                    });
                    if let Some((from, to)) = snapshot.choose_readings(ui) {
                        self.start(ui.ctx(), Job::Extra(Action::SnapshotReadings(snapshot.selected.clone(), from, to)));
                    }
                    if snapshot.compared() {
                        snapshot.choose_filter(ui, &mut self.extras.change_filter);
                    }
                }
                ui.horizontal_wrapped(|ui|{
                    ui.add_enabled_ui(loaded,|ui|{
                        ui.add(egui::TextEdit::singleline(&mut self.extras.session_name).char_limit(48).desired_width(200.).hint_text(tr("App or session name")));
                        if button(ui,"Capture snapshot",self.extras.snapshot.is_none()).clicked(){
                            let name=self.extras.session_name.clone();
                            self.start(ui.ctx(),Job::Extra(Action::SnapshotSave(name)));
                        }
                    });
                    if button(ui,"Reload sessions",false).clicked(){ self.start(ui.ctx(),Job::Extra(self.extras.reload())); }
                });
            });
            ui.add_space(12.);
            if let Some(snapshot)=&self.extras.snapshot{snapshot.render(ui,self.extras.change_filter)}
            else{
                heading(ui,"What gets compared",17.);
                note(ui,"Desktop registrations, top-level AppData folders and software keys. Changes may come from other apps. No installer is started or reversed.");
            }
        });
    }
    pub(crate) fn check_updates_on_request(&mut self, ctx: &Context) {
        if cfg!(any(test, feature = "preview")) {
            return;
        }
        if let Some(rx) = &self.extras.checking {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Update check interrupted.".into()),
            };
            if let Ok(Some(tag)) = &result {
                self.notice = Some(format!(
                    "{} {tag}  ·  {}",
                    tr(if self.extras.auto {
                        "Update installed. Reopen Unlatch."
                    } else {
                        "Update available"
                    }),
                    tr("Settings")
                ));
            }
            self.extras.result = Some(result);
            self.extras.checking = None;
        }
        if self.task.is_none()
            && !self.windows_busy()
            && self.dialog.is_none()
            && std::mem::take(&mut self.extras.update_due)
        {
            let (tx, rx) = mpsc::channel();
            self.extras.checking = Some(rx);
            let repaint = ctx.clone();
            let auto = self.prefs.auto_install && self.prefs.updates && updates::supported();
            self.extras.auto = auto;
            std::thread::spawn(move || {
                let _ = tx.send(updates::check(auto));
                repaint.request_repaint();
            });
        }
    }
    pub(crate) fn updating(&self) -> bool {
        self.extras.auto && self.extras.checking.is_some()
    }
    pub(crate) fn settings_page(&mut self, ui: &mut Ui) {
        let old = self.prefs.clone();
        let mut changed = false;
        let mut unlock = None;
        ScrollArea::vertical().id_salt("settings").show(ui,|ui|{
            ui.spacing_mut().item_spacing.y=4.;
            card().show(ui,|ui|{
                ui.set_width(ui.available_width()-2.);
                heading(ui,"Appearance",18.);
                changed|=preferences(ui,&mut self.prefs.theme,&mut self.prefs.language);
                self.library.controls(ui);
                if self.prefs.portable{note(ui,"Theme and language follow this portable copy.")}
                else{
                    ui.horizontal_wrapped(|ui|{
                        if button(ui,"Save portable settings",false).clicked(){
                            match self.prefs.portable_save(){
                                Ok(())=>self.prefs.portable=true,
                                Err(e)=>self.dialog=Some(Dialog::Error(e)),
                            }
                        }
                        note(ui,"Save only appearance to Unlatch.settings.json beside the app.");
                    });
                }
            });
            ui.add_space(6.);
            card().show(ui,|ui|{
                ui.set_width(ui.available_width()-2.);
                heading(ui,"Protection and recovery",18.);
                ui.horizontal_wrapped(|ui|{
                    ui.label(tr("Remind me about backups after"));
                    let mut days=self.prefs.reminder_days;
                    egui::ComboBox::from_id_salt("reminders").selected_text(if days==0{tr("Off")}else{format!("{} {}",days,tr("days"))}).show_ui(ui,|ui|{
                        for n in [0,7,14,30,60,90,180,365]{
                            ui.selectable_value(&mut days,n,if n==0{tr("Off")}else{format!("{} {}",n,tr("days"))});
                        }
                    });
                    if days!=self.prefs.reminder_days{self.prefs.reminder_days=days;changed=true;}
                });
                note(ui,"Right-click an app to protect it from removal in Unlatch. Drop an EXE or shortcut to identify its app.");
                changed |= self.extras.exclusions.show(ui,&mut self.prefs);
                if !self.prefs.locked.is_empty(){
                    ui.collapsing(format!("{} ({})",tr("Protected apps"),self.prefs.locked.len()),|ui|{
                        for key in &self.prefs.locked{
                            ui.horizontal(|ui|{
                                if ui.small_button(tr("Unlock app")).clicked(){unlock=Some(key.clone())}
                                let label=self.catalog.apps.iter().find(|a|a.id.to_lowercase()==*key).map(|a|a.name.as_str()).unwrap_or(key);
                                ui.add(egui::Label::new(label).truncate()).on_hover_text(key);
                            });
                        }
                    });
                }
            });
            ui.add_space(6.);
            card().show(ui,|ui|{
                ui.set_width(ui.available_width()-2.);
                heading(ui,"Updates",18.);
                ui.add_enabled_ui(self.extras.checking.is_none(),|ui|{
                    changed|=ui.checkbox(&mut self.prefs.updates,tr("Check GitHub for new releases on startup")).changed();
                    if !self.prefs.updates {self.prefs.auto_install=false;}
                    ui.add_enabled_ui(self.prefs.updates && updates::supported(),|ui|{
                        changed|=ui.checkbox(&mut self.prefs.auto_install,tr("Automatically install trusted signed updates")).changed();
                    });
                });
                ui.horizontal_wrapped(|ui|{
                    if self.extras.checking.is_some(){ui.spinner();}
                    else if button(ui,"Check now",false).clicked(){self.extras.update_due=true;ui.ctx().request_repaint();}
                    ui.label(concat!("v",env!("CARGO_PKG_VERSION")));
                    if let Some(result)=&self.extras.result{
                        match result{
                            Ok(Some(tag))=>{ui.colored_label(green(),format!("{} {tag}",tr(if self.extras.auto{"Update installed. Reopen Unlatch."}else{"Update available"})));},
                            Ok(None)=>{ui.label(tr("Up to date"));},
                            Err(e)=>{ui.colored_label(danger(),tr("Check failed")).on_hover_text(e);},
                        }
                    }
                    ui.hyperlink_to(tr("Latest release"),RELEASES);
                });
                if updates::supported(){note(ui,"Only matching trusted signatures and release checksums are accepted. The previous copy stays beside the app.");}
                else{note(ui,"Unsigned builds require manual installation.");}
            });
            ui.add_space(6.);
            card().show(ui,|ui|{
                ui.set_width(ui.available_width()-2.);
                heading(ui,"Export and support",18.);
                note(ui,"Save all listed desktop apps to a new file. Paths and uninstall commands are excluded.");
                if !self.catalog.warnings.is_empty(){ui.colored_label(danger(),tr("The inventory is incomplete."));}
                ui.horizontal_wrapped(|ui|{
                    for (name,csv) in [("Export CSV",true),("Export JSON",false)]{
                        if button(ui,name,false).clicked()&&!cfg!(feature="preview"){
                            match cli::choose(csv){
                                Ok(Some(path))=>self.start(ui.ctx(),Job::Extra(Action::Export(path,self.catalog.apps.clone()))),
                                Ok(None)=>{},Err(e)=>self.dialog=Some(Dialog::Error(e)),
                            }
                        }
                    }
                    if button(ui,"Preview bug report",false).clicked(){self.diagnostics(None);}
                });
            });
        });
        if changed {
            self.save_prefs(old)
        }
        if let Some(key) = unlock {
            self.toggle_lock(&key)
        }
    }
    pub(crate) fn diagnostics(&mut self, err: Option<&str>) {
        let build = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
            .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
            .ok()
            .and_then(|n| n.parse::<u32>().ok());
        let build = build
            .map(|n| n.to_string())
            .unwrap_or_else(|| "unknown".into());
        let code = err
            .and_then(os_code)
            .map(|n| n.to_string())
            .unwrap_or_else(|| "unavailable".into());
        let screen = match self.page {
            crate::Page::Installed => "Installed",
            crate::Page::Leftovers => "Leftovers",
            crate::Page::History => "History",
            crate::Page::Dashboard => "Disk usage",
            crate::Page::Recovery => "Recovery",
            crate::Page::Windows => "Windows tools",
            crate::Page::Settings => "Settings",
            crate::Page::Monitor => "Install monitor",
            crate::Page::Deep => "Deep scan",
            crate::Page::Discover => "Explore",
        };
        self.extras.feedback = Default::default();
        self.dialog = Some(Dialog::Diagnostic(format!(
            "Unlatch {} ({})\nWindows build {build}\nScreen: {screen}\nLast job: {}\nWindows error code: {code}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::ARCH,
            self.extras.last_operation
        )));
    }
}
fn os_code(text: &str) -> Option<u32> {
    text.rsplit_once("(os error ")?
        .1
        .split_once(')')?
        .0
        .parse()
        .ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_refresh_preserves_comparison_only_for_matching_baseline() {
        let mut tools = Tools::default();
        assert!(matches!(
            tools.monitor_refresh(),
            Action::SnapshotLoad(None)
        ));
        tools.accept_snapshot(Some(monitor::fixture(1, false)));
        assert!(matches!(
            tools.monitor_refresh(),
            Action::SnapshotLoad(Some(_))
        ));
        tools.accept_snapshot(Some(monitor::fixture(1, true)));
        assert!(matches!(tools.monitor_refresh(), Action::SnapshotDiff(_)));
        let current = tools.snapshot.clone().unwrap();
        tools.accept_snapshot(Some(monitor::fixture(1, false)));
        assert!(Arc::ptr_eq(&current, tools.snapshot.as_ref().unwrap()));
        tools.accept_snapshot(Some(monitor::fixture(1, true)));
        assert!(!Arc::ptr_eq(&current, tools.snapshot.as_ref().unwrap()));
        tools.accept_snapshot(Some(monitor::fixture(2, false)));
        assert!(matches!(
            tools.monitor_refresh(),
            Action::SnapshotLoad(Some(_))
        ));
        tools.accept_snapshot(None);
        assert!(tools.loaded && tools.snapshot.is_none());
    }

    #[test]
    fn monitor_navigation_keeps_the_reviewed_pair_and_filter_until_the_pair_changes() {
        let mut tools = Tools::default();
        tools.accept_snapshot(Some(monitor::history_fixture((0, 1))));
        tools.change_filter = monitor::Filter::Removed;
        assert!(matches!(
            tools.monitor_navigation(),
            Action::SnapshotReadings(selected, 0, 1) if selected.name == "Editor"
        ));
        assert!(matches!(
            tools.monitor_refresh(),
            Action::SnapshotLoad(Some(name)) if name == "Editor"
        ));
        tools.accept_snapshot(Some(monitor::history_fixture((0, 1))));
        assert!(tools.change_filter == monitor::Filter::Removed);
        tools.accept_snapshot(Some(monitor::history_fixture((0, 2))));
        assert!(tools.change_filter == monitor::Filter::All);
        assert!(matches!(
            tools.monitor_navigation(),
            Action::SnapshotSelect(name) if name == "Editor"
        ));
    }

    #[test]
    fn diagnostics_extract_only_numeric_code() {
        assert_eq!(os_code("Secret (os error 32) private"), Some(32));
        assert_eq!(os_code("path (os error my name)"), None);
    }
}
