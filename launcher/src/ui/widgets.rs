//! The game's controls, painted by hand: the bevelled button, the slot of the hotbar, the lever,
//! the experience gauge, the card and the pixel icons. A bevel is a light edge at the top and the
//! left and a dark one at the bottom and the right; nothing has a rounded corner.

use egui::{
    pos2, vec2, Color32, FontId, Painter, Rect, Response, RichText, Role, Sense, Shape, Stroke,
    StrokeKind, Ui, Widget, WidgetInfo,
};

use super::theme::{self, tokens};

/// The edges of a bevel `width` wide around `rect`, over `fill` when there is one.
pub fn bevel_shape(
    rect: Rect,
    fill: Option<Color32>,
    hi: Color32,
    lo: Color32,
    width: f32,
) -> Shape {
    let mut shapes = Vec::with_capacity(5);
    if let Some(fill) = fill {
        shapes.push(Shape::rect_filled(rect, 0.0, fill));
    }
    let w = width;
    for (edge, color) in [
        (
            Rect::from_min_max(rect.min, pos2(rect.max.x - w, rect.min.y + w)),
            hi,
        ),
        (
            Rect::from_min_max(rect.min, pos2(rect.min.x + w, rect.max.y - w)),
            hi,
        ),
        (
            Rect::from_min_max(pos2(rect.min.x + w, rect.max.y - w), rect.max),
            lo,
        ),
        (
            Rect::from_min_max(pos2(rect.max.x - w, rect.min.y + w), rect.max),
            lo,
        ),
    ] {
        shapes.push(Shape::rect_filled(edge, 0.0, color));
    }
    Shape::Vec(shapes)
}

/// A raised surface: the game's buttons and panels.
pub fn raised(painter: &Painter, rect: Rect, fill: Color32) {
    let k = tokens();
    painter.add(bevel_shape(
        rect,
        Some(fill),
        k.bevel_hi,
        k.bevel_lo,
        k.bevel_width,
    ));
}

/// A sunken surface: the slots, the fields, the tracks of the gauges.
pub fn sunken(painter: &Painter, rect: Rect, fill: Color32) {
    painter.add(sunken_shape(rect, fill));
}

