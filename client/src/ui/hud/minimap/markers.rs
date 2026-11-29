//! What the minimap draws over its image: the arrow of the player, turned by the camera, the
//! dots of the other players and of the mobs, and the coordinates of the player under it.

use bevy::asset::RenderAssetUsages;
use bevy::ecs::entity::EntityHashMap;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::players::Player;

use super::compose::MAP_SIZE;
use super::{column_of, MinimapCoords, MinimapImage, MinimapView};
use crate::camera::CameraController;
use crate::mob::MobRoot;
use crate::player::CurrentPlayerMarker;
use crate::ui::settings::{InterfaceSettings, MinimapChoice};
use crate::ui::theme;

/// The arrow of the player pointing north, from its top row: `#` its outline, `a` its fill.
const ARROW: [&str; 9] = [
    "...#...", "..#a#..", "..#a#..", ".#aaa#.", ".#aaa#.", "#aaaaa#", "#aa#aa#", "#a#.#a#",
    "##...##",
];
/// The arrow is drawn at twice the size of its pixels.
const ARROW_SCALE: f32 = 2.0;

/// The side of a dot, its outline included, in logical px.
pub const DOT_SIZE: f32 = 5.0;

/// The arrow of the player.
#[derive(Component)]
pub struct MinimapArrow;

/// The dot of a player or of a mob.
#[derive(Component)]
pub struct MinimapDot {
    pub target: Entity,
}

fn srgba(color: Color) -> [u8; 4] {
    color.to_srgba().to_u8_array()
}

