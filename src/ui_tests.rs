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
        installed: false,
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
    h.click(445., 270.);
    assert!(matches!(h.app.dialog, Some(Dialog::Purge(_))));
    assert!(!h.app.acknowledged);
    assert!(h.app.task.is_none());
    h.click(75., 425.);
    assert!(h.app.dialog.is_none());
    assert_eq!(h.app.recovery_items.folders.len(), 1);
    assert_eq!(h.app.recovery_items.registry.len(), 1);
    h.click(966., 433.);
    assert!(matches!(h.app.dialog, Some(Dialog::RestoreKey(_))));
    assert!(h.app.task.is_none());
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
fn typing_filters_live_and_clear_restores_the_list() {
    let mut h = Harness::new();
    h.click(342., 133.);
    h.frame(vec![Event::Text("nothing".into())]);
    assert!(h.app.catalog.rows.is_empty());
    h.click(794., 133.);
    assert_eq!(h.app.catalog.rows, [0]);
}
