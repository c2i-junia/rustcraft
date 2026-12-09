//! The gravity crystals as a player sees and hears them (`shared::world::crystals`): the gem of
//! each lit crystal near the camera floats over its socket, against the pull, turning slowly about
//! it and bobbing, and glows; motes of light fall from it toward the face that holds it, within
//! its field; and the nearest ones hum. The socket, and the gem of a crystal put out, resting on
//! it, dull, are drawn by the chunk meshes (`VoxelShape`).
//!
//! The gems are entities: at most `MAX_GEMS`, of the lit crystals within `GEM_DISTANCE` blocks
//! of the camera, which `ChunkMap` indexes by chunk, so finding them looks at a few hundred
//! chunks, not at blocks. They share one mesh and one material, as the motes do.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::audio::Volume;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use rand::Rng;
use shared::world::crystals::Crystal;
use shared::world::{global_block_to_chunk_pos, ChunkMap};
use shared::CHUNK_SIZE;

use super::{BlockChanged, ClientWorldMap};
use crate::audio::mix::Bus;
use crate::audio::settings::{AudioSettings, Channel};
use crate::audio::sounds::NamedSounds;
use crate::audio::weather::{ease, sink_gain};
use crate::audio::{Voice, VoiceSink};
use crate::camera::CameraController;
use crate::scenery::films::glow_image;
use crate::state::{GameSet, GameState};

/// How far from the camera the gems of the lit crystals are drawn, in blocks, and how many at
/// most, the nearest.
pub const GEM_DISTANCE: f32 = 64.0;
pub const MAX_GEMS: usize = 64;
/// How often the crystals near the camera are looked for again, in seconds, when no block
/// changed.
const SCAN_SECONDS: f32 = 0.25;

/// The half width and the half height of a gem, in blocks.
const GEM_HALF_WIDTH: f32 = 0.13;
/// The gap between the socket's top and the gem's lower tip, in blocks: about a third of a block,
/// which shows which way it pulls.
const GEM_GAP: f32 = 0.28;
/// The socket's thickness, one texel.
const SOCKET: f32 = 1.0 / 16.0;
/// How fast a gem turns about its pull, in radians a second.
const SPIN: f32 = 0.7;
/// How far a gem bobs each way, in blocks, and in how many seconds it goes and comes back.
const BOB: f32 = 0.035;
const BOB_SECONDS: f32 = 3.2;
/// The colour of a lit gem (the `mid` of `tools/assetgen/generate_gravity_crystal.py`), and how much
/// brighter than white its brightest facet is, for the bloom to catch.
const TEAL: Color = Color::srgb(0.125, 0.769, 0.627);
const GLOW: f32 = 2.5;
/// How bright each facet of a gem is, of its glow: the four of its upper half, then the four of
/// its lower half, as if lit from above.
const FACETS: [f32; 8] = [1.0, 0.7, 0.45, 0.75, 0.55, 0.38, 0.25, 0.4];

/// How far from the camera the crystals send out motes, in blocks, and how many crystals do at
/// most, the nearest.
const MOTES_DISTANCE: f32 = 24.0;
const MOTE_CRYSTALS: usize = 12;
/// The motes of a crystal at most, of all of them at most, and the time between two of a
/// crystal's, in seconds.
const MOTES_PER_GEM: u8 = 10;
const MAX_MOTES: usize = 120;
const MOTE_EVERY: f32 = 0.35;
/// How far across the pull from the crystal a mote starts, at most, in blocks, and how far from
/// the face that holds it: within the field, 4 blocks deep.
const MOTE_ACROSS: f32 = 1.4;
const MOTE_HEIGHT: [f32; 2] = [0.5, 3.6];
/// How fast a mote falls toward the face, in blocks a second.
const MOTE_SPEED: [f32; 2] = [0.45, 0.85];
/// The colour of a mote, a lighter teal.
const MOTE_TEAL: Color = Color::srgb(0.47, 0.94, 0.84);

/// The sound of the hum of a lit crystal, how far it is heard, in blocks, how loud right by it,
/// and how many of the nearest hum at once.
pub const HUM_SOUND: &str = "gravity/hum";
const HUM_DISTANCE: f32 = 12.0;
const HUM_VOLUME: f32 = 0.5;
const HUMS: usize = 3;

/// The lit crystals near the camera, the nearest first: `MAX_GEMS` at most, within
/// `GEM_DISTANCE`.
#[derive(Resource, Default, Debug)]
pub struct NearCrystals(pub Vec<Crystal>);

