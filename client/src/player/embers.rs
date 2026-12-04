//! The embers of the wings and of the thermals: a puff of gold under the wings on each flap
//! (`Footwork::flaps`), a burst of sparks on an ember dive (`Footwork::burst_ms`), sparks off the
//! tips of the wings while gliding, drawn for every player from the state each shows, in the
//! colours of its wings (`Worn`): embers for the Ember Wings, cyan sparks for the Storm Wings,
//! which also crackle on a dash (`Footwork::dash_ms`), pale motes for the Veil Wings; and
//! embers rising over the lava around the local player, where its thermals are. All through
//! the cheap particles of `portal::particles`.

use std::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::armour::ArmourPiece;
use shared::players::wings::WingKind;
use shared::players::Player;
use shared::world::BlockId;

use super::armour::Worn;
use super::CurrentPlayerMarker;
use crate::portal::particles::spawn_particle;
use crate::world::ClientWorldMap;

/// The mesh and the glowing materials of the embers, made once.
#[derive(Resource, Default)]
pub struct Embers(
    Option<(
        Handle<Mesh>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
    )>,
);

const EMBER: Color = Color::srgb(1.0, 0.42, 0.1);
const GOLD: Color = Color::srgb(1.0, 0.78, 0.32);
/// The sparks of the Storm Wings, and the motes of the Veil Wings.
const STORM: Color = Color::srgb(0.45, 0.92, 1.0);
const VEIL: Color = Color::srgb(0.85, 0.85, 1.0);

/// Sparks a second off the tips of the wings of a glider.
const TIP_SPARK_RATE: f32 = 14.0;
/// How far out from the middle of the body the tips of spread wings are, in blocks.
const TIP_REACH: f32 = 1.5;

/// How often the lava around the local player is sampled for embers, in seconds, how many
/// columns each time, how far around it and how far down from a little above it, in blocks.
const SAMPLE_SECONDS: f32 = 0.1;
const SAMPLES: usize = 4;
const SAMPLE_RADIUS: f32 = 24.0;
const SAMPLE_ABOVE: i32 = 8;
const SAMPLE_DEPTH: i32 = 48;
/// How high over the lava the embers of a sampled column rise, at most, in blocks, and how many
/// a column throws.
const EMBER_HEIGHT: f32 = 20.0;
const EMBERS_PER_COLUMN: usize = 3;

/// The wings of a player last seen: the flaps it had spent and whether it burst.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Seen {
    flaps: u8,
    burst: bool,
    dash: bool,
}

