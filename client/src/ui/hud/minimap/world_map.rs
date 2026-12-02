//! The world map: the whole loaded world over the whole screen, north up. Its key (`M`) opens it
//! during gameplay and closes it, as Escape does. It follows the player until dragged; Space
//! centres it on them again, and the wheel zooms it around the cursor, as `=` and `-` do around
//! its centre.
//!
//! The world is drawn into one image at one block a pixel, and the UI scales and moves that
//! image: dragging and zooming never draw it again. The arrow and the dots are children of the
//! image, placed in percent of it, so that they move with it and keep their size.

use std::time::Duration;

use accesskit::Role;
use bevy::a11y::AccessibilityNode;
use bevy::asset::RenderAssetUsages;
use bevy::ecs::entity::EntityHashMap;
use bevy::ecs::system::SystemParam;
use bevy::image::ImageSampler;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use shared::players::Player;
use shared::CHUNK_SIZE;

use super::colors::MinimapColors;
use super::compose::{compose_world, UNLOADED};
use super::markers::{arrow_image, chevron_image, MarkLook, MinimapArrow, DOT_SIZE};
use super::surface::MinimapSurface;
use super::MinimapCoords;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::mob::MobRoot;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::debug::debug_font;
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::theme;
use crate::ui::widgets::hints::{hint_bar, Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::raised_bevel;
use crate::ui::widgets::scroll::scroll_steps;

/// The title of the world map.
pub const WORLD_MAP_TITLE: &str = "map.title";

/// The logical px a block takes on the world map, from the farthest view to the nearest.
pub const SCALES: [f32; 4] = [1.0, 2.0, 4.0, 8.0];

/// The index in `SCALES` the world map opens at, until the player zooms.
const FIRST_SCALE: usize = 1;

/// How often the open map is drawn again at most while the world comes in around the player.
const REDRAW_EVERY: Duration = Duration::from_millis(250);

/// The key hints of the world map.
pub const WORLD_MAP_HINTS: [Hint; 6] = [
    Hint {
        keys: "Drag",
        action: "Move",
    },
    Hint {
        keys: "LMB",
        action: "Mark",
    },
    Hint {
        keys: "RMB",
        action: "Remove",
    },
    Hint {
        keys: "Wheel",
        action: "Zoom",
    },
    Hint {
        keys: "Space",
        action: "Centre",
    },
    Hint {
        keys: "Esc",
        action: "Close",
    },
];

/// The root of the world map, spawned when it opens and despawned when it closes.
#[derive(Component)]
pub struct WorldMapRoot;

/// The part of the screen the map shows the world in, above the hint bar.
#[derive(Component)]
pub struct WorldMapView;

/// The image of the world, moved and scaled in the view.
#[derive(Component)]
pub struct WorldMapPicture;

/// The arrow of the player on the world map.
#[derive(Component)]
pub struct WorldMapArrow;

/// The dot of a mob on the world map.
#[derive(Component)]
pub struct WorldMapDot {
    pub target: Entity,
}

/// The side of the mark of another player on the world map, its outline included, in logical
/// px: larger than the dot of a mob, so that it stands out (#201).
pub const PLAYER_MARK_SIZE: f32 = 9.0;

/// The mark of another player on the world map, with its name: a square where they are while the
/// view shows them, else a chevron at the edge of the view, toward them, with their distance.
#[derive(Component)]
pub struct WorldMapPlayer {
    pub target: Entity,
    /// How it was spawned: a change of any of it spawns it again.
    pub look: PlayerMarkLook,
}

/// What a mark of a player shows, but for where it is.
#[derive(Clone, PartialEq, Debug)]
pub struct PlayerMarkLook {
    /// Held at the edge of the view.
    pub held: bool,
    pub label: String,
    /// Its label on its left, toward the middle of the view.
    pub label_left: bool,
}

/// The chevron of a player held at the edge of the world map.
#[derive(Component)]
struct WorldMapChevron;

/// The image of the world map, what it was last drawn of, and how the player looks at it.
#[derive(Resource)]
pub struct WorldMap {
    pub handle: Handle<Image>,
    /// The image of the arrow of the player, and its size in logical px.
    arrow: (Handle<Image>, Vec2),
    /// The image of the chevron of a player held at the edge of the view, pointing north.
    chevron: Handle<Image>,
    /// The index in `SCALES` of the zoom, kept from one opening to the next.
    pub scale: usize,
    /// The point (x, z) of the world at the centre of the view, or `None` while it follows the
    /// player.
    pub focus: Option<Vec2>,
    /// The column (x, z) the top-left pixel of the image shows.
    pub corner: IVec2,
    /// The size of the image, in blocks.
    pub size: UVec2,
    /// The revision of the surface drawn, and when.
    drawn: Option<(u64, Duration)>,
    /// Whether the map was dragged since the button was pressed: the click that ends a drag
    /// names no place (`cartography::mark_on_click`).
    pub dragged: bool,
}

impl WorldMap {
    /// The logical px a block takes.
    pub fn block_px(&self) -> f32 {
        SCALES[self.scale]
    }
}

/// Whether the world map is open.
pub fn world_map_open(roots: Query<(), With<WorldMapRoot>>) -> bool {
    !roots.is_empty()
}

/// An empty image for the world map, drawn when it opens.
pub fn start_world_map(mut images: ResMut<Assets<Image>>, mut commands: Commands) {
    let mut image = Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[UNLOADED[0], UNLOADED[1], UNLOADED[2], 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    let handle = images.add(image);
    commands.insert_resource(WorldMap {
        handle,
        arrow: arrow_image(&mut images),
        chevron: chevron_image(&mut images),
        scale: FIRST_SCALE,
        focus: None,
        corner: IVec2::ZERO,
        size: UVec2::ZERO,
        drawn: None,
        dragged: false,
    });
}

/// Opens the world map on its key during gameplay, centred on the player, and closes it on its
/// key or on Escape. The pause menu leaves Escape alone while a dialog is open.
pub fn toggle_world_map(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    roots: Query<Entity, With<WorldMapRoot>>,
    map: Option<ResMut<WorldMap>>,
    assets: Res<AssetServer>,
    naming: Query<(), With<super::cartography::MarkerEditor>>,
    mut commands: Commands,
) {
    let Some(mut map) = map else {
        return;
    };
    // Escape closes the editor of a marker first
    if !naming.is_empty() {
        return;
    }
    let key = is_action_just_pressed(GameAction::OpenMap, &keyboard_input, &key_map);
    if let Ok(root) = roots.single() {
        if key || is_action_just_pressed(GameAction::Escape, &keyboard_input, &key_map) {
            commands.entity(root).despawn();
        }
    } else if key && *ui_mode == UIMode::Closed {
        map.focus = None;
        spawn_world_map(&mut commands, &assets, &map);
    }
}

/// Spawns the world map over the whole window.
pub fn spawn_world_map(commands: &mut Commands, assets: &AssetServer, map: &WorldMap) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            WorldMapRoot,
            Name::new("World map"),
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(crate::i18n::tr(WORLD_MAP_TITLE)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            // what is not loaded, all around the world
            BackgroundColor(theme::slot()),
            Visibility::Visible,
            GlobalZIndex(4),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let view = commands
        .spawn((
            WorldMapView,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(HINT_BAR_HEIGHT),
                overflow: Overflow::clip(),
                ..default()
            },
            ChildOf(root),
        ))
        .observe(drag_world_map)
        .observe(|_: On<Pointer<Press>>, map: Option<ResMut<WorldMap>>| {
            if let Some(mut map) = map {
                map.dragged = false;
            }
        })
        .observe(super::cartography::mark_on_click)
        .observe(zoom_world_map_with_the_wheel)
        .id();
    let picture = commands
        .spawn((
            WorldMapPicture,
            ImageNode::new(map.handle.clone()),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            // the view under it takes the drags and the wheel
            Pickable::IGNORE,
            ChildOf(view),
        ))
        .id();
    let (arrow, size) = map.arrow.clone();
    commands.spawn((
        MinimapArrow,
        WorldMapArrow,
        ImageNode::new(arrow),
        Node {
            position_type: PositionType::Absolute,
            width: px(size.x),
            height: px(size.y),
            ..default()
        },
        UiTransform::from_translation(Val2::percent(-50., -50.)),
        Pickable::IGNORE,
        ChildOf(picture),
    ));

    // the title and the coordinates of the player, at the top-left
    let header = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(theme::space_l()),
                top: px(theme::space_l()),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                padding: UiRect::axes(px(theme::space_l()), px(theme::space_xs())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            Pickable::IGNORE,
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        Text::new(crate::i18n::tr(WORLD_MAP_TITLE)),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_l()).into(),
            ..default()
        },
        TextColor(theme::text()),
        Pickable::IGNORE,
        ChildOf(header),
    ));
    commands.spawn((
        MinimapCoords,
        Text::default(),
        debug_font(assets),
        TextColor(theme::text()),
        Pickable::IGNORE,
        ChildOf(header),
    ));
    // north, at the top of the view
    commands.spawn((
        Text::new("N"),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_l()).into(),
            ..default()
        },
        TextColor(theme::accent()),
        Node {
            position_type: PositionType::Absolute,
            top: px(theme::space_l()),
            left: percent(50),
            ..default()
        },
        UiTransform::from_translation(Val2::percent(-50., 0.)),
        Pickable::IGNORE,
        ChildOf(root),
    ));
    commands.spawn((
        hint_bar(&WORLD_MAP_HINTS, font, assets.load(MONO_FONT_PATH)),
        ChildOf(root),
    ));
}

