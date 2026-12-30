use super::*;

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