/// Makes the mesh and the materials of the embers once.
fn assets(
    embers: &mut Embers,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> (
    Handle<Mesh>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
) {
    embers
        .0
        .get_or_insert_with(|| {
            let glowing = |color: Color| StandardMaterial {
                base_color: color,
                emissive: color.to_linear() * 3.0,
                unlit: true,
                ..default()
            };
            (
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(glowing(EMBER)),
                materials.add(glowing(GOLD)),
                materials.add(glowing(STORM)),
                materials.add(glowing(VEIL)),
            )
        })
        .clone()
}

/// Throws the embers of the flaps and of the dives each player makes, and the sparks off the
/// tips of the wings of those who glide.
pub fn throw_wing_embers(
    mut commands: Commands,
    time: Res<Time>,
    players: Query<(&Player, &Transform, Option<&Worn>)>,
    mut seen: Local<HashMap<PlayerId, Seen>>,
    mut embers: ResMut<Embers>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (mesh, ember, gold, storm, veil) = assets(&mut embers, &mut meshes, &mut materials);
    let mut rng = rand::thread_rng();
    seen.retain(|id, _| players.iter().any(|(player, ..)| player.id == *id));
    for (player, drawn, worn) in &players {
        let now = Seen {
            flaps: player.footwork.flaps,
            burst: player.footwork.burst_ms > 0,
            dash: player.footwork.dash_ms > 0,
        };
        let kind = worn
            .and_then(|worn| worn.0 .0[ArmourPiece::Chestplate as usize])
            .and_then(WingKind::of);
        let sparks = match kind {
            Some(WingKind::Storm) => &storm,
            Some(WingKind::Veil) => &veil,
            _ => &ember,
        };
        // A player first seen starts nothing
        let before = seen.insert(player.id, now).unwrap_or(now);
        let body = drawn.translation;
        let heading = player.velocity.normalize_or(Vec3::NEG_Z);
        let mut throw = |material: &Handle<StandardMaterial>, at, toward, life, size| {
            commands.queue(spawn_particle(
                mesh.clone(),
                material.clone(),
                at,
                life,
                size,
                toward,
            ));
        };
        let mut random = |y: f32| {
            Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-y..y),
                rng.gen_range(-1.0..1.0),
            )
        };
        if now.flaps > before.flaps {
            // The air beaten down and back
            for i in 0..14 {
                let spread = random(0.5);
                let toward = Vec3::NEG_Y * 3.0 - heading * 2.0 + spread * 1.5;
                throw(
                    &gold,
                    body + spread * 0.6,
                    toward,
                    0.7,
                    0.05 + 0.004 * i as f32,
                );
            }
        }
        if now.dash && !before.dash {
            // A crackle of lightning left behind along the dash
            for i in 0..40 {
                let out = random(1.0).normalize_or_zero();
                let toward = out * 3.0 - heading * 8.0;
                throw(
                    &storm,
                    body + out * 0.3 - heading * (i as f32 * 0.05),
                    toward,
                    0.4,
                    0.05 + 0.001 * i as f32,
                );
            }
        }
        if now.burst && !before.burst {
            // Sparks thrown out all around and behind the glider
            for i in 0..32 {
                let out = random(1.0).normalize_or_zero();
                let toward = out * 6.0 - heading * 4.0;
                throw(
                    sparks,
                    body + out * 0.4,
                    toward,
                    0.6,
                    0.06 + 0.001 * i as f32,
                );
            }
        }
        if !player.is_gliding {
            continue;
        }
        let spark = random(1.0);
        if (spark.y + 1.0) / 2.0 < TIP_SPARK_RATE * time.delta_secs() {
            // Off the tip of one wing or the other, left behind
            let side = heading.cross(Vec3::Y).normalize_or(Vec3::X);
            let tip = side * spark.x.signum();
            throw(sparks, body + tip * TIP_REACH, -heading * 0.5, 0.5, 0.06);
        }
    }
}

/// Throws embers over the lava around the local player, at random columns a few times a second:
/// the first block down each column, from a little above the player, that is lava throws a few
/// embers that rise and fade, so that a pool's thermal shows from afar.
pub fn show_thermals(
    mut commands: Commands,
    time: Res<Time>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    world_map: Res<ClientWorldMap>,
    mut since: Local<f32>,
    mut embers: ResMut<Embers>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Ok(player) = player.single() else {
        return;
    };
    *since += time.delta_secs();
    if *since < SAMPLE_SECONDS {
        return;
    }
    *since = 0.0;
    let (mesh, ember, gold, ..) = assets(&mut embers, &mut meshes, &mut materials);
    let mut rng = rand::thread_rng();
    let from = player.translation.floor().as_ivec3() + IVec3::Y * SAMPLE_ABOVE;
    for _ in 0..SAMPLES {
        let offset = Vec2::new(
            rng.gen_range(-SAMPLE_RADIUS..SAMPLE_RADIUS),
            rng.gen_range(-SAMPLE_RADIUS..SAMPLE_RADIUS),
        );
        let column = from + IVec3::new(offset.x as i32, 0, offset.y as i32);
        let top = (0..SAMPLE_DEPTH).find_map(|depth| {
            let at = column - IVec3::Y * depth;
            world_map.blocks.get_block(at).map(|block| (at, block.id))
        });
        let Some((at, BlockId::Lava)) = top else {
            continue;
        };
        let room = (from.y - at.y) as f32;
        for i in 0..EMBERS_PER_COLUMN {
            let height = rng.gen_range(1.0..EMBER_HEIGHT.min(room).max(1.5));
            let jitter = Vec3::new(rng.gen_range(0.0..1.0), 0.0, rng.gen_range(0.0..1.0));
            let material = if i == 0 { &gold } else { &ember };
            commands.queue(spawn_particle(
                mesh.clone(),
                material.clone(),
                at.as_vec3() + jitter + Vec3::Y * height,
                rng.gen_range(1.0..1.8),
                rng.gen_range(0.06..0.12),
                Vec3::new(0.0, rng.gen_range(1.5..3.0), 0.0),
            ));
        }
    }
}
