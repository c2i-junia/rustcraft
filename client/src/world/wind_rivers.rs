//! The wind rivers of the sky (`shared::world::wind`), as they are seen: flowing streaks along
//! each river near the camera. Each river is one static mesh of long ribbons ("lanes") around
//! its axis, a dashed texture on them that one shared material slides along at the speed of the
//! wind (`StandardMaterial::uv_transform`): no work on the CPU per frame but that offset. Two
//! levels of detail by distance (`VisibilityRange`): many thin lanes near, a few broad ones far.
//! The rivers are looked up again only when the camera has gone `RELOOK` blocks; those beyond
//! `FAR_END` are let go. Their sound is `audio::glide`'s.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::Affine2;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::players::constants::WIND_SPEED;
use shared::world::WindRiver;

use super::ClientWorldMap;
use crate::camera::CameraController;
use crate::state::{GameSet, GameState};

/// How often the streaks repeat along a lane, in blocks: a dash and a gap.
const DASH_PERIOD: f32 = 9.0;
/// How far apart the points of a lane are along the axis, in blocks.
const STEP: f32 = 4.0;
/// How far from the camera the near lanes fade out and the far ones in, and where the far ones
/// fade out, in blocks.
const NEAR_END: f32 = 160.0;
const FAR_END: f32 = 384.0;
const FADE: f32 = 24.0;
/// How far the camera goes before the rivers around it are looked up again, in blocks.
const RELOOK: f32 = 32.0;
/// The lanes of a river near and far, and how wide each is, in blocks.
const NEAR_LANES: usize = 18;
const NEAR_WIDTH: f32 = 0.12;
const FAR_LANES: usize = 6;
const FAR_WIDTH: f32 = 0.5;
/// How bright the streaks are: a faint white over the sky.
const STREAK: Color = Color::srgba(0.85, 0.93, 1.0, 0.35);
/// How far the streaks of a river fade in from its ends, in blocks.
const END_FADE: f32 = 16.0;

/// A wind river drawn, by the start of its axis (`key`).
#[derive(Component)]
pub struct WindRiverStreaks;

/// The material the streaks share, and the rivers drawn, by `key`.
#[derive(Resource, Default)]
pub struct DrawnRivers {
    material: Option<Handle<StandardMaterial>>,
    drawn: HashMap<[u32; 3], Entity>,
    /// Where the camera was when the rivers were last looked up.
    looked_from: Option<Vec3>,
}

pub fn wind_rivers_plugin(app: &mut App) {
    app.init_resource::<DrawnRivers>()
        .add_systems(OnExit(GameState::Game), forget_rivers)
        .add_systems(
            Update,
            (draw_wind_rivers, flow_streaks)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game))
                .run_if(crate::features::feature_enabled(
                    shared::features::ids::ABYSS,
                )),
        );
}

/// The key of a river: the bits of the start of its axis, the same for the same river.
fn key(river: &WindRiver) -> [u32; 3] {
    let start = river.points[0];
    [start.x.to_bits(), start.y.to_bits(), start.z.to_bits()]
}

/// The distance across from `at` to the box of `river`, in blocks.
fn distance_to(river: &WindRiver, at: Vec3) -> f32 {
    let (low, high) = river.bounds();
    at.clamp(low, high).distance(at)
}