/// Dragging the map moves it with the cursor, and stops it following the player.
fn drag_world_map(
    drag: On<Pointer<Drag>>,
    ui_scale: Res<UiScale>,
    map: Option<ResMut<WorldMap>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
) {
    let (Some(mut map), Ok(player)) = (map, player.single()) else {
        return;
    };
    if drag.button != PointerButton::Primary {
        return;
    }
    map.dragged = true;
    let focus = map.focus.unwrap_or(player.translation.xz());
    let moved = drag.delta / ui_scale.0 / map.block_px();
    map.focus = Some(keep_on_the_world(focus - moved, &map));
}

/// The wheel zooms the map around the cursor: the point of the world under it stays there.
fn zoom_world_map_with_the_wheel(
    scroll: On<Pointer<Scroll>>,
    ui_scale: Res<UiScale>,
    map: Option<ResMut<WorldMap>>,
    views: Query<&ComputedNode, With<WorldMapView>>,
    window: Query<&Window, With<PrimaryWindow>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    mut remainder: Local<f32>,
) {
    let (Some(mut map), Ok(player)) = (map, player.single()) else {
        return;
    };
    let steps = scroll_steps(&mut remainder, scroll.unit, scroll.y);
    let scale = zoomed(map.scale, steps);
    if scale == map.scale {
        return;
    }
    // the view starts at the top-left corner of the window
    let anchor = scroll.pointer_location.position / ui_scale.0
        - view_size(views.single().ok(), window.single().ok(), &ui_scale) / 2.0;
    let focus = map.focus.unwrap_or(player.translation.xz());
    let focus = zoom_focus(focus, anchor, map.block_px(), SCALES[scale]);
    map.scale = scale;
    // around the player, it still follows them
    if map.focus.is_some() || anchor != Vec2::ZERO {
        map.focus = Some(keep_on_the_world(focus, &map));
    }
}

