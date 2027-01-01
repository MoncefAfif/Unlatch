//! Discoverable keyboard navigation and virtualized alternate catalog views.
use crate::{App, Dialog, Page, model::AppSearch, style::*};
use egui::*;
use std::collections::HashMap;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    #[default]
    List,
    Compact,
    Grid,
}
#[derive(Default)]
pub(crate) struct Navigator {
    pub view: View,
    pub verified: HashMap<String, bool>,
    pub open: bool,
    query: String,
    focus: bool,
    pub top_count: usize,
    cursor: usize,
    pub storage_view: usize,
    pub storage_queries: [String; 3],
}
impl Navigator {
    pub fn start(&mut self) {
        self.query.clear();
        self.cursor = 0;
        self.open = true;
        self.focus = true;
    }
}
const PAGES: [(Page, &str); 10] = [
    (Page::Installed, "Installed apps"),
    (Page::Leftovers, "Leftover scan"),
    (Page::Deep, "Deep scan"),
    (Page::Recovery, "Recovery"),
    (Page::History, "History"),
    (Page::Dashboard, "Disk usage"),
    (Page::Windows, "Windows tools"),
    (Page::Discover, "Explore"),
    (Page::Monitor, "Install monitor"),
    (Page::Settings, "Settings"),
];

impl App {
    pub fn hotkeys(&mut self, ctx: &Context, enabled: bool) {
        if !enabled {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K)) {
            if self.nav.open {
                self.nav.open = false
            } else {
                self.nav.start()
            }
        }
        if self.nav.open {
            return;
        }
        if self.page == Page::Installed && !self.flow.selecting {
            if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::F)) {
                self.library.favorites(&mut self.catalog);
                self.reset_scroll = true;
            }
            for (k, v) in [
                (Key::Num1, View::List),
                (Key::Num2, View::Compact),
                (Key::Num3, View::Grid),
            ] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, k)) {
                    self.nav.view = v;
                    self.reset_scroll = true;
                }
            }
        }
    }
    pub fn palette(&mut self, ctx: &Context) {
        if !self.nav.open {
            return;
        }
        let mut target = None;
        let mut details = None;
        let mut all_matches = false;
        let (up, down) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
            )
        });
        let resp = Modal::new(Id::new("commands"))
            .frame(card())
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 80.).clamp(240., 470.));
                heading(ui, "Find a command", 20.);
                let search_id = ui.make_persistent_id("command-query");
                if up || down {
                    ui.memory_mut(|m| m.request_focus(search_id));
                }
                // Tab can focus a different result or the Close button.
                // Only translate Enter to a list selection in the search box.
                let enter = ui.memory(|m| m.has_focus(search_id))
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                let field = ui.add(
                    TextEdit::singleline(&mut self.nav.query)
                        .id(search_id)
                        .char_limit(200)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Search pages and apps")),
                );
                // The first sizing pass can discard focus requested before
                // TextEdit has registered. Reclaim it after vertical navigation.
                if std::mem::replace(&mut self.nav.focus, up || down) || up || down {
                    field.request_focus();
                }
                let query = self.nav.query.trim().to_lowercase();
                let pages: Vec<_> = PAGES
                    .into_iter()
                    .filter(|(_, name)| crate::i18n::matches_label(name, &query))
                    .collect();
                // Rank before applying the preview limit. An exact app name
                // might be behind dozens of publisher or path matches.
                let mut apps = Vec::new();
                if !query.is_empty() {
                    let search = AppSearch::new(&query);
                    apps.extend(
                        self.catalog
                            .apps
                            .iter()
                            .filter_map(|app| search.rank(app).map(|rank| (rank, app))),
                    );
                    apps.sort_by_key(|(rank, _)| *rank);
                }
                let shown = apps.len().min(25);
                let count = pages.len() + shown + usize::from(apps.len() > shown);
                let cursor = &mut self.nav.cursor;
                if field.changed() || *cursor >= count {
                    *cursor = 0;
                }
                if count > 0 {
                    if down {
                        *cursor = (*cursor + 1) % count;
                    }
                    if up {
                        *cursor = (*cursor + count - 1) % count;
                    }
                }
                ScrollArea::vertical()
                    .id_salt("command-list")
                    .max_height((ctx.screen_rect().height() - 245.).max(90.))
                    .show(ui, |ui| {
                        if count == 0 {
                            note(ui, "No matches. Try an app, publisher or page.");
                            return;
                        }
                        for index in 0..count {
                            let label = if let Some((_, name)) = pages.get(index) {
                                tr(name)
                            } else if index == pages.len() + shown {
                                format!("{} ({})", tr("Show all matching apps"), apps.len())
                            } else {
                                let app = apps[index - pages.len()].1;
                                format!(
                                    "{}   /   {}   {}   {}",
                                    tr("App details"),
                                    app.name,
                                    app.version,
                                    app.publisher
                                )
                            };
                            let selected = *cursor == index;
                            let response =
                                ui.selectable_label(selected && field.has_focus(), label);
                            if response.has_focus() {
                                *cursor = index;
                            }
                            if selected && (field.changed() || up || down) {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() || (enter && selected) {
                                if let Some((page, _)) = pages.get(index) {
                                    target = Some(*page);
                                } else if index == pages.len() + shown {
                                    all_matches = true;
                                } else {
                                    details = Some(apps[index - pages.len()].1.clone());
                                }
                            }
                        }
                    });
                note(ui, "↑ ↓  Navigate     Enter  Open     Esc  Close");
                note(
                    ui,
                    "Try combining a name, publisher and version, or use size:>=1GB.",
                );
                note(
                    ui,
                    "Ctrl + F   Search     F5   Refresh     Ctrl + 1 / 2 / 3   Layout",
                );
                if ui.button(tr("Close")).clicked() {
                    self.nav.open = false;
                }
            });
        if resp.should_close() || !self.nav.open {
            self.nav.open = false;
            return;
        }
        if all_matches {
            self.catalog.show_matches(&self.nav.query);
            self.reset_scroll = true;
            target = Some(Page::Installed);
        }
        if let Some(page) = target {
            self.nav.open = false;
            self.notice = None;
            self.page = page;
            if !cfg!(feature = "preview")
                && (matches!(
                    page,
                    Page::Recovery | Page::History | Page::Dashboard | Page::Monitor
                ) || page == Page::Leftovers && self.scan_stale)
            {
                self.refresh_on_navigation(ctx);
            }
        } else if let Some(p) = details {
            self.nav.open = false;
            self.dialog = Some(Dialog::Details(p));
        }
    }
    pub fn view_row(&mut self, ui: &mut Ui) {
        let rect = row_rect(ui, 30.);
        self.views(ui, rect.left_center() + vec2(48., 0.));
    }
    pub fn view_controls(&mut self, ui: &mut Ui, header: Rect) {
        self.views(ui, header.right_center() - vec2(328., 1.));
    }
    fn views(&mut self, ui: &mut Ui, center: Pos2) {
        for (i, (v, name, glyph)) in [
            (View::List, "List", "\u{e8fd}"),
            (View::Compact, "Compact", "\u{e700}"),
            (View::Grid, "Grid", "\u{e80a}"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect =
                Rect::from_center_size(center + vec2(37. * (i as f32 - 1.), 0.), vec2(34., 32.));
            let r = press(ui, rect, ("layout", i)).on_hover_text(format!(
                "{}   Ctrl + {}",
                tr(name),
                i + 1
            ));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tr(name)));
            let active = if self.flow.selecting && self.nav.view == View::Grid {
                v == View::List
            } else {
                self.nav.view == v
            };
            let hover = active || r.hovered() || r.has_focus();
            if hover {
                ui.painter().rect_filled(rect, 7, pale());
            }
            icon(
                ui.painter(),
                rect.center(),
                glyph,
                16.,
                if hover { accent() } else { muted() },
            );
            if r.clicked() && !(self.flow.selecting && v == View::Grid) {
                self.nav.view = v;
                self.reset_scroll = true;
            }
        }
    }
    pub fn grid(&mut self, ui: &mut Ui) {
        let cols = ((ui.available_width() - 14.) / 230.).floor().max(1.) as usize;
        let c = &self.catalog;
        let mut scroll = ScrollArea::vertical()
            .id_salt("catalog grid")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 112., c.rows.len().div_ceil(cols), |ui, range| {
            for row in range {
                let r = row_rect(ui, 112.);
                let width = (r.width() - 8.) / cols as f32;
                for col in 0..cols {
                    let Some(idx) = c.rows.get(row * cols + col) else {
                        break;
                    };
                    let app = &c.apps[*idx];
                    let rect = inset(r, col as f32 * width, width - 7.);
                    let response = press(ui, rect, ("grid", &app.id)).on_hover_text(format!(
                        "{}  ·  {}",
                        app.name,
                        tr("View details")
                    ));
                    response.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &app.name)
                    });
                    let hover = response.hovered() || response.has_focus();
                    let p = ui.painter();
                    p.rect(
                        rect,
                        11,
                        if hover { hover_fill() } else { surface() },
                        (1., if hover { accent() } else { edge() }),
                        StrokeKind::Inside,
                    );
                    let origin = rect.min + vec2(14., 14.);
                    tile(
                        p,
                        Rect::from_min_size(origin, vec2(34., 34.)),
                        self.icons.get(&app.icon),
                        &app.name,
                    );
                    let title =
                        Rect::from_min_size(origin + vec2(46., -1.), vec2(rect.width() - 70., 19.));
                    text_line(p, title, &app.name, bold(15.), ink());
                    text_line(
                        p,
                        title.translate(vec2(0., 21.)),
                        &app.publisher,
                        FontId::proportional(13.),
                        muted(),
                    );
                    p.hline(
                        rect.x_range().shrink(14.),
                        rect.bottom() - 42.,
                        (1., divider()),
                    );
                    let pos = rect.left_bottom() + vec2(14., -21.);
                    let locked = self.prefs.protected(app);
                    let label = if locked {
                        tr("Protected")
                    } else if app.version.is_empty() {
                        tr("View details")
                    } else {
                        app.version.clone()
                    };
                    text_line(
                        p,
                        Rect::from_min_size(pos - vec2(0., 11.), vec2(rect.width() - 118., 22.)),
                        &label,
                        bold(12.),
                        accent(),
                    );
                    p.text(
                        rect.right_bottom() - vec2(14., 21.),
                        Align2::RIGHT_CENTER,
                        crate::model::reported(app.size_kb),
                        bold(13.),
                        muted(),
                    );
                    if response.clicked() {
                        self.dialog = Some(Dialog::Details(app.clone()));
                    }
                }
            }
        });
    }
}
