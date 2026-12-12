//! The look of the launcher: the "Brasier" palette of the web admin (`web/admin/src/app.css`),
//! its fonts (Pixelify Sans for titles, tabs and buttons, Rubik for the rest), square corners
//! everywhere, and egui's stock widgets restyled to match. The widgets drawn by hand are in
//! `widgets.rs`.

use std::sync::Arc;

use egui::{
    epaint::Shadow, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    RichText, Stroke, Vec2,
};

/// The admin's tokens, under the names of its CSS (`--surface-2` is `SURFACE_2`).
pub mod c {
    use egui::Color32;

    const fn hex(value: u32) -> Color32 {
        Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    // Grounds, from the darkest
    pub const SIDE: Color32 = hex(0x100d0b);
    pub const BG: Color32 = hex(0x15110f);
    pub const SURFACE: Color32 = hex(0x231b17);
    pub const SURFACE_2: Color32 = hex(0x2c221d);
    pub const SURFACE_HOVER: Color32 = hex(0x281f1a);
    pub const SURFACE_2_HOVER: Color32 = hex(0x352a24);
    pub const INSET: Color32 = hex(0x15110f);

    // Lines
    pub const LINE_SOFT: Color32 = hex(0x30261f);
    pub const LINE: Color32 = hex(0x4f3f34);
    pub const LINE_STRONG: Color32 = hex(0x5a4636);

    // Text
    pub const FG_STRONG: Color32 = hex(0xfff7ea);
    pub const FG: Color32 = hex(0xf3e9dc);
    pub const FG_2: Color32 = hex(0xd8ccbd);
    pub const MUTED: Color32 = hex(0xb9ac9e);
    pub const FAINT: Color32 = hex(0x9c9085);

    pub const LINK: Color32 = hex(0x7fe6ff);
    pub const FOCUS: Color32 = hex(0x7fe6ff);

    // The primary action: ember orange, with its bevel
    pub const ACCENT: Color32 = hex(0xff6a1a);
    pub const ACCENT_FG: Color32 = hex(0x1a0c04);
    pub const ACCENT_EDGE: Color32 = hex(0xb8440a);
    pub const ACCENT_HI: Color32 = hex(0xff9552);
    pub const ACCENT_HOVER: Color32 = hex(0xff7d36);

    // The bevel of a plain button
    pub const BEVEL_LO: Color32 = hex(0x1b1513);
    pub const BEVEL_HI: Color32 = hex(0x3d3028);

    // The colour of the nightlies: the admin's "realms" mode
    pub const MODE: Color32 = hex(0xb48cff);
    pub const MODE_BG: Color32 = hex(0x261c38);

    // States: a ground, a text on it, and a dot
    pub const OK: Color32 = hex(0x9af0a4);
    pub const OK_BG: Color32 = hex(0x17361d);
    pub const OK_DOT: Color32 = hex(0x6be27a);
    pub const WARN: Color32 = hex(0xffb27a);
    pub const WARN_BG: Color32 = hex(0x4a210c);
    pub const WARN_DOT: Color32 = hex(0xff6a1a);
    pub const INFO: Color32 = hex(0x9fe9ff);
    pub const INFO_BG: Color32 = hex(0x14283c);
    pub const INFO_DOT: Color32 = hex(0x5fe1ff);
    pub const DANGER: Color32 = hex(0xff9a86);
    pub const DANGER_BG: Color32 = hex(0x2c1a15);
    pub const DANGER_LINE: Color32 = hex(0x7a2f22);
    pub const DANGER_LO: Color32 = hex(0x1d100c);
    pub const DANGER_HOVER: Color32 = hex(0x3a2019);
}

/// `color` at `alpha` (0 to 1) of its opacity.
pub fn alpha(color: Color32, alpha: f32) -> Color32 {
    color.gamma_multiply(alpha.clamp(0.0, 1.0))
}

/// Pixelify Sans: titles, tabs, buttons.
pub fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

/// Rubik Medium: names and labels that stand out.
pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

pub fn display_font(size: f32) -> FontId {
    FontId::new(size, display())
}

pub fn medium_font(size: f32) -> FontId {
    FontId::new(size, medium())
}

pub fn body_font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn install(ctx: &egui::Context) {
    use super::assets;
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        ("pixelify", assets::DISPLAY_FONT),
        ("rubik", assets::BODY_FONT),
        ("rubik-medium", assets::MEDIUM_FONT),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // egui's own fonts stay behind ours, for the arrows, symbols and emoji Rubik lacks
    let mut fallback = fonts.families[&FontFamily::Proportional].clone();
    // Hack has the arrows and triangles the others lack
    fallback.insert(1.min(fallback.len()), "Hack".into());
    let family = |first: &str| {
        let mut list = vec![first.to_string()];
        list.extend(fallback.iter().cloned());
        list
    };
    fonts
        .families
        .insert(FontFamily::Proportional, family("rubik"));
    fonts.families.insert(display(), family("pixelify"));
    fonts.families.insert(medium(), family("rubik-medium"));
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = c::BG;
        v.window_fill = c::SURFACE;
        v.extreme_bg_color = c::INSET;
        v.text_edit_bg_color = Some(c::INSET);
        v.faint_bg_color = c::SURFACE_2;
        v.override_text_color = Some(c::FG);
        v.hyperlink_color = c::LINK;
        v.selection.bg_fill = alpha(c::FOCUS, 0.35);
        v.selection.stroke = Stroke::new(2.0, c::FOCUS);
        v.window_stroke = Stroke::new(2.0, c::LINE);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(150),
        };
        v.popup_shadow = Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(150),
        };
        v.text_cursor.stroke = Stroke::new(2.0, c::FG);
        let w = &mut v.widgets;
        for (state, fill, stroke) in [
            (&mut w.noninteractive, c::SURFACE, c::LINE),
            (&mut w.inactive, c::SURFACE_2, c::LINE_STRONG),
            (&mut w.hovered, c::SURFACE_2_HOVER, c::LINE_STRONG),
            (&mut w.active, c::SURFACE_2_HOVER, c::FOCUS),
            (&mut w.open, c::SURFACE_2, c::LINE_STRONG),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(2.0, stroke);
            state.corner_radius = CornerRadius::ZERO;
            state.fg_stroke.color = c::FG;
            state.expansion = 0.0;
        }
        w.noninteractive.fg_stroke.color = c::MUTED;
        w.noninteractive.bg_stroke = Stroke::new(1.0, c::LINE);
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.window_margin = Margin::same(20);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = false;
        style.spacing.scroll.foreground_color = false;
        for (text, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 22.0),
            (egui::TextStyle::Monospace, 12.5),
        ] {
            if let Some(font) = style.text_styles.get_mut(&text) {
                font.size = size;
            }
        }
        if let Some(heading) = style.text_styles.get_mut(&egui::TextStyle::Heading) {
            heading.family = display();
        }
    });
}

/// The title of a page, in the display font.
pub fn heading(text: &str) -> RichText {
    RichText::new(text)
        .font(display_font(22.0))
        .color(c::FG_STRONG)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(c::MUTED)
}

pub fn faint(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(c::FAINT).size(12.5)
}

pub fn danger(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(c::DANGER)
}

/// `bytes` in MB or GB, as people read them.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_in_the_units_and_the_decimal_mark_of_the_language() {
        assert!(size(60_000_000, false).ends_with("MB"));
        assert!(size(2_500_000_000, false).ends_with("GB"));
        assert!(size(2_500_000_000, true).contains(','));
        assert!(!size(2_500_000_000, false).contains(','));
    }
}
