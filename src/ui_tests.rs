//! Drive egui with synthetic pointer events, without a desktop or a real
//! uninstaller. The fixture cannot pass the launcher's registration check.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

mod cleanup_flow;
mod interface;
mod monitor_checks;
mod recovery_preview;

#[test]
#[cfg(not(feature = "preview"))]
fn failed_rescan_leaves_no_actionable_selection() {
    let mut h = Harness::new();
    let app = h.app.catalog.apps[0].clone();
    h.app.page = Page::Leftovers;
    h.app.target.clone_from(&app.name);
    h.app.scan = Some(Report {
        app,
        found: vec![cleanup::sample_finding()],
        registry: vec![],
        blocked: None,
        warnings: vec![],
    });
    h.app.selected = vec![true];
    h.app.folder_mode = cleanup::FolderMode::Whole;
    h.app.refresh(&h.ctx);
    assert!(h.app.scan_stale && h.app.selected.is_empty());
    assert_eq!(h.app.folder_mode, cleanup::FolderMode::KeepData);
    h.deliver(false, Err("Scan unavailable".into()));
    h.app.dialog = None;
    assert!(
        h.label("Results have changed. Scan again to review current locations.")
            .is_some()
    );
    assert!(h.label("Cleanup report").is_none());
}

#[cfg(not(feature = "preview"))]
#[test]
fn keep_estimate_through_restore_point_review() {
    let mut h = Harness::new();
    let p = h.app.catalog.apps[0].clone();
    h.app.deep.test_preview(&p);
    h.app.page = Page::Deep;
    h.click_label("Review uninstaller");
    assert!(h.app.baseline.is_some());
    h.click_label("Create restore point");
    assert!(h.app.page == Page::Windows && h.app.task.is_none() && !h.app.windows_busy());
    h.click_label("Cancel");
    h.click_label("Back to uninstall");
    assert!(matches!(&h.app.dialog,Some(Dialog::Uninstall(q)) if q==&p));
    assert!(
        h.app.baseline.is_some(),
        "Same review reopened but its estimate was lost"
    );
}
#[test]
fn old_deep_result() {
    let mut h = Harness::new();
    let p = h.app.catalog.apps[0].clone();
    h.app.deep.test_preview(&p);
    let report = Report {
        app: p,
        found: vec![],
        registry: vec![],
        warnings: vec![],
        blocked: None,
    };
    h.deliver(
        true,
        Ok(Done::Scanned(
            Box::new(report),
            Some((vec![], vec![])),
            None,
        )),
    );
    assert!(h.app.catalog.apps.is_empty());
    h.app.page = Page::Deep;
    h.frame(vec![]);
    assert!(
        h.app.deep.installed_preview().is_none(),
        "Removed app still has an installed preview"
    );
}
#[test]
fn rejected_from_history() {
    let mut h = Harness::new();
    h.app.page = Page::History;
    h.app.history_failed = false;
    h.app.extras.auxiliary = false;
    let p = h.app.catalog.apps[0].clone();
    h.app.before_launch(&p).unwrap();
    let launch = Job::Uninstall(p);
    let (tx, result) = mpsc::channel();
    h.app.task = Some(Task {
        kind: TaskKind::Other,
        label: launch.label(),
        result,
        writing: launch.writing(),
        wait: Some((Arc::new(AtomicBool::new(false)), Instant::now())),
        close_requested: false,
    });
    tx.send(Ok(Done::LaunchRejected("Registration changed".into())))
        .unwrap();
    h.app.receive(&h.ctx);
    assert!(h.app.flow.pending.is_empty());
    h.app.dialog = None;
    assert!(
        h.label("Could not read history. Refresh to try again.")
            .is_none(),
        "Launch rejection made History show a read failure"
    );
}

#[cfg(not(feature = "preview"))]
#[test]
#[ignore = "reads local disk usage and the Windows program list"]
fn dashboard_refresh_replaces_the_old_catalog() {
    let mut h = Harness::new();
    h.app.page = Page::Dashboard;
    h.app.catalog.apps[0].size_kb = 42;
    h.app.catalog.search = "fixture".into();
    h.app.catalog.filter();
    h.app.refresh(&h.ctx);
    let limit = Instant::now() + std::time::Duration::from_secs(30);
    while h.app.task.is_some() {
        h.app.receive(&h.ctx);
        assert!(Instant::now() < limit);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.app.dialog.is_none());
    assert!(
        !h.app.catalog.apps.iter().any(|p| p.id == "fixture"),
        "Disk usage still has the synthetic prior inventory"
    );
    assert_eq!(h.app.catalog.search, "fixture");
    assert!(
        h.app
            .catalog
            .rows
            .iter()
            .all(|&i| i < h.app.catalog.apps.len())
    );
}

