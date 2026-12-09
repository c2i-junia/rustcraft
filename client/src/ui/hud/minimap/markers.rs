//! What the minimap draws over its image: the arrow of the player and its cone of view, turned
//! by the camera, the marks of the other players and of the mobs, and the coordinates of the
//! player under it.

use bevy::asset::RenderAssetUsages;
use bevy::ecs::entity::EntityHashMap;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::players::{Player, ViewMode};

use super::compose::MAP_SIZE;
use super::{column_of, MinimapAxis, MinimapCoords, MinimapImage, MinimapView};
use crate::camera::CameraController;
use crate::mob::{Mob, MobRoot};
use crate::player::CurrentPlayerMarker;
use crate::ui::assets::FONT_PATH;
use crate::ui::settings::{InterfaceSettings, MinimapChoice};
use crate::ui::theme;

/// The arrow of the player pointing north, in logical px: its tip, its right wing, its notch and
/// its left wing. Its box is `ARROW_SIZE`, whose centre is the point it turns around.
const ARROW: [Vec2; 4] = [
    Vec2::new(8.0, 1.0),
    Vec2::new(15.0, 17.5),
    Vec2::new(8.0, 13.1),
    Vec2::new(1.0, 17.5),
];
const ARROW_SIZE: Vec2 = Vec2::new(16.0, 21.0);
/// The half width of the dark outline of the arrow and of the chevrons, in logical px.
const OUTLINE: f32 = 0.8;
/// The pixels of the images drawn here, a logical px.
const DENSITY: u32 = 2;

/// The chevron of a player held at the edge of the map, pointing north.
const CHEVRON: [Vec2; 4] = [
    Vec2::new(5.0, 0.8),
    Vec2::new(9.2, 9.2),
    Vec2::new(5.0, 6.9),
    Vec2::new(0.8, 9.2),
];

/// The side of the cone of view, in logical px, its point at the centre.
pub const CONE_SIZE: f32 = 100.0;
/// The reach of the cone from the player, and its half angle.
const CONE_REACH: f32 = 46.0;
const CONE_HALF_ANGLE: f32 = 32.0;
/// The opacity of the cone at the player, fading to nothing at its reach.
const CONE_ALPHA: f32 = 0.55;

/// The side of a dot of the world map, its outline included, in logical px.
pub const DOT_SIZE: f32 = 5.0;

/// The size of the labels of the players on the map.
const LABEL_FONT_SIZE: f32 = 10.0;

/// The arrow of the player, and its cone of view.
#[derive(Component)]
pub struct MinimapArrow;

/// How the mark of a player or of a mob looks on the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkLook {
    /// A mob that does not attack: a light round dot.
    Passive,
    /// A mob that attacks: a red diamond.
    Hostile,
    /// Another player on the map: a turquoise square, with its name.
    Player,
    /// Another player beyond the map: a chevron at its edge, toward the player, with its name and
    /// its distance.
    Held,
}

impl MarkLook {
    /// The side of the mark, its outline included, in logical px.
    pub fn size(self) -> f32 {
        match self {
            MarkLook::Passive => 5.0,
            MarkLook::Hostile | MarkLook::Player => 6.0,
            MarkLook::Held => 10.0,
        }
    }
}

/// The mark of a player or of a mob.
#[derive(Component)]
pub struct MinimapDot {
    pub target: Entity,
    pub look: MarkLook,
}

/// The name of a player by its mark, and its distance when it is beyond the map.
#[derive(Component)]
pub struct MinimapDotLabel;

/// The chevron of a player held at the edge of the map.
#[derive(Component)]
pub struct MinimapChevron;

/// An image of `size` logical px at `DENSITY`, of the colour of `paint` at each point.
fn painted(size: Vec2, sampler: ImageSampler, paint: impl Fn(Vec2) -> Option<Color>) -> Image {
    // 4 × 4 samples a pixel, which smooth the edges
    const SAMPLES: u32 = 4;
    let (width, height) = (
        (size.x * DENSITY as f32) as u32,
        (size.y * DENSITY as f32) as u32,
    );
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = Vec3::ZERO;
            let mut alpha = 0.0;
            for i in 0..SAMPLES * SAMPLES {
                let sub =
                    (Vec2::new((i % SAMPLES) as f32, (i / SAMPLES) as f32) + 0.5) / SAMPLES as f32;
                let at = (Vec2::new(x as f32, y as f32) + sub) / DENSITY as f32;
                if let Some(color) = paint(at) {
                    let color = color.to_srgba();
                    sum += Vec3::new(color.red, color.green, color.blue) * color.alpha;
                    alpha += color.alpha;
                }
            }
            let rgb = if alpha > 0.0 { sum / alpha } else { Vec3::ZERO };
            let alpha = alpha / (SAMPLES * SAMPLES) as f32;
            pixels.extend(
                [rgb.x, rgb.y, rgb.z, alpha].map(|channel| (channel * 255.0).round() as u8),
            );
        }
    }
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = sampler;
    image
}

