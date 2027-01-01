use super::*;

#[test]
fn timeline_search_and_filter_are_kept_when_toggling_preview_privacy() {
    let mut h = Harness::new();
    h.app.page = Page::Monitor;
    h.screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 1050.));
    h.app.live.sample_timeline();
    h.frame(vec![]);
    for pressed in [true, false] {
        h.frame(vec![Event::Key {
            key: egui::Key::F,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }]);
    }
    h.frame(vec![Event::Text("editor".into())]);
    assert!(h.label("Events  ·  1 / 3").is_some());
    h.click_label("After gap");
    assert!(h.label("No matching events").is_some());
    h.click_label("Changes only");
    assert!(h.label("+0002s    Added   Private Editor").is_some());
    assert!(
        h.label("+0003s    After gap · Removed   Other Tool")
            .is_none()
    );
    h.click_label("Timeline JSON");
    assert!(matches!(&h.app.dialog,Some(Dialog::ExportComparison(p)) if p.timeline && !p.names));
    for _ in 0..14 {
        h.frame(vec![]);
    }
    h.click_label("Include event details and paths");
    assert!(matches!(&h.app.dialog,Some(Dialog::ExportComparison(p)) if p.timeline && p.names));
    h.key(egui::Key::Escape);
    assert!(h.label("Events  ·  1 / 3").is_some());
    h.click_label("Timeline CSV");
    assert!(matches!(&h.app.dialog,Some(Dialog::ExportComparison(p)) if p.timeline && !p.names));
}

#[test]
fn named_session_reload_and_clear_use_the_reviewed_selection() {
    let mut h = Harness::new();
    h.app.page = Page::Monitor;
    let mut snapshot = monitor::fixture(7, true);
    snapshot.selected.name = "Editor before update".into();
    snapshot.choices = vec![snapshot.selected.name.clone(), "Another app".into()];
    let selected = snapshot.selected.clone();
    h.app
        .extra_result(extras::Outcome::Snapshot(Some(snapshot)));
    assert!(
        matches!(h.app.extras.monitor_refresh(),extras::Action::SnapshotLoad(Some(name)) if name == selected.name)
    );
    h.click_label("Clear snapshot");
    assert!(matches!(&h.app.dialog, Some(Dialog::ClearSnapshot(saved)) if saved == &selected));
    h.key(egui::Key::Escape);
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    assert!(h.label("Export JSON").is_some());
}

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
fn comparison_filter_shows_only_matching_rows_and_keeps_incomplete_sources_visible() {
    let mut h = Harness::new();
    h.screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 1330.));
    h.app.page = Page::Monitor;
    h.app
        .extra_result(extras::Outcome::Snapshot(Some(monitor::fixture(1, true))));
    h.click_label("Removed (1)");
    assert!(h.label("Private folder").is_some());
    assert!(h.label("Changed   ·   1").is_none());
    assert!(h.label("Added   ·   1").is_none());
    assert!(h.label("No matching changes").is_some());
    assert!(h.label("Incomplete").is_some());
    h.click_label("All changes (3)");
    assert!(h.label("Changed   ·   1").is_some());
    assert!(h.label("Added   ·   1").is_some());
    assert!(h.label("No matching changes").is_none());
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