/// `=` and `-` zoom the map around its centre, and Space centres it on the player again.
pub fn world_map_keys(
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    map: Option<ResMut<WorldMap>>,
) {
    let Some(mut map) = map else {
        return;
    };
    let mut steps = 0;
    if is_action_just_pressed(GameAction::MinimapZoomIn, &keyboard_input, &key_map) {
        steps += 1;
    }
    if is_action_just_pressed(GameAction::MinimapZoomOut, &keyboard_input, &key_map) {
        steps -= 1;
    }
    let scale = zoomed(map.scale, steps);
    if scale != map.scale {
        map.scale = scale;
    }
    if keyboard_input.just_pressed(KeyCode::Space) {
        map.focus = None;
    }
}

/// The index in `SCALES` `steps` zooms in (or out, when negative) from `scale`.
pub fn zoomed(scale: usize, steps: i32) -> usize {
    (scale as i32 + steps).clamp(0, SCALES.len() as i32 - 1) as usize
}

/// The point at the centre of the view after zooming from `from` to `to` px a block, so that the
/// point `anchor` px from the centre shows the same place of the world.
pub fn zoom_focus(focus: Vec2, anchor: Vec2, from: f32, to: f32) -> Vec2 {
    focus + anchor / from - anchor / to
}

/// The size of the view in logical px, as laid out, or before the layout of the frame the map
/// opens in, the window less the hint bar.
pub fn view_size(view: Option<&ComputedNode>, window: Option<&Window>, ui_scale: &UiScale) -> Vec2 {
    view.map(|view| view.size() * view.inverse_scale_factor())
        .filter(|size| size.cmpgt(Vec2::ZERO).all())
        .or_else(|| window.map(|window| window.size() / ui_scale.0 - Vec2::Y * HINT_BAR_HEIGHT))
        .unwrap_or_default()
}