/// The mesh and the materials of the gems and of the motes, shared by all.
#[derive(Resource)]
struct CrystalLooks {
    gem: Handle<Mesh>,
    lit: Handle<StandardMaterial>,
    mote: Handle<Mesh>,
    mote_glow: Handle<StandardMaterial>,
}

/// The gem of a lit crystal, floating over its socket.
#[derive(Component, Debug)]
pub struct Gem {
    pub crystal: Crystal,
    /// Its own offset of the turn and of the bob, so that the gems do not move as one.
    phase: f32,
    next_mote: f32,
    motes: u8,
}

/// A mote of light falling from the gem `gem` toward the face that holds its crystal.
#[derive(Component, Debug)]
pub struct CrystalMote {
    gem: Entity,
    velocity: Vec3,
    age: f32,
    life: f32,
    size: f32,
}

/// The hum of the crystal at `cell`, its volume eased toward its target.
#[derive(Component, Debug)]
pub struct CrystalHum {
    cell: IVec3,
    volume: f32,
}

pub fn crystals_plugin(app: &mut App) {
    app.init_resource::<NearCrystals>()
        .add_systems(Startup, setup_looks)
        // the gems go with the game: found again on coming back
        .add_systems(OnExit(GameState::Game), |mut near: ResMut<NearCrystals>| {
            near.0.clear()
        })
        .add_systems(
            Update,
            (
                (find_crystals, sync_gems, float_gems).chain(),
                (send_motes, drift_motes).chain(),
                hum,
            )
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game))
                .run_if(crate::features::feature_enabled(
                    shared::features::ids::GRAVITY,
                )),
        );
}

fn setup_looks(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let glow = images.add(glow_image());
    commands.insert_resource(CrystalLooks {
        gem: meshes.add(gem_mesh()),
        // unlit, as it shines: its facets are shaded by the colours of the mesh
        lit: materials.add(StandardMaterial {
            base_color: Color::from(LinearRgba::from(TEAL) * GLOW),
            unlit: true,
            ..default()
        }),
        mote: meshes.add(Rectangle::new(1.0, 1.0)),
        mote_glow: materials.add(StandardMaterial {
            // an unlit material shows its base colour only, not its emissive one
            base_color: Color::from(LinearRgba::from(MOTE_TEAL) * 2.5),
            base_color_texture: Some(glow),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            fog_enabled: false,
            ..default()
        }),
    });
}

/// A gem: two pyramids of four faces on a square, `GEM_HALF_WIDTH` from its centre to each
/// corner, 1.6 times that to each tip, each face shaded by `FACETS`.
fn gem_mesh() -> Mesh {
    let (w, h) = (GEM_HALF_WIDTH, GEM_HALF_WIDTH * 1.6);
    let ring = [Vec3::X * w, Vec3::Z * w, Vec3::NEG_X * w, Vec3::NEG_Z * w];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut colours = Vec::new();
    for (half, (tip, up)) in [(Vec3::Y * h, true), (Vec3::NEG_Y * h, false)]
        .into_iter()
        .enumerate()
    {
        for at in 0..4 {
            let (a, b) = (ring[at], ring[(at + 1) % 4]);
            let face = if up { [tip, b, a] } else { [tip, a, b] };
            let normal = (face[1] - face[0]).cross(face[2] - face[0]).normalize();
            let shade = FACETS[half * 4 + at];
            positions.extend(face.map(|v| v.to_array()));
            normals.extend([normal.to_array(); 3]);
            colours.extend([[shade, shade, shade, 1.0]; 3]);
        }
    }
    let indices = (0..positions.len() as u32).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(indices))
}

/// The centre of the face that holds `crystal`: where its socket lies.
pub fn face_centre(crystal: &Crystal) -> Vec3 {
    crystal.cell.as_vec3() + Vec3::splat(0.5) + crystal.pull.pull().as_vec3() * 0.5
}

/// Where the centre of the gem of `crystal` floats, `t` seconds into its bob.
pub fn gem_centre(crystal: &Crystal, t: f32) -> Vec3 {
    let half_height = GEM_HALF_WIDTH * 1.6;
    let bob = BOB * (t * std::f32::consts::TAU / BOB_SECONDS).sin();
    face_centre(crystal) + crystal.pull.up() * (SOCKET + GEM_GAP + half_height + bob)
}

