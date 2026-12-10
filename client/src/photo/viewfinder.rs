//! The viewfinder: a camera in hand, the right button raises it to the eye and lowers it. Raised,
//! the screen shows its 3:2 frame and nothing of the HUD; the eye's camera sees through its lens
//! (`Zoom::lens`), the wheel turns its focal length and the keys 1 to 6 load a film, in place of
//! the hotbar's.

use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::ui::UiTargetCamera;
use bevy::window::PrimaryWindow;
use shared::players::{Inventory, Player};
use shared::world::photos::{focal_fov, Film, DEFAULT_FOCAL, PRINT_HEIGHT, PRINT_WIDTH};
use shared::world::{ItemId, ItemStack};
use shared::MAX_INVENTORY_SLOTS;

use crate::audio::PlayNamedSound;
use crate::camera::staging::CameraAway;
use crate::camera::Zoom;
use crate::i18n::{tr, trf};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::assets::{load_font, MONO_FONT_PATH};
use crate::ui::hud::hotbar::{hotbar_key_index, Hotbar};
use crate::ui::hud::UIMode;
use crate::ui::theme;
use crate::ui::widgets::hints::key_cap;
use crate::ui::widgets::scroll::scroll_steps;

/// The focal lengths the wheel steps through, in mm: the primes of a 35 mm camera.
pub const FOCALS: [u16; 10] = [18, 24, 28, 35, 50, 70, 85, 105, 135, 200];

/// Over the HUD, which hides under it, and under the toasts.
const VIEWFINDER_Z: i32 = 30;
/// The colour of the dark outside the frame.
const MASK: Color = Color::srgba(0.02, 0.02, 0.03, 0.72);
/// The colour of the lines and the texts of the viewfinder: a warm white.
const INK: Color = Color::srgba(0.98, 0.94, 0.86, 0.92);
/// The colour of the thirds of the frame.
const THIRDS: Color = Color::srgba(0.98, 0.94, 0.86, 0.16);
/// The colour of the film loaded among the films.
const LOADED: Color = Color::srgb(1.0, 0.68, 0.26);
/// The length and the thickness of the arms of the corners of the frame, in logical px.
const CORNER: f32 = 34.0;
const STROKE: f32 = 2.0;
/// How long the blind takes to open after a raise and after a shot, in seconds.
const RAISE_BLIND: f32 = 0.16;
const SHOT_BLIND: f32 = 0.2;
/// How long the viewfinder tells something, and the print just shot shows, in seconds.
const NOTICE_TIME: f32 = 2.5;
const PREVIEW_TIME: f32 = 3.0;
/// The width of the picture of the print just shot, in logical px.
const PREVIEW_WIDTH: f32 = 210.0;

/// The camera of the local player: raised or not, its focal length and its film, which stay
/// from a raise to the next, and the shot being taken.
#[derive(Resource)]
pub struct Viewfinder {
    raised: bool,
    pub focal: u16,
    pub film: Film,
    /// When it was raised, on the real clock, in seconds.
    raised_at: f32,
    /// When the last shot was taken.
    pub(super) shot_at: Option<f32>,
    /// The frames the shot being taken has waited for the screen; `None` between shots.
    pub(super) exposing: Option<u32>,
    /// What the viewfinder tells, and since when.
    notice: Option<(String, f32)>,
    /// The picture of the print just shot, and since when.
    pub(super) preview: Option<(Handle<Image>, f32)>,
}

impl Default for Viewfinder {
    fn default() -> Self {
        Self {
            raised: false,
            focal: DEFAULT_FOCAL,
            film: Film::default(),
            raised_at: 0.0,
            shot_at: None,
            exposing: None,
            notice: None,
            preview: None,
        }
    }
}

impl Viewfinder {
    /// Whether the camera is at the eye: the wheel and the number keys are its, not the
    /// hotbar's.
    pub fn raised(&self) -> bool {
        self.raised
    }

    /// Shows `text` in the viewfinder from `now`.
    pub(super) fn tell(&mut self, text: String, now: f32) {
        self.notice = Some((text, now));
    }
}