/// `focus` kept within the image of the world, so that the map is never dragged away from it.
fn keep_on_the_world(focus: Vec2, map: &WorldMap) -> Vec2 {
    let corner = map.corner.as_vec2();
    focus.clamp(corner, corner + map.size.as_vec2().max(Vec2::ZERO))
}

/// Where the top-left corner of the image goes in a view of `view` logical px centred on the
/// point `focus` of the world, at `block_px` px a block: on whole px, so that every block of a
/// zoom is the same size.
pub fn picture_corner(corner: IVec2, focus: Vec2, view: Vec2, block_px: f32) -> Vec2 {
    (view / 2.0 + (corner.as_vec2() - focus) * block_px).round()
}

/// Draws the world into the image while the map is open, when the surface changed, at most every
/// `REDRAW_EVERY` so that the chunks coming in do not draw it every frame.
pub fn draw_world_map(
    time: Res<Time>,
    map: Option<ResMut<WorldMap>>,
    surface: Option<Res<MinimapSurface>>,
    colors: Option<Res<MinimapColors>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Some(mut map), Some(surface), Some(colors)) = (map, surface, colors) else {
        return;
    };
    let now = time.elapsed();
    match map.drawn {
        Some((revision, _)) if revision == surface.revision => return,
        Some((_, at)) if now.saturating_sub(at) < REDRAW_EVERY => return,
        _ => {}
    }
    let Some((min, max)) = surface.bounds() else {
        return;
    };
    let corner = min * CHUNK_SIZE;
    let size = ((max - min + IVec2::ONE) * CHUNK_SIZE).as_uvec2();
    let Some(mut image) = images.get_mut(&map.handle) else {
        return;
    };
    if image.size() != size {
        image.resize(Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        });
    }
    let Some(pixels) = image.data.as_mut() else {
        return;
    };
    compose_world(&surface, &colors, corner, size.x, pixels);
    map.corner = corner;
    map.size = size;
    map.drawn = Some((surface.revision, now));
}

/// The marks of the other players on the world map, and what places them.
#[derive(SystemParam)]
pub struct PlayerMarks<'w, 's> {
    others: Query<
        'w,
        's,
        (Entity, &'static GlobalTransform, &'static Player),
        Without<CurrentPlayerMarker>,
    >,
    marks: Query<
        'w,
        's,
        (
            Entity,
            &'static WorldMapPlayer,
            &'static mut Node,
            &'static Children,
        ),
        (
            Without<WorldMapPicture>,
            Without<WorldMapArrow>,
            Without<WorldMapDot>,
        ),
    >,
    chevrons: Query<'w, 's, &'static mut UiTransform, With<WorldMapChevron>>,
    assets: Option<Res<'w, AssetServer>>,
}

/// Where the mark of a player goes on the world map, and what it shows.
#[derive(Clone, PartialEq, Debug)]
pub struct PlayerMarkAt {
    pub look: PlayerMarkLook,
    /// On the image in percent of it, or held in the view in logical px from its top-left
    /// corner: the centre of the mark.
    pub at: Vec2,
    /// The angle of the chevron of a held mark, clockwise from the north, in radians.
    pub angle: f32,
}