/// The dashes of the streaks, a texture repeating along them: 32 pixels along, 4 across, a
/// soft dash over half of it, softer at its edges.
fn streak_image() -> Image {
    let (width, height) = (32u32, 4u32);
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let across = if y == 0 || y == height - 1 { 0.45 } else { 1.0 };
        for x in 0..width {
            let t = x as f32 / width as f32;
            // A dash from 0 to 0.5, eased in and out
            let along = if t < 0.5 {
                (t * std::f32::consts::TAU).sin().max(0.0)
            } else {
                0.0
            };
            let alpha = (along * across * 255.0) as u8;
            data.extend_from_slice(&[255, 255, 255, alpha]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// The mesh of `lanes` ribbons `width` wide along `river`, in the world's coordinates: each
/// at its own place across the axis, turning slowly about it, its dashes at their own phase.
/// The colours fade the streaks in from the ends of the river.
pub fn river_mesh(river: &WindRiver, lanes: usize, width: f32) -> Mesh {
    // The points along the axis, every `STEP` blocks, with the direction of their piece
    let mut samples: Vec<(Vec3, Vec3, f32)> = Vec::new();
    let mut travelled = 0.0;
    for piece in river.points.windows(2) {
        let (from, to) = (piece[0], piece[1]);
        let length = from.distance(to);
        let axis = (to - from) / length;
        let steps = (length / STEP).ceil() as usize;
        let last = piece[1] == *river.points.last().unwrap();
        for i in 0..steps + usize::from(last) {
            let along = (i as f32 * STEP).min(length);
            samples.push((from + axis * along, axis, travelled + along));
        }
        travelled += length;
    }
    let total = travelled;
    let mut positions = Vec::with_capacity(samples.len() * lanes * 2);
    let mut uvs = Vec::with_capacity(positions.capacity());
    let mut colours = Vec::with_capacity(positions.capacity());
    let mut indices = Vec::new();
    for lane in 0..lanes {
        // A spread of places across the river, by the golden angle
        let golden = lane as f32 * 0.618_034;
        let angle0 = golden.fract() * std::f32::consts::TAU;
        let reach = river.radius * (0.25 + 0.7 * ((lane as f32 * 0.37 + 0.11).fract()));
        let phase = (lane as f32 * 0.29).fract();
        let first = positions.len() as u32;
        for &(centre, axis, s) in &samples {
            let side = axis.cross(Vec3::Y).normalize_or(Vec3::X);
            let up = side.cross(axis);
            let angle = angle0 + s * 0.015;
            let (sin, cos) = angle.sin_cos();
            let out = side * cos + up * sin;
            let around = up * cos - side * sin;
            let at = centre + out * reach;
            positions.push((at - around * width / 2.0).to_array());
            positions.push((at + around * width / 2.0).to_array());
            let u = s / DASH_PERIOD + phase;
            uvs.push([u, 0.0]);
            uvs.push([u, 1.0]);
            let fade = (s / END_FADE).min((total - s) / END_FADE).clamp(0.0, 1.0);
            colours.push([1.0, 1.0, 1.0, fade]);
            colours.push([1.0, 1.0, 1.0, fade]);
        }
        for i in 0..samples.len() as u32 - 1 {
            let a = first + 2 * i;
            indices.extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(indices))
}

/// Draws the rivers within `FAR_END` of the camera, and lets go of those beyond it, once the
/// camera went `RELOOK` blocks since the last look; none in a world without rivers.
pub fn draw_wind_rivers(
    mut commands: Commands,
    world_map: Res<ClientWorldMap>,
    cameras: Query<&GlobalTransform, With<CameraController>>,
    mut drawn: ResMut<DrawnRivers>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(rivers) = world_map.blocks.wind_rivers() else {
        for (_, entity) in drawn.drawn.drain() {
            commands.entity(entity).try_despawn();
        }
        drawn.looked_from = None;
        return;
    };
    let Ok(camera) = cameras.single() else {
        return;
    };
    let at = camera.translation();
    if drawn
        .looked_from
        .is_some_and(|from| from.distance(at) < RELOOK)
    {
        return;
    }
    drawn.looked_from = Some(at);
    let material = drawn
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: STREAK,
                base_color_texture: Some(images.add(streak_image())),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            })
        })
        .clone();
    let near: HashMap<[u32; 3], WindRiver> = rivers
        .near(at.xz(), FAR_END)
        .filter(|river| distance_to(river, at) <= FAR_END + FADE)
        .map(|river| (key(&river), river))
        .collect();
    drawn.drawn.retain(|key, entity| {
        let keep = near.contains_key(key);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    for (key, river) in near {
        if drawn.drawn.contains_key(&key) {
            continue;
        }
        let entity = commands
            .spawn((
                WindRiverStreaks,
                Transform::IDENTITY,
                Visibility::default(),
                DespawnOnExit(GameState::Game),
            ))
            .id();
        let levels = [
            (
                NEAR_LANES,
                NEAR_WIDTH,
                VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: NEAR_END..NEAR_END + FADE,
                    use_aabb: true,
                },
            ),
            (
                FAR_LANES,
                FAR_WIDTH,
                VisibilityRange {
                    start_margin: NEAR_END..NEAR_END + FADE,
                    end_margin: FAR_END..FAR_END + FADE,
                    use_aabb: true,
                },
            ),
        ];
        for (lanes, width, range) in levels {
            commands.spawn((
                Mesh3d(meshes.add(river_mesh(&river, lanes, width))),
                MeshMaterial3d(material.clone()),
                Transform::IDENTITY,
                range,
                NotShadowCaster,
                NotShadowReceiver,
                ChildOf(entity),
            ));
        }
        drawn.drawn.insert(key, entity);
    }
}

/// Slides the dashes of every streak along at the speed of the wind.
fn flow_streaks(
    time: Res<Time>,
    drawn: Res<DrawnRivers>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(material) = drawn.material.as_ref() else {
        return;
    };
    if drawn.drawn.is_empty() {
        return;
    }
    let Some(mut material) = materials.get_mut(material) else {
        return;
    };
    let offset = (time.elapsed_secs_wrapped() * WIND_SPEED / DASH_PERIOD).fract();
    material.uv_transform = Affine2::from_translation(Vec2::new(-offset, 0.0));
}

/// Forgets the rivers drawn when the game is left: their entities go with it.
fn forget_rivers(mut drawn: ResMut<DrawnRivers>) {
    drawn.drawn.clear();
    drawn.looked_from = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::WindRivers;

    fn a_river() -> WindRiver {
        WindRivers::of(3).in_region(IVec2::ZERO)[0].unwrap()
    }

    #[test]
    fn the_lanes_of_a_river_run_inside_it_from_end_to_end() {
        let river = a_river();
        let mesh = river_mesh(&river, NEAR_LANES, NEAR_WIDTH);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        assert!(positions.len() > NEAR_LANES * 2 * 50, "{}", positions.len());
        assert_eq!(positions.len() % (NEAR_LANES * 2), 0);
        for &position in positions {
            let at = Vec3::from_array(position);
            assert!(
                river.draught_at(at).is_some() || distance_to(&river, at) < 1.0,
                "{at} out of the river"
            );
        }
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("no indices");
        };
        assert!(indices.iter().all(|&i| (i as usize) < positions.len()));
    }

    #[test]
    fn the_rivers_near_the_camera_are_drawn_and_let_go_beyond() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .init_resource::<DrawnRivers>()
            .add_systems(Update, (draw_wind_rivers, flow_streaks).chain());
        let rivers = WindRivers::of(3);
        let mut world_map = ClientWorldMap::default();
        world_map.blocks.set_wind_rivers(Some(rivers));
        app.insert_resource(world_map);
        let river = a_river();
        let camera = app
            .world_mut()
            .spawn((
                CameraController::default(),
                GlobalTransform::from_translation(river.points[3]),
            ))
            .id();
        app.update();
        let streaks = |app: &mut App| {
            app.world_mut()
                .query_filtered::<(), With<WindRiverStreaks>>()
                .iter(app.world())
                .count()
        };
        let drawn = streaks(&mut app);
        assert!(drawn >= 1, "{drawn}");
        // Two levels of detail each
        let meshes = app
            .world_mut()
            .query_filtered::<(), (With<Mesh3d>, With<VisibilityRange>)>()
            .iter(app.world())
            .count();
        assert_eq!(meshes, 2 * drawn);
        // Far away, every one is let go
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(
                1e6, 200.0, 1e6,
            )));
        app.update();
        app.update();
        let left = app.world().resource::<DrawnRivers>().drawn.len();
        let far_rivers = rivers
            .near(Vec2::splat(1e6), FAR_END)
            .filter(|river| distance_to(river, Vec3::new(1e6, 200.0, 1e6)) <= FAR_END + FADE)
            .count();
        assert_eq!(left, far_rivers);
        // A world without rivers draws none
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .set_wind_rivers(None);
        app.update();
        app.update();
        assert_eq!(streaks(&mut app), 0);
    }
}