/// The 3:2 frame of the viewfinder in a window of `size`: the largest one, centred.
pub fn frame_rect(size: Vec2) -> Rect {
    let aspect = PRINT_WIDTH as f32 / PRINT_HEIGHT as f32;
    let frame = if size.x >= size.y * aspect {
        Vec2::new(size.y * aspect, size.y)
    } else {
        Vec2::new(size.x, size.x / aspect)
    };
    Rect::from_center_size(size / 2.0, frame)
}

/// The vertical field of view the eye's camera takes in a window of `size` so that the frame of
/// the viewfinder sees that of the lens `focal`.
pub fn projection_fov(focal: u16, size: Vec2) -> f32 {
    let lens = focal_fov(f32::from(focal));
    let frame = frame_rect(size);
    2.0 * ((lens / 2.0).tan() * size.y / frame.height().max(1.0)).atan()
}

/// The focal length `steps` primes from `focal` (toward the longer ones when positive), within
/// `FOCALS`.
pub fn step_focal(focal: u16, steps: i32) -> u16 {
    let nearest = FOCALS
        .iter()
        .enumerate()
        .min_by_key(|(_, prime)| prime.abs_diff(focal))
        .map_or(0, |(index, _)| index as i32);
    FOCALS[(nearest + steps).clamp(0, FOCALS.len() as i32 - 1) as usize]
}

/// Whether the selected slot of the hotbar holds a camera.
pub fn holds_camera(inventory: &Inventory, hotbar: Option<&Hotbar>) -> bool {
    hotbar
        .and_then(|hotbar| inventory.inner.get(&hotbar.selected))
        .is_some_and(|stack| stack.item_id == ItemId::Camera)
}

/// The paper of `inventory`, on which the prints are printed.
pub fn paper(inventory: &Inventory) -> u32 {
    (0..MAX_INVENTORY_SLOTS)
        .filter_map(|slot| inventory.inner.get(&slot))
        .filter(|stack: &&ItemStack| stack.item_id == ItemId::Paper)
        .map(|stack| stack.nb)
        .sum()
}

pub(super) fn sound(name: &str, volume: f32, pitch: Option<f32>) -> PlayNamedSound {
    PlayNamedSound {
        name: name.to_string(),
        at: None,
        volume,
        pitch,
    }
}

/// The right button raises the camera in hand and lowers it; it is lowered when it leaves the
/// hand, when a screen opens, at death and when the eye's camera goes elsewhere. Raised, the eye
/// sees through its lens.
#[allow(clippy::too_many_arguments)]
pub fn raise_and_lower(
    mouse: Res<ButtonInput<MouseButton>>,
    ui_mode: Res<UIMode>,
    inventory: Res<Inventory>,
    hotbar: Query<&Hotbar>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    away: Res<CameraAway>,
    window: Query<&Window, With<PrimaryWindow>>,
    time: Res<Time<Real>>,
    mut viewfinder: ResMut<Viewfinder>,
    mut zoom: ResMut<Zoom>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let able = player
        .single()
        .is_ok_and(|player| !player.is_dead() && player.sleeping.is_none());
    let holds = able
        && *ui_mode == UIMode::Closed
        && !away.0
        && holds_camera(&inventory, hotbar.single().ok());
    let raised = holds && (viewfinder.raised != mouse.just_pressed(MouseButton::Right));
    if raised != viewfinder.raised {
        viewfinder.raised = raised;
        viewfinder.raised_at = time.elapsed_secs();
        viewfinder.preview = None;
        viewfinder.notice = None;
        let name = if raised {
            "camera/raise"
        } else {
            "camera/lower"
        };
        sounds.write(sound(name, 0.8, None));
    }
    let lens = window
        .single()
        .ok()
        .filter(|_| raised)
        .map(|window| projection_fov(viewfinder.focal, window.size()));
    if zoom.lens != lens {
        zoom.lens = lens;
    }
}