fn sunken_shape(rect: Rect, fill: Color32) -> Shape {
    let k = tokens();
    bevel_shape(
        rect,
        Some(fill),
        k.bevel_lo,
        theme::mix(k.slot, k.bevel_hi, 0.45),
        k.bevel_width,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// A panel over the world: raised, as the game's.
    Raised,
    /// A card of a grid: sunken, in a light ring.
    Card,
    /// A panel over a picture: the panel colour, translucent.
    Glass,
    /// A warning: raised, in the colour of danger.
    Danger,
}

/// Draws `add` on a surface with `margin` around it.
pub fn surface<R>(
    ui: &mut Ui,
    kind: Surface,
    margin: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let behind = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(margin).show(ui, add);
    let rect = inner.response.rect;
    ui.painter().set(behind, surface_shape(rect, kind));
    inner
}

pub fn surface_shape(rect: Rect, kind: Surface) -> Shape {
    let k = tokens();
    match kind {
        Surface::Raised => bevel_shape(rect, Some(k.raise), k.bevel_hi, k.bevel_lo, k.bevel_width),
        Surface::Card => Shape::Vec(vec![
            Shape::rect_filled(rect.expand(k.bevel_width), 0.0, k.bevel_hi),
            sunken_shape(rect, k.slot),
        ]),
        Surface::Glass => bevel_shape(
            rect,
            Some(theme::alpha(k.panel, 0.86)),
            theme::alpha(k.bevel_hi, 0.9),
            k.bevel_lo,
            k.bevel_width,
        ),
        Surface::Danger => bevel_shape(
            rect,
            Some(theme::danger_surface()),
            theme::mix(k.danger, k.bevel_hi, 0.5),
            k.bevel_lo,
            k.bevel_width,
        ),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    /// The main action of a screen, in the ember colour.
    Accent,
    /// An action that removes something.
    Danger,
}

/// The game's bevelled button.
pub struct Button {
    text: String,
    font: FontId,
    tone: Tone,
    min_size: egui::Vec2,
    padding: egui::Vec2,
    selected: bool,
    left: bool,
}

impl Button {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            font: FontId::proportional(14.0),
            tone: Tone::Normal,
            min_size: vec2(0.0, 30.0),
            padding: vec2(14.0, 6.0),
            selected: false,
            left: false,
        }
    }
    pub fn accent(text: impl Into<String>) -> Self {
        Self::new(text).tone(Tone::Accent)
    }
    pub fn danger(text: impl Into<String>) -> Self {
        Self::new(text).tone(Tone::Danger)
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// In the pixel font, as the game writes its verbs.
    pub fn pixel(mut self, size: f32) -> Self {
        self.font = theme::pixel_font(size);
        self
    }
    pub fn small(mut self) -> Self {
        self.font = FontId::proportional(13.0);
        self.min_size.y = 26.0;
        self.padding = vec2(10.0, 4.0);
        self
    }
    pub fn min_size(mut self, size: egui::Vec2) -> Self {
        self.min_size = size;
        self
    }
    /// Its text at the left, as a row of a list.
    pub fn left(mut self) -> Self {
        self.left = true;
        self
    }
    /// Drawn pressed in: the chosen one of a group.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let k = tokens();
        let enabled = ui.is_enabled();
        let ink = match self.tone {
            Tone::Accent => theme::on_accent(),
            _ => k.text,
        };
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.clone(), self.font.clone(), ink);
        let size = (galley.size() + self.padding * 2.0).max(self.min_size);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &self.text));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let hovered = response.hovered() && enabled;
        let pressed = (response.is_pointer_button_down_on() && enabled) || self.selected;
        let (fill, hi, lo) = match self.tone {
            Tone::Normal => (
                if hovered || self.selected {
                    k.raise_hover
                } else {
                    k.raise
                },
                k.bevel_hi,
                k.bevel_lo,
            ),
            Tone::Accent => (
                if hovered {
                    theme::mix(k.accent, k.accent_hi, 0.35)
                } else {
                    k.accent
                },
                k.accent_hi,
                k.accent_lo,
            ),
            Tone::Danger => (
                if hovered { k.danger_hover } else { k.danger },
                theme::mix(k.danger, Color32::WHITE, 0.35),
                theme::mix(k.danger, Color32::BLACK, 0.55),
            ),
        };
        let (hi, lo) = if pressed { (lo, hi) } else { (hi, lo) };
        let dim = |c: Color32| {
            if enabled {
                c
            } else {
                theme::alpha(c, k.disabled_alpha)
            }
        };
        let painter = ui.painter();
        painter.add(bevel_shape(
            rect,
            Some(dim(fill)),
            dim(hi),
            dim(lo),
            k.bevel_width,
        ));
        if self.selected && self.tone == Tone::Normal {
            painter.rect_stroke(
                rect.shrink(k.bevel_width),
                0.0,
                Stroke::new(2.0, k.accent),
                StrokeKind::Inside,
            );
        }
        let shift = if pressed {
            vec2(0.0, 1.0)
        } else {
            egui::Vec2::ZERO
        };
        let at = if self.left {
            egui::pos2(
                rect.left() + self.padding.x,
                rect.center().y - galley.size().y / 2.0,
            )
        } else {
            rect.center() - galley.size() / 2.0
        } + shift;
        painter.galley(at.round(), galley, dim(ink));
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                0.0,
                Stroke::new(2.0, k.accent_hi),
                StrokeKind::Outside,
            );
        }
        response
    }
}

