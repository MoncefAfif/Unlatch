//! Drive egui with synthetic pointer events, without a desktop or a real
//! uninstaller. The fixture cannot pass the launcher's registration check.
use super::*;
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

struct Harness {
    ctx: Context,
    app: App,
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
        let mut h = Self { ctx, app };
        for _ in 0..3 {
            h.frame(vec![]);
        }
        h
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1130., 752.))),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| self.app.draw(ctx));
    }

    // Locate the rendered control rather than depending on font metrics.
    fn label(&mut self, text: &str) -> Option<Pos2> {
        self.frame(vec![]);
        self.frame(vec![]);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1130., 752.))),
            ..Default::default()
        };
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
    h.click_label("Move to recovery (1)");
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
        Some(vec![]),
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
    assert!(flag.load(std::sync::atomic::Ordering::Relaxed));
}

#[test]
fn uninstall_click_only_opens_a_confirmation() {
    let mut h = Harness::new();
    h.click(1026., 240.);
    assert!(matches!(h.app.dialog, Some(Dialog::Uninstall(_))));
    assert!(h.app.task.is_none());
    h.click(90., 420.);
    assert!(h.app.dialog.is_none());
    assert!(h.app.task.is_none());
}

#[test]
fn app_details_and_scan_navigation_work() {
    let mut h = Harness::new();
    h.click(338., 235.);
    assert!(matches!(h.app.dialog, Some(Dialog::Details(_))));
    h.click(90., 420.);
    h.click(83., 204.);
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
    h.key(egui::Key::Tab); // First folder
    h.key(egui::Key::Enter);
    assert_eq!(h.app.selected, [true]);
    assert!(h.app.task.is_none() && h.app.dialog.is_none());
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
