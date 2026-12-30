//! A guided path through the existing confirmations. No cleanup permission is inherited.
use crate::{
    App, Dialog, Job, Page, Program, extras,
    history::Event,
    model::{Report, human_bytes},
    style::*,
};
use egui::{ScrollArea, Ui};
use std::fmt::Write;

pub(crate) struct Baseline {
    app: Program,
    confirmed: bool,
    locations: usize,
    paths: Vec<String>,
    bytes: u64,
}

pub(crate) struct Summary {
    pub app: Option<String>,
    pub text: String,
}

fn utc(time: u64) -> String {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::FileTimeToSystemTime,
    };
    let Some(ticks) = time
        .checked_add(11_644_473_600)
        .and_then(|s| s.checked_mul(10_000_000))
    else {
        return format!("{time} Unix seconds");
    };
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut st = SYSTEMTIME::default();
    // SAFETY: source and destination are valid, nonoverlapping stack values.
    if unsafe { FileTimeToSystemTime(&ft, &mut st) } == 0 {
        return format!("{time} Unix seconds");
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

impl Summary {
    pub fn build(&mut self, history: &[Event]) {
        let matching = history
            .iter()
            .filter(|e| {
                self.app.as_ref().is_none_or(|name| {
                    name.eq_ignore_ascii_case(&e.app)
                        || crate::cleanup::app_folder(name).eq_ignore_ascii_case(&e.app)
                })
            })
            .collect::<Vec<_>>();
        let ok = matching.iter().filter(|e| e.success).count();
        let out = &mut self.text;
        let _ = writeln!(
            out,
            "\nCleanup history · {} completed · {} failed",
            ok,
            matching.len() - ok
        );
        let _ = writeln!(
            out,
            "Retained local history, newest first (up to 200 actions across apps)."
        );
        if self.app.is_some() {
            let _ = writeln!(
                out,
                "Matched by app name. Earlier installs can appear here."
            );
        }
        for event in matching {
            let result = if event.success { "OK" } else { "Failed" };
            let _ = writeln!(
                out,
                "\n[{}] {} · {} · {}\n{}",
                utc(event.time),
                result,
                event.app,
                event.action,
                event.detail
            );
        }
        let _ = writeln!(
            out,
            "\nQuarantine frees no space. Disk changes during permanent deletion can include other activity. Vendor actions are outside this log."
        );
    }

    fn new(app: Option<String>) -> Self {
        Self {
            app,
            text: format!(
                "Unlatch {} · Cleanup report\nGenerated {}\n",
                env!("CARGO_PKG_VERSION"),
                utc(std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs())
            ),
        }
    }
    pub fn history(events: &[Event]) -> Self {
        let mut s = Self::new(None);
        s.build(events);
        s
    }
    fn scan(report: &Report, app: &App) -> Self {
        let mut s = Self::new(Some(report.app.name.clone()));
        let out = &mut s.text;
        let _ = writeln!(out, "\n{} · Latest leftover scan", report.app.name);
        if let Some(b) = app
            .baseline
            .as_ref()
            .filter(|b| b.confirmed && b.app == report.app)
        {
            let _ = writeln!(
                out,
                "Pre-uninstall Deep scan estimate · {} locations · {}\nThe leftover scan below checks a smaller set of locations.",
                b.locations,
                human_bytes(b.bytes)
            );
            for item in &b.paths {
                let _ = writeln!(out, "  Before · {item}");
            }
        }
        if let Some(reason) = &report.blocked {
            let _ = writeln!(out, "Review only · {reason}");
        }
        let _ = writeln!(
            out,
            "{} remaining folders · {} registry matches · {} warnings",
            report.found.len(),
            report.registry.len(),
            report.warnings.len()
        );
        let locked = app.prefs.protected(&report.app);
        for f in &report.found {
            let label = if locked || app.prefs.excludes_path(&f.path) {
                "Protected"
            } else if f.preview.personal_data() {
                "Possible personal data"
            } else {
                "Folder"
            };
            let _ = writeln!(
                out,
                "{label} · {} · {}",
                human_bytes(f.bytes),
                f.path.display()
            );
        }
        for k in &report.registry {
            let label = if locked || app.prefs.excludes(&k.exclusion_key()) {
                "Protected"
            } else {
                "Registry"
            };
            let _ = writeln!(out, "{label} · {}", k.path());
        }
        for w in &report.warnings {
            let _ = writeln!(out, "Warning · {w}");
        }
        s
    }
}
impl App {
    pub(crate) fn confirm_baseline(&mut self, app: &Program) {
        // A preview belongs to a single reviewed launch, even for repeat runs
        // of the same registered application.
        self.baseline = self
            .baseline
            .take()
            .filter(|b| !b.confirmed && b.app == *app);
        if let Some(b) = &mut self.baseline {
            b.confirmed = true;
        }
    }

    pub(crate) fn guided_preview(&mut self, ui: &mut Ui) {
        if let Some((p, count, size)) = self.deep.installed_preview() {
            let current = self.catalog.apps.contains(p)
                && self.catalog.warnings.is_empty()
                && !self.prefs.protected(p);
            card().inner_margin(10).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    heading(ui, "Guided uninstall", 16.);
                    if ui
                        .add_enabled(current, egui::Button::new(tr("Review uninstaller")))
                        .clicked()
                    {
                        self.baseline = Some(Baseline {
                            app: p.clone(),
                            confirmed: false,
                            locations: count,
                            paths: self.deep.preview_paths(),
                            bytes: size,
                        });
                        self.dialog = Some(Dialog::Uninstall(p.clone()));
                    }
                    if !current {
                        note(ui, "Check app protection and refresh the installed list.");
                    }
                });
            });
        } else if let Some(target) = self.deep.former_target()
            && ui.small_button(tr("Review leftovers")).clicked()
        {
            self.start(ui.ctx(), Job::Scan(target.clone()));
        }
    }
    pub(crate) fn summary_actions(&mut self, ui: &mut Ui) {
        let Some(report) = self.scan.as_ref() else {
            return;
        };
        let mut open = false;
        let mut recover = false;
        let mut deep = false;
        let mut feedback = false;
        ui.horizontal_wrapped(|ui| {
            let clear = report.blocked.is_none() && report.warnings.is_empty();
            ui.colored_label(
                if clear { green() } else { danger() },
                tr(if clear {
                    "Scan complete"
                } else {
                    "Review required"
                }),
            );
            deep = button(ui, "Deep scan", false).clicked();
            open = button(ui, "Cleanup report", false).clicked();
            recover = button(ui, "Open Recovery", false).clicked();
            feedback = button(ui, "Report a bug", false).clicked();
        });
        if let Some(b) = self
            .baseline
            .as_ref()
            .filter(|b| b.confirmed && b.app == report.app)
        {
            note(
                ui,
                format!(
                    "Before removal · Deep scan found {} locations ({}) across a wider scope.",
                    b.locations,
                    human_bytes(b.bytes)
                ),
            );
        }
        if open {
            let mut s = Summary::scan(report, self);
            if cfg!(feature = "preview") {
                s.build(&self.history);
                self.dialog = Some(Dialog::Summary(s));
            } else {
                self.start(ui.ctx(), Job::Extra(extras::Action::Report(s)));
            }
        } else if deep {
            let former = report.blocked.is_none() && !report.app.id.is_empty();
            if cfg!(feature = "preview") {
                self.deep.select(&report.app);
            } else {
                self.deep.start_for(ui.ctx(), &report.app, former);
            }
            self.page = Page::Deep;
            self.notice = None;
        } else if recover {
            self.open_recovery(ui, report.app.name.clone());
        } else if feedback {
            self.diagnostics(None)
        }
    }
    fn open_recovery(&mut self, ui: &Ui, filter: String) {
        self.page = Page::Recovery;
        self.recovery_query = crate::cleanup::app_folder(&filter).to_owned();
        if !cfg!(feature = "preview") {
            self.refresh(ui.ctx());
        }
    }
    pub(crate) fn summary_dialog(&mut self, ui: &mut Ui, limit: f32, s: &Summary) -> bool {
        heading(ui, "Cleanup report", 21.);
        note(
            ui,
            "Contains local paths and app names. Review before sharing.",
        );
        ScrollArea::vertical()
            .max_height((limit - 70.).max(90.))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(&s.text).monospace())
                        .wrap()
                        .selectable(true),
                );
            });
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            close = button(ui, "Close", false).clicked();
            if button(ui, "Copy report", false).clicked() {
                ui.ctx().copy_text(s.text.clone());
            }
            if ui
                .add_enabled(
                    !cfg!(feature = "preview"),
                    egui::Button::new(tr("Save report")),
                )
                .clicked()
            {
                match crate::cli::choose_file("txt", "Unlatch-cleanup") {
                    Ok(Some(path)) => {
                        self.start(
                            ui.ctx(),
                            Job::Extra(extras::Action::SaveReport(path, s.text.clone())),
                        );
                        close = true;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        self.dialog = Some(Dialog::Error(e));
                        close = true;
                    }
                }
            }
            if button(ui, "Open Recovery", true).clicked() {
                self.open_recovery(ui, s.app.clone().unwrap_or_default());
                close = true;
            }
        });
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtered_report_matches_whole_app_names_and_preserves_failures() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 UTC");
        let mut s = Summary::new(Some("Pen".into()));
        let mut evt = Event {
            app: "PEN".into(),
            time: 20,
            action: "Restore folder".into(),
            detail: "Locked".into(),
            success: false,
        };
        let mut data = vec![evt.clone()];
        evt.app = "Pen Plus".into();
        data.push(evt);
        s.build(&data);
        assert!(
            s.text.contains("Locked")
                && s.text.contains("1 failed")
                && !s.text.contains("Pen Plus")
        );
        assert!(Summary::history(&data).text.contains("2 failed"));
    }
}

#[cfg(test)]
#[test]
fn export_creates_only_new_text_reports() {
    let name = std::env::temp_dir().join(format!("Unlatch-test-report-{}.txt", std::process::id()));
    assert!(crate::cli::save_report(&name.with_extension("exe"), "test").is_err());
    crate::cli::save_report(&name, "one").unwrap();
    assert!(crate::cli::save_report(&name, "two").is_err());
    assert_eq!(std::fs::read_to_string(&name).unwrap(), "one");
    std::fs::remove_file(name).unwrap();
}
