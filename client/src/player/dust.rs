//! The dust the moves of the body kick up (`movement::Footwork`): a puff as a slide starts and a
//! trail while it rubs the ground, a puff off the ledge of a mantle and off the wall of a
//! wall-kick, and chips off the wall at each bite of the ice axes. Drawn for every player, from
//! the state each shows.

use std::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::Player;

use crate::portal::particles::spawn_particle;

/// The mesh and the material of a speck of dust, made once.
#[derive(Resource, Default)]
pub struct Dust {
    mesh: Option<Handle<Mesh>>,
    material: Option<Handle<StandardMaterial>>,
}

/// The colour of dust, a light earth.
const DUST: [u8; 3] = [160, 138, 120];
/// Specks a second a slide trails on the ground.
const TRAIL_RATE: f32 = 30.0;

/// The moves of a player last seen, whose starts throw a puff.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Seen {
    sliding: bool,
    mantling: bool,
    kicks: u8,
    bites: u8,
}

/// Throws the dust of the moves each player starts, and the trail of its slide.
pub fn kick_up_dust(
    mut commands: Commands,
    time: Res<Time>,
    players: Query<(&Player, &Transform)>,
    mut seen: Local<HashMap<PlayerId, Seen>>,
    mut dust: ResMut<Dust>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let mesh = dust
        .mesh
        .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
        .clone();
    let material = dust
        .material
        .get_or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color: Color::srgb_u8(DUST[0], DUST[1], DUST[2]),
                perceptual_roughness: 1.0,
                ..default()
            })
        })
        .clone();
    let mut rng = rand::thread_rng();
    seen.retain(|id, _| players.iter().any(|(player, _)| player.id == *id));
    for (player, drawn) in &players {
        let footwork = player.footwork;
        let now = Seen {
            sliding: footwork.sliding,
            mantling: footwork.mantle.is_some(),
            kicks: footwork.kicks,
            bites: footwork.bites,
        };
        // A player first seen starts nothing
        let before = seen.insert(player.id, now).unwrap_or(now);
        // Along the floor of the player's gravity
        let up = player.gravity.up();
        let feet = drawn.translation - up * player.height / 2.0;
        let heading = (player.velocity - up * player.velocity.dot(up)).normalize_or_zero();
        let trail = player.on_ground && rng.gen_range(0.0..1.0) < TRAIL_RATE * time.delta_secs();
        let mut puff = |at: Vec3, toward: Vec3, specks: usize| {
            for _ in 0..specks {
                let spread = Vec3::new(
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(0.2..1.0),
                    rng.gen_range(-1.0..1.0),
                );
                commands.queue(spawn_particle(
                    mesh.clone(),
                    material.clone(),
                    at + spread * 0.1,
                    rng.gen_range(0.3..0.6),
                    rng.gen_range(0.04..0.08),
                    toward + spread * 0.8,
                ));
            }
        };
        if now.sliding && !before.sliding {
            puff(feet, -heading * 1.5, 8);
        }
        if now.sliding && trail {
            puff(feet - heading * 0.3, -heading, 1);
        }
        if let (true, false, Some(mantle)) = (now.mantling, before.mantling, footwork.mantle) {
            puff(mantle.to - up * player.height / 2.0, up * 0.5, 6);
        }
        if now.kicks > before.kicks {
            // Off the wall, behind the kick
            puff(drawn.translation - heading * 0.4, heading * 0.5, 10);
        }
        if let (true, Some(cling)) = (now.bites != before.bites, footwork.cling) {
            // Off the wall, where the axes bite over the head
            let wall = player.gravity.to_world(cling.wall);
            let axes = drawn.translation + wall * 0.4 + up * player.height * 0.4;
            puff(axes, -wall * 0.6 - up * 0.5, 4);
        }
    }
}