/// The distance from `point` to the outline of `polygon`, and whether it is inside it.
fn to_polygon(point: Vec2, polygon: &[Vec2]) -> (f32, bool) {
    let mut distance = f32::MAX;
    let mut inside = false;
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let edge = b - a;
        let along = ((point - a).dot(edge) / edge.length_squared()).clamp(0.0, 1.0);
        distance = distance.min(point.distance(a + edge * along));
        if (a.y > point.y) != (b.y > point.y)
            && point.x < a.x + (point.y - a.y) / (b.y - a.y) * edge.x
        {
            inside = !inside;
        }
    }
    (distance, inside)
}

/// A polygon of `fill`, outlined in the dark of the bevels.
fn outlined(size: Vec2, polygon: &'static [Vec2], fill: Color) -> Image {
    painted(size, ImageSampler::linear(), move |at| {
        let (distance, inside) = to_polygon(at, polygon);
        if distance < OUTLINE {
            Some(theme::bevel_lo())
        } else {
            inside.then_some(fill)
        }
    })
}

/// The image of the arrow, pointing north, and its size on screen in logical px.
pub fn arrow_image(images: &mut Assets<Image>) -> (Handle<Image>, Vec2) {
    let image = outlined(ARROW_SIZE, &ARROW, theme::accent());
    (images.add(image), ARROW_SIZE)
}

/// The cone of view last painted, with the colour of the theme it was painted in. Painting it
/// takes about 13 ms (16 samples for each of its 200 × 200 pixels), which each entry into a
/// world, a transfer between servers included, would pay again.
#[derive(Default)]
pub struct PaintedCone(Option<(Color, Handle<Image>)>);

/// The image of the cone of view, pointing north from its centre: the one in `painted` while
/// the theme keeps its colour.
fn cone_image(images: &mut Assets<Image>, cone: &mut PaintedCone) -> Handle<Image> {
    if let Some((color, handle)) = &cone.0 {
        if *color == theme::accent_hi() && images.contains(handle) {
            return handle.clone();
        }
    }
    let color = theme::accent_hi().to_srgba();
    let image = painted(Vec2::splat(CONE_SIZE), ImageSampler::linear(), |at| {
        let from = at - Vec2::splat(CONE_SIZE / 2.0);
        let reach = 1.0 - from.length() / CONE_REACH;
        // its sides softened over two degrees
        let angle = from.x.atan2(-from.y).to_degrees().abs();
        let side = ((CONE_HALF_ANGLE - angle) / 2.0).clamp(0.0, 1.0);
        let alpha = CONE_ALPHA * reach.max(0.0) * side;
        (alpha > 0.0).then(|| color.with_alpha(alpha).into())
    });
    let handle = images.add(image);
    cone.0 = Some((theme::accent_hi(), handle.clone()));
    handle
}

/// The image of the chevron of a player held at the edge, pointing north.
pub fn chevron_image(images: &mut Assets<Image>) -> Handle<Image> {
    let size = Vec2::splat(MarkLook::Held.size());
    images.add(outlined(size, &CHEVRON, theme::experience()))
}

/// The images of the marks of the minimap, made once.
#[derive(Resource, Clone)]
pub struct MarkImages {
    chevron: Handle<Image>,
}

/// Spawns the cone of view and the arrow at the centre of `view`, and makes the images of the
/// marks.
pub fn spawn_arrow(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    cone: &mut PaintedCone,
    view: Entity,
) {
    commands.spawn((
        MinimapArrow,
        ImageNode::new(cone_image(images, cone)),
        Node {
            position_type: PositionType::Absolute,
            width: px(CONE_SIZE),
            height: px(CONE_SIZE),
            left: px((MAP_SIZE as f32 - CONE_SIZE) / 2.0),
            top: px((MAP_SIZE as f32 - CONE_SIZE) / 2.0),
            ..default()
        },
        ChildOf(view),
    ));
    let (image, size) = arrow_image(images);
    commands.spawn((
        MinimapArrow,
        ImageNode::new(image),
        Node {
            position_type: PositionType::Absolute,
            width: px(size.x),
            height: px(size.y),
            left: px((MAP_SIZE as f32 - size.x) / 2.0),
            top: px((MAP_SIZE as f32 - size.y) / 2.0),
            ..default()
        },
        ChildOf(view),
    ));
    commands.insert_resource(MarkImages {
        chevron: chevron_image(images),
    });
}

