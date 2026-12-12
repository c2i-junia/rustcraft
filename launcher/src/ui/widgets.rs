//! The controls of the web admin, painted by hand: its bevelled button (a 2 px border, a dark
//! edge at the bottom and a light one at the top, swapped when pressed), its state pills, its
//! tabs, its boxes to tick, and the pixel icons of the installations. Nothing has a rounded
//! corner.

use egui::{
    pos2, vec2, Color32, FontId, Painter, Rect, Response, RichText, Role, Sense, Stroke,
    StrokeKind, Ui, Widget, WidgetInfo,
};

use super::theme::{self, c};
use crate::config::BlockIcon;

/// The fill, border and edges of a bevelled box. `pressed` swaps the edges, as the admin's
/// `:active`.
#[allow(clippy::too_many_arguments)]
pub fn bevel(
    painter: &Painter,
    rect: Rect,
    fill: Color32,
    border: Color32,
    hi: Option<Color32>,
    lo: Option<Color32>,
    pressed: bool,
) {
    painter.rect_filled(rect, 0.0, fill);
    let inner = rect.shrink(2.0);
    let (top, bottom) = if pressed { (3.0, 1.0) } else { (2.0, 3.0) };
    let (top_color, bottom_color) = if pressed { (lo, hi) } else { (hi, lo) };
    if let Some(color) = top_color {
        painter.rect_filled(
            Rect::from_min_size(inner.min, vec2(inner.width(), top)),
            0.0,
            color,
        );
    }
    if let Some(color) = bottom_color {
        painter.rect_filled(
            Rect::from_min_max(pos2(inner.left(), inner.bottom() - bottom), inner.max),
            0.0,
            color,
        );
    }
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, border), StrokeKind::Inside);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Plain,
    /// The main action, in the ember colour.
    Primary,
    /// An action that removes something.
    Danger,
}

/// The admin's button.
pub struct Button {
    text: String,
    font: FontId,
    variant: Variant,
    min_size: egui::Vec2,
    padding: f32,
    selected: bool,
    hint: Option<String>,
}

impl Button {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font: theme::display_font(14.0),
            variant: Variant::Plain,
            min_size: vec2(0.0, 36.0),
            padding: 12.0,
            selected: false,
            hint: None,
        }
    }
    pub fn primary(text: impl Into<String>) -> Self {
        Self::new(text).variant(Variant::Primary)
    }
    pub fn danger(text: impl Into<String>) -> Self {
        Self::new(text).variant(Variant::Danger)
    }
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }
    pub fn small(mut self) -> Self {
        self.font = theme::display_font(13.0);
        self.min_size.y = 32.0;
        self.padding = 10.0;
        self
    }
    pub fn font(mut self, font: FontId) -> Self {
        self.font = font;
        self
    }
    pub fn min_size(mut self, size: egui::Vec2) -> Self {
        self.min_size = size;
        self
    }
    /// Drawn pressed in: the chosen one of a group.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// What the pointer shows over it, and what a screen reader says: an icon button's name.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let enabled = ui.is_enabled();
        let ink = match (enabled, self.variant) {
            (false, _) => c::MUTED,
            (true, Variant::Primary) => c::ACCENT_FG,
            (true, Variant::Danger) => c::DANGER,
            (true, Variant::Plain) => c::FG,
        };
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.clone(), self.font.clone(), ink);
        let size =
            vec2(galley.size().x + 2.0 * self.padding, galley.size().y + 8.0).max(self.min_size);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let name = self.hint.clone().unwrap_or_else(|| self.text.clone());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
        if ui.is_rect_visible(rect) {
            paint_button(
                ui,
                rect,
                &response,
                self.variant,
                self.selected,
                galley,
                ink,
            );
        }
        match self.hint {
            Some(hint) => response.on_hover_text(hint),
            None => response,
        }
    }
}

