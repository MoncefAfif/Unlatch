pub use crate::i18n::tr;
use crate::i18n::{self, Language};
use egui::*;
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

// egui's drawing helpers run on the window thread. Don't affect parallel
// preview/test windows or perform a registry query on each painted row.
thread_local! {
    static DARK: Cell<bool> = const { Cell::new(false) };
    static WINDOWS: Cell<Option<(Instant,bool)>> = const { Cell::new(None) };
}

fn windows_dark() -> bool {
    if let Some((then, value)) = WINDOWS.get()
        && then.elapsed() < Duration::from_secs(2)
    {
        return value;
    }
    let value = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .is_ok_and(|light| light == 0);
    WINDOWS.set(Some((Instant::now(), value)));
    value
}

pub const NAVY: Color32 = Color32::from_rgb(24, 29, 50);
pub const NAV_HOVER: Color32 = Color32::from_rgb(38, 44, 69);
pub const NAV_ACTIVE: Color32 = Color32::from_rgb(55, 57, 100);
pub const LILAC: Color32 = Color32::from_rgb(183, 180, 255);
pub const NAV_TEXT: Color32 = Color32::from_rgb(191, 198, 222);
pub const WHITE: Color32 = Color32::WHITE;

macro_rules! swatches {
    ($($name:ident: ($r:literal,$g:literal,$b:literal) / ($dr:literal,$dg:literal,$db:literal)),+ $(,)?) => {
        $(pub fn $name()-> Color32 {
            if DARK.get(){ Color32::from_rgb($dr,$dg,$db) }
            else { Color32::from_rgb($r,$g,$b) }
        })+
    };
}

swatches! {
    ink: (30,36,60) / (238,241,251),
    muted: (93,104,131) / (175,185,207),
    paper: (246,247,251) / (17,20,32),
    surface: (255,255,255) / (31,36,54),
    edge: (221,225,236) / (64,72,98),
    accent: (83,71,207) / (190,183,255),
    primary_fill: (83,71,207) / (95,80,203),
    pale: (236,235,255) / (56,54,98),
    danger: (174,50,60) / (255,154,163),
    danger_fill: (174,50,60) / (181,50,68),
    green: (13,111,88) / (101,218,184),
    warning_fill: (255,249,234) / (60,48,30),
    hover_fill: (249,249,255) / (42,47,72),
    divider: (235,237,244) / (48,54,77),
}

pub fn preferences(ui: &mut Ui, theme: &mut Theme, language: &mut Language) -> bool {
    let before = (*theme, *language);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Theme"));
        for (choice, name) in [
            (Theme::System, "System"),
            (Theme::Light, "Light"),
            (Theme::Dark, "Dark"),
        ] {
            ui.selectable_value(theme, choice, tr(name));
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Language"));
        ui.selectable_value(language, Language::English, "English");
        ui.selectable_value(language, Language::French, "Français");
        ui.selectable_value(language, Language::Spanish, "Español");
        ui.selectable_value(language, Language::German, "Deutsch");
        ui.selectable_value(language, Language::Arabic, i18n::arabic("العربية"));
    });
    if before != (*theme, *language) {
        ui.ctx().request_repaint();
        true
    } else {
        false
    }
}

pub fn apply(ctx: &Context, theme: Theme, language: Language) {
    i18n::select(language);
    let dark = match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => windows_dark(),
    };
    if DARK.get() != dark || ctx.style().visuals.dark_mode != dark {
        colors(ctx, dark);
    }
}

pub const LOGO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));

// An owned FontData makes egui clone the whole file when parsing the face.
// Share one immutable copy per system font, including across DPI changes.
fn system_fonts() -> &'static [Option<Vec<u8>>; 3] {
    static FONTS: OnceLock<[Option<Vec<u8>>; 3]> = OnceLock::new();
    FONTS.get_or_init(|| {
        let root =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts");
        [
            &["segoeui.ttf", "tahoma.ttf", "arial.ttf"][..],
            &["seguisb.ttf", "segoeuib.ttf", "tahomabd.ttf", "arialbd.ttf"][..],
            &["SegoeIcons.ttf", "segmdl2.ttf"][..],
        ]
        .map(|names| names.iter().find_map(|file| fs::read(root.join(file)).ok()))
    })
}