#[test]
fn dashboard_read_failure_preserves_catalog_and_reports_the_failure() {
    let mut h = Harness::new();
    h.app.page = Page::Dashboard;
    h.app.recovery_result(
        &h.ctx,
        recovery_tools::Outcome::DashboardFailed("Test read failed".into()),
    );
    assert_eq!(h.app.catalog.apps[0].id, "fixture");
    assert_eq!(h.app.catalog.warnings, ["Test read failed"]);
    assert!(matches!(h.app.dialog, Some(Dialog::Error(_))));
}

struct Harness {
    ctx: Context,
    app: App,
    screen: Rect,
    native_scale: f32,
}

impl Harness {
    fn new() -> Self {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.task = None;
        app.set_apps(
            &ctx,
            vec![Program {
                name: "Fixture".into(),
                id: "fixture".into(),
                command: r#""C:\Fixture\uninstall.exe" /demo"#.into(),
                ..Default::default()
            }],
        );
        let mut h = Self {
            ctx,
            app,
            screen: Rect::from_min_size(Pos2::ZERO, vec2(1130., 752.)),
            native_scale: 1.,
        };
        for _ in 0..3 {
            h.frame(vec![]);
        }
        h
    }

    fn input(&self, events: Vec<Event>) -> RawInput {
        let mut input = RawInput {
            screen_rect: Some(self.screen),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(self.native_scale);
        input
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = self.input(events);
        let _ = self.ctx.run(input, |ctx| self.app.draw(ctx));
    }

    // Locate the rendered control rather than depending on font metrics.
    fn label(&mut self, text: &str) -> Option<Pos2> {
        self.frame(vec![]);
        self.frame(vec![]);
        let input = self.input(vec![]);
        let out = self.ctx.run(input, |ctx| self.app.draw(ctx));
        out.shapes.iter().find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text().trim() == text
            {
                Some(t.pos + t.galley.size() / 2.)
            } else {
                None
            }
        })
    }

    fn deliver(&mut self, writing: bool, outcome: Result<Done, String>) {
        let (tx, result) = mpsc::channel();
        self.app.task = Some(Task {
            kind: match (self.app.page, writing) {
                (Page::History, true) => TaskKind::ClearHistory,
                (Page::History, false) => TaskKind::History,
                (Page::Installed, false) => TaskKind::Refresh,
                _ => TaskKind::Other,
            },
            label: "Test operation",
            result,
            wait: None,
            writing,
            close_requested: false,
        });
        tx.send(outcome).unwrap();
        self.app.receive(&self.ctx);
    }

    fn click_label(&mut self, text: &str) {
        let p = self
            .label(text)
            .unwrap_or_else(|| panic!("Missing label {text}"));
        self.click(p.x, p.y);
    }

    fn click(&mut self, x: f32, y: f32) {
        let pos = pos2(x, y);
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![]);
    }

    fn key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }
}

#[test]
fn compact_high_dpi_dialogs_keep_warnings_and_cancel_reachable() {
    let mut h = Harness::new();
    let size = winit::dpi::PhysicalSize::new(1338, 620);
    h.native_scale = 1.75;
    let zoom = desktop::compact_zoom(size, f64::from(h.native_scale));
    h.ctx.options_mut(|opts| opts.zoom_factor = zoom);
    h.screen = Rect::from_min_size(
        Pos2::ZERO,
        vec2(size.width as f32, size.height as f32) / (zoom * h.native_scale),
    );
    let mut backup = cleanup::sample_backup();
    backup.original = format!("C:\\{}Settings", "Very long folder name\\".repeat(95)).into();
    h.app.dialog = Some(Dialog::Purge(backup.clone()));
    for text in [
        "Delete this quarantine copy?",
        "I understand this cannot be undone.",
        "Delete permanently",
        "Cancel",
    ] {
        assert!(
            h.screen.shrink(12.).contains(h.label(text).unwrap()),
            "{text}"
        );
    }
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    h.app.dialog = Some(Dialog::Restore(backup));
    assert!(
        h.screen
            .shrink(12.)
            .contains(h.label("Restore folder").unwrap())
    );
    h.key(egui::Key::Escape);
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}