fn paint_button(
    ui: &Ui,
    rect: Rect,
    response: &Response,
    variant: Variant,
    selected: bool,
    galley: std::sync::Arc<egui::Galley>,
    ink: Color32,
) {
    let enabled = ui.is_enabled();
    let hovered = response.hovered() && enabled;
    let pressed = (response.is_pointer_button_down_on() && enabled) || selected;
    let painter = ui.painter();
    if !enabled {
        bevel(painter, rect, c::SURFACE_2, c::LINE, None, None, false);
    } else {
        let (fill, border, hi, lo) = match variant {
            Variant::Plain => (
                if hovered || selected {
                    c::SURFACE_2_HOVER
                } else {
                    c::SURFACE_2
                },
                if selected {
                    c::ACCENT_EDGE
                } else {
                    c::LINE_STRONG
                },
                Some(c::BEVEL_HI),
                Some(c::BEVEL_LO),
            ),
            Variant::Primary => (
                if hovered { c::ACCENT_HOVER } else { c::ACCENT },
                c::ACCENT_EDGE,
                Some(c::ACCENT_HI),
                Some(c::ACCENT_EDGE),
            ),
            Variant::Danger => (
                if hovered {
                    c::DANGER_HOVER
                } else {
                    c::DANGER_BG
                },
                c::DANGER_LINE,
                None,
                Some(c::DANGER_LO),
            ),
        };
        bevel(painter, rect, fill, border, hi, lo, pressed);
    }
    let shift = if pressed && enabled { 1.0 } else { 0.0 };
    let at = rect.center() - galley.size() / 2.0 + vec2(0.0, shift - 0.5);
    painter.galley(at.round(), galley, ink);
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            0.0,
            Stroke::new(2.0, c::FOCUS),
            StrokeKind::Outside,
        );
    }
}

/// A state, as the admin's badges: a ground, a text and a square dot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Ok,
    Info,
    /// The nightlies.
    Mode,
}

impl Tone {
    pub fn colors(self) -> (Color32, Color32, Color32) {
        match self {
            Tone::Ok => (c::OK_BG, c::OK, c::OK_DOT),
            Tone::Info => (c::INFO_BG, c::INFO, c::INFO_DOT),
            Tone::Mode => (c::MODE_BG, c::MODE, c::MODE),
        }
    }
}

pub fn pill(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let (ground, ink, dot) = tone.colors();
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), theme::medium_font(12.0), ink);
    let size = vec2(galley.size().x + 8.0 + 7.0 + 6.0 + 8.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, ground);
    painter.rect_filled(
        Rect::from_min_size(
            pos2(rect.left() + 8.0, rect.center().y - 3.5),
            vec2(7.0, 7.0),
        ),
        0.0,
        dot,
    );
    painter.galley(
        pos2(rect.left() + 21.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    response
}

/// A tab of the game's header: its name, underlined in the accent colour when it is open.
pub fn tab(ui: &mut Ui, text: &str, active: bool) -> Response {
    let ink = if active { c::FG_STRONG } else { c::FG_2 };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), theme::display_font(16.0), ink);
    let size = vec2(galley.size().x + 4.0, ui.available_height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, active, text));
    let painter = ui.painter();
    let ink = if response.hovered() && !active {
        c::FG_STRONG
    } else {
        ink
    };
    painter.galley(
        pos2(rect.left() + 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    if active {
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max),
            0.0,
            c::ACCENT,
        );
    } else if response.hovered() {
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max),
            0.0,
            c::LINE,
        );
    }
    response
}

/// A box to tick.
pub fn check(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let mut response = mark(ui, *on, text, Role::CheckBox);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// One choice among several.
pub fn radio(ui: &mut Ui, chosen: bool, text: &str) -> Response {
    mark(ui, chosen, text, Role::RadioButton)
}

fn mark(ui: &mut Ui, chosen: bool, text: &str, role: Role) -> Response {
    let galley = ui.painter().layout(
        text.to_string(),
        theme::body_font(14.0),
        c::FG,
        (ui.available_width() - 26.0).max(60.0),
    );
    let size = vec2(26.0 + galley.size().x, galley.size().y.max(18.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(role, ui.is_enabled(), chosen, text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let square = Rect::from_min_size(
            pos2(
                rect.left(),
                rect.top() + (galley.size().y.min(18.0) - 18.0) / 2.0 + 1.0,
            ),
            vec2(18.0, 18.0),
        );
        let border = if response.hovered() {
            c::FG_2
        } else {
            c::LINE_STRONG
        };
        painter.rect_filled(square, 0.0, c::INSET);
        painter.rect_stroke(square, 0.0, Stroke::new(2.0, border), StrokeKind::Inside);
        if chosen {
            painter.rect_filled(square.shrink(5.0), 0.0, c::ACCENT);
        }
        if response.has_focus() {
            painter.rect_stroke(
                square.expand(2.0),
                0.0,
                Stroke::new(2.0, c::FOCUS),
                StrokeKind::Outside,
            );
        }
        painter.galley(pos2(rect.left() + 26.0, rect.top()), galley, c::FG);
    }
    response
}

/// A field to type in, sunken on the inset ground.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(RichText::new(hint).color(c::FAINT))
            .desired_width(width)
            .margin(egui::Margin::symmetric(10, 8))
            .background_color(c::INSET),
    )
}

/// The label over a field of a form.
pub fn label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::medium_font(13.0))
            .color(c::FG),
    );
}