pub fn setup(ctx: &Context) {
    // Rasterize glyphs when first used rather than preloading every text style.
    ctx.options_mut(|options| options.preload_font_glyphs = false);
    let mut fonts = FontDefinitions::default();
    let mut fallback = fonts.families[&FontFamily::Proportional].clone();
    for ((key, family), face) in [
        ("body", FontFamily::Proportional),
        ("strong", FontFamily::Name("strong".into())),
        ("icons", FontFamily::Name("icons".into())),
    ]
    .into_iter()
    .zip(system_fonts())
    {
        let mut list = fallback.clone();
        if let Some(data) = face {
            fonts
                .font_data
                .insert(key.into(), FontData::from_static(data).into());
            list.insert(0, key.into());
        }
        if key == "body" {
            fallback = list.clone();
        }
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    i18n::select(Language::English);
    colors(ctx, false);
}

fn colors(ctx: &Context, dark: bool) {
    DARK.set(dark);
    let theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(theme);
    ctx.set_visuals_of(
        theme,
        if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        },
    );
    ctx.style_mut_of(theme, |s| {
        s.visuals.override_text_color = Some(ink());
        s.visuals.panel_fill = paper();
        s.visuals.window_fill = surface();
        s.visuals.selection.bg_fill = pale();
        s.visuals.selection.stroke = Stroke::new(1_f32, accent());
        s.visuals.hyperlink_color = accent();
        s.visuals.widgets.inactive.bg_fill = paper();
        s.visuals.widgets.inactive.weak_bg_fill = surface();
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, edge());
        s.visuals.widgets.hovered.weak_bg_fill = pale();
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, accent());
        s.visuals.widgets.active.weak_bg_fill = pale();
        s.spacing.item_spacing = vec2(10., 8.);
        s.spacing.interact_size = vec2(24., 26.);
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles.insert(TextStyle::Button, bold(14.));
    });
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn glyph(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn heading(ui: &mut Ui, text: impl Into<String>, size: f32) {
    raw_heading(ui, tr(&text.into()), size);
}

pub fn raw_heading(ui: &mut Ui, text: impl Into<String>, size: f32) {
    ui.label(RichText::new(text).font(bold(size)).color(ink()));
}

pub fn note(ui: &mut Ui, text: impl Into<String>) {
    let text = i18n::paragraph(ui, &text.into());
    ui.label(RichText::new(text).size(14.).color(muted()));
}

pub fn card() -> Frame {
    Frame::new()
        .fill(surface())
        .stroke(Stroke::new(1_f32, edge()))
        .corner_radius(12)
        .inner_margin(20)
}

pub fn button(ui: &mut Ui, text: &str, primary: bool) -> Response {
    let (fill, fg, line) = if primary {
        (primary_fill(), WHITE, primary_fill())
    } else {
        (surface(), ink(), edge())
    };
    ui.add(
        Button::new(
            RichText::new(format!("  {}  ", tr(text)))
                .font(bold(14.))
                .color(fg),
        )
        .min_size(vec2(58., 36.))
        .corner_radius(7)
        .stroke((1., line))
        .fill(fill),
    )
}

pub fn icon(p: &Painter, center: Pos2, glyph_text: &str, size: f32, color: Color32) {
    p.text(
        center,
        Align2::CENTER_CENTER,
        glyph_text,
        glyph(size),
        color,
    );
}

pub fn text_line(p: &Painter, rect: Rect, label: &str, font: FontId, color: Color32) {
    let mut job =
        text::LayoutJob::simple_singleline(label.replace(['\r', '\n', '\t'], " "), font, color);
    job.wrap.max_width = rect.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.);
    p.with_clip_rect(p.clip_rect().intersect(rect))
        .galley(pos, galley, color);
}

pub fn tile(p: &Painter, rect: Rect, icon: Option<TextureId>, name: &str) {
    if let Some(id) = icon {
        p.image(
            id,
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            WHITE,
        );
    } else {
        let seed = name
            .bytes()
            .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        let color = [
            accent(),
            green(),
            if DARK.get() {
                Color32::from_rgb(255, 173, 137)
            } else {
                Color32::from_rgb(164, 67, 45)
            },
            if DARK.get() {
                Color32::from_rgb(137, 204, 255)
            } else {
                Color32::from_rgb(38, 105, 171)
            },
            if DARK.get() {
                Color32::from_rgb(244, 155, 218)
            } else {
                Color32::from_rgb(152, 55, 121)
            },
            if DARK.get() {
                Color32::from_rgb(173, 200, 237)
            } else {
                Color32::from_rgb(67, 99, 144)
            },
        ][seed as usize % 6];
        p.rect_filled(rect, 8, color.gamma_multiply(0.13));
        let initial = name
            .chars()
            .find(|c| c.is_alphanumeric())
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            bold(17.),
            color,
        );
    }
}

pub fn row_rect(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}