#[test]
fn removing_a_registry_key_requires_a_fresh_confirmation() {
    let mut h = Harness::new();
    h.app.page = Page::Leftovers;
    h.app.target = "Alpine Studio".into();
    h.app.scan = Some(model::Report {
        app: Program {
            name: h.app.target.clone(),
            ..Default::default()
        },
        found: vec![],
        registry: vec![registry::example().item],
        warnings: vec![],
        blocked: None,
    });
    h.app.acknowledged = true;
    h.frame(vec![]);
    h.frame(vec![]);
    // Find the actual button label, including any wrapping due to system fonts.
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1130., 752.))),
        ..Default::default()
    };
    let out = h.ctx.run(input, |ctx| h.app.draw(ctx));
    let pos = out
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text().trim() == "Review key"
            {
                Some(t.pos + t.galley.size() / 2.)
            } else {
                None
            }
        })
        .expect("Review key action");
    h.click(pos.x, pos.y);
    assert!(matches!(h.app.dialog, Some(Dialog::RemoveKey(_))));
    assert!(!h.app.acknowledged);
    assert!(h.app.task.is_none());
    h.click(71., 413.);
    assert!(h.app.dialog.is_none());
    assert!(h.app.task.is_none());
}

#[test]
fn quarantine_delete_requires_separate_confirmation() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    h.app.recovery_items.folders = vec![cleanup::sample_backup()];
    h.app.recovery_items.registry = vec![registry::example()];
    h.app.acknowledged = true;
    h.frame(vec![]);
    h.frame(vec![]);
    h.click_label("Delete permanently");
    assert!(matches!(h.app.dialog, Some(Dialog::Purge(_))));
    assert!(!h.app.acknowledged);
    assert!(h.app.task.is_none());
    h.click(75., 425.);
    assert!(h.app.dialog.is_none());
    assert_eq!(h.app.recovery_items.folders.len(), 1);
    assert_eq!(h.app.recovery_items.registry.len(), 1);
    h.click_label("Restore key");
    assert!(matches!(h.app.dialog, Some(Dialog::RestoreKey(_))));
    assert!(h.app.task.is_none());
}

#[test]
fn read_only_scan_disables_both_cleanup_actions() {
    let mut h = Harness::new();
    // Show the folder recommendation, linked recordings and the key together.
    h.screen.max.y = 1050.;
    h.app.folder_mode = cleanup::FolderMode::Whole;
    h.app.page = Page::Leftovers;
    h.app.target = "Alpine Studio".into();
    h.app.scan = Some(Report {
        app: Program {
            name: h.app.target.clone(),
            ..Default::default()
        },
        found: vec![cleanup::sample_finding()],
        registry: vec![registry::example().item],
        warnings: vec![],
        blocked: Some("Inventory unavailable".into()),
    });
    h.app.selected = vec![true];
    h.click_label("Move to recovery (0)");
    assert_eq!(h.app.selected, [false]);
    assert!(h.app.dialog.is_none());
    h.click_label("Review key");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}

#[test]
fn partial_cleanup_keeps_the_target_and_remaining_review() {
    let mut h = Harness::new();
    let (tx, result) = mpsc::channel();
    h.app.task = Some(Task {
        result,
        kind: TaskKind::Other,
        label: "Cleanup",
        wait: None,
        writing: true,
        close_requested: false,
    });
    let target = Program {
        name: "Alpine Studio".into(),
        publisher: "Alpine".into(),
        ..Default::default()
    };
    let report = Report {
        app: target.clone(),
        found: vec![cleanup::sample_finding()],
        registry: vec![registry::example().item],
        warnings: vec!["File changed".into()],
        blocked: None,
    };
    h.app.selected = vec![true, true];
    tx.send(Ok(Done::Scanned(
        Box::new(report),
        Some((vec![], vec![])),
        Some("One moved".into()),
    )))
    .unwrap();
    h.app.receive(&h.ctx);
    assert!(h.app.page == Page::Leftovers);
    assert_eq!(h.app.selected, [false]);
    assert_eq!(h.app.scan.as_ref().unwrap().app, target);
    assert!(h.label("File changed").is_some());
    assert!(h.label("View Recovery").is_some());
    assert!(h.label("Review key").is_some());
}