/// A row of a menu: its text, at full width; in the danger colour for what removes.
pub fn menu_item(ui: &mut Ui, text: &str, danger: bool) -> Response {
    let width = ui.available_width().max(180.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, text));
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 0.0, c::SURFACE_2_HOVER);
    }
    painter.text(
        pos2(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        theme::body_font(14.0),
        if danger { c::DANGER } else { c::FG },
    );
    response
}

/// The frame of a menu or a dropdown.
pub fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(c::SURFACE)
        .stroke(Stroke::new(2.0, c::LINE))
        .inner_margin(4)
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(150),
        })
}

/// A plain bar of progress: a sunken track, filled with the accent colour.
pub fn progress(painter: &Painter, rect: Rect, fraction: f32) {
    painter.rect_filled(rect, 0.0, c::INSET);
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, c::LINE), StrokeKind::Inside);
    let inner = rect.shrink(3.0);
    let width = inner.width() * fraction.clamp(0.0, 1.0);
    if width >= 1.0 {
        painter.rect_filled(
            Rect::from_min_size(inner.min, vec2(width, inner.height())),
            0.0,
            c::ACCENT,
        );
    }
}

/// A small square of colour, as the dots of the admin.
pub fn dot(painter: &Painter, center: egui::Pos2, color: Color32) {
    painter.rect_filled(Rect::from_center_size(center, vec2(8.0, 8.0)), 0.0, color);
}

/// A number from `x`, `y` and `seed`, the same each time: the grain of a block.
fn grain(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) % 100
}

const fn rgb(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// One of three shades, the first the most common.
fn shade(colors: [Color32; 3], n: u32) -> Color32 {
    match n {
        0..55 => colors[0],
        55..82 => colors[1],
        _ => colors[2],
    }
}

/// The colour of the pixel `x`, `y` (0 to 7, from the top left) of `icon`.
pub fn icon_pixel(icon: BlockIcon, x: u32, y: u32) -> Color32 {
    const DIRT: [Color32; 3] = [rgb(0x86593a), rgb(0x6b4429), rgb(0x9b6c48)];
    const GRASS: [Color32; 3] = [rgb(0x5f9e3c), rgb(0x4a8530), rgb(0x76b34d)];
    const STONE: [Color32; 3] = [rgb(0x7d7873), rgb(0x67625d), rgb(0x948f89)];
    const SAND: [Color32; 3] = [rgb(0xdcc68e), rgb(0xc9b077), rgb(0xebdaa8)];
    const WOOD: [Color32; 3] = [rgb(0xb0814c), rgb(0x9c6f3f), rgb(0xc2955d)];
    const BRICK: [Color32; 3] = [rgb(0x9a4a36), rgb(0x82392a), rgb(0xae5a43)];
    const LEAVES: [Color32; 3] = [rgb(0x3f8238), rgb(0x2f6a2b), rgb(0x55a048)];
    const ICE: [Color32; 3] = [rgb(0x9fcff2), rgb(0x86bce6), rgb(0xc4e4fa)];
    const EMBER: [Color32; 3] = [rgb(0x5a2410), rgb(0xff6a1a), rgb(0xffb27a)];
    let n = grain(x, y, icon as u32 + 1);
    match icon {
        BlockIcon::Grass => {
            if y < 2 || (y == 2 && n < 50) {
                shade(GRASS, n)
            } else {
                shade(DIRT, n)
            }
        }
        BlockIcon::Dirt => shade(DIRT, n),
        BlockIcon::Stone => shade(STONE, n),
        BlockIcon::Sand => shade(SAND, n),
        BlockIcon::Planks => {
            let offset = if (y / 4).is_multiple_of(2) { 0 } else { 4 };
            if y % 4 == 3 || (x + offset) % 8 == 7 {
                rgb(0x7a552c)
            } else {
                shade(WOOD, n)
            }
        }
        BlockIcon::Brick => {
            let joint = if (y / 4).is_multiple_of(2) { 3 } else { 7 };
            if y % 4 == 3 || x == joint {
                rgb(0xc8b8a4)
            } else {
                shade(BRICK, n)
            }
        }
        BlockIcon::Leaves => {
            if n < 14 {
                rgb(0x1f461d)
            } else {
                shade(LEAVES, n)
            }
        }
        BlockIcon::Ice => {
            if (x + 8 - y) % 8 == 2 && x > 0 && y > 0 {
                rgb(0xe6f4ff)
            } else {
                shade(ICE, n)
            }
        }
        BlockIcon::Ember => match n {
            0..40 => EMBER[0],
            40..82 => EMBER[1],
            _ => EMBER[2],
        },
        BlockIcon::Crystal => {
            let gem = matches!(
                (x, y),
                (1, 1) | (2, 1) | (1, 2) | (5, 3) | (6, 3) | (5, 4) | (6, 4) | (2, 6) | (3, 6)
            );
            if gem {
                if n < 50 {
                    c::MODE
                } else {
                    rgb(0xd9c6ff)
                }
            } else {
                shade(STONE, n)
            }
        }
    }
}

/// Paints `icon` over `rect`, one square per pixel.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: BlockIcon) {
    let cell = (rect.width().min(rect.height()) / 8.0).floor().max(1.0);
    let origin = (rect.center() - vec2(cell * 4.0, cell * 4.0)).round();
    for y in 0..8 {
        for x in 0..8 {
            painter.rect_filled(
                Rect::from_min_size(
                    origin + vec2(x as f32 * cell, y as f32 * cell),
                    vec2(cell, cell),
                ),
                0.0,
                icon_pixel(icon, x, y),
            );
        }
    }
}