/// While the camera is raised, the wheel turns its focal length and the keys 1 to 6 load its
/// films.
pub fn turn_the_rings(
    mut scroll: MessageReader<MouseWheel>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut remainder: Local<f32>,
    mut viewfinder: ResMut<Viewfinder>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    if !viewfinder.raised {
        scroll.clear();
        *remainder = 0.0;
        return;
    }
    let steps: i32 = scroll
        .read()
        .map(|event| scroll_steps(&mut remainder, event.unit, event.y))
        .sum();
    let focal = step_focal(viewfinder.focal, steps);
    if focal != viewfinder.focal {
        viewfinder.focal = focal;
        // the ring clicks higher toward the long lenses
        let rank = FOCALS.iter().position(|&f| f == focal).unwrap_or(0) as f32;
        let pitch = 0.85 + rank / FOCALS.len() as f32 * 0.4;
        sounds.write(sound("camera/zoom", 0.7, Some(pitch)));
    }
    let film = hotbar_key_index(&keyboard).and_then(|index| Film::ALL.get(index as usize));
    if let Some(&film) = film.filter(|&&film| film != viewfinder.film) {
        viewfinder.film = film;
        sounds.write(sound("camera/film", 0.8, None));
    }
}

/// A part of the viewfinder that `draw_viewfinder` places.
#[derive(Component, Clone, Copy, PartialEq)]
pub(crate) enum Part {
    Root,
    Mask(Side),
    Frame,
    Preview,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

/// A text of the viewfinder.
#[derive(Component, Clone, Copy, PartialEq)]
pub(super) enum Readout {
    Focal,
    Film,
    Paper,
    Notice,
}

/// The chip of a film, by its rank in `Film::ALL`.
#[derive(Component)]
pub(super) struct FilmChip(usize);

/// The black over the whole viewfinder, which opens after a raise and after a shot.
#[derive(Component)]
pub(super) struct Blind;

/// The picture of the print just shot.
#[derive(Component)]
pub(super) struct PreviewPicture;

/// The nodes of the HUD the viewfinder hid from the drawing of a frame.
#[derive(Resource, Default)]
pub struct HiddenHud(Vec<Entity>);

fn absolute() -> Node {
    Node {
        position_type: PositionType::Absolute,
        ..default()
    }
}

pub fn spawn_viewfinder(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.init_resource::<HiddenHud>();
    let font = load_font(&asset_server);
    let glyphs: Handle<Font> = asset_server.load(MONO_FONT_PATH);
    let text = |size: f32, colour: Color| {
        (
            TextFont {
                font: font.clone().into(),
                font_size: px(size).into(),
                ..default()
            },
            TextColor(colour),
            Pickable::IGNORE,
        )
    };
    let ink = |node: Node| (node, BackgroundColor(INK), Pickable::IGNORE);
    let root = commands
        .spawn((
            Part::Root,
            Name::new("Viewfinder"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                display: Display::None,
                ..default()
            },
            GlobalZIndex(VIEWFINDER_Z),
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();
    for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
        commands.spawn((
            Part::Mask(side),
            absolute(),
            BackgroundColor(MASK),
            Pickable::IGNORE,
            ChildOf(root),
        ));
    }
    let frame = commands
        .spawn((Part::Frame, absolute(), Pickable::IGNORE, ChildOf(root)))
        .id();
    // The thirds
    for third in [1.0 / 3.0, 2.0 / 3.0] {
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(third * 100.0),
                width: px(1),
                height: percent(100),
                ..default()
            },
            BackgroundColor(THIRDS),
            Pickable::IGNORE,
            ChildOf(frame),
        ));
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                top: percent(third * 100.0),
                height: px(1),
                width: percent(100),
                ..default()
            },
            BackgroundColor(THIRDS),
            Pickable::IGNORE,
            ChildOf(frame),
        ));
    }
    // The corners: an arm across and an arm up each, set in from the edges
    let inset = px(theme::space_m());
    for (left, top) in [(true, true), (false, true), (true, false), (false, false)] {
        for across in [true, false] {
            let mut node = Node {
                position_type: PositionType::Absolute,
                width: px(if across { CORNER } else { STROKE }),
                height: px(if across { STROKE } else { CORNER }),
                ..default()
            };
            if left {
                node.left = inset;
            } else {
                node.right = inset;
            }
            if top {
                node.top = inset;
            } else {
                node.bottom = inset;
            }
            commands.spawn((ink(node), ChildOf(frame)));
        }
    }
    // The mark of the middle
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(18),
            height: px(18),
            border: UiRect::all(px(1)),
            ..default()
        },
        UiTransform::from_translation(Val2::percent(-50., -50.)),
        BorderColor::all(INK),
        Pickable::IGNORE,
        ChildOf(frame),
    ));
    // The keys, along the top of the frame
    let hints = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(theme::space_m() + theme::space_s()),
                width: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(frame),
        ))
        .id();
    for (keys, action) in [
        ("LMB", "photo.hint.shoot"),
        ("Wheel", "photo.hint.zoom"),
        ("1-6", "photo.hint.film"),
        ("RMB", "photo.hint.lower"),
    ] {
        commands.spawn((key_cap(keys, font.clone(), glyphs.clone()), ChildOf(hints)));
        commands.spawn((
            Text::new(tr(action)),
            text(theme::font_s(), INK),
            Node {
                margin: UiRect::right(px(theme::space_m())),
                ..default()
            },
            ChildOf(hints),
        ));
    }
    // What the viewfinder tells, over the readouts
    let notice = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(theme::space_xxl() + theme::space_l()),
                width: percent(100),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(frame),
        ))
        .id();
    commands.spawn((
        Readout::Notice,
        Text::new(""),
        text(theme::font_m(), LOADED),
        ChildOf(notice),
    ));
    // The readouts, along the bottom of the frame: the lens, the films, the paper
    let readouts = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(theme::space_m() + theme::space_s()),
                left: px(theme::space_xl()),
                right: px(theme::space_xl()),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(frame),
        ))
        .id();
    commands.spawn((
        Readout::Focal,
        Text::new(""),
        text(theme::font_xl(), INK),
        ChildOf(readouts),
    ));
    let films = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(readouts),
        ))
        .id();
    commands.spawn((
        Readout::Film,
        Text::new(""),
        text(theme::font_m(), INK),
        ChildOf(films),
    ));
    let chips = commands
        .spawn((
            Node {
                column_gap: px(theme::space_xs()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(films),
        ))
        .id();
    for (rank, _) in Film::ALL.iter().enumerate() {
        commands.spawn((
            FilmChip(rank),
            Node {
                min_width: px(22),
                justify_content: JustifyContent::Center,
                padding: UiRect::axes(px(theme::space_xs()), px(1)),
                border: UiRect::all(px(1)),
                ..default()
            },
            BorderColor::all(INK),
            BackgroundColor(Color::NONE),
            Pickable::IGNORE,
            ChildOf(chips),
            children![(
                Text::new((rank + 1).to_string()),
                text(theme::font_s(), INK)
            )],
        ));
    }
    commands.spawn((
        Readout::Paper,
        Text::new(""),
        text(theme::font_m(), INK),
        ChildOf(readouts),
    ));
    // The print just shot, rising at the bottom right of the frame
    commands.spawn((
        Part::Preview,
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::space_xl()),
            padding: UiRect {
                left: px(6),
                right: px(6),
                top: px(6),
                bottom: px(20),
            },
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgb(0.96, 0.95, 0.91)),
        Pickable::IGNORE,
        ChildOf(frame),
        children![(
            PreviewPicture,
            ImageNode::default(),
            Node {
                width: px(PREVIEW_WIDTH),
                height: px(PREVIEW_WIDTH * PRINT_HEIGHT as f32 / PRINT_WIDTH as f32),
                ..default()
            },
            Pickable::IGNORE,
        )],
    ));
    commands.spawn((
        Blind,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::NONE),
        Pickable::IGNORE,
        ChildOf(root),
    ));
}

