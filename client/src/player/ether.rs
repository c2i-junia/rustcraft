//! The ether runes as they are seen and heard (`shared::players::ether`): the afterimages a blink
//! leaves along its path, the pale column of light of a rising column with its motes, the puff
//! of a slab of an ether bridge fading, and their sounds. The columns and the slabs the client
//! predicted run out here too, by the frame, as the server's run out by the tick.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::constants::{COLUMN_HEIGHT, COLUMN_RADIUS};
use shared::players::ether::Blink;
use shared::players::Player;
use shared::world::{BlockId, EtherColumn};

use crate::audio::sounds::Sound;
use crate::audio::PlaySound;
use crate::portal::particles::{spawn_particle, spawn_turned_particle};
use crate::state::GameState;
use crate::world::{BlockChanged, ClientWorldMap};

/// The meshes and the materials of the ether, made once: the body of an afterimage, the column,
/// a mote; the afterimage's, the column's and the motes' glow.
#[derive(Resource, Default)]
pub struct EtherLooks(Option<Looks>);

#[derive(Clone)]
struct Looks {
    body: Handle<Mesh>,
    column: Handle<Mesh>,
    mote: Handle<Mesh>,
    ghost: Handle<StandardMaterial>,
    light: Handle<StandardMaterial>,
    spark: Handle<StandardMaterial>,
}

/// The teal of the ether, the pale one of the column and the sparks' white.
const ETHER: Color = Color::srgb(0.31, 0.76, 0.75);
const PALE: Color = Color::srgb(0.62, 0.94, 0.88);
const SPARK: Color = Color::srgb(0.9, 1.0, 0.98);

/// How many afterimages a blink leaves between where it started and where it ended, and how long
/// the first and the last of them last, in seconds: those nearer the end last longer.
const AFTERIMAGES: usize = 5;
const AFTERIMAGE_SECONDS: (f32, f32) = (0.18, 0.42);
/// The box of an afterimage of a body 1.8 high.
const BODY: Vec3 = Vec3::new(0.6, 1.8, 0.32);

/// How many motes a second rise in a column, and how fast, in blocks/s.
const MOTES_PER_SECOND: f32 = 28.0;
const MOTE_RISE: (f32, f32) = (3.0, 6.0);
/// How long a column takes to thin away at its end, in ms.
const COLUMN_THIN_MS: f32 = 600.0;

/// How many sparks puff out of a slab fading, and how seldom its sound is heard again, in
/// seconds: a bridge's slabs fade one after the other.
const SLAB_SPARKS: usize = 4;
const SLAB_SOUND_EVERY: f32 = 0.15;

/// A column of light drawn by `draw_columns`, which keeps as many as there are columns.
#[derive(Component)]
pub struct ColumnLight;