/// An icon in a sunken slot, `side` wide.
pub fn slot(painter: &Painter, rect: Rect, icon: BlockIcon) {
    painter.rect_filled(rect, 0.0, c::INSET);
    painter.rect_stroke(rect, 0.0, Stroke::new(2.0, c::LINE), StrokeKind::Inside);
    paint_icon(painter, rect.shrink(rect.width() * 0.18), icon);
}

/// A glyph of 8 × 8 pixels for the side bar: `#` is painted.
pub type Glyph = [&'static str; 8];

pub const GLYPH_NEWS: Glyph = [
    "########", "#......#", "#.####.#", "#......#", "#.####.#", "#.###..#", "#......#", "########",
];
pub const GLYPH_SETTINGS: Glyph = [
    "...##...", ".#.##.#.", "..####..", "###..###", "###..###", "..####..", ".#.##.#.", "...##...",
];
pub const GLYPH_FOLDER: Glyph = [
    "........", "###.....", "#..####.", "#......#", "#......#", "#......#", "########", "........",
];

pub fn paint_glyph(painter: &Painter, rect: Rect, glyph: &Glyph, color: Color32) {
    let cell = (rect.width().min(rect.height()) / 8.0).floor().max(1.0);
    let origin = (rect.center() - vec2(cell * 4.0, cell * 4.0)).round();
    for (y, row) in glyph.iter().enumerate() {
        for (x, code) in row.bytes().enumerate() {
            if code == b'#' {
                painter.rect_filled(
                    Rect::from_min_size(
                        origin + vec2(x as f32 * cell, y as f32 * cell),
                        vec2(cell, cell),
                    ),
                    0.0,
                    color,
                );
            }
        }
    }
}

/// A small square button holding a glyph: open a folder, a menu.
pub fn glyph_button(ui: &mut Ui, glyph: Option<&Glyph>, text: &str, hint: &str) -> Response {
    let size = vec2(36.0, 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), hint));
    let pressed = response.is_pointer_button_down_on();
    let painter = ui.painter();
    bevel(
        painter,
        rect,
        if response.hovered() {
            c::SURFACE_2_HOVER
        } else {
            c::SURFACE_2
        },
        c::LINE_STRONG,
        Some(c::BEVEL_HI),
        Some(c::BEVEL_LO),
        pressed,
    );
    let inner = Rect::from_center_size(rect.center() - vec2(0.0, 0.5), vec2(16.0, 16.0));
    match glyph {
        Some(glyph) => paint_glyph(painter, inner, glyph, c::FG_2),
        None => {
            painter.text(
                rect.center() - vec2(0.0, 1.0),
                egui::Align2::CENTER_CENTER,
                text,
                theme::display_font(16.0),
                c::FG,
            );
        }
    }
    response.on_hover_text(hint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_icons_look_the_same() {
        // Two icons of the same pixels could not be told apart in the picker
        let pixels = |icon| {
            (0..64)
                .map(|n| icon_pixel(icon, n % 8, n / 8))
                .collect::<Vec<_>>()
        };
        for (n, a) in BlockIcon::ALL.iter().enumerate() {
            for b in &BlockIcon::ALL[n + 1..] {
                assert_ne!(pixels(*a), pixels(*b), "{a:?} / {b:?}");
            }
        }
    }
}
