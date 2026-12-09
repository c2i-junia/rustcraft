//! The fireballs the mods launch (`MobKind::Fireball`): a glowing orb (its model), which leaves a
//! trail of embers as it flies, drawn where the orb is drawn.

use bevy::prelude::*;
use rand::Rng;

use super::Mob;
use crate::portal::particles::spawn_particle;
use shared::world::MobKind;

/// The embers a fireball sheds per block it flies.
const EMBERS_PER_BLOCK: f32 = 3.0;
/// The most embers a fireball sheds in one frame, after a long one.
const MAX_EMBERS_A_FRAME: usize = 6;
/// The colours of the embers: from the white-hot core to the red of the flames.
const EMBER_COLORS: [[u8; 3]; 3] = [[255, 236, 150], [255, 150, 40], [220, 60, 20]];

/// The mesh of the embers and their materials, made with the first.
#[derive(Resource, Default)]
pub struct Embers {
    mesh: Option<Handle<Mesh>>,
    materials: Vec<Handle<StandardMaterial>>,
}

/// Where each fireball was drawn last frame, and the share of an ember it owes.
#[derive(Component, Default)]
pub struct Trail {
    last: Option<Vec3>,
    owed: f32,
}

/// Sheds the embers of each fireball along the way it was drawn since the last frame: they
/// drift up, shrink and fade.
pub fn trail_fireballs(
    mut commands: Commands,
    mut fireballs: Query<(Entity, &Mob, &Transform, Option<&mut Trail>)>,
    mut embers: ResMut<Embers>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let mut rng = rand::thread_rng();
    for (entity, mob, transform, trail) in &mut fireballs {
        if mob.kind != MobKind::Fireball {
            continue;
        }
        let Some(mut trail) = trail else {
            commands.entity(entity).try_insert(Trail {
                last: Some(transform.translation),
                owed: 0.0,
            });
            continue;
        };
        let now = transform.translation;
        let Some(last) = trail.last.replace(now) else {
            continue;
        };
        trail.owed += last.distance(now) * EMBERS_PER_BLOCK;
        let count = (trail.owed as usize).min(MAX_EMBERS_A_FRAME);
        trail.owed -= trail.owed.floor();
        if count == 0 {
            continue;
        }
        let mesh = embers
            .mesh
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone();
        if embers.materials.is_empty() {
            embers.materials = EMBER_COLORS
                .iter()
                .map(|&[r, g, b]| {
                    materials.add(StandardMaterial {
                        base_color: Color::srgba_u8(r, g, b, 230),
                        unlit: true,
                        alpha_mode: AlphaMode::Blend,
                        ..default()
                    })
                })
                .collect();
        }
        for k in 0..count {
            let along = last.lerp(now, (k as f32 + rng.gen_range(0.0..1.0)) / count as f32);
            let jitter = Vec3::new(
                rng.gen_range(-0.12..0.12),
                rng.gen_range(-0.12..0.12),
                rng.gen_range(-0.12..0.12),
            );
            let color = rng.gen_range(0..embers.materials.len());
            commands.queue(spawn_particle(
                mesh.clone(),
                embers.materials[color].clone(),
                along + jitter,
                rng.gen_range(0.25..0.5),
                rng.gen_range(0.06..0.12),
                Vec3::Y * rng.gen_range(0.3..0.9) + jitter,
            ));
        }
    }
}