/// The angle of a view looking along `forward`, clockwise from the north (-Z), in radians.
pub fn heading(forward: Vec3) -> f32 {
    forward.x.atan2(-forward.z)
}

/// Turns the arrows, of the minimap and of the world map, the way the camera looks.
pub fn point_minimap_arrow(
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut arrows: Query<&mut UiTransform, With<MinimapArrow>>,
    view_mode: Option<Res<ViewMode>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    // The way the player looks, which the camera in front of it does not
    let view = view_mode.as_deref().copied().unwrap_or_default();
    let rotation = Rot2::radians(heading(view.look_direction(camera.forward().into())));
    for mut transform in &mut arrows {
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
}

/// Where the centre of something at `position` falls on the map centred on the column `center`
/// at `zoom` blocks a pixel, in logical px from its top-left corner.
pub fn map_offset(position: Vec3, center: IVec2, zoom: i32) -> Vec2 {
    let half = MAP_SIZE as f32 / 2.0;
    Vec2::splat(half) + (position.xz() - center.as_vec2()) / zoom as f32
}

/// The top-left corner of a mark of side `size` centred at `offset` on the map, or `None` when
/// it falls beyond the map and is not `held`. A mark that is held stays at the edge, toward
/// where it is.
pub fn dot_corner(offset: Vec2, size: f32, held: bool) -> Option<Vec2> {
    let corner = offset - Vec2::splat(size / 2.0);
    let max = Vec2::splat(MAP_SIZE as f32 - size);
    if held {
        Some(corner.clamp(Vec2::ZERO, max))
    } else {
        (corner.cmpge(Vec2::ZERO).all() && corner.cmple(max).all()).then_some(corner)
    }
}

/// Where a mark goes, and what it says.
pub struct Shown {
    corner: Vec2,
    look: MarkLook,
    /// The angle of the chevron of a held player, clockwise from the north, in radians.
    angle: f32,
    label: String,
}

/// The mark of another player called `name` at `position`, seen from `from`: on the map, or
/// held at its edge.
fn player_mark(name: &str, position: Vec3, from: Vec3, center: IVec2, zoom: i32) -> Shown {
    let offset = map_offset(position, center, zoom);
    if let Some(corner) = dot_corner(offset, MarkLook::Player.size(), false) {
        return Shown {
            corner,
            look: MarkLook::Player,
            angle: 0.0,
            label: name.to_owned(),
        };
    }
    let toward = (position - from).xz();
    let distance = toward.length().round() as i64;
    let corner = dot_corner(offset, MarkLook::Held.size(), true).unwrap_or_default();
    Shown {
        corner,
        look: MarkLook::Held,
        angle: toward.x.atan2(-toward.y),
        label: if name.is_empty() {
            format!("{distance} m")
        } else {
            format!("{name} {distance} m")
        },
    }
}

/// The node of the label of a mark: above it at the right, or beside a chevron toward the middle
/// of the map.
fn label_node(look: MarkLook, corner: Vec2) -> Node {
    let size = look.size();
    let mut node = Node {
        position_type: PositionType::Absolute,
        padding: UiRect::horizontal(px(2)),
        ..default()
    };
    if look == MarkLook::Held {
        node.top = px(0);
        if corner.x > MAP_SIZE as f32 / 2.0 {
            node.right = px(size + 1.0);
        } else {
            node.left = px(size + 1.0);
        }
    } else {
        node.left = px(size + 1.0);
        node.top = px(-LABEL_FONT_SIZE - 1.0);
    }
    node
}

/// The box the label of `shown` takes on the map, about: its glyphs are about 0.6 of its size
/// wide, with the padding of `label_node` on each side.
fn label_box(shown: &Shown) -> Rect {
    let width = shown.label.chars().count() as f32 * LABEL_FONT_SIZE * 0.6 + 4.0;
    let size = shown.look.size();
    let (left, top) = if shown.look == MarkLook::Held {
        let left = if shown.corner.x > MAP_SIZE as f32 / 2.0 {
            shown.corner.x - 1.0 - width
        } else {
            shown.corner.x + size + 1.0
        };
        (left, shown.corner.y)
    } else {
        (
            shown.corner.x + size + 1.0,
            shown.corner.y - LABEL_FONT_SIZE - 1.0,
        )
    };
    Rect::new(left, top, left + width, top + LABEL_FONT_SIZE + 2.0)
}

/// Leaves out the label of each mark of `marks` (the nearest player first) that would cover the
/// label of one before it: in a crowd, a round full of bots, the names drawn stay readable, the
/// nearest ones.
fn declutter<'a>(marks: impl IntoIterator<Item = &'a mut Shown>) {
    let mut kept: Vec<Rect> = Vec::new();
    for mark in marks {
        if mark.label.is_empty() {
            continue;
        }
        let rect = label_box(mark);
        if kept.iter().any(|other| !other.intersect(rect).is_empty()) {
            mark.label.clear();
        } else {
            kept.push(rect);
        }
    }
}