#[test]
fn recovery_offers_inspection_when_no_valid_slots_remain() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    h.app.recovery_items = model::Recovery {
        warnings: vec!["Unreadable folder".into()],
        folder_warning: true,
        ..Default::default()
    };
    assert!(h.label("Some backups need attention").is_some());
    assert_eq!(
        h.label("Open storage").is_some(),
        !cfg!(feature = "preview")
    );
    assert!(h.label("Delete permanently").is_none());
    assert!(h.label("Restore folder").is_none());
}

#[test]
fn recovery_filters_and_orders_folders_by_size() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let mut bigger = cleanup::sample_backup();
    bigger.app = "Larger fixture".into();
    bigger.bytes *= 2;
    h.app.recovery_items.folders = vec![cleanup::sample_backup(), bigger];
    h.click_label("Newest first");
    assert!(h.app.largest_first);
    assert!(h.label("Larger fixture").unwrap().y < h.label("Alpine Studio").unwrap().y);
    h.app.recovery_query = "LaRgEr".into();
    assert!(h.label("Alpine Studio").is_none());
    assert!(h.label("Larger fixture").is_some());
}

#[test]
fn history_report_filters_and_resets_permission_after_preview() {
    let mut h = Harness::new();
    h.app.page = Page::History;
    h.app.history = ["Unshared Editor", "Other Tool"]
        .map(|name| history::Event {
            app: name.into(),
            time: 1,
            action: "Restore folder".into(),
            success: true,
            detail: "Private location".into(),
        })
        .to_vec();
    h.app.history_query = "editor".into();
    h.click_label("Cleanup report");
    let Some(Dialog::Summary(report)) = h.app.dialog.take() else {
        panic!("no preview")
    };
    assert!(
        report.text.contains("1 of 2")
            && !report.text.contains("Unshared")
            && !report.text.contains("Private location")
    );
    h.click_label("Include all history");
    h.click_label("Include names, paths and details");
    h.click_label("Cleanup report");
    let Some(Dialog::Summary(report)) = h.app.dialog.take() else {
        panic!("no full preview")
    };
    assert!(
        report.text.contains("2 of 2")
            && report.text.contains("Other Tool")
            && report.text.contains("Private location")
    );
    assert!(!h.app.history_private && !h.app.history_all);
}

#[test]
fn clear_history_cancel_preserves_logs_and_backups() {
    let mut h = Harness::new();
    h.app.page = Page::History;
    h.app.history = vec![history::Event {
        app: "Example".into(),
        action: "Move to recovery".into(),
        time: 1,
        detail: "Sample".into(),
        success: true,
    }];
    h.app.recovery_items.folders = vec![cleanup::sample_backup()];
    h.app.history_query = "mismatch".into();
    assert!(h.label("No actions match this search.").is_some());
    h.app.history_query = "SaMpLe".into();
    assert!(h.label("Example").is_some());
    h.click_label("Clear history");
    assert!(matches!(h.app.dialog, Some(Dialog::ClearHistory)));
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    assert_eq!(h.app.history.len(), 1);
    assert_eq!(h.app.recovery_items.folders.len(), 1);
}

#[test]
fn uninstaller_timeout_can_be_extended_or_stopped() {
    let mut h = Harness::new();
    let (_tx, result) = mpsc::channel();
    let flag = Arc::new(AtomicBool::new(false));
    let start = Instant::now() - std::time::Duration::from_secs(125);
    h.app.task = Some(Task {
        kind: TaskKind::Other,
        label: "Waiting",
        result,
        wait: Some((flag.clone(), start)),
        writing: false,
        close_requested: false,
    });
    h.click_label("Keep waiting");
    assert!(!flag.load(std::sync::atomic::Ordering::Relaxed));
    assert!(h.label("Keep waiting").is_none());
    h.click_label("Stop waiting");
    assert!(h.app.flow.cancelled);
    assert!(flag.load(std::sync::atomic::Ordering::Relaxed));
}

