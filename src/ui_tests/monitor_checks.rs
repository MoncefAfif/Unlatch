use super::*;

#[test]
fn comparison_survives_navigation_and_failed_refresh() {
    let mut h = Harness::new();
    h.app.page = Page::Monitor;
    let result = |after| extras::Outcome::Snapshot(Some(monitor::fixture(1, after)));
    h.app.extra_result(result(false));
    assert!(h.label("Export CSV").is_none());
    h.app.extra_result(result(true));
    assert!(h.label("Export CSV").is_some());
    h.app.extra_result(result(false));
    assert!(h.label("Export JSON").is_some());
    h.deliver(false, Err("Comparison failed.".into()));
    assert!(matches!(h.app.dialog, Some(Dialog::Error(_))));
    h.app.dialog = None;
    assert!(h.label("Export JSON").is_some());
    h.app.extra_result(extras::Outcome::Snapshot(None));
    assert!(h.label("Export CSV").is_none());
}

#[test]
fn comparison_export_requires_preview_and_resets_names_on_cancel() {
    let mut h = Harness::new();
    h.app.page = Page::Monitor;
    h.app
        .extra_result(extras::Outcome::Snapshot(Some(monitor::fixture(1, true))));
    let wait = |h: &mut Harness, names| {
        let start = Instant::now();
        while h.app.task.is_some() && start.elapsed() < std::time::Duration::from_secs(5) {
            h.app.receive(&h.ctx);
            std::thread::yield_now();
        }
        // Let the modal finish measuring the scrollable preview and its
        // scrollbars before targeting controls in the recentered dialog.
        for _ in 0..16 {
            h.frame(vec![]);
        }
        match &h.app.dialog {
            Some(Dialog::ExportComparison(preview)) => assert_eq!(preview.names, names),
            Some(Dialog::Error(message)) => panic!("Preview failed: {message}"),
            _ => panic!("Expected preview with names={names}"),
        }
    };
    h.click_label("Export JSON");
    wait(&mut h, false);
    h.click_label("Include names and versions");
    wait(&mut h, true);
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    h.click_label("Export CSV");
    wait(&mut h, false);
    h.key(egui::Key::Escape);
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
}
