//! Settings, read-only exports and installation comparisons.
use crate::{App, Dialog, Job, cli, monitor, style::*, updates};
use egui::{Context, ScrollArea, Ui};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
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
    snapshot: Option<monitor::Comparison>,
    loaded: bool,
}
pub(crate) enum Action {
    Report(crate::guide::Summary),
    SaveReport(PathBuf, String),
    SnapshotLoad,
    SnapshotSave,
    SnapshotDiff,
    SnapshotClear,
    Export(PathBuf, Vec<crate::Program>),
}
pub(crate) enum Outcome {
    Snapshot(Option<monitor::Comparison>),
    Report(crate::guide::Summary),
    SavedReport,
    Exported,
}
impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Report(_) => "Preparing cleanup report…",
            Self::SaveReport(..) => "Saving cleanup report…",
            Self::SnapshotLoad => "Opening saved snapshot…",
            Self::SnapshotSave => "Capturing installation snapshot…",
            Self::SnapshotDiff => "Comparing local snapshots…",
            Self::SnapshotClear => "Clearing saved snapshot…",
            Self::Export(..) => "Exporting inventory…",
        }
    }
    pub fn writing(&self) -> bool {
        matches!(
            self,
            Self::SnapshotSave | Self::SnapshotClear | Self::Export(..) | Self::SaveReport(..)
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
            Self::SnapshotLoad => monitor::load()?,
            Self::SnapshotSave => Some(monitor::capture()?),
            Self::SnapshotDiff => Some(monitor::compare()?),
            Self::SnapshotClear => {
                monitor::clear()?;
                None
            }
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
            Outcome::Snapshot(s) => {
                self.extras.snapshot = s;
                self.extras.loaded = true;
            }
            Outcome::Exported => self.notice = Some("Inventory saved.".into()),
        }
    }
    pub(crate) fn monitor_page(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("snapshot").show(ui,|ui|{
            self.live.show(ui);
            ui.add_space(8.);
            card().show(ui,|ui|{
                ui.set_width((ui.available_width()-2.).max(1.));
                heading(ui,"Before installing",18.);
                note(ui,"Capture a baseline, run the installer yourself, then return here to compare. The baseline is encrypted for this Windows account and survives a restart.");
                ui.add_space(6.);
                let loaded=self.extras.loaded||cfg!(feature="preview");
                if self.extras.snapshot.is_none(){
                    if !loaded && self.task.is_none() && button(ui,"Clear snapshot",false).clicked(){self.dialog=Some(Dialog::ClearSnapshot)}
                    ui.add_enabled_ui(loaded,|ui|{
                        if button(ui,"Capture snapshot",true).clicked(){self.start(ui.ctx(),Job::Extra(Action::SnapshotSave))}
                    });
                }else{
                    ui.horizontal_wrapped(|ui|{
                        if button(ui,"Compare now",true).clicked(){self.start(ui.ctx(),Job::Extra(Action::SnapshotDiff))}
                        if button(ui,"Clear snapshot",false).clicked(){self.dialog=Some(Dialog::ClearSnapshot)}
                    });
                }
            });
            ui.add_space(12.);
            if let Some(snapshot)=&self.extras.snapshot{snapshot.render(ui)}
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
    fn diagnostics_extract_only_numeric_code() {
        assert_eq!(os_code("Secret (os error 32) private"), Some(32));
        assert_eq!(os_code("path (os error my name)"), None);
    }
}