/// A picture of 8 × 8 pixels, a row per text: `.` is empty, each letter a colour of `paint`.
pub type Icon = [&'static str; 8];

pub const ICON_PLAY: Icon = [
    "........", ".aa.....", ".aaaa...", ".aaaaaa.", ".aaaaaa.", ".aaaa...", ".aa.....", "........",
];
pub const ICON_CHEST: Icon = [
    "........", ".ffffff.", "fafffffa", "ffffffff", "aaaabaaa", "ffffffff", "fafffffa", ".ffffff.",
];
pub const ICON_LAYERS: Icon = [
    "dddddddd", "ffdfffff", "ffffffff", "gggggggg", "ggcgggcg", "gggggggg", "cccccccc", "cccccccc",
];
pub const ICON_BOOK: Icon = [
    "........", ".bbbbbb.", ".bccccb.", ".bbbbbb.", ".bccccb.", ".bbbbbb.", ".bcccbb.", ".bbbbbb.",
];
pub const ICON_GEAR: Icon = [
    "...gg...", ".g.gg.g.", "..gggg..", "ggg..ggg", "ggg..ggg", "..gggg..", ".g.gg.g.", "...gg...",
];

fn paint(code: u8) -> Option<Color32> {
    let k = tokens();
    Some(match code {
        b'a' => k.accent,
        b'b' => k.text,
        b'c' => k.bevel_hi,
        b'd' => k.ok,
        b'e' => k.experience,
        b'f' => k.earth(1),
        b'g' => k.muted,
        _ => return None,
    })
}

/// Paints `icon` over `rect`, one square per pixel.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: &Icon) {
    let cell = rect.width().min(rect.height()) / 8.0;
    let origin = rect.center() - vec2(cell * 4.0, cell * 4.0);
    for (y, row) in icon.iter().enumerate() {
        for (x, code) in row.bytes().enumerate() {
            if let Some(color) = paint(code) {
                let min = origin + vec2(x as f32 * cell, y as f32 * cell);
                painter.rect_filled(
                    Rect::from_min_size(min.round(), vec2(cell, cell).round()),
                    0.0,
                    color,
                );
            }
        }
    }
}

/// A slot of the hotbar: an icon, the key that chooses it and what it opens, written under it.
pub fn slot(
    ui: &mut Ui,
    size: egui::Vec2,
    icon: &Icon,
    key: &str,
    label: &str,
    selected: bool,
) -> Response {
    let k = tokens();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    let fill = if selected {
        theme::mix(k.slot, k.raise_hover, 0.45)
    } else if response.hovered() {
        theme::mix(k.slot, k.raise, 0.6)
    } else {
        k.slot
    };
    sunken(painter, rect, fill);
    let icon_side = 26.0;
    let icon_rect = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 8.0 + icon_side / 2.0),
        vec2(icon_side, icon_side),
    );
    paint_icon(painter, icon_rect, icon);
    painter.text(
        rect.left_top() + vec2(5.0, 3.0),
        egui::Align2::LEFT_TOP,
        key,
        theme::pixel_font(11.0),
        k.muted,
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 7.0),
        egui::Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(12.5),
        if selected {
            k.accent_hi
        } else {
            theme::mix(k.muted, k.text, 0.5)
        },
    );
    if selected {
        painter.rect_stroke(rect, 0.0, Stroke::new(3.0, k.accent), StrokeKind::Inside);
    }
    response
}

/// The lever of a setting: off to the left, on to the right in green. Flips `on` when clicked.
pub fn lever(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let k = tokens();
    let (rect, mut response) = ui.allocate_exact_size(vec2(52.0, 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let track = if *on {
            theme::mix(k.slot, k.ok, 0.25)
        } else {
            k.slot
        };
        sunken(painter, rect, track);
        let side = rect.height() - 6.0;
        let x = if *on {
            rect.right() - 3.0 - side
        } else {
            rect.left() + 3.0
        };
        let knob = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(side, side));
        if *on {
            painter.add(bevel_shape(
                knob,
                Some(if response.hovered() { k.ok_hover } else { k.ok }),
                theme::mix(k.ok, Color32::WHITE, 0.45),
                theme::mix(k.ok, Color32::BLACK, 0.5),
                k.bevel_width,
            ));
        } else {
            raised(
                painter,
                knob,
                if response.hovered() {
                    k.raise_hover
                } else {
                    k.raise
                },
            );
        }
    }
    response
}