#[test]
fn queue_requires_review_and_supports_cancel_without_launch() {
    let mut h = Harness::new();
    h.click_label("Batch uninstall");
    assert!(h.app.flow.selecting);
    h.click_label("Select");
    assert_eq!(h.app.flow.selected.len(), 1);
    h.click_label("Review queue");
    assert!(matches!(h.app.dialog, Some(Dialog::Batch)));
    assert!(h.app.task.is_none());
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none());
    assert!(h.app.task.is_none());
    h.click_label("Exit batch");
    assert!(h.app.flow.selected.is_empty());
}

#[test]
fn protected_rows_cannot_launch_or_join_batch() {
    let mut h = Harness::new();
    h.app.prefs.locked.insert("fixture".into());
    h.click_label("Protected");
    assert!(matches!(h.app.dialog, Some(Dialog::Details(_))));
    assert!(h.label("Unlock app").is_some());
    assert!(h.label("Run uninstaller").is_none());
    h.key(egui::Key::Escape);
    let p = h.app.catalog.apps[0].clone();
    assert!(h.app.before_launch(&p).is_err());
    assert!(h.app.flow.pending.is_empty());
    assert!(h.app.task.is_none());
}

#[test]
fn error_report_excludes_untrusted_text_and_app_identity() {
    let mut h = Harness::new();
    h.app.dialog = Some(Dialog::Error(
        "private error from Fixture (os error 32)".into(),
    ));
    h.click_label("Preview bug report");
    let Some(Dialog::Diagnostic(body)) = h.app.dialog else {
        panic!("Expected preview")
    };
    assert!(body.contains("code: 32"));
    assert!(!body.contains("Fixture") && !body.contains("private"));
}

#[test]
fn compact_windows_fit_settings_and_about_navigation() {
    let mut h = Harness::new();
    h.screen = Rect::from_min_size(Pos2::ZERO, vec2(770., 440.));
    for label in ["Settings", "About", "Batch uninstall", "Refresh"] {
        let pos = h.label(label).unwrap();
        assert!(h.screen.contains(pos), "{label} {pos:?}");
    }
    h.click_label("Settings");
    assert!(h.app.page == Page::Settings);
    assert!(!h.app.prefs.updates);
    assert!(h.app.task.is_none());
}

#[test]
fn uninstall_click_only_opens_a_confirmation() {
    let mut h = Harness::new();
    h.click_label("Uninstall");
    assert!(matches!(h.app.dialog, Some(Dialog::Uninstall(_))));
    assert!(h.app.task.is_none());
    h.click(90., 420.);
    assert!(h.app.dialog.is_none());
    assert!(h.app.task.is_none());
}

#[test]
fn app_details_and_scan_navigation_work() {
    let mut h = Harness::new();
    h.click_label("Fixture");
    assert!(matches!(h.app.dialog, Some(Dialog::Details(_))));
    h.click(90., 420.);
    h.click_label("Leftover scan");
    assert!(h.app.page == Page::Leftovers);
    assert!(h.app.task.is_none());
}

#[test]
#[cfg(not(feature = "preview"))]
fn leftover_search_submits_with_enter_or_scan_button() {
    for keyboard in [true, false] {
        let mut h = Harness::new();
        h.app.page = Page::Leftovers;
        h.frame(vec![]);
        h.click(342., 133.);
        h.frame(vec![Event::Text("Unlatch UI Test Fixture".into())]);
        assert_eq!(h.app.target, "Unlatch UI Test Fixture");
        assert!(h.app.task.is_none());
        if keyboard {
            h.key(egui::Key::Enter);
        } else {
            h.click_label("Scan");
        }
        assert_eq!(
            h.app.task.unwrap().label,
            Job::Scan(Program::default()).label()
        );
    }
}

#[test]
fn enter_on_a_scan_result_does_not_start_another_scan() {
    let mut h = Harness::new();
    h.app.folder_mode = cleanup::FolderMode::Whole;
    h.app.page = Page::Leftovers;
    h.app.target = "Alpine Studio".into();
    h.app.scan = Some(Report {
        app: Program {
            name: h.app.target.clone(),
            ..Default::default()
        },
        found: vec![cleanup::sample_finding()],
        registry: vec![],
        warnings: vec![],
        blocked: None,
    });
    h.app.selected = vec![false];
    h.frame(vec![]);
    h.click(342., 133.);
    h.key(egui::Key::Tab); // Scan again
    h.key(egui::Key::Tab); // Deep scan
    h.key(egui::Key::Tab); // Cleanup report
    h.key(egui::Key::Tab); // Open Recovery
    h.key(egui::Key::Tab); // Report a bug
    h.key(egui::Key::Tab); // Installation evidence
    h.key(egui::Key::Tab); // Keep my data
    h.key(egui::Key::Tab); // First folder
    h.key(egui::Key::Enter);
    assert_eq!(h.app.selected, [true]);
    assert!(h.app.task.is_none() && h.app.dialog.is_none());
}