/// The image of the arrow, pointing north, and its size on screen in logical px.
pub fn arrow_image(images: &mut Assets<Image>) -> (Handle<Image>, Vec2) {
    let width = ARROW[0].len();
    let pixels: Vec<u8> = ARROW
        .iter()
        .flat_map(|row| row.chars())
        .flat_map(|pixel| match pixel {
            '#' => srgba(theme::bevel_lo()),
            'a' => srgba(theme::accent()),
            _ => [0; 4],
        })
        .collect();
    let mut image = Image::new(
        Extent3d {
            width: width as u32,
            height: ARROW.len() as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    let size = Vec2::new(width as f32, ARROW.len() as f32) * ARROW_SCALE;
    (images.add(image), size)
}

/// Spawns the arrow at the centre of `view`.
pub fn spawn_arrow(commands: &mut Commands, images: &mut Assets<Image>, view: Entity) {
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
}

/// The angle of a view looking along `forward`, clockwise from the north (-Z), in radians.
pub fn heading(forward: Vec3) -> f32 {
    forward.x.atan2(-forward.z)
}

/// Turns the arrows, of the minimap and of the world map, the way the camera looks.
pub fn point_minimap_arrow(
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut arrows: Query<&mut UiTransform, With<MinimapArrow>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let rotation = Rot2::radians(heading(camera.forward().into()));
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

/// The top-left corner of a dot centred at `offset` on the map, or `None` when it falls beyond
/// the map and is not `held`. A dot that is held stays at the edge, toward where it is.
pub fn dot_corner(offset: Vec2, held: bool) -> Option<Vec2> {
    let corner = offset - Vec2::splat(DOT_SIZE / 2.0);
    let max = Vec2::splat(MAP_SIZE as f32 - DOT_SIZE);
    if held {
        Some(corner.clamp(Vec2::ZERO, max))
    } else {
        (corner.cmpge(Vec2::ZERO).all() && corner.cmple(max).all()).then_some(corner)
    }
}

/// Puts a dot on the map for every other player, held at its edge, and for every mob within it,
/// and takes away the dots of those gone or beyond the map. Only what the map shows has a node,
/// and none while the minimap is off.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn place_minimap_dots(
    mut commands: Commands,
    settings: Res<InterfaceSettings>,
    image: Option<Res<MinimapImage>>,
    view: Query<Entity, With<MinimapView>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    others: Query<(Entity, &GlobalTransform), (With<Player>, Without<CurrentPlayerMarker>)>,
    mobs: Query<(Entity, &GlobalTransform), With<MobRoot>>,
    mut dots: Query<(Entity, &MinimapDot, &mut Node)>,
    mut shown: Local<EntityHashMap<(Vec2, bool)>>,
) {
    let (Some(image), Ok(view), Ok(player)) = (image, view.single(), player.single()) else {
        return;
    };
    if settings.minimap == MinimapChoice::Off {
        for (dot, ..) in &dots {
            commands.entity(dot).despawn();
        }
        return;
    }
    let center = column_of(player.translation);
    let zoom = image.blocks_per_pixel();
    // the corner of the dot of every target the map shows
    shown.clear();
    let targets = || {
        let others = others
            .iter()
            .map(|(entity, transform)| (entity, transform, true));
        others.chain(
            mobs.iter()
                .map(|(entity, transform)| (entity, transform, false)),
        )
    };
    for (entity, transform, held) in targets() {
        if let Some(corner) = dot_corner(map_offset(transform.translation(), center, zoom), held) {
            shown.insert(entity, (corner, held));
        }
    }

    for (dot, MinimapDot { target }, mut node) in &mut dots {
        // taken out, so that what is left has no dot yet, and a second dot of a target goes
        let Some((corner, _)) = shown.remove(target) else {
            commands.entity(dot).despawn();
            continue;
        };
        // A write marks the node changed, which lays the UI out again: only on a move
        if node.left != px(corner.x) || node.top != px(corner.y) {
            node.left = px(corner.x);
            node.top = px(corner.y);
        }
    }
    // in the order of the targets, as they are drawn over one another
    for (target, ..) in targets() {
        let Some((corner, held)) = shown.remove(&target) else {
            continue;
        };
        let color = if held { theme::text() } else { theme::danger() };
        commands.spawn((
            MinimapDot { target },
            Node {
                position_type: PositionType::Absolute,
                width: px(DOT_SIZE),
                height: px(DOT_SIZE),
                left: px(corner.x),
                top: px(corner.y),
                border: UiRect::all(px(1)),
                ..default()
            },
            BackgroundColor(color),
            BorderColor::all(theme::bevel_lo()),
            ChildOf(view),
        ));
    }
}

/// Writes the coordinates of the player under the map, in whole blocks.
pub fn write_minimap_coords(
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    mut coords: Query<&mut Text, With<MinimapCoords>>,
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
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use bevy::ecs::system::RunSystemOnce;

    use super::*;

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
            dot_corner(Vec2::splat(64.0), false),
            Some(Vec2::splat(61.5))
        );
        // beyond the map to the north-east: held at its corner, or not shown
        let beyond = Vec2::new(500.0, -30.0);
        assert_eq!(dot_corner(beyond, true), Some(Vec2::new(123.0, 0.0)));
        assert_eq!(dot_corner(beyond, false), None);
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
            .query_filtered::<(), (With<MinimapDot>, Changed<Node>)>()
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
        let node = world
            .query::<(&MinimapDot, &Node)>()
            .single(&world)
            .unwrap()
            .1;
        let corner = dot_corner(
            map_offset(Vec3::new(30.0, 64.0, -30.0), IVec2::ZERO, 1),
            false,
        )
        .unwrap();
        assert_eq!((node.left, node.top), (px(corner.x), px(corner.y)));
    }

    #[test]
    fn another_player_beyond_the_map_keeps_a_dot_at_its_edge() {
        let (mut world, _) = world_with(&[Vec3::new(900.0, 64.0, 0.0)]);
        let other = world
            .spawn((
                Player::default(),
                GlobalTransform::from_xyz(900.0, 64.0, 0.0),
            ))
            .id();
        place(&mut world);
        assert_eq!(dotted(&mut world), vec![other]);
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
