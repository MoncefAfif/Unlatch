use super::*;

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