#[test]
fn failed_clear_preserves_readable_history_and_filter() {
    let mut h = Harness::new();
    h.app.page = Page::History;
    h.app.history = vec![history::Event {
        app: "Example Editor".into(),
        action: "Restore folder".into(),
        time: 1,
        success: true,
        detail: "Sample data".into(),
    }];
    h.app.history_query = "editor".into();
    h.deliver(true, Err("Access denied".into()));
    assert!(!h.app.history_failed);
    assert_eq!(h.app.history.len(), 1);
    assert_eq!(h.app.history_query, "editor");
    assert!(matches!(&h.app.dialog, Some(Dialog::Error(msg))
        if msg.contains("Could not clear history") && msg.contains("Access denied")));
    h.app.dialog = None;
    assert!(h.label("Example Editor").is_some());
    assert!(
        h.label("Could not read history. Refresh to try again.")
            .is_none()
    );
    h.deliver(true, Ok(Done::History(vec![], None)));
    assert!(h.app.history.is_empty());
}

#[test]
fn failed_clear_does_not_hide_an_existing_history_read_error() {
    let mut h = Harness::new();
    h.app.page = Page::History;
    h.deliver(false, Err("Unreadable log".into()));
    assert!(h.app.history_failed);
    h.deliver(true, Err("Access denied".into()));
    assert!(h.app.history_failed);
    h.deliver(false, Ok(Done::History(vec![], None)));
    assert!(!h.app.history_failed);
}

#[test]
fn incomplete_inventory_explains_skips_and_clears_after_successful_refresh() {
    let mut h = Harness::new();
    let app = h.app.catalog.apps[0].clone();
    h.deliver(
        false,
        Ok(Done::List((vec![], vec!["Unreadable entry".into()]))),
    );
    assert!(h.label("No desktop apps found").is_none());
    assert!(h.label("Retry").is_some());
    h.click_label("Show details");
    assert!(h.label("Unreadable entry").is_some());
    h.click_label("Close");
    h.deliver(false, Ok(Done::List((vec![app], vec![]))));
    assert!(h.label("Show details").is_none());
    assert_eq!(h.app.catalog.rows.len(), 1);
    h.deliver(false, Err("Could not read registrations".into()));
    assert_eq!(h.app.catalog.rows.len(), 1);
    assert!(h.label("Some app details could not be read.").is_some());
}

#[test]
fn registry_warning_alone_offers_the_correct_storage_folder() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    h.app.recovery_items = model::Recovery {
        registry_warning: true,
        warnings: vec!["Cannot verify example.ulreg".into()],
        ..Default::default()
    };
    assert!(h.label("Cannot verify example.ulreg").is_some());
    assert!(h.label("Open storage").is_none());
    assert_eq!(
        h.label("Open registry backups").is_some(),
        !cfg!(feature = "preview")
    );
}

#[test]
fn typing_filters_live_and_clear_restores_the_list() {
    let mut h = Harness::new();
    h.click(342., 133.);
    h.frame(vec![Event::Text("nothing".into())]);
    assert!(h.app.catalog.rows.is_empty());
    h.click(794., 133.);
    assert_eq!(h.app.catalog.rows, [0]);
}
#[test]
fn alternate_layouts_keep_details_and_confirmation_separate() {
    let mut h = Harness::new();
    for view in [navigator::View::Grid, navigator::View::Compact] {
        h.app.nav.view = view;
        h.click_label("Fixture");
        assert!(matches!(h.app.dialog, Some(Dialog::Details(_))));
        assert!(h.app.task.is_none());
        h.app.dialog = None;
    }
}
#[test]
fn command_palette_and_simulation_do_not_start_removal() {
    let mut h = Harness::new();
    h.app.nav.start();
    h.frame(vec![]);
    h.frame(vec![Event::Text("deep".into())]);
    h.key(egui::Key::Enter);
    assert_eq!(h.app.page as u8, Page::Deep as u8);
    assert!(!h.app.deep.is_busy());
    h.app.page = Page::Installed;
    h.click_label("Fixture");
    h.click_label("Simulate cleanup");
    assert!(h.app.page == Page::Deep && h.app.task.is_none() && !h.app.deep.is_busy());
}