/// The mark of another player called `name` at `position`, the player at `from`: on the image
/// while `px`, where it falls in the view, is within it (or the view has no size yet), else held
/// at its edge.
pub fn player_mark_at(
    name: &str,
    position: Vec3,
    from: Vec3,
    percent: Vec2,
    px: Vec2,
    view: Vec2,
) -> PlayerMarkAt {
    let half = Vec2::splat(PLAYER_MARK_SIZE / 2.0);
    if view.cmple(Vec2::ZERO).any() || (px.cmpge(half).all() && px.cmple(view - half).all()) {
        return PlayerMarkAt {
            look: PlayerMarkLook {
                held: false,
                label: name.to_owned(),
                label_left: false,
            },
            at: percent,
            angle: 0.0,
        };
    }
    let half = Vec2::splat(MarkLook::Held.size() / 2.0);
    let at = px.clamp(half, (view - half).max(half));
    let toward = px - at;
    let distance = (position - from).xz().length().round() as i64;
    PlayerMarkAt {
        look: PlayerMarkLook {
            held: true,
            label: if name.is_empty() {
                format!("{distance} m")
            } else {
                format!("{name} {distance} m")
            },
            label_left: at.x > view.x / 2.0,
        },
        at,
        angle: toward.x.atan2(-toward.y),
    }
}

/// Spawns the mark of the player `target` as `shown` says: in `picture`, or held in `view`.
fn spawn_player_mark(
    commands: &mut Commands,
    target: Entity,
    shown: &PlayerMarkAt,
    (picture, view): (Entity, Entity),
    chevron: &Handle<Image>,
    font: &Handle<Font>,
) {
    let look = &shown.look;
    let size = if look.held {
        MarkLook::Held.size()
    } else {
        PLAYER_MARK_SIZE
    };
    let mut node = Node {
        position_type: PositionType::Absolute,
        width: px(size),
        height: px(size),
        ..default()
    };
    let mut mark = if look.held {
        node.left = px(shown.at.x - size / 2.0);
        node.top = px(shown.at.y - size / 2.0);
        let mut mark = commands.spawn((node, ChildOf(view)));
        mark.with_child((
            WorldMapChevron,
            ImageNode::new(chevron.clone()),
            Node {
                width: px(size),
                height: px(size),
                ..default()
            },
            UiTransform::from_rotation(Rot2::radians(shown.angle)),
            Pickable::IGNORE,
        ));
        mark
    } else {
        node.left = Val::Percent(shown.at.x);
        node.top = Val::Percent(shown.at.y);
        node.border = UiRect::all(px(1));
        commands.spawn((
            node,
            UiTransform::from_translation(Val2::percent(-50., -50.)),
            BackgroundColor(theme::experience()),
            BorderColor::all(theme::bevel_lo()),
            ChildOf(picture),
        ))
    };
    mark.insert((
        WorldMapPlayer {
            target,
            look: look.clone(),
        },
        Pickable::IGNORE,
    ));
    if look.label.is_empty() {
        return;
    }
    // above the square at its right, or beside the chevron toward the middle of the view
    let mut label = Node {
        position_type: PositionType::Absolute,
        padding: UiRect::horizontal(px(3)),
        ..default()
    };
    match (look.held, look.label_left) {
        (false, _) => {
            label.left = px(size + 1.0);
            label.bottom = px(size - 1.0);
        }
        (true, true) => label.right = px(size + 2.0),
        (true, false) => label.left = px(size + 2.0),
    }
    if look.held {
        label.top = px((size - theme::font_s()) / 2.0 - 1.0);
    }
    mark.with_child((
        Text::new(look.label.clone()),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_s()).into(),
            ..default()
        },
        TextColor(theme::experience_hi()),
        TextLayout::default().with_no_wrap(),
        BackgroundColor(theme::bevel_lo().with_alpha(0.8)),
        label,
        Pickable::IGNORE,
    ));
}

