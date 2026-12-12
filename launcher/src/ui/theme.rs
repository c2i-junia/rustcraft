//! The look of the launcher: the game's own design tokens (`assets/ui/theme.ron`, built into the
//! launcher), the game's pixel font for titles and verbs, and egui's stock widgets restyled to
//! match (square corners, the game's surfaces). The widgets drawn by hand are in `widgets.rs`.

use std::sync::{Arc, LazyLock};

use egui::{
    epaint::Shadow, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    RichText, Stroke, Vec2,
};
use serde::{de::Error as _, Deserialize, Deserializer};

/// The game's theme, as the client reads it. The launcher is built from the same tree.
const SOURCE: &str = include_str!("../../../assets/ui/theme.ron");

/// The tokens of `theme.ron` the launcher uses. Other tokens are left out (no
/// `deny_unknown_fields`): the game may add some without breaking the launcher.
#[derive(Clone, Debug, Deserialize)]
pub struct Tokens {
    #[serde(deserialize_with = "hex")]
    pub panel: Color32,
    #[serde(deserialize_with = "hex")]
    pub raise: Color32,
    #[serde(deserialize_with = "hex")]
    pub raise_hover: Color32,
    #[serde(deserialize_with = "hex")]
    pub bevel_hi: Color32,
    #[serde(deserialize_with = "hex")]
    pub bevel_lo: Color32,
    pub bevel_width: f32,
    #[serde(deserialize_with = "hex")]
    pub slot: Color32,
    #[serde(deserialize_with = "hex")]
    pub accent: Color32,
    #[serde(deserialize_with = "hex")]
    pub accent_hi: Color32,
    #[serde(deserialize_with = "hex")]
    pub accent_lo: Color32,
    #[serde(deserialize_with = "hex")]
    pub experience: Color32,
    #[serde(deserialize_with = "hex")]
    pub experience_hi: Color32,
    #[serde(deserialize_with = "hex")]
    pub experience_lo: Color32,
    #[serde(deserialize_with = "hex")]
    pub ok_hover: Color32,
    #[serde(deserialize_with = "hex")]
    pub ok: Color32,
    #[serde(deserialize_with = "hex")]
    pub danger_hover: Color32,
    #[serde(deserialize_with = "hex")]
    pub danger: Color32,
    #[serde(deserialize_with = "hex")]
    pub text: Color32,
    #[serde(deserialize_with = "hex")]
    pub muted: Color32,
    /// Grass, dirt, sand, stone, clay and pine: what the chunk of a download and the strata of
    /// the versions are made of.
    #[serde(deserialize_with = "hexes")]
    pub thumbnail_colors: Vec<Color32>,
    pub disabled_alpha: f32,
    pub font_s: f32,
    pub font_m: f32,
    pub font_l: f32,
    pub font_xl: f32,
}

impl Tokens {
    /// The `n`th earthy colour, the first when the theme has fewer.
    pub fn earth(&self, n: usize) -> Color32 {
        self.thumbnail_colors
            .get(n)
            .or(self.thumbnail_colors.first())
            .copied()
            .unwrap_or(self.raise)
    }
}

fn color(text: &str) -> Option<Color32> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(Color32::from_rgb(
        (value >> 16) as u8,
        (value >> 8) as u8,
        value as u8,
    ))
}

/// Reads a colour written `"#RRGGBB"`.
fn hex<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color32, D::Error> {
    let text = String::deserialize(deserializer)?;
    color(&text).ok_or_else(|| D::Error::custom(format!("{text:?} is not a colour")))
}

/// Reads a list of colours written `"#RRGGBB"`.
fn hexes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Color32>, D::Error> {
    Vec::<String>::deserialize(deserializer)?
        .iter()
        .map(|text| {
            color(text).ok_or_else(|| D::Error::custom(format!("{text:?} is not a colour")))
        })
        .collect()
}

pub fn parse(source: &str) -> Result<Tokens, String> {
    ron::from_str(source).map_err(|e| e.to_string())
}