/// The transform that puts a mark of look `look` with its top-left corner at `corner` on the
/// map: the node of a mark stays at the top-left corner of the map, and only its transform
/// moves, which lays nothing out again (`place_minimap_dots`). Hostile marks are turned into
/// diamonds.
fn mark_transform(look: MarkLook, corner: Vec2) -> UiTransform {
    UiTransform {
        translation: Val2::px(corner.x, corner.y),
        rotation: if look == MarkLook::Hostile {
            Rot2::degrees(45.0)
        } else {
            Rot2::IDENTITY
        },
        ..UiTransform::IDENTITY
    }
}

/// `corner` on the grid of the physical pixels, `pixel` logical px wide: where the layout would
/// have put a node placed there (it rounds every position to the physical pixels), and the mark
/// is written again only once it moves by a pixel.
fn snapped(corner: Vec2, pixel: f32) -> Vec2 {
    (corner / pixel).round() * pixel
}
/// Spawns the mark of `target` as `shown` says, in `view`.
fn spawn_mark(
    commands: &mut Commands,
    target: Entity,
    shown: &Shown,
    view: Entity,
    font: &Handle<Font>,
    chevron: Option<&Handle<Image>>,
) {
    let size = shown.look.size();
    let mut node = Node {
        position_type: PositionType::Absolute,
        width: px(size),
        height: px(size),
        left: px(0),
        top: px(0),
        ..default()
    };
    let mark = commands
        .spawn((
            MinimapDot {
                target,
                look: shown.look,
            },
            ChildOf(view),
        ))
        .id();
    let mut mark = commands.entity(mark);
    match shown.look {
        MarkLook::Passive | MarkLook::Hostile | MarkLook::Player => {
            node.border = UiRect::all(px(1));
            let color = match shown.look {
                MarkLook::Passive => {
                    node.border_radius = BorderRadius::MAX;
                    theme::text()
                }
                MarkLook::Hostile => theme::danger(),
                _ => theme::experience(),
            };
            mark.insert((BackgroundColor(color), BorderColor::all(theme::bevel_lo())));
        }
        MarkLook::Held => {
            mark.with_child((
                MinimapChevron,
                ImageNode::new(chevron.cloned().unwrap_or_default()),
                Node {
                    width: px(size),
                    height: px(size),
                    ..default()
                },
                UiTransform::from_rotation(Rot2::radians(shown.angle)),
            ));
        }
    }
    mark.insert((node, mark_transform(shown.look, shown.corner)));
    if matches!(shown.look, MarkLook::Player | MarkLook::Held) {
        let mut label = label_node(shown.look, shown.corner);
        if shown.label.is_empty() {
            label.display = Display::None;
        }
        mark.with_child((
            MinimapDotLabel,
            Text::new(shown.label.clone()),
            TextFont {
                font: font.clone().into(),
                font_size: px(LABEL_FONT_SIZE).into(),
                ..default()
            },
            TextColor(theme::experience_hi()),
            TextLayout::default().with_no_wrap(),
            BackgroundColor(theme::bevel_lo().with_alpha(0.8)),
            label,
        ));
    }
}