/// The lit crystals of `world` within `radius` blocks of `eye`, the nearest first, `most` at
/// most. Looks at the crystals `ChunkMap` indexes in the chunks about `eye`.
pub fn nearest_lit(world: &ChunkMap, eye: Vec3, radius: f32, most: usize) -> Vec<Crystal> {
    let reach = (radius / CHUNK_SIZE as f32).ceil() as i32;
    let centre = global_block_to_chunk_pos(&eye.floor().as_ivec3());
    let mut found: Vec<(f32, Crystal)> = Vec::new();
    for x in -reach..=reach {
        for y in -reach..=reach {
            for z in -reach..=reach {
                let chunk = centre + IVec3::new(x, y, z);
                for crystal in world.crystals_of_chunk(chunk) {
                    let distance = (crystal.cell.as_vec3() + 0.5).distance(eye);
                    if crystal.lit && distance <= radius {
                        found.push((distance, *crystal));
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.truncate(most);
    found.into_iter().map(|(_, crystal)| crystal).collect()
}

/// Looks for the lit crystals near the camera again, every `SCAN_SECONDS` or as soon as a block
/// changed.
fn find_crystals(
    time: Res<Time>,
    mut since: Local<f32>,
    mut changed: MessageReader<BlockChanged>,
    world: Res<ClientWorldMap>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut near: ResMut<NearCrystals>,
) {
    *since += time.delta_secs();
    let block_changed = changed.read().count() > 0;
    if *since < SCAN_SECONDS && !block_changed {
        return;
    }
    let Ok(camera) = camera.single() else {
        return;
    };
    *since = 0.0;
    shared::perf_scope!("client.crystals.find");
    let found = nearest_lit(&world.blocks, camera.translation(), GEM_DISTANCE, MAX_GEMS);
    if near.0 != found {
        near.0 = found;
    }
}

/// Gives each lit crystal near the camera its gem, and takes away the gems of the others.
fn sync_gems(
    mut commands: Commands,
    near: Res<NearCrystals>,
    looks: Res<CrystalLooks>,
    gems: Query<(Entity, &Gem)>,
) {
    if !near.is_changed() {
        return;
    }
    let mut wanted: HashMap<IVec3, Crystal> = near.0.iter().map(|c| (c.cell, *c)).collect();
    for (entity, gem) in &gems {
        if wanted.get(&gem.crystal.cell) == Some(&gem.crystal) {
            wanted.remove(&gem.crystal.cell);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for crystal in wanted.into_values() {
        let phase = phase_of(crystal.cell);
        commands.spawn((
            Name::new("Gravity crystal gem"),
            Gem {
                crystal,
                phase,
                next_mote: phase,
                motes: 0,
            },
            Mesh3d(looks.gem.clone()),
            MeshMaterial3d(looks.lit.clone()),
            Transform::from_translation(gem_centre(&crystal, phase))
                .with_rotation(crystal.pull.rotation()),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// A number from 0 to `BOB_SECONDS` of its own for the crystal at `cell`.
fn phase_of(cell: IVec3) -> f32 {
    let hash = cell.x.wrapping_mul(73_856_093)
        ^ cell.y.wrapping_mul(19_349_663)
        ^ cell.z.wrapping_mul(83_492_791);
    (hash.rem_euclid(1000) as f32 / 1000.0) * BOB_SECONDS
}

/// Turns the gems about their pull and bobs them.
fn float_gems(time: Res<Time>, mut gems: Query<(&Gem, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (gem, mut transform) in &mut gems {
        let t = t + gem.phase;
        transform.translation = gem_centre(&gem.crystal, t);
        transform.rotation = gem.crystal.pull.rotation() * Quat::from_rotation_y(t * SPIN);
    }
}

/// Sends out the motes of the gems nearest the camera: each falls from somewhere in the field,
/// across the pull about its crystal, toward the face that holds it, and goes as it reaches it.
fn send_motes(
    mut commands: Commands,
    time: Res<Time>,
    looks: Res<CrystalLooks>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut gems: Query<(Entity, &mut Gem)>,
    motes: Query<(), With<CrystalMote>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let eye = camera.translation();
    let mut alive = motes.iter().count();
    let mut near: Vec<(f32, Entity)> = gems
        .iter()
        .map(|(entity, gem)| (face_centre(&gem.crystal).distance(eye), entity))
        .filter(|(distance, _)| *distance <= MOTES_DISTANCE)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(MOTE_CRYSTALS);
    let mut rng = rand::thread_rng();
    for (_, entity) in near {
        let Ok((_, mut gem)) = gems.get_mut(entity) else {
            continue;
        };
        gem.next_mote -= time.delta_secs();
        if gem.next_mote > 0.0 || gem.motes >= MOTES_PER_GEM || alive >= MAX_MOTES {
            continue;
        }
        gem.next_mote = MOTE_EVERY * rng.gen_range(0.6..1.4);
        gem.motes += 1;
        alive += 1;
        let pull = gem.crystal.pull.pull().as_vec3();
        // the two axes across the pull
        let (u, v) = pull.any_orthonormal_pair();
        let across = u * rng.gen_range(-MOTE_ACROSS..MOTE_ACROSS)
            + v * rng.gen_range(-MOTE_ACROSS..MOTE_ACROSS);
        let height = rng.gen_range(MOTE_HEIGHT[0]..MOTE_HEIGHT[1]);
        let speed = rng.gen_range(MOTE_SPEED[0]..MOTE_SPEED[1]);
        let at = face_centre(&gem.crystal) + across - pull * height;
        commands.spawn((
            Name::new("Gravity crystal mote"),
            CrystalMote {
                gem: entity,
                velocity: pull * speed,
                age: 0.0,
                life: (height - 0.05) / speed,
                size: rng.gen_range(0.06..0.12),
            },
            Mesh3d(looks.mote.clone()),
            MeshMaterial3d(looks.mote_glow.clone()),
            Transform::from_translation(at).with_scale(Vec3::ZERO),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// Moves the motes, turned to the camera, swelling in and out of their life, and takes away those
/// at its end.
fn drift_motes(
    mut commands: Commands,
    time: Res<Time>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut motes: Query<(Entity, &mut CrystalMote, &mut Transform)>,
    mut gems: Query<&mut Gem>,
) {
    let turn = camera.single().map(GlobalTransform::rotation).ok();
    let dt = time.delta_secs();
    for (entity, mut mote, mut transform) in &mut motes {
        mote.age += dt;
        if mote.age >= mote.life {
            commands.entity(entity).despawn();
            if let Ok(mut gem) = gems.get_mut(mote.gem) {
                gem.motes = gem.motes.saturating_sub(1);
            }
            continue;
        }
        transform.translation += mote.velocity * dt;
        let k = mote.age / mote.life;
        let swell = (k * 5.0).min(1.0) * ((1.0 - k) * 8.0).min(1.0);
        transform.scale = Vec3::splat(mote.size * swell);
        if let Some(turn) = turn {
            transform.rotation = turn;
        }
    }
}

/// The volume of the hum of a crystal `distance` blocks from the ears.
pub fn hum_volume(distance: f32) -> f32 {
    let k = (1.0 - distance / HUM_DISTANCE).clamp(0.0, 1.0);
    HUM_VOLUME * k * k
}

/// The speed the hum of the crystal at `cell` plays at, a little off 1, so that two crystals
/// side by side do not hum as one.
fn hum_speed(cell: IVec3) -> f32 {
    0.96 + 0.08 * phase_of(cell) / BOB_SECONDS
}

/// Hums near the nearest lit crystals, `HUMS` at most: a loop from each gem, louder as the ears
/// come near, which starts when they come within hearing and stops once they are gone.
#[allow(clippy::too_many_arguments)]
fn hum(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AudioSettings>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    gems: Query<&Gem>,
    mut hums: Query<(
        Entity,
        &mut CrystalHum,
        &mut Transform,
        Option<&mut VoiceSink>,
    )>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let ears = camera.translation();
    let mut near: Vec<(f32, Crystal)> = gems
        .iter()
        .map(|gem| (gem_centre(&gem.crystal, 0.0).distance(ears), gem.crystal))
        .filter(|(distance, _)| *distance < HUM_DISTANCE)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(HUMS);
    let mut targets: HashMap<IVec3, (f32, Vec3)> = near
        .iter()
        .map(|(distance, crystal)| {
            let at = gem_centre(crystal, 0.0);
            (crystal.cell, (hum_volume(*distance), at))
        })
        .collect();
    let secs = time.delta_secs();
    let channel = settings.volume_of(Channel::Effects);
    for (entity, mut hum, mut transform, sink) in &mut hums {
        let target = match targets.remove(&hum.cell) {
            Some((volume, at)) => {
                transform.translation = at;
                volume
            }
            None => 0.0,
        };
        hum.volume = ease(hum.volume, target, secs);
        if hum.volume <= 0.0 && target <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(mut sink) = sink {
            let gain = sink_gain(hum.volume, channel);
            sink.set_volume(Volume::Linear(gain));
            if gain > 0.0 && sink.is_paused() {
                sink.play();
            }
        }
    }
    for (cell, (volume, at)) in targets {
        if volume <= 0.0 {
            continue;
        }
        let Some(source) = named.get(HUM_SOUND, &asset_server) else {
            continue;
        };
        commands.spawn((
            Name::new("Gravity crystal hum"),
            Voice::new(source, Bus::Ambience),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.0))
                .with_speed(hum_speed(cell))
                .with_spatial(true),
            Transform::from_translation(at),
            CrystalHum { cell, volume: 0.0 },
            DespawnOnExit(GameState::Game),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::gravity::Gravity;
    use shared::world::signal::state;
    use shared::world::{BlockData, BlockDirection, BlockId};

    /// A gravity crystal held by the block a `pull` away from it, lit or out.
    fn crystal(pull: Gravity, lit: bool) -> BlockData {
        let (direction, level) = match pull {
            Gravity::Down => (BlockDirection::Front, state::DOWN),
            Gravity::Up => (BlockDirection::Front, state::UP),
            _ => (BlockDirection::toward(pull.pull()).unwrap(), 0),
        };
        let id = if lit {
            BlockId::GravityCrystal
        } else {
            BlockId::GravityCrystalOut
        };
        BlockData {
            level,
            ..BlockData::new(id, direction)
        }
    }

    #[test]
    fn a_gem_floats_a_third_of_a_block_over_its_socket_against_the_pull() {
        for pull in Gravity::ALL {
            let cell = IVec3::new(3, 70, -2);
            let c = Crystal {
                cell,
                pull,
                lit: true,
            };
            let face = face_centre(&c);
            // on the face shared with the block holding it
            let holder = (cell + pull.pull()).as_vec3() + 0.5;
            assert!(
                (holder - face).abs().max_element() <= 0.5 + 1e-5,
                "{pull:?}"
            );
            assert!((face - holder).dot(pull.up()) > 0.49, "{pull:?}");
            for t in [0.0, 0.8, 1.6, 2.4] {
                let gem = gem_centre(&c, t);
                let height = (gem - face).dot(pull.up());
                let tip = height - GEM_HALF_WIDTH * 1.6;
                assert!(tip - SOCKET > 0.2 && tip - SOCKET < 0.36, "{pull:?} {tip}");
                // within its cell, straight over the socket
                assert!(height + GEM_HALF_WIDTH * 1.6 < 1.0, "{pull:?}");
                assert!((gem - face).cross(pull.up()).length() < 1e-5, "{pull:?}");
            }
        }
    }

    #[test]
    fn the_gems_go_to_the_nearest_lit_crystals_within_reach() {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-80, 0, -16), IVec3::new(80, 47, 15));
        let eye = Vec3::new(0.5, 20.5, 0.5);
        // lit ones at 3, 10 and 70 blocks, one out at 2
        world.set_block(IVec3::new(3, 20, 0), crystal(Gravity::Up, true));
        world.set_block(IVec3::new(-10, 20, 0), crystal(Gravity::East, true));
        world.set_block(IVec3::new(70, 20, 0), crystal(Gravity::Down, true));
        world.set_block(IVec3::new(0, 22, 0), crystal(Gravity::Down, false));
        let cells = |found: Vec<Crystal>| found.iter().map(|c| c.cell).collect::<Vec<_>>();
        assert_eq!(
            cells(nearest_lit(&world, eye, GEM_DISTANCE, MAX_GEMS)),
            [IVec3::new(3, 20, 0), IVec3::new(-10, 20, 0)]
        );
        assert_eq!(
            cells(nearest_lit(&world, eye, GEM_DISTANCE, 1)),
            [IVec3::new(3, 20, 0)]
        );
        assert_eq!(
            nearest_lit(&world, eye, GEM_DISTANCE, 1)[0].pull,
            Gravity::Up
        );
    }

    #[test]
    fn the_hum_is_heard_near_a_crystal_only() {
        assert!(hum_volume(0.0) > hum_volume(5.0));
        assert!(hum_volume(5.0) > 0.0);
        assert_eq!(hum_volume(HUM_DISTANCE + 1.0), 0.0);
        for cell in [IVec3::ZERO, IVec3::new(5, -3, 99), IVec3::splat(-1000)] {
            assert!((0.96..=1.04).contains(&hum_speed(cell)));
        }
    }
}
