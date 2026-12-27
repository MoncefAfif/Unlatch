use egui::*;
use std::{fs, path::PathBuf, sync::OnceLock};

pub const NAVY: Color32 = Color32::from_rgb(24, 29, 50);
pub const NAV_HOVER: Color32 = Color32::from_rgb(38, 44, 69);
pub const NAV_ACTIVE: Color32 = Color32::from_rgb(55, 57, 100);
pub const LILAC: Color32 = Color32::from_rgb(183, 180, 255);
pub const NAV_TEXT: Color32 = Color32::from_rgb(191, 198, 222);
pub const INK: Color32 = Color32::from_rgb(30, 36, 60);
pub const MUTED: Color32 = Color32::from_rgb(93, 104, 131);
pub const PAPER: Color32 = Color32::from_rgb(246, 247, 251);
pub const WHITE: Color32 = Color32::WHITE;
pub const EDGE: Color32 = Color32::from_rgb(221, 225, 236);
pub const ACCENT: Color32 = Color32::from_rgb(83, 71, 207);
pub const PALE: Color32 = Color32::from_rgb(236, 235, 255);
pub const DANGER: Color32 = Color32::from_rgb(174, 50, 60);
pub const GREEN: Color32 = Color32::from_rgb(13, 111, 88);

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
            &["segoeui.ttf"][..],
            &["seguisb.ttf", "segoeuib.ttf"][..],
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
    ctx.set_visuals(Visuals::light());
    ctx.style_mut(|s| {
        s.visuals.override_text_color = Some(INK);
        s.visuals.panel_fill = PAPER;
        s.visuals.window_fill = WHITE;
        s.visuals.selection.bg_fill = ACCENT;
        s.visuals.selection.stroke = Stroke::new(1_f32, WHITE);
        s.visuals.hyperlink_color = ACCENT;
        s.visuals.widgets.inactive.bg_fill = PAPER;
        s.visuals.widgets.inactive.weak_bg_fill = WHITE;
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, EDGE);
        s.visuals.widgets.hovered.weak_bg_fill = PALE;
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, ACCENT);
        s.visuals.widgets.active.weak_bg_fill = PALE;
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
    ui.label(RichText::new(text).font(bold(size)).color(INK));
}

pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(14.).color(MUTED));
}

pub fn card() -> Frame {
    Frame::new()
        .fill(WHITE)
        .stroke(Stroke::new(1_f32, EDGE))
        .corner_radius(12)
        .inner_margin(20)
}

pub fn button(ui: &mut Ui, text: &str, primary: bool) -> Response {
    let (fill, fg, line) = if primary {
        (ACCENT, WHITE, ACCENT)
    } else {
        (WHITE, INK, EDGE)
    };
    ui.add(
        Button::new(
            RichText::new(format!("  {text}  "))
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
            ACCENT,
            GREEN,
            Color32::from_rgb(164, 67, 45),
            Color32::from_rgb(38, 105, 171),
            Color32::from_rgb(152, 55, 121),
            Color32::from_rgb(67, 99, 144),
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
        if hovered { PALE } else { WHITE },
        (1., if hovered { LILAC } else { EDGE }),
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
        WHITE,
        (1., if focused { ACCENT } else { EDGE }),
        StrokeKind::Inside,
    );
    icon(
        ui.painter(),
        rect.left_center() + vec2(21., 0.),
        "\u{e721}",
        16.,
        MUTED,
    );
    let mut cleared = false;
    let mut space = rect.width() - 56.;
    if !value.is_empty() {
        space -= 23.;
        let clear = inset(rect, rect.width() - 37., 34.);
        if press(ui, clear, "clear").on_hover_text("Clear").clicked() {
            value.clear();
            cleared = true;
        }
        icon(ui.painter(), clear.center(), "\u{e711}", 13., MUTED);
    } else if space > 295. && !focused {
        space -= 56.;
        ui.painter().text(
            rect.right_center() - vec2(14., 0.),
            Align2::RIGHT_CENTER,
            "Ctrl+F",
            FontId::proportional(12.),
            MUTED,
        );
    }
    let mut edit = ui.put(
        inset(rect, 40., space.max(20.)).shrink2(vec2(0., 7.)),
        TextEdit::singleline(value)
            .id(ident)
            .frame(false)
            .hint_text(hint)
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