/// Puts a mark on the map for every other player, held at its edge, and for every mob within it,
/// and takes away the marks of those gone or beyond the map. Only what the map shows has a node,
/// and none while the minimap is off. A mark moves by its `UiTransform`, not by its `Node`: a
/// node written lays the whole interface out again, in every frame of a walk among mobs.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn place_minimap_dots(
    mut commands: Commands,
    settings: Res<InterfaceSettings>,
    image: Option<Res<MinimapImage>>,
    marks: Option<Res<MarkImages>>,
    assets: Option<Res<AssetServer>>,
    view: Query<(Entity, Option<&ComputedNode>), With<MinimapView>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    others: Query<(Entity, &GlobalTransform, &Player), Without<CurrentPlayerMarker>>,
    mobs: Query<(Entity, &GlobalTransform, Option<&Mob>), With<MobRoot>>,
    mut dots: Query<(Entity, &MinimapDot, &mut UiTransform, Option<&Children>)>,
    mut chevrons: Query<&mut UiTransform, (With<MinimapChevron>, Without<MinimapDot>)>,
    mut labels: Query<(&mut Text, &mut Node), (With<MinimapDotLabel>, Without<MinimapDot>)>,
    mut shown: Local<EntityHashMap<Shown>>,
) {
    shared::perf_scope!("client.minimap.dots");
    let (Some(image), Ok((view, view_node)), Ok(player)) = (image, view.single(), player.single())
    else {
        return;
    };
    // a logical px, in the tests where nothing was laid out
    let pixel = view_node.map_or(1.0, |node| node.inverse_scale_factor());
    if settings.minimap == MinimapChoice::Off {
        for (dot, ..) in &dots {
            commands.entity(dot).despawn();
        }
        return;
    }
    let center = column_of(player.translation);
    let zoom = image.blocks_per_pixel();
    // where the mark of every target the map shows goes
    shown.clear();
    for (entity, transform, other) in &others {
        let mark = player_mark(
            &other.name,
            transform.translation(),
            player.translation,
            center,
            zoom,
        );
        shown.insert(entity, mark);
    }
    // the names of a crowd, the nearest first, none over another
    let mut nearest: Vec<(f32, Entity)> = others
        .iter()
        .map(|(entity, transform, _)| {
            let away = transform.translation().distance_squared(player.translation);
            (away, entity)
        })
        .collect();
    nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut named: Vec<(Entity, Shown)> = nearest
        .into_iter()
        .filter_map(|(_, entity)| shown.remove(&entity).map(|mark| (entity, mark)))
        .collect();
    declutter(named.iter_mut().map(|(_, mark)| mark));
    shown.extend(named);
    for (entity, transform, mob) in &mobs {
        let look = if mob.is_some_and(|mob| mob.kind.is_hostile()) {
            MarkLook::Hostile
        } else {
            MarkLook::Passive
        };
        let offset = map_offset(transform.translation(), center, zoom);
        if let Some(corner) = dot_corner(offset, look.size(), false) {
            shown.insert(
                entity,
                Shown {
                    corner,
                    look,
                    angle: 0.0,
                    label: String::new(),
                },
            );
        }
    }

    for (dot, mark, mut transform, children) in &mut dots {
        // taken out, so that what is left has no mark yet; a mark that changes its look goes,
        // and comes again
        let Some(here) = shown.remove(&mark.target) else {
            commands.entity(dot).despawn();
            continue;
        };
        if here.look != mark.look {
            commands.entity(dot).despawn();
            shown.insert(mark.target, here);
            continue;
        }
        // Written only on a move of a pixel
        let wanted = mark_transform(here.look, snapped(here.corner, pixel));
        if *transform != wanted {
            *transform = wanted;
        }
        for child in children.into_iter().flatten() {
            if let Ok(mut chevron) = chevrons.get_mut(*child) {
                let rotation = Rot2::radians(here.angle);
                if chevron.rotation != rotation {
                    chevron.rotation = rotation;
                }
            }
            if let Ok((mut text, mut label)) = labels.get_mut(*child) {
                if text.0 != here.label {
                    text.0.clone_from(&here.label);
                }
                let mut wanted = label_node(here.look, here.corner);
                if here.label.is_empty() {
                    wanted.display = Display::None;
                }
                if (label.left, label.right, label.display)
                    != (wanted.left, wanted.right, wanted.display)
                {
                    (label.left, label.right, label.display) =
                        (wanted.left, wanted.right, wanted.display);
                }
            }
        }
    }
    if shown.is_empty() {
        return;
    }
    let font = assets
        .map(|assets| assets.load(FONT_PATH))
        .unwrap_or_default();
    let chevron = marks.as_ref().map(|marks| &marks.chevron);
    // in the order of the targets, players over mobs, as they are drawn over one another
    let targets = mobs
        .iter()
        .map(|(entity, ..)| entity)
        .chain(others.iter().map(|(entity, ..)| entity));
    for target in targets {
        if let Some(mut here) = shown.remove(&target) {
            here.corner = snapped(here.corner, pixel);
            spawn_mark(&mut commands, target, &here, view, &font, chevron);
        }
    }
}