/// The experience bar of the game: a sunken track, filled `fraction` of the way.
pub fn paint_gauge(painter: &Painter, rect: Rect, fraction: f32) {
    let k = tokens();
    sunken(painter, rect, k.slot);
    let inner = rect.shrink(k.bevel_width);
    let fill = Rect::from_min_size(
        inner.min,
        vec2(inner.width() * fraction.clamp(0.0, 1.0), inner.height()),
    );
    if fill.width() >= 1.0 {
        painter.rect_filled(fill, 0.0, k.experience);
        let edge = (inner.height() / 4.0).clamp(1.0, k.bevel_width);
        painter.rect_filled(
            Rect::from_min_size(fill.min, vec2(fill.width(), edge)),
            0.0,
            k.experience_hi,
        );
        painter.rect_filled(
            Rect::from_min_max(pos2(fill.min.x, fill.max.y - edge), fill.max),
            0.0,
            k.experience_lo,
        );
    }
}

pub fn gauge(ui: &mut Ui, fraction: f32, size: egui::Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    paint_gauge(ui.painter(), rect, fraction);
    response
}

/// A choice among several, as a radio button would be: a sunken square, filled when chosen.
pub fn choice(ui: &mut Ui, chosen: bool, text: impl Into<String>) -> Response {
    mark(ui, chosen, text.into(), Role::RadioButton)
}

/// A box to tick.
pub fn check(ui: &mut Ui, on: &mut bool, text: impl Into<String>) -> Response {
    let mut response = mark(ui, *on, text.into(), Role::CheckBox);
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

fn mark(ui: &mut Ui, chosen: bool, text: String, kind: Role) -> Response {
    let k = tokens();
    let galley = ui.painter().layout(
        text.clone(),
        FontId::proportional(14.0),
        k.text,
        (ui.available_width() - 26.0).max(60.0),
    );
    let size = vec2(26.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(kind, true, chosen, &text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let square = Rect::from_min_size(pos2(rect.left(), rect.top() + 1.0), vec2(18.0, 18.0));
        sunken(
            painter,
            square,
            if response.hovered() {
                theme::mix(k.slot, k.raise, 0.6)
            } else {
                k.slot
            },
        );
        if chosen {
            painter.rect_filled(square.shrink(5.0), 0.0, k.accent);
        }
        painter.galley(pos2(rect.left() + 26.0, rect.top() + 1.0), galley, k.text);
    }
    response
}

/// A small label: a channel, a state.
pub fn tag(ui: &mut Ui, text: impl Into<String>, fill: Color32, ink: Color32) -> Response {
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text.into()).color(ink).size(11.5));
        })
        .response
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TagKind {
    Plain,
    Stable,
    Nightly,
    Official,
    Good,
}

/// A tag in the colours of what it names.
pub fn kind_tag(ui: &mut Ui, text: impl Into<String>, kind: TagKind) -> Response {
    let k = tokens();
    let (fill, ink) = match kind {
        TagKind::Plain => (theme::mix(k.slot, k.raise, 0.8), k.muted),
        TagKind::Stable => (theme::mix(k.panel, k.accent, 0.14), k.accent_hi),
        TagKind::Nightly => (theme::mix(k.panel, k.experience, 0.16), k.experience_hi),
        TagKind::Official => (
            theme::mix(k.panel, k.ok, 0.2),
            theme::mix(k.ok, k.text, 0.5),
        ),
        TagKind::Good => (theme::mix(k.panel, k.ok, 0.2), k.ok_hover),
    };
    tag(ui, text, fill, ink)
}

/// Paints a bevel over the edges of an area whose layer is `layer`: what a modal window's frame
/// cannot draw.
pub fn bevel_over(ctx: &egui::Context, layer: egui::LayerId, rect: Rect) {
    let k = tokens();
    ctx.layer_painter(layer).add(bevel_shape(
        rect,
        None,
        k.bevel_hi,
        k.bevel_lo,
        k.bevel_width,
    ));
}