static TOKENS: LazyLock<Tokens> =
    LazyLock::new(|| parse(SOURCE).expect("assets/ui/theme.ron is built in and must read"));

/// The tokens in use.
pub fn tokens() -> &'static Tokens {
    &TOKENS
}

/// `color` at `alpha` (0 to 1) of its opacity.
pub fn alpha(color: Color32, alpha: f32) -> Color32 {
    color.gamma_multiply(alpha.clamp(0.0, 1.0))
}

/// `a` mixed with `b`, `t` of the way to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

/// The text over the accent colour: the darkest of the accent's shades.
pub fn on_accent() -> Color32 {
    mix(tokens().accent_lo, Color32::BLACK, 0.8)
}

/// The night behind everything: the panel, darker.
pub fn night() -> Color32 {
    mix(tokens().panel, Color32::BLACK, 0.35)
}

/// The surface of a message about something wrong.
pub fn danger_surface() -> Color32 {
    mix(tokens().panel, tokens().danger, 0.22)
}

pub fn pixel() -> FontFamily {
    FontFamily::Name("pixel".into())
}

/// The game's pixel font, for titles and verbs.
pub fn pixel_font(size: f32) -> FontId {
    FontId::new(size, pixel())
}

pub fn install(ctx: &egui::Context) {
    let k = tokens();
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
        v.panel_fill = k.panel;
        v.window_fill = k.panel;
        v.extreme_bg_color = k.slot;
        v.faint_bg_color = k.raise;
        v.override_text_color = Some(k.text);
        v.hyperlink_color = k.accent_hi;
        v.selection.bg_fill = k.accent_lo;
        v.selection.stroke = Stroke::new(1.0, k.accent_hi);
        v.window_stroke = Stroke::new(k.bevel_width, k.bevel_hi);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_black_alpha(150),
        };
        v.popup_shadow = Shadow {
            offset: [4, 4],
            blur: 0,
            spread: 0,
            color: Color32::from_black_alpha(160),
        };
        v.text_cursor.stroke = Stroke::new(2.0, k.accent);
        let w = &mut v.widgets;
        for (state, fill, stroke) in [
            (&mut w.noninteractive, k.slot, k.bevel_lo),
            (&mut w.inactive, k.raise, k.bevel_lo),
            (&mut w.hovered, k.raise_hover, k.bevel_hi),
            (&mut w.active, k.raise_hover, k.accent_lo),
            (&mut w.open, k.raise, k.bevel_hi),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.corner_radius = CornerRadius::ZERO;
            state.fg_stroke.color = k.text;
            state.expansion = 0.0;
        }
        w.noninteractive.fg_stroke.color = k.muted;
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.window_margin = Margin::same(20);
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = false;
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

/// The title of a screen, in the pixel font.
pub fn heading(text: &str) -> RichText {
    RichText::new(text)
        .font(pixel_font(tokens().font_xl - 4.0))
        .color(tokens().text)
}

/// A title inside a card.
pub fn subheading(text: &str) -> RichText {
    RichText::new(text)
        .font(pixel_font(tokens().font_s))
        .color(tokens().text)
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(mix(tokens().muted, tokens().text, 0.4))
}

pub fn faint(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(tokens().muted).size(12.5)
}

pub fn danger(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(mix(tokens().danger, tokens().text, 0.35))
}

pub fn pixel_text(text: &str, size: f32) -> RichText {
    RichText::new(text).font(pixel_font(size))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_theme_reads_into_the_launchers_tokens() {
        // A token renamed or removed in the game's theme would stop the launcher at start-up
        let tokens = parse(SOURCE).unwrap();
        assert!(!tokens.thumbnail_colors.is_empty());
    }

    #[test]
    fn a_colour_that_is_not_hex_is_refused() {
        assert!(color("#12345").is_none());
        assert!(color("123456").is_none());
        assert!(color("#GG0000").is_none());
        assert!(color("#a0b1c2").is_some());
    }
}
