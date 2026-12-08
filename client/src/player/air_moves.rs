//! The air accessories as they are seen and heard (`shared::players::air_moves`), for every
//! player from the state each shows: a ring of wind at the feet and a whoof on each air jump
//! (`Footwork::air_jumped`), two flame jets at the heels while the Rocket Boots thrust
//! (`Footwork::rocketing`), the pop of their burner as they catch fire again, and their cough
//! as the fuel runs out (`Footwork::rocket_spent_ms`). The roar of the local player's boots is a
//! loop of `audio::glide`.

use std::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::constants::ROCKET_FUEL_MS;
use shared::players::Player;

use crate::audio::sounds::Sound;
use crate::audio::PlaySound;
use crate::portal::particles::spawn_particle;

/// The mesh and the materials of the wind and the flames, made once.
#[derive(Resource, Default)]
pub struct AirAssets(
    Option<(
        Handle<Mesh>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
        Handle<StandardMaterial>,
    )>,
);

/// The wind of an air jump, and the flames of the boots, hot and hotter.
const WIND: Color = Color::srgba(0.86, 0.95, 1.0, 0.8);
const FLAME: Color = Color::srgb(1.0, 0.45, 0.1);
const CORE: Color = Color::srgb(1.0, 0.86, 0.45);

/// How many specks the ring of an air jump throws, and how fast out, in blocks/s.
const RING_SPECKS: usize = 18;
const RING_SPEED: f32 = 3.5;
/// Flames a second out of each heel while the boots thrust.
const FLAME_RATE: f32 = 70.0;
/// How far apart the heels are, from the middle of the body, in blocks.
const HEEL_SPREAD: f32 = 0.12;
/// How long the boots must have been cold, in seconds, for the pop of their burner to be heard
/// again: their thrust comes and goes as they hold a climb.
const COLD_SECONDS: f32 = 0.4;

/// What a player was last seen doing in the air.
#[derive(Clone, Copy, Default)]
pub struct Seen {
    air_jumped: u8,
    rocket_spent_ms: u32,
    /// Seconds since the boots last thrust.
    cold: f32,
}

fn assets(
    air: &mut AirAssets,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> (
    Handle<Mesh>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
    Handle<StandardMaterial>,
) {
    air.0
        .get_or_insert_with(|| {
            let glowing = |color: Color| StandardMaterial {
                base_color: color,
                emissive: color.to_linear() * 3.0,
                unlit: true,
                ..default()
            };
            (
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(StandardMaterial {
                    base_color: WIND,
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    ..default()
                }),
                materials.add(glowing(FLAME)),
                materials.add(glowing(CORE)),
            )
        })
        .clone()
}

/// Shows and plays the air jumps and the rockets of every player.
pub fn show_air_moves(
    mut commands: Commands,
    time: Res<Time>,
    players: Query<(&Player, &Transform)>,
    mut seen: Local<HashMap<PlayerId, Seen>>,
    mut air: ResMut<AirAssets>,
    mut sounds: MessageWriter<PlaySound>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (mesh, wind, flame, core) = assets(&mut air, &mut meshes, &mut materials);
    let mut rng = rand::thread_rng();
    seen.retain(|id, _| players.iter().any(|(player, _)| player.id == *id));
    for (player, drawn) in &players {
        let footwork = &player.footwork;
        let thrusting = footwork.rocketing && !player.is_dead();
        // A player first seen starts nothing
        let before = seen.get(&player.id).copied().unwrap_or(Seen {
            air_jumped: footwork.air_jumped,
            rocket_spent_ms: footwork.rocket_spent_ms,
            cold: 0.0,
        });
        let cold = if thrusting {
            0.0
        } else {
            before.cold + time.delta_secs()
        };
        seen.insert(
            player.id,
            Seen {
                air_jumped: footwork.air_jumped,
                rocket_spent_ms: footwork.rocket_spent_ms,
                cold,
            },
        );
        let up = player.gravity.up();
        let feet = drawn.translation - up * (player.height / 2.0);
        if footwork.air_jumped != before.air_jumped {
            sounds.write(PlaySound::at(Sound::AirJump, feet));
            // A ring of wind blown out along the floor of the player's gravity
            for i in 0..RING_SPECKS {
                let angle = std::f32::consts::TAU * i as f32 / RING_SPECKS as f32;
                let out = player
                    .gravity
                    .to_world(Vec3::new(angle.cos(), 0.0, angle.sin()));
                commands.queue(spawn_particle(
                    mesh.clone(),
                    wind.clone(),
                    feet + out * 0.3,
                    rng.gen_range(0.35..0.5),
                    rng.gen_range(0.05..0.08),
                    out * RING_SPEED - up * 0.5,
                ));
            }
        }
        if thrusting && before.cold >= COLD_SECONDS {
            sounds.write(PlaySound::at(Sound::RocketIgnite, feet));
        }
        if footwork.rocket_spent_ms == ROCKET_FUEL_MS && before.rocket_spent_ms < ROCKET_FUEL_MS {
            sounds.write(PlaySound::at(Sound::RocketCough, feet));
        }
        if !thrusting {
            continue;
        }
        // Two jets down from the heels, a little behind the feet
        let side = drawn.rotation * Vec3::X;
        let back = drawn.rotation * Vec3::Z;
        for heel in [-HEEL_SPREAD, HEEL_SPREAD] {
            let jets = FLAME_RATE * time.delta_secs();
            let count = jets.floor() as usize + usize::from(rng.gen_range(0.0..1.0) < jets.fract());
            for _ in 0..count {
                let spread = Vec3::new(
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(-1.0..1.0),
                ) * 0.6;
                let hot = rng.gen_range(0.0..1.0) < 0.35;
                commands.queue(spawn_particle(
                    mesh.clone(),
                    if hot { core.clone() } else { flame.clone() },
                    feet + side * heel + back * 0.08,
                    rng.gen_range(0.15..0.3),
                    rng.gen_range(0.05..0.09),
                    -up * 5.0 + spread + player.velocity * 0.5,
                ));
            }
        }
    }
}
