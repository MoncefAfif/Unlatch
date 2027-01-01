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

impl Baseline {
    pub(crate) fn pending_for(&self, app: &Program) -> bool {
        !self.confirmed && &self.app == app
    }
}

pub(crate) struct Summary {
    pub app: Option<String>,
    pub text: String,
    private_text: Option<String>,
    redacted: bool,
}

pub(crate) fn utc(time: u64) -> String {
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

pub(crate) fn history_query(text: &str) -> String {
    let text = text.trim();
    text.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text)
        .replace('/', "\\")
        .to_lowercase()
}

pub(crate) fn matches_history(event: &Event, query: &str) -> bool {
    query.is_empty()
        || [&event.app, &event.detail]
            .iter()
            .any(|s| s.to_lowercase().replace('/', "\\").contains(query))
        || crate::i18n::matches_label(&event.action, query)
        || crate::i18n::matches_label(if event.success { "Completed" } else { "Failed" }, query)
}

fn redacted_action(action: &str) -> &str {
    match action {
        "Move to recovery"
        | "Start vendor uninstaller"
        | "Restore folder"
        | "Recover a file"
        | "Delete permanently"
        | "Back up and remove key"
        | "Restore key"
        | "Remove Store app"
        | "Back up and remove entry"
        | "Restore entry"
        | "Create restore point"
        | "Restore to new folder"
        | "Deep scan quarantine" => action,
        _ => "Other action",
    }
}

impl Summary {
    pub fn build(&mut self, history: &[Event]) {
        let app = self
            .app
            .as_deref()
            .map(|s| crate::cleanup::app_folder(s).to_lowercase());
        let matching = history
            .iter()
            .filter(|e| {
                app.as_ref()
                    .is_none_or(|name| crate::cleanup::app_folder(&e.app).to_lowercase() == *name)
            })
            .collect::<Vec<_>>();
        self.append_history(&matching);
    }

    fn append_history(&mut self, matching: &[&Event]) {
        let by_app = self.app.is_some();
        Self::write_history(&mut self.text, matching, by_app, self.redacted);
        if let Some(private) = &mut self.private_text {
            Self::write_history(private, matching, by_app, false);
        }
    }