fn set_node(node: &mut Mut<Node>, left: Val, top: Val, width: Val, height: Val) {
    if node.left != left || node.top != top || node.width != width || node.height != height {
        node.left = left;
        node.top = top;
        node.width = width;
        node.height = height;
    }
}

/// How far the blind is closed `since` seconds after it started opening over `time` seconds.
fn blind(since: f32, time: f32) -> f32 {
    let open = (since / time).clamp(0.0, 1.0);
    1.0 - open * open
}

/// Shows the viewfinder while the camera is raised: its frame fitted to the window, its
/// readouts, what it tells, the print just shot, and its blind.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_viewfinder(
    viewfinder: Res<Viewfinder>,
    inventory: Res<Inventory>,
    window: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    time: Res<Time<Real>>,
    mut parts: Query<(&Part, &mut Node)>,
    mut readouts: Query<(&Readout, &mut Text)>,
    mut chips: Query<(&FilmChip, &mut BackgroundColor), Without<Blind>>,
    mut blinds: Query<&mut BackgroundColor, With<Blind>>,
    mut pictures: Query<&mut ImageNode, With<PreviewPicture>>,
) {
    let raised = viewfinder.raised;
    for (part, mut node) in &mut parts {
        if *part == Part::Root {
            let display = if raised { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
        }
    }
    let Some(window) = window.single().ok().filter(|_| raised) else {
        return;
    };
    let now = time.elapsed_secs();
    let size = Vec2::new(window.width(), window.height()) / ui_scale.0;
    let frame = frame_rect(size);
    let preview = viewfinder
        .preview
        .as_ref()
        .filter(|(_, at)| now - at < PREVIEW_TIME);
    for (part, mut node) in &mut parts {
        match part {
            Part::Root => {}
            Part::Mask(Side::Top) => {
                set_node(&mut node, px(0), px(0), percent(100), px(frame.min.y))
            }
            Part::Mask(Side::Bottom) => set_node(
                &mut node,
                px(0),
                px(frame.max.y),
                percent(100),
                px(size.y - frame.max.y),
            ),
            Part::Mask(Side::Left) => set_node(
                &mut node,
                px(0),
                px(frame.min.y),
                px(frame.min.x),
                px(frame.height()),
            ),
            Part::Mask(Side::Right) => set_node(
                &mut node,
                px(frame.max.x),
                px(frame.min.y),
                px(size.x - frame.max.x),
                px(frame.height()),
            ),
            Part::Frame => set_node(
                &mut node,
                px(frame.min.x),
                px(frame.min.y),
                px(frame.width()),
                px(frame.height()),
            ),
            Part::Preview => {
                let display = if preview.is_some() {
                    Display::Flex
                } else {
                    Display::None
                };
                if node.display != display {
                    node.display = display;
                }
                // It rises from under the frame, stays, and sinks again
                let since = preview.map_or(0.0, |(_, at)| now - at);
                let rise = (since / 0.35).min(1.0);
                let sink = ((since - (PREVIEW_TIME - 0.35)) / 0.35).clamp(0.0, 1.0);
                let out = (1.0 - rise * (2.0 - rise)) + sink * sink;
                let bottom = px(theme::space_xxl() * 2.0 - out * 260.0);
                if node.bottom != bottom {
                    node.bottom = bottom;
                }
            }
        }
    }
    if let Some((picture, _)) = preview {
        for mut image in &mut pictures {
            if image.image != *picture {
                image.image = picture.clone();
            }
        }
    }
    let paper = if inventory.in_creative {
        tr("photo.paper_free").to_string()
    } else {
        match paper(&inventory) {
            0 => tr("photo.paper_none").to_string(),
            count => trf("photo.paper", &[("count", &count)]),
        }
    };
    let notice = viewfinder
        .notice
        .as_ref()
        .filter(|(_, at)| now - at < NOTICE_TIME)
        .map_or("", |(text, _)| text.as_str());
    for (readout, mut text) in &mut readouts {
        let wanted = match readout {
            Readout::Focal => trf("photo.focal", &[("focal", &viewfinder.focal)]),
            Readout::Film => tr(&format!("photo.film.{}", viewfinder.film.key())).to_string(),
            Readout::Paper => paper.clone(),
            Readout::Notice => notice.to_string(),
        };
        if text.0 != wanted {
            text.0 = wanted;
        }
    }
    for (chip, mut background) in &mut chips {
        let loaded = Film::ALL.get(chip.0) == Some(&viewfinder.film);
        background.set_if_neq(BackgroundColor(if loaded {
            LOADED.with_alpha(0.55)
        } else {
            Color::NONE
        }));
    }
    let closed = blind(now - viewfinder.raised_at, RAISE_BLIND).max(
        viewfinder
            .shot_at
            .map_or(0.0, |at| blind(now - at, SHOT_BLIND)),
    );
    for mut background in &mut blinds {
        background.set_if_neq(BackgroundColor(Color::BLACK.with_alpha(closed * 0.92)));
    }
}

/// While the camera is raised, hides the HUD from the drawing of the frame, and the viewfinder
/// too while a shot is taken: the screen shows what the shot will. It runs once the visibility
/// of the frame is known, so that no system that shows or hides a part of the HUD later in the
/// frame (the menus', the reticle's, the chat's) shows it again.
#[allow(clippy::type_complexity)]
pub fn hide_the_hud(
    viewfinder: Res<Viewfinder>,
    mut hidden: ResMut<HiddenHud>,
    roots: Query<(Entity, Option<&Part>), (With<Node>, Without<ChildOf>, Without<UiTargetCamera>)>,
    children: Query<&Children>,
    mut drawn: Query<&mut InheritedVisibility, With<Node>>,
) {
    if !viewfinder.raised {
        return;
    }
    for (root, part) in &roots {
        if part == Some(&Part::Root) && viewfinder.exposing.is_none() {
            continue;
        }
        for node in std::iter::once(root).chain(children.iter_descendants(root)) {
            if let Ok(mut visibility) = drawn.get_mut(node) {
                if visibility.get() {
                    *visibility = InheritedVisibility::HIDDEN;
                    hidden.0.push(node);
                }
            }
        }
    }
}

/// Gives the HUD back what `hide_the_hud` hid, before the frame's systems: the visibility of a
/// node is worked out again only when it changes.
pub fn show_the_hud_again(
    hidden: Option<ResMut<HiddenHud>>,
    mut drawn: Query<&mut InheritedVisibility>,
) {
    let Some(mut hidden) = hidden.filter(|hidden| !hidden.0.is_empty()) else {
        return;
    };
    for node in hidden.0.drain(..) {
        if let Ok(mut visibility) = drawn.get_mut(node) {
            *visibility = InheritedVisibility::VISIBLE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_is_the_largest_three_by_two_inside_the_window_and_centred() {
        for size in [
            Vec2::new(1920.0, 1080.0),
            Vec2::new(800.0, 600.0),
            Vec2::new(1000.0, 400.0),
            Vec2::new(600.0, 900.0),
        ] {
            let frame = frame_rect(size);
            assert!(
                (frame.width() / frame.height() - 1.5).abs() < 1e-4,
                "{size}"
            );
            assert!(frame.min.x >= -1e-3 && frame.min.y >= -1e-3, "{size}");
            assert!(
                frame.max.x <= size.x + 1e-3 && frame.max.y <= size.y + 1e-3,
                "{size}"
            );
            // it touches two opposite sides of the window
            let touches =
                (frame.width() - size.x).abs() < 1e-3 || (frame.height() - size.y).abs() < 1e-3;
            assert!(touches, "{size}");
            assert!((frame.center() - size / 2.0).length() < 1e-3, "{size}");
        }
    }

    #[test]
    fn the_frame_sees_the_field_of_its_lens_in_every_window() {
        for size in [Vec2::new(1920.0, 1080.0), Vec2::new(800.0, 600.0)] {
            for focal in FOCALS {
                let fov = projection_fov(focal, size);
                // the share of the screen's height the frame takes, seen through the camera
                let frame = frame_rect(size);
                let seen = 2.0 * ((fov / 2.0).tan() * frame.height() / size.y).atan();
                assert!(
                    (seen - focal_fov(f32::from(focal))).abs() < 1e-4,
                    "{size} {focal}"
                );
            }
        }
    }

    #[test]
    fn the_wheel_steps_through_the_primes_and_stops_at_their_ends() {
        let longest = *FOCALS.last().unwrap();
        let widest = FOCALS[0];
        assert!(step_focal(DEFAULT_FOCAL, 1) > DEFAULT_FOCAL);
        assert!(step_focal(DEFAULT_FOCAL, -1) < DEFAULT_FOCAL);
        assert_eq!(step_focal(longest, 3), longest);
        assert_eq!(step_focal(widest, -3), widest);
        assert_eq!(step_focal(DEFAULT_FOCAL, 0), DEFAULT_FOCAL);
        // a focal length between two primes goes on from the nearest
        assert!(FOCALS.contains(&step_focal(DEFAULT_FOCAL + 1, 1)));
    }

    #[test]
    fn the_blind_opens_from_closed_to_open() {
        assert!((blind(0.0, 0.2) - 1.0).abs() < 1e-6);
        assert!(blind(0.1, 0.2) > 0.0 && blind(0.1, 0.2) < 1.0);
        assert_eq!(blind(0.3, 0.2), 0.0);
    }
}