/// Writes the coordinates of the player in whole blocks: under the minimap, one by axis, and on
/// one line on the world map.
pub fn write_minimap_coords(
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    mut coords: Query<&mut Text, With<MinimapCoords>>,
    mut axes: Query<(&MinimapAxis, &mut Text), Without<MinimapCoords>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let block = player.translation.floor().as_ivec3();
    let line = format!("X {}  Y {}  Z {}", block.x, block.y, block.z);
    for mut text in &mut coords {
        if text.0 != line {
            text.0.clone_from(&line);
        }
    }
    for (MinimapAxis(axis), mut text) in &mut axes {
        let value = block[*axis].to_string();
        if text.0 != value {
            text.0 = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn the_cone_of_view_is_painted_once_for_a_colour_of_the_theme() {
        let mut images = Assets::<Image>::default();
        let mut cone = PaintedCone::default();
        let first = cone_image(&mut images, &mut cone);
        let again = cone_image(&mut images, &mut cone);
        assert_eq!(first, again);
        assert_eq!(images.len(), 1);
        // an image dropped from the assets is painted again
        images.remove(&first);
        let anew = cone_image(&mut images, &mut cone);
        assert_ne!(anew, first);
        assert!(images.contains(&anew));
    }

    #[test]
    fn the_heading_turns_clockwise_from_the_north() {
        assert!((heading(Vec3::NEG_Z) - 0.0).abs() < 1e-6);
        assert!((heading(Vec3::X) - FRAC_PI_2).abs() < 1e-6);
        assert!((heading(Vec3::new(-1.0, -0.5, 0.0)) + FRAC_PI_2).abs() < 1e-6);
        assert!((heading(Vec3::Z).abs() - PI).abs() < 1e-6);
    }

    #[test]
    fn a_dot_is_placed_by_the_zoom_and_held_at_the_edge_if_it_must() {
        let center = IVec2::new(10, -20);
        // the player's own column is the centre of the map
        assert_eq!(
            map_offset(Vec3::new(10.0, 70.0, -20.0), center, 1),
            Vec2::splat(64.0)
        );
        // 8 blocks east and 4 south, two blocks a pixel
        assert_eq!(
            map_offset(Vec3::new(18.0, 0.0, -16.0), center, 2),
            Vec2::new(68.0, 66.0)
        );

        assert_eq!(
            dot_corner(Vec2::splat(64.0), 5.0, false),
            Some(Vec2::splat(61.5))
        );
        // beyond the map to the north-east: held at its corner, or not shown
        let beyond = Vec2::new(500.0, -30.0);
        assert_eq!(dot_corner(beyond, 5.0, true), Some(Vec2::new(123.0, 0.0)));
        assert_eq!(dot_corner(beyond, 10.0, true), Some(Vec2::new(118.0, 0.0)));
        assert_eq!(dot_corner(beyond, 5.0, false), None);
    }

    /// A world with the minimap On, the player at the origin, and `mobs` at their positions.
    fn world_with(mobs: &[Vec3]) -> (World, Vec<Entity>) {
        let mut world = World::new();
        world.insert_resource(InterfaceSettings::default());
        world.insert_resource(MinimapImage {
            handle: Handle::default(),
            zoom: 0,
            drawn: None,
        });
        world.spawn(MinimapView);
        world.spawn((CurrentPlayerMarker {}, Transform::from_xyz(0.5, 64.0, 0.5)));
        let mobs = mobs
            .iter()
            .map(|&at| {
                world
                    .spawn((MobRoot, GlobalTransform::from_translation(at)))
                    .id()
            })
            .collect();
        (world, mobs)
    }

    fn place(world: &mut World) {
        world.run_system_once(place_minimap_dots).unwrap();
    }

    /// The targets of the dots, sorted.
    fn dotted(world: &mut World) -> Vec<Entity> {
        let mut targets: Vec<Entity> = world
            .query::<&MinimapDot>()
            .iter(world)
            .map(|dot| dot.target)
            .collect();
        targets.sort();
        targets
    }

    #[test]
    fn only_the_mobs_on_the_map_have_a_dot_one_each_written_only_on_a_move() {
        // 3000 mobs, every other one beyond the map
        let positions: Vec<Vec3> = (0..3000)
            .map(|i| {
                let near = Vec3::new((i % 100) as f32 - 50.0, 64.0, (i / 100) as f32 - 15.0);
                if i % 2 == 0 {
                    near
                } else {
                    near + Vec3::X * 500.0
                }
            })
            .collect();
        let (mut world, mobs) = world_with(&positions);
        place(&mut world);
        let mut on_the_map: Vec<Entity> = mobs.iter().copied().step_by(2).collect();
        on_the_map.sort();
        assert_eq!(dotted(&mut world), on_the_map);

        // nothing moved: no dot is spawned again nor written
        world.clear_trackers();
        place(&mut world);
        assert_eq!(dotted(&mut world), on_the_map);
        let changed = world
            .query_filtered::<(), (With<MinimapDot>, Or<(Changed<Node>, Changed<UiTransform>)>)>()
            .iter(&world)
            .count();
        assert_eq!(changed, 0);
    }

    #[test]
    fn a_dot_goes_with_its_mob_and_comes_when_one_walks_onto_the_map() {
        let (mut world, mobs) = world_with(&[
            Vec3::new(5.0, 64.0, 5.0),
            Vec3::new(-20.0, 64.0, 10.0),
            Vec3::new(300.0, 64.0, 0.0),
        ]);
        place(&mut world);
        let mut first_two = vec![mobs[0], mobs[1]];
        first_two.sort();
        assert_eq!(dotted(&mut world), first_two);

        // the first leaves the map, the second is gone, the third walks onto the map
        world
            .entity_mut(mobs[0])
            .insert(GlobalTransform::from_xyz(-400.0, 64.0, 0.0));
        world.despawn(mobs[1]);
        world
            .entity_mut(mobs[2])
            .insert(GlobalTransform::from_xyz(30.0, 64.0, -30.0));
        place(&mut world);
        assert_eq!(dotted(&mut world), vec![mobs[2]]);
        let transform = *world
            .query::<(&MinimapDot, &UiTransform)>()
            .single(&world)
            .unwrap()
            .1;
        let corner = dot_corner(
            map_offset(Vec3::new(30.0, 64.0, -30.0), IVec2::ZERO, 1),
            MarkLook::Passive.size(),
            false,
        )
        .unwrap();
        // on the grid of the pixels, by its transform
        assert_eq!(
            transform.translation,
            Val2::px(corner.x.round(), corner.y.round())
        );
    }

    #[test]
    fn another_player_beyond_the_map_keeps_a_chevron_at_its_edge_toward_it() {
        let (mut world, _) = world_with(&[Vec3::new(900.0, 64.0, 0.0)]);
        let other = world
            .spawn((
                Player {
                    name: "Lou".into(),
                    ..default()
                },
                GlobalTransform::from_xyz(150.5, 64.0, 0.5),
            ))
            .id();
        place(&mut world);
        let marks: Vec<(Entity, MarkLook)> = world
            .query::<&MinimapDot>()
            .iter(&world)
            .map(|dot| (dot.target, dot.look))
            .collect();
        assert_eq!(marks, vec![(other, MarkLook::Held)]);
        let rotation = world
            .query_filtered::<&UiTransform, With<MinimapChevron>>()
            .single(&world)
            .unwrap()
            .rotation;
        // due east, 150 blocks away
        assert!((rotation.as_radians() - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        let label = world
            .query_filtered::<&Text, With<MinimapDotLabel>>()
            .single(&world)
            .unwrap();
        assert_eq!(label.0, "Lou 150 m");

        // on the map, a square with the name alone
        world
            .entity_mut(other)
            .insert(GlobalTransform::from_xyz(10.5, 64.0, 0.5));
        place(&mut world);
        world.flush();
        let marks: Vec<MarkLook> = world
            .query::<&MinimapDot>()
            .iter(&world)
            .map(|dot| dot.look)
            .collect();
        assert_eq!(marks, vec![MarkLook::Player]);
        let label = world
            .query_filtered::<&Text, With<MinimapDotLabel>>()
            .single(&world)
            .unwrap();
        assert_eq!(label.0, "Lou");
    }

    #[test]
    fn the_names_of_a_crowd_at_the_edge_do_not_cover_one_another() {
        let held = |x: f32, y: f32, label: &str| Shown {
            corner: Vec2::new(x, y),
            look: MarkLook::Held,
            angle: 0.0,
            label: label.to_owned(),
        };
        // the nearest first: the second on the first's line goes, the third a line lower stays
        let mut marks = [
            held(MAP_SIZE as f32 - 10.0, 40.0, "Bot Kit 89 m"),
            held(MAP_SIZE as f32 - 10.0, 44.0, "Bot Cleo 92 m"),
            held(MAP_SIZE as f32 - 10.0, 60.0, "Bot Ivo 95 m"),
            held(MAP_SIZE as f32 - 10.0, 46.0, "Bot Ada 99 m"),
        ];
        declutter(marks.iter_mut());
        let labels: Vec<&str> = marks.iter().map(|mark| mark.label.as_str()).collect();
        assert_eq!(labels, ["Bot Kit 89 m", "", "Bot Ivo 95 m", ""]);
    }

    #[test]
    fn a_name_left_out_is_hidden_and_comes_back_when_room_is_made() {
        let (mut world, _) = world_with(&[Vec3::new(900.0, 64.0, 0.0)]);
        let lou = world
            .spawn((
                Player {
                    name: "Lou".into(),
                    ..default()
                },
                GlobalTransform::from_xyz(150.5, 64.0, 0.5),
            ))
            .id();
        let max = world
            .spawn((
                Player {
                    name: "Max".into(),
                    ..default()
                },
                GlobalTransform::from_xyz(160.5, 64.0, 1.5),
            ))
            .id();
        place(&mut world);
        world.flush();
        let shown = |world: &mut World, target: Entity| {
            let label = world
                .query::<(&MinimapDot, &Children)>()
                .iter(world)
                .find(|(dot, _)| dot.target == target)
                .map(|(_, children)| children.iter().collect::<Vec<_>>())
                .unwrap()
                .into_iter()
                .find_map(|child| {
                    world
                        .get::<Node>(child)
                        .filter(|_| world.get::<MinimapDotLabel>(child).is_some())
                })
                .unwrap()
                .display;
            label != Display::None
        };
        assert!(shown(&mut world, lou), "the nearest named");
        assert!(!shown(&mut world, max), "behind Lou's name");
        // Max goes north: its name has room
        world
            .entity_mut(max)
            .insert(GlobalTransform::from_xyz(0.5, 64.0, -160.5));
        place(&mut world);
        world.flush();
        assert!(shown(&mut world, lou));
        assert!(shown(&mut world, max));
    }

    #[test]
    fn a_hostile_mob_is_marked_apart_from_a_passive_one() {
        let (mut world, mobs) =
            world_with(&[Vec3::new(5.0, 64.0, 5.0), Vec3::new(-8.0, 64.0, 1.0)]);
        use shared::world::{MobKind, ServerMob};
        let kind = |kind| Mob::of(0, &ServerMob::new(kind, Vec3::ZERO));
        world.entity_mut(mobs[0]).insert(kind(MobKind::Pig));
        world.entity_mut(mobs[1]).insert(kind(MobKind::Gnawer));
        place(&mut world);
        let look = |world: &mut World, mob| {
            world
                .query::<&MinimapDot>()
                .iter(world)
                .find(|dot| dot.target == mob)
                .unwrap()
                .look
        };
        assert_eq!(look(&mut world, mobs[0]), MarkLook::Passive);
        assert_eq!(look(&mut world, mobs[1]), MarkLook::Hostile);
    }

    #[test]
    fn the_minimap_off_holds_no_dot() {
        let (mut world, mobs) = world_with(&[Vec3::new(5.0, 64.0, 5.0), Vec3::new(8.0, 64.0, 1.0)]);
        place(&mut world);
        assert_eq!(dotted(&mut world).len(), 2);

        world.resource_mut::<InterfaceSettings>().minimap = MinimapChoice::Off;
        place(&mut world);
        assert!(dotted(&mut world).is_empty());
        place(&mut world);
        assert!(dotted(&mut world).is_empty());

        world.resource_mut::<InterfaceSettings>().minimap = MinimapChoice::On;
        place(&mut world);
        let mut both = mobs.clone();
        both.sort();
        assert_eq!(dotted(&mut world), both);
    }
}