    fn write_history(out: &mut String, matching: &[&Event], by_app: bool, redacted: bool) {
        let ok = matching.iter().filter(|e| e.success).count();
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
        if by_app {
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
                if redacted { "[hidden]" } else { &event.app },
                if redacted {
                    redacted_action(&event.action)
                } else {
                    &event.action
                },
                if redacted {
                    "[details hidden]"
                } else {
                    &event.detail
                }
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
            private_text: None,
            redacted: false,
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
    pub fn history(
        events: &[Event],
        query: &str,
        status: Option<bool>,
        include_private: bool,
    ) -> Self {
        let mut s = Self::new(None);
        s.redacted = !include_private;
        let visible: Vec<_> = events
            .iter()
            .filter(|event| {
                status.is_none_or(|ok| event.success == ok) && matches_history(event, query)
            })
            .collect();
        let scope = match status {
            Some(true) => "Completed actions",
            Some(false) => "Failed actions",
            None if query.is_empty() => "All retained actions",
            None => "Filtered actions",
        };
        let _ = writeln!(s.text, "{scope} · {} of {}", visible.len(), events.len());
        if !include_private {
            s.text
                .push_str("Redacted export · app names, paths and details hidden\n");
        }
        s.append_history(&visible);
        s
    }
    fn displayed(&self) -> &str {
        if self.redacted {
            &self.text
        } else {
            self.private_text.as_deref().unwrap_or(&self.text)
        }
    }
    fn scan(report: &Report, app: &App) -> Self {
        let mut s = Self::new(Some(report.app.name.clone()));
        s.redacted = true;
        let plan = report.folder_plan(app.folder_mode, &app.prefs, &app.selected);
        let mut private = s.text.clone();
        let out = &mut private;
        // Build the shareable report from known labels and counts. Never try
        // to find and replace private strings inside arbitrary error messages.
        s.text
            .push_str("\nLatest leftover scan · app names, paths and details hidden\n");
        let _ = writeln!(out, "\n{} · Latest leftover scan", report.app.name);
        if let Some(b) = app
            .baseline
            .as_ref()
            .filter(|b| b.confirmed && b.app == report.app)
        {
            let _ = writeln!(
                s.text,
                "Pre-uninstall Deep scan estimate · {} locations · {}",
                b.locations,
                human_bytes(b.bytes)
            );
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
            s.text.push_str("Review only\n");
            let _ = writeln!(out, "Review only · {reason}");
        }
        let mode = if app.folder_mode == crate::cleanup::FolderMode::KeepData {
            "Keep my data"
        } else {
            "Whole folders"
        };
        for target in [&mut s.text, &mut *out] {
            let _ = writeln!(
                target,
                "{} remaining folders · {} registry matches · {} warnings",
                report.found.len(),
                report.registry.len(),
                report.warnings.len()
            );
            let _ = writeln!(
                target,
                "{mode} · selected {} of {} eligible · {} · {} with personal file hints",
                plan.selected.len(),
                plan.eligible,
                human_bytes(plan.selected_bytes),
                plan.personal
            );
            let _ = writeln!(
                target,
                "Eligible for recovery · {} · moving files frees no space",
                human_bytes(plan.eligible_bytes)
            );
        }
        let locked = app.prefs.protected(&report.app);
        for (f, eligible) in report.folder_rows(app.folder_mode) {
            let label = if locked || app.prefs.excludes_path(&f.path) {
                "Protected by settings"
            } else if report.blocked.is_some() {
                "Review only"
            } else if !eligible && f.preview.personal_data() {
                "Kept · possible personal data"
            } else if !eligible {
                "Parent kept · includes cache sizes"
            } else if app.folder_mode == crate::cleanup::FolderMode::KeepData {
                "Eligible cache"
            } else if f.preview.personal_data() {
                "Eligible whole folder · possible personal data"
            } else {
                "Eligible whole folder"
            };
            let marker = if plan.selected.iter().any(|entry| std::ptr::eq(*entry, f)) {
                "Selected · "
            } else {
                ""
            };
            let _ = writeln!(s.text, "{marker}{label} · {}", human_bytes(f.bytes));
            let _ = writeln!(
                out,
                "{marker}{label} · {} · {}",
                human_bytes(f.bytes),
                f.path.display()
            );
        }
        for k in &report.registry {
            let label = if locked || app.prefs.excludes(&k.exclusion_key()) {
                "Protected"
            } else if report.blocked.is_some() {
                "Review only"
            } else {
                "Registry"
            };
            let _ = writeln!(s.text, "Registry key · {label}");
            let _ = writeln!(out, "{label} · {}", k.path());
        }
        for w in &report.warnings {
            let _ = writeln!(out, "Warning · {w}");
        }
        s.private_text = Some(private);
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
        self.live.evidence(ui, &report.app);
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
        self.recovery_tools.reset_filter();
        self.recovery_query = if filter.is_empty() {
            String::new()
        } else {
            format!("app:\"{}\"", crate::cleanup::app_folder(&filter))
        };
        if !cfg!(feature = "preview") {
            self.refresh(ui.ctx());
        }
    }
    pub(crate) fn summary_dialog(&mut self, ui: &mut Ui, limit: f32, s: &mut Summary) -> bool {
        heading(ui, "Cleanup report", 21.);
        if s.private_text.is_some() {
            let mut detailed = !s.redacted;
            if ui
                .checkbox(&mut detailed, tr("Include names, paths and details"))
                .changed()
            {
                s.redacted = !detailed;
            }
        }
        if s.redacted {
            note(
                ui,
                "App names, paths and details hidden. Review before sharing.",
            );
        } else {
            note(
                ui,
                "Contains local paths and app names. Review before sharing.",
            );
        }
        let displayed = s.displayed();
        ScrollArea::vertical()
            .id_salt(("cleanup-report", s.redacted))
            .max_height((limit - 84.).max(68.))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(displayed).monospace())
                        .wrap()
                        .selectable(true),
                );
            });
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            close = button(ui, "Close", false).clicked();
            if button(ui, "Copy report", false).clicked() {
                ui.ctx().copy_text(displayed.to_owned());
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
                            Job::Extra(extras::Action::SaveReport(path, displayed.to_owned())),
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
    fn scan_report_keeps_private_fields_out_of_the_default_preview_and_export() {
        let mut app = App::new(&egui::Context::default());
        app.task = None;
        let report = Report {
            app: Program {
                name: "Secret App".into(),
                ..Default::default()
            },
            found: vec![crate::cleanup::sample_finding()],
            registry: vec![crate::registry::example().item],
            warnings: vec!["Private warning".into()],
            blocked: Some("Private blocker".into()),
        };
        let mut summary = Summary::scan(&report, &app);
        summary.build(&[Event {
            app: "Secret App".into(),
            time: 0,
            success: false,
            action: "Secret action".into(),
            detail: "Private detail".into(),
        }]);
        let path = report.found[0].path.display().to_string();
        let sensitive = [
            "Secret App",
            "Private warning",
            "Private blocker",
            "Private detail",
            "Secret action",
            "Alpine Studio",
            path.as_str(),
        ];
        assert!(summary.displayed().contains("Other action"));
        assert!(summary.displayed().contains("1 failed"));
        assert!(summary.displayed().contains("Review only"));
        assert!(
            sensitive
                .iter()
                .all(|field| !summary.displayed().contains(field))
        );
        summary.redacted = false;
        for field in sensitive {
            assert!(summary.displayed().contains(field), "Missing {field}");
        }
        summary.redacted = true;
        assert!(
            sensitive
                .iter()
                .all(|field| !summary.displayed().contains(field))
        );
    }
    #[test]
    fn history_search_recognizes_translated_labels_and_paths_without_using_translated_data() {
        let event = Event {
            app: "Éditeur Pro".into(),
            action: "Restore folder".into(),
            detail: r"C:\Data\file".into(),
            success: false,
            time: 42,
        };
        crate::i18n::select(crate::i18n::Language::French);
        let label = tr("Restore folder").to_lowercase();
        assert_ne!(label, "restore folder");
        assert!(matches_history(&event, &label));
        assert!(matches_history(&event, &tr("Failed").to_lowercase()));
        assert!(matches_history(&event, "restore folder"));
        assert!(matches_history(&event, &history_query(r#""C:/data/FILE""#)));
        crate::i18n::select(crate::i18n::Language::English);
        let mut s = Summary::new(Some("ÉDITEUR PRO".into()));
        let mut from_install = event.clone();
        from_install.app.push_str(" (x64)");
        s.build(&[from_install, event]);
        assert!(s.text.contains("2 failed"));
    }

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
        assert!(
            Summary::history(&data, "", None, false)
                .text
                .contains("2 failed")
        );
    }
}

#[cfg(test)]
#[test]
fn history_export_matches_search_and_excludes_private_payloads() {
    let first = Event {
        time: 24,
        app: "Hidden app".into(),
        action: "Restore folder".into(),
        detail: r"C:\Users\Alice\Files".into(),
        success: true,
    };
    let other = Event {
        time: 30,
        app: "Other app".into(),
        action: "Secret custom action".into(),
        detail: "Failure".into(),
        success: false,
    };
    let rows = [first, other];
    let filtered = Summary::history(&rows, "alice", None, false).text;
    assert!(
        filtered.contains("1 of 2")
            && filtered.contains("Restore folder")
            && filtered.contains("0 failed")
    );
    assert!(
        !filtered.contains("Hidden app")
            && !filtered.to_lowercase().contains("alice")
            && !filtered.contains("Failure")
    );
    let full = Summary::history(&rows, "", None, false).text;
    assert!(full.contains("2 of 2") && full.contains("1 failed") && !full.contains("Secret"));
    let private = Summary::history(&rows, "alice", None, true).text;
    assert!(
        private.contains("Hidden app")
            && private.contains("Alice")
            && !private.contains("Other app")
    );
}
#[cfg(test)]
#[test]
fn eligible_cache_in_report() {
    let mut f = crate::cleanup::sample_finding();
    let mut c = f.clone();
    c.path.push("Cache");
    let want = c.path.display().to_string();
    c.bytes = 36 * 1024 * 1024;
    c.preview = Default::default();
    f.caches.push(c);
    let r = Report {
        app: Program {
            name: "Alpine Studio".into(),
            ..Default::default()
        },
        found: vec![f],
        registry: vec![],
        warnings: vec![],
        blocked: None,
    };
    let mut app = App::new(&egui::Context::default());
    app.task = None;
    assert!(
        r.folder_rows(app.folder_mode)
            .any(|(row, eligible)| eligible && row.path.display().to_string() == want)
    );
    let summary = Summary::scan(&r, &app);
    assert!(
        summary.text.contains("Eligible cache")
            && !summary.text.contains(&want)
            && summary.private_text.as_ref().unwrap().contains(&want),
        "Eligible child cache missing from report"
    );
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