pub fn press(ui: &Ui, rect: Rect, id: impl std::hash::Hash) -> Response {
    ui.interact(rect, ui.make_persistent_id(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn outlined(p: &Painter, rect: Rect, hovered: bool) {
    p.rect(
        rect,
        7,
        if hovered { pale() } else { surface() },
        (1., if hovered { LILAC } else { edge() }),
        StrokeKind::Inside,
    );
}

pub fn inset(rect: Rect, x: f32, w: f32) -> Rect {
    Rect::from_min_size(rect.min + vec2(x, 0.), vec2(w, rect.height()))
}

pub fn search_input(
    ui: &mut Ui,
    rect: Rect,
    value: &mut String,
    hint: &str,
    focus: bool,
) -> Response {
    let ident = ui.make_persistent_id("search");
    let focused = ui.memory(|m| m.has_focus(ident));
    ui.painter().rect(
        rect,
        8,
        surface(),
        (1., if focused { accent() } else { edge() }),
        StrokeKind::Inside,
    );
    icon(
        ui.painter(),
        rect.left_center() + vec2(21., 0.),
        "\u{e721}",
        16.,
        muted(),
    );
    let mut cleared = false;
    let mut space = rect.width() - 56.;
    if !value.is_empty() {
        space -= 23.;
        let clear = inset(rect, rect.width() - 37., 34.);
        if press(ui, clear, "clear")
            .on_hover_text(tr("Clear"))
            .clicked()
        {
            value.clear();
            cleared = true;
        }
        icon(ui.painter(), clear.center(), "\u{e711}", 13., muted());
    } else if space > 295. && !focused {
        space -= 56.;
        ui.painter().text(
            rect.right_center() - vec2(14., 0.),
            Align2::RIGHT_CENTER,
            "Ctrl+F",
            FontId::proportional(12.),
            muted(),
        );
    }
    let mut edit = ui.put(
        inset(rect, 40., space.max(20.)).shrink2(vec2(0., 7.)),
        TextEdit::singleline(value)
            .id(ident)
            .frame(false)
            .hint_text(tr(hint))
            .font(FontId::proportional(15.))
            .vertical_align(Align::Center)
            .margin(Margin::ZERO)
            .char_limit(200),
    );
    if focus {
        edit.request_focus();
    }
    if cleared {
        edit.mark_changed();
    }
    edit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_and_language_can_switch_in_a_running_window() {
        let ctx = Context::default();
        setup(&ctx);
        let light = paper();
        apply(&ctx, Theme::Dark, Language::French);
        assert!(ctx.style().visuals.dark_mode);
        assert_eq!(ctx.style().visuals.panel_fill, paper());
        assert_ne!(surface(), Color32::WHITE);
        assert_ne!(light, paper());
        assert_eq!(tr("Settings"), "Paramètres");
        apply(&ctx, Theme::Light, Language::Arabic);
        assert!(!ctx.style().visuals.dark_mode);
        assert_eq!(light, paper());
        assert_eq!(tr("Settings"), i18n::arabic("الإعدادات"));
        apply(&ctx, Theme::Light, Language::Spanish);
        assert_eq!(tr("Settings"), "Ajustes");
        apply(&ctx, Theme::Light, Language::German);
        assert_eq!(tr("Settings"), "Einstellungen");
        WINDOWS.set(Some((Instant::now(), true)));
        apply(&ctx, Theme::System, Language::English);
        assert!(ctx.style().visuals.dark_mode);
        assert_eq!(tr("Settings"), "Settings");
        WINDOWS.set(Some((Instant::now(), false)));
        apply(&ctx, Theme::System, Language::English);
        assert_eq!(light, paper());
        WINDOWS.set(None);
    }

    #[test]
    fn ordinary_text_contrast_in_both_themes() {
        fn luminance(c: Color32) -> f32 {
            let rgba = Rgba::from(c);
            0.2126 * rgba.r() + 0.7152 * rgba.g() + 0.0722 * rgba.b()
        }
        let ctx = Context::default();
        setup(&ctx);
        for theme in [Theme::Dark, Theme::Light] {
            apply(&ctx, theme, Language::English);
            for (fg, bg) in [
                (ink(), surface()),
                (muted(), paper()),
                (danger(), surface()),
                (accent(), pale()),
                (green(), paper()),
                (WHITE, primary_fill()),
                (WHITE, danger_fill()),
            ] {
                let (a, b) = (luminance(fg), luminance(bg));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(ratio >= 4.5, "{fg:?} against {bg:?} = {ratio}");
            }
        }
    }
}
