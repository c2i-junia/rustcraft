//! The look of the mock-ups: dark panels, the ember accent, the game's pixel font for the big
//! buttons.

use std::sync::Arc;

use egui::{
    epaint::Shadow, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    RichText, Stroke, Vec2,
};

pub const SIDEBAR: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x10);
pub const PANEL: Color32 = Color32::from_rgb(0x11, 0x13, 0x18);
pub const CARD: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x25);
pub const RAISED: Color32 = Color32::from_rgb(0x22, 0x26, 0x2f);
pub const LINE: Color32 = Color32::from_rgb(0x2c, 0x31, 0x3b);
pub const LINE_HI: Color32 = Color32::from_rgb(0x3a, 0x40, 0x4c);
pub const INK: Color32 = Color32::from_rgb(0xEF, 0xE9, 0xDA);
pub const DIM: Color32 = Color32::from_rgb(0xb4, 0xae, 0x9f);
pub const FAINT: Color32 = Color32::from_rgb(0x7d, 0x78, 0x6c);
pub const ACCENT: Color32 = Color32::from_rgb(0xF0, 0xB5, 0x4A);
pub const ACCENT_HI: Color32 = Color32::from_rgb(0xF6, 0xCF, 0x86);
pub const ACCENT_LO: Color32 = Color32::from_rgb(0x8A, 0x65, 0x24);
pub const OK_BG: Color32 = Color32::from_rgb(0x1f, 0x3a, 0x22);
pub const OK: Color32 = Color32::from_rgb(0xb8, 0xe6, 0xbb);
pub const ERR_BG: Color32 = Color32::from_rgb(0x3a, 0x24, 0x20);
pub const ERR: Color32 = Color32::from_rgb(0xff, 0xb3, 0xa8);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x1a, 0x12, 0x06);

pub fn pixel() -> FontFamily {
    FontFamily::Name("pixel".into())
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "rustcraft".into(),
        Arc::new(FontData::from_static(super::assets::PIXEL_FONT)),
    );
    // Hack has the arrows and dots Ubuntu lacks
    if let Some(proportional) = fonts.families.get_mut(&FontFamily::Proportional) {
        proportional.insert(1, "Hack".into());
    }
    let mut pixel_fonts = vec!["rustcraft".to_string()];
    pixel_fonts.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(pixel(), pixel_fonts);
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.extreme_bg_color = SIDEBAR;
        v.faint_bg_color = CARD;
        v.override_text_color = Some(INK);
        v.hyperlink_color = ACCENT_HI;
        v.selection.bg_fill = ACCENT_LO;
        v.selection.stroke = Stroke::new(1.0, ACCENT_HI);
        v.window_stroke = Stroke::new(1.0, LINE_HI);
        v.window_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(140),
        };
        v.popup_shadow = v.window_shadow;
        let w = &mut v.widgets;
        for (state, fill, stroke) in [
            (&mut w.noninteractive, CARD, LINE),
            (&mut w.inactive, RAISED, LINE),
            (&mut w.hovered, Color32::from_rgb(0x2a, 0x2f, 0x3a), LINE_HI),
            (
                &mut w.active,
                Color32::from_rgb(0x31, 0x37, 0x43),
                ACCENT_LO,
            ),
            (&mut w.open, RAISED, LINE_HI),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.corner_radius = CornerRadius::same(6);
            state.fg_stroke.color = INK;
        }
        w.noninteractive.fg_stroke.color = DIM;
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.window_margin = Margin::same(20);
        for (text, size) in [
            (egui::TextStyle::Body, 14.5),
            (egui::TextStyle::Button, 14.5),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 24.0),
            (egui::TextStyle::Monospace, 12.5),
        ] {
            if let Some(font) = style.text_styles.get_mut(&text) {
                font.size = size;
            }
        }
    });
}

pub fn heading(text: &str) -> RichText {
    RichText::new(text).size(26.0).strong().color(INK)
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(DIM)
}

pub fn faint(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(FAINT).size(12.5)
}

pub fn pixel_text(text: &str, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, pixel()))
}

/// The ember button of the main action.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(ON_ACCENT).strong())
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, ACCENT_HI))
        .corner_radius(6)
}

/// The card everything sits on.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(10)
        .inner_margin(Margin::same(16))
}

/// A small coloured label: a channel, a state.
pub fn badge(ui: &mut egui::Ui, text: &str, fill: Color32, ink: Color32) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(4)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(ink).size(11.5).strong());
        });
}

pub fn channel_badge(ui: &mut egui::Ui, nightly: bool, text: &str) {
    if nightly {
        badge(
            ui,
            text,
            Color32::from_rgb(0x2a, 0x22, 0x3a),
            Color32::from_rgb(0xd0, 0xbb, 0xff),
        );
    } else {
        badge(ui, text, OK_BG, OK);
    }
}

/// `bytes` in Mo or Go, as people read them.
pub fn size(bytes: u64, french: bool) -> String {
    let (mega, giga) = if french { ("Mo", "Go") } else { ("MB", "GB") };
    let value = bytes as f64 / 1_000_000.0;
    let text = if value >= 1000.0 {
        format!("{:.1} {giga}", value / 1000.0)
    } else {
        format!("{value:.0} {mega}")
    };
    if french {
        text.replace('.', ",")
    } else {
        text
    }
}