/// Makes the meshes and the materials once.
fn looks(
    looks: &mut EtherLooks,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Looks {
    looks
        .0
        .get_or_insert_with(|| {
            let glow = |color: Color, strength: f32| StandardMaterial {
                base_color: Color::from(LinearRgba::from(color) * strength),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                double_sided: true,
                fog_enabled: false,
                ..default()
            };
            Looks {
                body: meshes.add(Cuboid::from_size(BODY)),
                column: meshes.add(column_mesh()),
                mote: meshes.add(Cuboid::from_length(1.0)),
                ghost: materials.add(glow(ETHER, 0.55)),
                light: materials.add(glow(PALE, 0.35)),
                spark: materials.add(StandardMaterial {
                    base_color: SPARK,
                    emissive: LinearRgba::from(SPARK) * 3.0,
                    unlit: true,
                    ..default()
                }),
            }
        })
        .clone()
}

/// The mesh of a column, its base at its origin: an open cylinder of `COLUMN_RADIUS` and
/// `COLUMN_HEIGHT`, bright at its foot and fading out toward its top (its vertices' colours).
fn column_mesh() -> Mesh {
    let mut mesh = Cylinder::new(COLUMN_RADIUS, COLUMN_HEIGHT)
        .mesh()
        .resolution(24)
        .segments(8)
        .build()
        .translated_by(Vec3::Y * COLUMN_HEIGHT / 2.0);
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!("a cylinder has positions");
    };
    let colours: Vec<[f32; 4]> = positions
        .iter()
        .map(|[_, y, _]| {
            let shade = (1.0 - y / COLUMN_HEIGHT).powf(1.5);
            [shade, shade, shade, 1.0]
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    mesh.asset_usage = RenderAssetUsages::RENDER_WORLD;
    mesh
}

/// The afterimages of a blink: the transforms of the bodies left from its start to its end
/// (the last just short of where the body is now), turned as `rotation`, and how long each
/// lasts.
fn afterimages(
    blink: &Blink,
    rotation: Quat,
    scale: f32,
) -> impl Iterator<Item = (Transform, f32)> {
    let Blink { from, to, .. } = *blink;
    (0..AFTERIMAGES).map(move |i| {
        let t = i as f32 / AFTERIMAGES as f32;
        let (first, last) = AFTERIMAGE_SECONDS;
        (
            Transform::from_translation(from.lerp(to, t))
                .with_rotation(rotation)
                .with_scale(Vec3::splat(scale)),
            first + (last - first) * t,
        )
    })
}

/// How the afterimages of the blink of `player` are turned: standing along its gravity's up,
/// facing the way it stepped, or the way it looks when it stepped straight up or down.
fn facing(blink: &Blink, player: &Player) -> Quat {
    let up = -player.gravity.pull().as_vec3();
    let flat = |v: Vec3| (v - up * v.dot(up)).try_normalize();
    let forward = flat(blink.to - blink.from)
        .or_else(|| flat(player.camera_transform.forward().as_vec3()))
        .unwrap_or_else(|| up.any_orthonormal_vector());
    Transform::default().looking_to(forward, up).rotation
}

/// Runs the columns and the slabs the client knows down by the time of the frame, as the server
/// does by its ticks, and tells of the slabs taken away.
pub fn fade_ether(
    time: Res<Time>,
    mut world_map: ResMut<ClientWorldMap>,
    mut carried: Local<f32>,
    mut block_changes: MessageWriter<BlockChanged>,
) {
    *carried += time.delta_secs() * 1000.0;
    let delta_ms = carried.floor();
    *carried -= delta_ms;
    let delta_ms = delta_ms as u32;
    if delta_ms == 0 {
        return;
    }
    world_map.blocks.ether_columns_mut().fade(delta_ms);
    let before = Some(shared::world::BlockData::new(
        BlockId::EtherSlab,
        shared::world::BlockDirection::Front,
    ));
    let gone = world_map.blocks.fade_ether_slabs(delta_ms);
    block_changes.write_batch(gone.into_iter().map(|position| BlockChanged {
        position,
        before,
        after: None,
        by_local_player: true,
    }));
}

/// What the ether of a player last showed: the blink and whether its bridge was open.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Seen {
    blink: Option<(Vec3, Vec3)>,
    bridge: bool,
}

/// Leaves the afterimages of each player's new blink, and plays the sounds of its blinks and of
/// the bridges it opens.
pub fn show_blinks(
    mut commands: Commands,
    players: Query<&Player>,
    mut seen: Local<HashMap<PlayerId, Seen>>,
    mut ether_looks: ResMut<EtherLooks>,
    (meshes, materials, mut sounds): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
        MessageWriter<PlaySound>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    seen.retain(|id, _| players.iter().any(|player| player.id == *id));
    for player in &players {
        let ether = &player.footwork.ether;
        let now = Seen {
            blink: ether.blink.map(|blink| (blink.from, blink.to)),
            bridge: ether.bridge.is_some(),
        };
        let Some(before) = seen.insert(player.id, now) else {
            continue;
        };
        if let Some(blink) = ether.blink.filter(|_| now.blink != before.blink) {
            let looks = looks(&mut ether_looks, &mut meshes, &mut materials);
            let rotation = facing(&blink, player);
            for (transform, lifetime) in afterimages(&blink, rotation, player.height / 1.8) {
                commands.queue(spawn_turned_particle(
                    looks.body.clone(),
                    looks.ghost.clone(),
                    transform,
                    lifetime,
                    transform.scale.x,
                    Vec3::ZERO,
                ));
            }
            sounds.write(PlaySound::at(Sound::EtherStep, blink.to));
        }
        if now.bridge && !before.bridge {
            sounds.write(PlaySound::at(Sound::EtherBridge, player.position));
        }
    }
}

/// Draws a pale column of light over each rising column, thinning away at its end, with motes
/// rising in it, and plays the sound of each column raised.
#[allow(clippy::too_many_arguments)]
pub fn draw_columns(
    mut commands: Commands,
    time: Res<Time>,
    world_map: Res<ClientWorldMap>,
    mut lights: Query<(&mut Transform, &mut Visibility), With<ColumnLight>>,
    mut heard: Local<HashSet<(PlayerId, u64)>>,
    mut ether_looks: ResMut<EtherLooks>,
    (meshes, materials, mut sounds): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
        MessageWriter<PlaySound>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let columns: Vec<EtherColumn> = world_map.blocks.ether_columns().iter().copied().collect();
    heard.retain(|key| columns.iter().any(|c| (c.caster, c.cast_ms) == *key));
    if columns.is_empty() && lights.is_empty() {
        return;
    }
    let looks = looks(&mut ether_looks, &mut meshes, &mut materials);
    let mut rng = rand::thread_rng();
    let mut wanted = columns.iter().map(|column| {
        let thin = (column.left_ms as f32 / COLUMN_THIN_MS).min(1.0);
        // the mesh is a rune's column, `COLUMN_HEIGHT` high: an updraft of a spell may be taller
        let tall = column.height / COLUMN_HEIGHT;
        Transform::from_translation(column.base).with_scale(Vec3::new(thin, tall, thin))
    });
    for (mut transform, mut visibility) in &mut lights {
        match wanted.next() {
            Some(column) => {
                *transform = column;
                visibility.set_if_neq(Visibility::Inherited);
            }
            None => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }
    for column in wanted {
        commands.spawn((
            ColumnLight,
            Mesh3d(looks.column.clone()),
            MeshMaterial3d(looks.light.clone()),
            column,
            Visibility::Inherited,
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
    for column in &columns {
        if heard.insert((column.caster, column.cast_ms)) {
            sounds.write(PlaySound::at(Sound::RisingColumn, column.base));
        }
        let motes = MOTES_PER_SECOND * time.delta_secs();
        let count = motes.floor() as usize + usize::from(rng.gen_bool(motes.fract() as f64));
        for _ in 0..count {
            let angle = rng.gen_range(0.0..std::f32::consts::TAU);
            let out = COLUMN_RADIUS * rng.gen_range(0.0f32..1.0).sqrt();
            let at = column.base
                + Vec3::new(
                    angle.cos() * out,
                    rng.gen_range(0.0..column.height * 0.6),
                    angle.sin() * out,
                );
            commands.queue(spawn_particle(
                looks.mote.clone(),
                looks.spark.clone(),
                at,
                rng.gen_range(0.8..1.6),
                rng.gen_range(0.04..0.08),
                Vec3::Y * rng.gen_range(MOTE_RISE.0..MOTE_RISE.1),
            ));
        }
    }
}

/// Puffs sparks out of each slab of an ether bridge fading, with its sound.
pub fn show_fading_slabs(
    mut commands: Commands,
    time: Res<Time>,
    mut changes: MessageReader<BlockChanged>,
    mut last_heard: Local<Option<f32>>,
    mut ether_looks: ResMut<EtherLooks>,
    (meshes, materials, mut sounds): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
        MessageWriter<PlaySound>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let now = time.elapsed_secs();
    let mut rng = rand::thread_rng();
    for change in changes.read() {
        let faded = change.before.is_some_and(|b| b.id == BlockId::EtherSlab)
            && change.after.is_none_or(|b| b.id != BlockId::EtherSlab);
        if !faded {
            continue;
        }
        let looks = looks(&mut ether_looks, &mut meshes, &mut materials);
        let centre = change.position.as_vec3() + Vec3::new(0.5, 0.9, 0.5);
        for _ in 0..SLAB_SPARKS {
            let jitter = Vec3::new(rng.gen_range(-0.4..0.4), 0.0, rng.gen_range(-0.4..0.4));
            commands.queue(spawn_particle(
                looks.mote.clone(),
                looks.spark.clone(),
                centre + jitter,
                rng.gen_range(0.4..0.8),
                rng.gen_range(0.05..0.09),
                Vec3::new(jitter.x, rng.gen_range(0.5..1.5), jitter.z),
            ));
        }
        if last_heard.is_none_or(|at| now - at >= SLAB_SOUND_EVERY) {
            *last_heard = Some(now);
            sounds.write(PlaySound::at(Sound::EtherSlabFade, centre));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal::particles::Particle;
    use shared::players::ether::Bridge;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<EtherLooks>()
            .init_resource::<ClientWorldMap>()
            .add_message::<PlaySound>()
            .add_message::<BlockChanged>()
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(16),
            ));
        app
    }

    /// Runs `frames` frames, and returns what they asked to be heard.
    fn run(app: &mut App, frames: usize) -> Vec<Sound> {
        let mut heard = Vec::new();
        for _ in 0..frames {
            app.update();
            heard.extend(
                app.world_mut()
                    .resource_mut::<Messages<PlaySound>>()
                    .drain()
                    .map(|request| request.sound),
            );
        }
        heard
    }

    fn particles(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<Particle>>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn a_blink_leaves_afterimages_along_its_path_and_is_heard_once() {
        let mut app = app();
        app.add_systems(Update, show_blinks);
        let mut player = Player::new(1, "blinker".into(), Vec3::ZERO, Transform::default());
        let entity = app
            .world_mut()
            .spawn((player.clone(), Transform::default()))
            .id();
        assert!(run(&mut app, 1).is_empty());
        assert_eq!(particles(&mut app), 0);
        player.footwork.ether.blink = Some(Blink {
            from: Vec3::ZERO,
            to: Vec3::new(0.0, 0.0, -5.0),
            left_ms: 400,
        });
        player.footwork.ether.bridge = Some(Bridge {
            level: -2,
            left_ms: 5000,
        });
        app.world_mut().entity_mut(entity).insert(player);
        let heard = run(&mut app, 2);
        assert_eq!(particles(&mut app), AFTERIMAGES);
        assert_eq!(heard, [Sound::EtherStep, Sound::EtherBridge]);
        // Along the path, from where it started, those further lasting longer
        let images: Vec<(Transform, f32)> = afterimages(
            &Blink {
                from: Vec3::ZERO,
                to: Vec3::new(0.0, 0.0, -5.0),
                left_ms: 400,
            },
            Quat::IDENTITY,
            1.0,
        )
        .collect();
        assert_eq!(images[0].0.translation, Vec3::ZERO);
        assert!(images
            .windows(2)
            .all(|w| w[1].0.translation.z < w[0].0.translation.z));
        assert!(images.windows(2).all(|w| w[1].1 > w[0].1));
        // Standing along the gravity's up, facing the way of the step
        let player = Player::new(1, "blinker".into(), Vec3::ZERO, Transform::default());
        let step = Blink {
            from: Vec3::ZERO,
            to: Vec3::new(-3.0, 4.0, 0.0),
            left_ms: 400,
        };
        let turned = facing(&step, &player);
        assert!((turned * Vec3::NEG_Z).dot(Vec3::NEG_X) > 0.999);
        assert!((turned * Vec3::Y).dot(Vec3::Y) > 0.999);
    }

    #[test]
    fn a_column_is_drawn_while_it_stands_with_its_motes_and_heard_once() {
        let mut app = app();
        app.add_systems(Update, (fade_ether, draw_columns).chain());
        let column = EtherColumn {
            base: Vec3::new(0.5, 64.0, 0.5),
            height: shared::players::constants::COLUMN_HEIGHT,
            left_ms: 6000,
            caster: 1,
            cast_ms: 10,
        };
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .ether_columns_mut()
            .raise(column);
        let heard = run(&mut app, 3);
        let lights: Vec<(Transform, Visibility)> = app
            .world_mut()
            .query_filtered::<(&Transform, &Visibility), With<ColumnLight>>()
            .iter(app.world())
            .map(|(t, v)| (*t, *v))
            .collect();
        assert_eq!(lights.len(), 1);
        assert_eq!(lights[0].0.translation, column.base);
        assert_eq!(lights[0].1, Visibility::Inherited);
        assert_eq!(heard, [Sound::RisingColumn]);
        // Gone, the light is hidden
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .ether_columns_mut()
            .replace(Vec::new());
        app.update();
        let hidden = app
            .world_mut()
            .query_filtered::<&Visibility, With<ColumnLight>>()
            .single(app.world())
            .copied()
            .unwrap();
        assert_eq!(hidden, Visibility::Hidden);
    }

    #[test]
    fn the_column_mesh_fades_toward_its_top() {
        let mesh = column_mesh();
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions");
        };
        let Some(VertexAttributeValues::Float32x4(colours)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("no colours");
        };
        for (position, colour) in positions.iter().zip(colours) {
            assert!(position[1] >= -1e-4 && position[1] <= COLUMN_HEIGHT + 1e-4);
            if position[1] < 1e-4 {
                assert!(colour[0] > 0.99);
            }
            if position[1] > COLUMN_HEIGHT - 1e-4 {
                assert!(colour[0] < 1e-4);
            }
        }
    }

    #[test]
    fn a_slab_the_client_laid_fades_with_sparks_and_a_sound() {
        let mut app = app();
        app.add_systems(Update, (fade_ether, show_fading_slabs).chain());
        {
            let mut world_map = app.world_mut().resource_mut::<ClientWorldMap>();
            world_map.blocks =
                shared::world::ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
            assert!(world_map.blocks.lay_ether_slab(IVec3::new(1, 2, 3), 1));
        }
        let heard = run(&mut app, 3);
        let world_map = app.world().resource::<ClientWorldMap>();
        assert_eq!(world_map.blocks.get_block(IVec3::new(1, 2, 3)), None);
        assert_eq!(particles(&mut app), SLAB_SPARKS);
        assert_eq!(heard, [Sound::EtherSlabFade]);
    }
}
