use super::*;

#[test]
fn filter_shortcuts_keep_scope_and_quoted_phrases_in_each_layout() {
    for view in [
        navigator::View::List,
        navigator::View::Compact,
        navigator::View::Grid,
    ] {
        let mut h = Harness::new();
        let mut small = h.app.catalog.apps[0].clone();
        small.name = "Demo Tool".into();
        small.per_user = true;
        let large = Program {
            id: "large".into(),
            size_kb: 1024 * 1024,
            ..small.clone()
        };
        let system = Program {
            id: "machine".into(),
            per_user: false,
            ..large.clone()
        };
        h.app.set_apps(&h.ctx, vec![small, large, system]);
        h.app.nav.view = view;
        h.app.catalog.scope = model::Scope::Personal;
        h.app.catalog.search = r#"name:"Demo Tool""#.into();
        h.app.catalog.filter();
        h.click_label("Filters");
        h.click_label("1 GB or larger");
        assert_eq!(h.app.catalog.rows, [1]);
        h.click_label("Filters");
        h.click_label("Unknown size");
        assert_eq!(h.app.catalog.rows, [0]);
        h.click_label("Filters");
        h.click_label("Unknown size");
        assert_eq!(h.app.catalog.search, r#"name:"Demo Tool""#);
        assert_eq!(h.app.catalog.rows, [0, 1]);
        assert!(h.app.dialog.is_none() && h.app.task.is_none());
    }
}

#[test]
fn details_sidebar_supports_favorites_history_and_keyboard_filtering() {
    let mut h = Harness::new();
    h.app.dialog = Some(Dialog::Details(h.app.catalog.apps[0].clone()));
    h.click_label("Favorite");
    h.click_label("Uninstall and cleanup history");
    assert!(h.label("No recorded actions for this name.").is_some());
    h.key(egui::Key::Escape);
    assert!(h.app.dialog.is_none());
    let toggle = || Event::Key {
        key: egui::Key::F,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL | Modifiers::SHIFT,
    };
    h.frame(vec![toggle()]);
    assert_eq!(h.app.catalog.group.as_deref(), Some(""));
    assert_eq!(h.app.catalog.rows, [0]);
    h.click_label("All groups");
    assert!(h.app.catalog.group.is_none());
    assert_eq!(h.app.catalog.rows.len(), h.app.catalog.apps.len());
}

#[test]
fn size_shortcuts_replace_custom_ranges_without_overwriting_quoted_filters() {
    let filter = crate::ui::filter_query;
    assert_eq!(
        filter(
            r#""size:4GB" size:<250MB SIZE:>=20KB scope:user"#,
            "size:unknown"
        ),
        (false, r#""size:4GB" scope:user size:unknown"#.into())
    );
    assert_eq!(
        filter("missing:size", "size:unknown"),
        (true, String::new())
    );
    assert_eq!(filter("size:<=5MB abc", "size:>=1GB").1, "abc size:>=1GB");
    let named = Program {
        name: "size:4GB".into(),
        ..Default::default()
    };
    assert!(
        crate::model::AppSearch::new(r#""size:4GB""#)
            .rank(&named)
            .is_some()
    );
}

#[test]
fn palette_empty_quotes_do_not_open_the_first_app() {
    let mut h = Harness::new();
    h.app.nav.start();
    h.frame(vec![]);
    h.frame(vec![]);
    h.frame(vec![Event::Text("\"\"".into())]);
    h.key(egui::Key::Enter);
    assert!(h.app.nav.open && h.app.dialog.is_none() && h.app.task.is_none());
    assert!(
        h.label("No matches. Try an app, publisher or page.")
            .is_some()
    );
}

#[test]
fn palette_enter_follows_tab_focus_instead_of_the_older_highlight() {
    let mut h = Harness::new();
    h.app.nav.start();
    h.frame(vec![]);
    h.frame(vec![]);
    h.key(egui::Key::Tab);
    h.key(egui::Key::Tab);
    h.key(egui::Key::Enter);
    assert!(h.app.page == Page::Leftovers && !h.app.nav.open);
}

#[test]
fn leftover_scan_never_guesses_between_two_registrations_with_the_same_name() {
    let mut h = Harness::new();
    let mut first = h.app.catalog.apps[0].clone();
    first.name = "Éditeur".into();
    let mut other = first.clone();
    other.id = "second".into();
    other.publisher = "Other publisher".into();
    h.app.set_apps(&h.ctx, vec![first.clone(), other.clone()]);
    h.app.scan = None;
    h.app.target = " édITEUR ".into();
    h.app.page = Page::Leftovers;
    h.app.refresh(&h.ctx);
    assert!(
        matches!(&h.app.dialog, Some(Dialog::ChooseScan(matches)) if matches == &[first.clone(),other.clone()])
    );
    assert!(h.app.task.is_none());
    h.click_label("Cancel");
    assert!(h.app.dialog.is_none() && h.app.task.is_none());
    h.app.scan = Some(Report::paused(other.clone(), "Review".into()));
    assert_eq!(h.app.scan_target(), Some(other));
    h.app.scan = None;
    h.app.set_apps(&h.ctx, vec![first.clone()]);
    assert_eq!(h.app.scan_target(), Some(first));
    h.app.target = "Removed editor".into();
    assert!(h.app.scan_target().unwrap().id.is_empty());
}

#[test]
fn history_filter_scopes_reports_and_clear_confirms_hidden_rows() {
    let mut h = Harness::new();
    h.app.page = Page::History;
    h.app.history = [true, false]
        .map(|success| history::Event {
            app: "Éditeur Alpha".into(),
            action: "Restore folder".into(),
            detail: r"C:\Demo\My files".into(),
            time: 42,
            success,
        })
        .to_vec();
    h.app.history_query = r#""c:/demo/my files""#.into();
    h.click_label("Include all history");
    h.click_label("Include names, paths and details");
    h.click_label("Failed (1)");
    assert_eq!(h.app.history_status, Some(false));
    assert!(!h.app.history_private && !h.app.history_all);
    h.click_label("Cleanup report");
    let Some(Dialog::Summary(summary)) = h.app.dialog.take() else {
        panic!("Missing summary");
    };
    assert!(summary.text.contains("Failed actions · 1 of 2"));
    assert!(summary.text.contains("0 completed · 1 failed"));
    assert!(!summary.text.contains("Éditeur") && !summary.text.contains("Demo"));
    h.click_label("Include all history");
    h.click_label("Cleanup report");
    let Some(Dialog::Summary(summary)) = h.app.dialog.take() else {
        panic!("Missing summary");
    };
    assert!(summary.text.contains("All retained actions · 2 of 2"));
    assert_eq!(h.app.history_status, Some(false));
    h.click_label("Clear history");
    assert!(
        h.label("This clears every action, including hidden results.")
            .is_some()
    );
    h.click_label("Cancel");
    assert_eq!(h.app.history.len(), 2);
    h.deliver(true, Ok(Done::History(vec![], None)));
    assert!(h.app.history_status.is_none() && h.app.history_query.is_empty());
}

#[test]
fn refresh_drops_changed_and_missing_selections_without_replacing_commands() {
    let mut h = Harness::new();
    let original = h.app.catalog.apps[0].clone();
    let mut changed = original.clone();
    changed.command.push_str(" /different");
    let mut missing = original.clone();
    missing.id = "missing".into();
    let mut kept = original.clone();
    kept.id = "unchanged".into();
    h.app.flow.selecting = true;
    h.app.flow.quiet = true;
    h.app.flow.selected = vec![original, kept.clone(), missing];
    h.deliver(false, Ok(Done::List((vec![kept.clone(), changed], vec![]))));
    assert_eq!(h.app.flow.selected, [kept]);
    assert!(!h.app.flow.quiet);
    assert!(h.app.flow.summary.is_some());
    h.app.flow.running = true;
    h.app.set_apps(&h.ctx, vec![]);
    assert_eq!(h.app.flow.selected.len(), 1);
}

#[test]
fn palette_ranks_before_limiting_and_can_open_the_full_filtered_list() {
    let mut h = Harness::new();
    let apps = (0..31)
        .map(|i| Program {
            id: i.to_string(),
            name: if i == 30 {
                "Studio".into()
            } else {
                format!("Studio extension {i}")
            },
            size_kb: 1024 * 1024,
            ..Default::default()
        })
        .collect();
    h.app.set_apps(&h.ctx, apps);
    h.app.catalog.scope = model::Scope::Personal;
    h.app.catalog.filter();
    for key in [egui::Key::Enter, egui::Key::ArrowUp] {
        h.app.nav.start();
        h.frame(vec![]);
        h.frame(vec![]);
        h.frame(vec![Event::Text("name:studio size:>=1GB".into())]);
        h.key(key);
        if key == egui::Key::Enter {
            assert!(matches!(&h.app.dialog, Some(Dialog::Details(p)) if p.id == "30"));
            h.app.dialog = None;
        } else {
            h.key(egui::Key::Enter);
            assert_eq!(h.app.catalog.rows.len(), 31);
            assert_eq!(h.app.catalog.total_kb, 31 * 1024 * 1024);
            assert!(h.app.catalog.scope == model::Scope::All && !h.app.nav.open);
        }
    }
    assert!(h.app.task.is_none());
}

#[test]
fn disk_search_keeps_per_tab_filters_and_can_find_missing_sizes() {
    let mut h = Harness::new();
    h.app.page = Page::Dashboard;
    let apps = h.app.catalog.apps.clone();
    h.deliver(
        false,
        Ok(Done::RecoveryTool(recovery_tools::Outcome::Dashboard(
            Box::new(recovery_tools::Disk::sample()),
            apps,
            vec![],
        ))),
    );
    h.app.catalog.scope = model::Scope::Personal;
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
    h.frame(vec![Event::Text("size:unknown".into())]);
    assert_eq!(h.app.nav.storage_queries[0], "size:unknown");
    h.click_label("Recovery by app");
    assert_eq!(h.app.nav.storage_view, 1);
    assert_eq!(h.app.nav.storage_queries[1], "");
    h.app.nav.storage_view = 0;
    h.click_label("Show all matching apps");
    assert!(h.app.page == Page::Installed);
    assert_eq!(h.app.catalog.search, "size:unknown");
    assert_eq!(h.app.catalog.rows, [0]);
}

#[test]
fn grid_can_sort_both_directions_without_leaving_grid() {
    let mut h = Harness::new();
    let mut small = h.app.catalog.apps[0].clone();
    small.size_kb = 100;
    let mut large = small.clone();
    large.id = "other".into();
    large.name = "Other".into();
    large.size_kb = 500;
    h.app.set_apps(&h.ctx, vec![small, large]);
    h.app.nav.view = navigator::View::Grid;
    h.click_label("Size");
    assert_eq!(h.app.catalog.rows, [1, 0]);
    h.click_label("Size ↓");
    assert_eq!(h.app.catalog.rows, [0, 1]);
    assert!(h.app.nav.view == navigator::View::Grid);
}

#[test]
fn palette_arrows_move_selection_and_filter_changes_reset_it() {
    let mut h = Harness::new();
    h.app.nav.start();
    h.frame(vec![]);
    h.key(egui::Key::ArrowDown);
    h.key(egui::Key::Enter);
    assert!(h.app.page == Page::Leftovers);
    h.app.catalog.apps[0].publisher = "AcmeWorks".into();
    h.app.nav.start();
    h.frame(vec![]);
    h.key(egui::Key::ArrowUp);
    h.frame(vec![Event::Text("AcmeWorks".into())]);
    h.key(egui::Key::Enter);
    assert!(matches!(&h.app.dialog,Some(Dialog::Details(p)) if p.id=="fixture"));
}

#[test]
fn empty_grid_and_list_can_reset_scope_and_search() {
    for layout in [crate::navigator::View::Grid, crate::navigator::View::List] {
        let mut h = Harness::new();
        h.app.nav.view = layout;
        h.app.catalog.scope = crate::model::Scope::Personal;
        h.app.catalog.search = "NotPresent".into();
        h.app.catalog.filter();
        h.click_label("Clear search and filters");
        assert_eq!(h.app.catalog.rows.len(), 1);
        assert!(h.app.catalog.search.is_empty());
        assert!(h.app.catalog.scope == crate::model::Scope::All);
    }
}

#[test]
fn command_search_understands_arabic_and_english_in_the_arabic_ui() {
    for query in ["الاستعادة", "Recovery"] {
        let mut h = Harness::new();
        i18n::select(i18n::Language::Arabic);
        h.app.nav.start();
        assert!(h.label(&i18n::tr("Recovery")).is_some());
        h.frame(vec![Event::Text(query.into())]);
        h.key(egui::Key::Enter);
        i18n::select(i18n::Language::English);
        assert!(h.app.page == Page::Recovery, "No match for {query}");
    }
}

#[test]
#[cfg(not(feature = "preview"))]
fn ctrl_f_focuses_store_search() {
    let mut h = Harness::new();
    h.app.page = Page::Windows;
    h.app.win.sample_store();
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
    h.frame(vec![Event::Text("NoSuchPackage".into())]);
    assert!(h.label("No matching Store apps.").is_some());
}