#[test]
fn quiet_msi_needs_fresh_consent_in_each_batch_review() {
    let mut h = Harness::new();
    h.click_label("Batch uninstall");
    h.click_label("Select");
    h.click_label("Review queue");
    h.click_label("Quiet MSI removal without restart");
    assert!(h.app.flow.quiet);
    h.click_label("Cancel");
    h.click_label("Exit batch");
    h.click_label("Batch uninstall");
    h.click_label("Select");
    h.click_label("Review queue");
    assert!(!h.app.flow.quiet);
    assert!(h.app.task.is_none());
}

#[test]
fn clean_resumed_scans_and_final_cleanup_rescans_resolve_only_their_checkpoint() {
    for writing in [false, true] {
        let mut h = Harness::new();
        let mut other = h.app.catalog.apps[0].clone();
        other.id = "second".into();
        h.app.before_launch(&other).unwrap();
        h.app.before_launch(&h.app.catalog.apps[0].clone()).unwrap();
        let target = h.app.flow.pending[0].target();
        let report = Report {
            app: target,
            found: vec![],
            registry: vec![],
            warnings: vec![],
            blocked: None,
        };
        h.deliver(
            writing,
            Ok(Done::Scanned(
                Box::new(report),
                Some((vec![], vec![])),
                None,
            )),
        );
        assert_eq!(h.app.flow.pending.len(), 1);
        assert!(h.app.flow.pending[0].matches(&other));
    }
}

#[test]
fn failed_restore_keeps_the_job_and_code_during_refresh() {
    let mut h = Harness::new();
    h.app.page = Page::Recovery;
    let (tx, result) = mpsc::channel();
    h.app.task = Some(Task {
        kind: TaskKind::Other,
        label: Job::Restore(cleanup::sample_backup()).label(),
        result,
        wait: None,
        writing: true,
        close_requested: false,
    });
    tx.send(Err("fixture (os error 32)".into())).unwrap();
    h.app.receive(&h.ctx);
    let Some(Dialog::Error(message)) = h.app.dialog.take() else {
        panic!("No error")
    };
    h.app.diagnostics(Some(&message));
    let Some(Dialog::Diagnostic(body)) = h.app.dialog else {
        panic!("No diagnosis")
    };
    assert!(
        body.contains("Restoring the original folder")
            && body.contains("code: 32")
            && !body.contains("fixture")
    );
}
#[test]
fn report_dialog_and_exclusions_do_not_start_a_move() {
    let mut h = Harness::new();
    h.app.page = Page::Leftovers;
    let example = cleanup::sample_finding();
    h.app
        .prefs
        .protect_path(example.path.to_str().unwrap())
        .unwrap();
    h.app.scan = Some(Report {
        app: h.app.catalog.apps[0].clone(),
        found: vec![example],
        registry: vec![],
        warnings: vec![],
        blocked: None,
    });
    h.app.selected = vec![true];
    assert!(h.label("Protected by your settings").is_some());
    assert_eq!(h.app.selected, [false]);
    h.click_label("Report a bug");
    assert!(matches!(h.app.dialog, Some(Dialog::Diagnostic(_))));
    assert!(h.label("Copy and open GitHub").is_some());
    assert!(h.app.task.is_none());
}

#[test]
fn guided_preview_requires_a_fresh_explicit_uninstall_decision() {
    let mut h = Harness::new();
    let program = h.app.catalog.apps[0].clone();
    h.app.deep.test_preview(&program);
    h.app.page = Page::Deep;
    h.app.prefs.locked.insert(program.id.to_lowercase());
    h.click_label("Review uninstaller");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    h.app.prefs.locked.clear();
    h.click_label("Review uninstaller");
    assert!(matches!(h.app.dialog.as_ref(),Some(Dialog::Uninstall(p)) if *p==program));
    assert!(h.app.baseline.is_some() && h.app.task.is_none());
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none() && h.app.flow.pending.is_empty());
    assert!(h.app.baseline.is_none());
}