/// Places the image in the view, and the arrow of the player, the dots of the mobs and the
/// marks of the other players on it. Only the mobs the view shows have a dot; another player
/// beyond the view is held at its edge.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn place_world_map(
    mut commands: Commands,
    map: Option<Res<WorldMap>>,
    ui_scale: Res<UiScale>,
    views: Query<(Entity, &ComputedNode), With<WorldMapView>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut pictures: Query<(Entity, &mut Node), With<WorldMapPicture>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    mut players: PlayerMarks,
    mobs: Query<(Entity, &GlobalTransform), With<MobRoot>>,
    mut arrows: Query<&mut Node, (With<WorldMapArrow>, Without<WorldMapPicture>)>,
    mut dots: Query<
        (Entity, &WorldMapDot, &mut Node),
        (Without<WorldMapPicture>, Without<WorldMapArrow>),
    >,
    mut shown: Local<EntityHashMap<Vec2>>,
    mut shown_players: Local<EntityHashMap<PlayerMarkAt>>,
) {
    let (Some(map), Ok((picture, mut node)), Ok(player)) =
        (map, pictures.single_mut(), player.single())
    else {
        return;
    };
    let view_entity = views.single().ok().map(|(entity, _)| entity);
    let block_px = map.block_px();
    let view = view_size(
        views.single().ok().map(|(_, node)| node),
        window.single().ok(),
        &ui_scale,
    );
    let focus = map.focus.unwrap_or(player.translation.xz());
    let corner = picture_corner(map.corner, focus, view, block_px);
    let size = map.size.as_vec2() * block_px;
    set_rect(&mut node, corner, size);

    // in percent of the image, so that the markers move and scale with it
    let at = |position: Vec3| {
        (position.xz() - map.corner.as_vec2()) / map.size.as_vec2().max(Vec2::ONE) * 100.0
    };
    let on_the_world =
        |percent: Vec2| percent.cmpge(Vec2::ZERO).all() && percent.cmple(Vec2::splat(100.0)).all();

    for mut arrow in &mut arrows {
        set_percent(&mut arrow, at(player.translation));
    }

    // shown when on the world and within the view, a dot at its edge included; before the view
    // has a size, everywhere on the world
    let margin = Vec2::splat(DOT_SIZE / 2.0);
    let in_view = |percent: Vec2| {
        let at = corner + percent / 100.0 * size;
        view.cmple(Vec2::ZERO).any() || (at.cmpge(-margin).all() && at.cmple(view + margin).all())
    };

    // where the dot of every mob the map shows goes
    shown.clear();
    for (entity, transform) in &mobs {
        let percent = at(transform.translation());
        if on_the_world(percent) && in_view(percent) {
            shown.insert(entity, percent);
        }
    }
    for (dot, WorldMapDot { target }, mut node) in &mut dots {
        // taken out, so that what is left has no dot yet, and a second dot of a target goes
        let Some(percent) = shown.remove(target) else {
            commands.entity(dot).despawn();
            continue;
        };
        set_percent(&mut node, percent);
    }
    // in the order of the mobs, as they are drawn over one another
    for (target, _) in &mobs {
        let Some(percent) = shown.remove(&target) else {
            continue;
        };
        commands.spawn((
            WorldMapDot { target },
            Node {
                position_type: PositionType::Absolute,
                width: px(DOT_SIZE),
                height: px(DOT_SIZE),
                left: Val::Percent(percent.x),
                top: Val::Percent(percent.y),
                border: UiRect::all(px(1)),
                ..default()
            },
            UiTransform::from_translation(Val2::percent(-50., -50.)),
            BackgroundColor(theme::danger()),
            BorderColor::all(theme::bevel_lo()),
            Pickable::IGNORE,
            ChildOf(picture),
        ));
    }

    // every other player, over the mobs (#201)
    let Some(view_entity) = view_entity else {
        return;
    };
    shown_players.clear();
    for (entity, transform, other) in &players.others {
        let position = transform.translation();
        let percent = at(position);
        let px = corner + percent / 100.0 * size;
        let mark = player_mark_at(&other.name, position, player.translation, percent, px, view);
        shown_players.insert(entity, mark);
    }
    for (mark, WorldMapPlayer { target, look }, mut node, children) in &mut players.marks {
        // a mark whose look changed goes, and comes again
        let Some(here) = shown_players.remove(target) else {
            commands.entity(mark).despawn();
            continue;
        };
        if here.look != *look {
            commands.entity(mark).despawn();
            shown_players.insert(*target, here);
            continue;
        }
        if look.held {
            let corner = here.at - MarkLook::Held.size() / 2.0;
            if node.left != px(corner.x) || node.top != px(corner.y) {
                node.left = px(corner.x);
                node.top = px(corner.y);
            }
            let rotation = Rot2::radians(here.angle);
            for child in children {
                if let Ok(mut chevron) = players.chevrons.get_mut(*child) {
                    if chevron.rotation != rotation {
                        chevron.rotation = rotation;
                    }
                }
            }
        } else {
            set_percent(&mut node, here.at);
        }
    }
    if shown_players.is_empty() {
        return;
    }
    let font = players
        .assets
        .as_ref()
        .map(|assets| assets.load(FONT_PATH))
        .unwrap_or_default();
    for (target, ..) in &players.others {
        if let Some(here) = shown_players.remove(&target) {
            spawn_player_mark(
                &mut commands,
                target,
                &here,
                (picture, view_entity),
                &map.chevron,
                &font,
            );
        }
    }
}

/// Moves and sizes `node`, writing only what changed: a write lays the UI out again.
fn set_rect(node: &mut Mut<Node>, corner: Vec2, size: Vec2) {
    let rect = [px(corner.x), px(corner.y), px(size.x), px(size.y)];
    if [node.left, node.top, node.width, node.height] != rect {
        [node.left, node.top, node.width, node.height] = rect;
    }
}

/// Puts `node` at `at` percent of its parent, writing only on a move.
fn set_percent(node: &mut Mut<Node>, at: Vec2) {
    let (left, top) = (Val::Percent(at.x), Val::Percent(at.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn zooming_keeps_the_point_under_the_cursor_and_stops_at_the_ends() {
        assert_eq!(zoomed(1, 1), 2);
        assert_eq!(zoomed(1, -5), 0);
        assert_eq!(zoomed(2, 9), SCALES.len() - 1);

        // 40 px right of the centre at 2 px a block is 20 blocks east; at 4 px, 10 blocks
        let focus = Vec2::new(100.0, -50.0);
        let anchor = Vec2::new(40.0, 0.0);
        let zoomed = zoom_focus(focus, anchor, 2.0, 4.0);
        assert_eq!(zoomed + anchor / 4.0, focus + anchor / 2.0);
        assert_eq!(zoomed, Vec2::new(110.0, -50.0));
        // around the centre, the centre stays
        assert_eq!(zoom_focus(focus, Vec2::ZERO, 2.0, 8.0), focus);
    }

    #[test]
    fn the_image_is_placed_so_that_the_focus_is_at_the_centre() {
        // an image from (-64, -32); the focus 64 blocks east and 32 south of its corner
        let corner = picture_corner(
            IVec2::new(-64, -32),
            Vec2::ZERO,
            Vec2::new(800.0, 600.0),
            2.0,
        );
        assert_eq!(corner, Vec2::new(400.0 - 128.0, 300.0 - 64.0));
        // on whole px
        let corner = picture_corner(IVec2::ZERO, Vec2::splat(0.3), Vec2::splat(101.0), 1.0);
        assert_eq!(corner, Vec2::splat(50.0));
    }

    #[test]
    fn only_the_mobs_within_the_view_have_a_dot_and_dragging_moves_which() {
        let mut world = World::new();
        world.insert_resource(UiScale::default());
        // 128 blocks wide from (-64, -64), at 2 px a block, in a view of 100 px
        world.insert_resource(WorldMap {
            handle: Handle::default(),
            arrow: (Handle::default(), Vec2::ONE),
            chevron: Handle::default(),
            scale: 1,
            focus: None,
            corner: IVec2::splat(-64),
            size: UVec2::splat(128),
            drawn: None,
            dragged: false,
        });
        world.spawn((
            WorldMapView,
            ComputedNode {
                size: Vec2::splat(100.0),
                ..default()
            },
        ));
        world.spawn((WorldMapPicture, Node::default()));
        world.spawn((CurrentPlayerMarker {}, Transform::from_xyz(0.0, 64.0, 0.0)));
        let mut mob = |x: f32| {
            world
                .spawn((MobRoot, GlobalTransform::from_xyz(x, 64.0, 0.0)))
                .id()
        };
        // within the view, on the world beyond the view, beyond the world
        let (near, east) = (mob(10.0), mob(40.0));
        mob(500.0);
        let dotted = |world: &mut World| {
            world.run_system_once(place_world_map).unwrap();
            world
                .query::<&WorldMapDot>()
                .iter(world)
                .map(|dot| dot.target)
                .collect::<Vec<_>>()
        };
        assert_eq!(dotted(&mut world), vec![near]);

        // dragged 40 blocks east: the first leaves the view, the second comes in
        world.resource_mut::<WorldMap>().focus = Some(Vec2::new(40.0, 0.0));
        assert_eq!(dotted(&mut world), vec![east]);
        world.despawn(east);
        assert!(dotted(&mut world).is_empty());
    }

    #[test]
    fn another_player_has_a_named_mark_and_is_held_at_the_edge_beyond_the_view() {
        let view = Vec2::new(200.0, 100.0);
        let from = Vec3::new(0.0, 64.0, 0.0);
        // within the view: on the image, named
        let mark = player_mark_at(
            "Sam",
            from,
            from,
            Vec2::splat(40.0),
            Vec2::new(50.0, 50.0),
            view,
        );
        assert!(!mark.look.held);
        assert_eq!(mark.look.label, "Sam");
        assert_eq!(mark.at, Vec2::splat(40.0));
        // 300 blocks east, far right of the view: at its right edge, pointing east, its label
        // on its left, with its distance
        let east = from + Vec3::new(300.0, 0.0, 0.0);
        let mark = player_mark_at(
            "Lou",
            east,
            from,
            Vec2::splat(200.0),
            Vec2::new(700.0, 50.0),
            view,
        );
        assert!(mark.look.held && mark.look.label_left);
        assert_eq!(mark.look.label, "Lou 300 m");
        let half = MarkLook::Held.size() / 2.0;
        assert_eq!(mark.at, Vec2::new(200.0 - half, 50.0));
        assert!((mark.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        // north-west, beyond a corner: in that corner, the label on its right
        let mark = player_mark_at("", east, from, Vec2::ZERO, Vec2::new(-50.0, -50.0), view);
        assert_eq!(mark.at, Vec2::splat(half));
        assert!(!mark.look.label_left);
        assert_eq!(mark.look.label, "300 m");
        assert!((mark.angle + std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        // before the view has a size, on the image
        assert!(
            !player_mark_at("Sam", east, from, Vec2::ZERO, Vec2::splat(-9.0), Vec2::ZERO)
                .look
                .held
        );
    }

    #[test]
    fn the_mark_of_a_player_follows_them_from_the_image_to_the_edge() {
        let mut world = World::new();
        world.insert_resource(UiScale::default());
        world.insert_resource(WorldMap {
            handle: Handle::default(),
            arrow: (Handle::default(), Vec2::ONE),
            chevron: Handle::default(),
            scale: 1,
            focus: None,
            corner: IVec2::splat(-64),
            size: UVec2::splat(128),
            drawn: None,
            dragged: false,
        });
        let view = world
            .spawn((
                WorldMapView,
                ComputedNode {
                    size: Vec2::splat(100.0),
                    ..default()
                },
            ))
            .id();
        let picture = world.spawn((WorldMapPicture, Node::default())).id();
        world.spawn((CurrentPlayerMarker {}, Transform::from_xyz(0.0, 64.0, 0.0)));
        let sam = world
            .spawn((
                Player {
                    name: "Sam".into(),
                    ..default()
                },
                GlobalTransform::from_xyz(10.0, 64.0, 0.0),
            ))
            .id();
        let marks = |world: &mut World| {
            world.run_system_once(place_world_map).unwrap();
            world
                .query::<(&WorldMapPlayer, &ChildOf)>()
                .iter(world)
                .map(|(mark, parent)| (mark.target, mark.look.clone(), parent.parent()))
                .collect::<Vec<_>>()
        };
        let named = |held: bool, label: &str, label_left: bool| PlayerMarkLook {
            held,
            label: label.into(),
            label_left,
        };
        assert_eq!(
            marks(&mut world),
            vec![(sam, named(false, "Sam", false), picture)]
        );
        // no dot of a mob for a player
        assert!(world.query::<&WorldMapDot>().iter(&world).next().is_none());
        // moved 100 blocks east, beyond the view: held at its right edge, then back in it
        world
            .entity_mut(sam)
            .insert(GlobalTransform::from_xyz(100.0, 64.0, 0.0));
        assert_eq!(
            marks(&mut world),
            vec![(sam, named(true, "Sam 100 m", true), view)]
        );
        world
            .entity_mut(sam)
            .insert(GlobalTransform::from_xyz(-10.0, 64.0, 5.0));
        assert_eq!(
            marks(&mut world),
            vec![(sam, named(false, "Sam", false), picture)]
        );
        world.despawn(sam);
        assert!(marks(&mut world).is_empty());
    }
}
