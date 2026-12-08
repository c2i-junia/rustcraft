//! The hexes the spells hold the mobs in (`Mob::hex`): a frozen mob stands in a shell of ice,
//! a burning one throws flames and smoke.

use std::collections::HashMap;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use rand::Rng;

use crate::mob::Mob;
use crate::portal::particles::spawn_particle;
use crate::state::GameState;

/// The shell of ice around the frozen mob `mob`.
#[derive(Component)]
pub struct IceShell {
    mob: Entity,
}

/// The ice's look, and the flames', made with the first.
#[derive(Default)]
pub struct HexLooks {
    cube: Option<Handle<Mesh>>,
    ice: Option<Handle<StandardMaterial>>,
    flame: Option<Handle<StandardMaterial>>,
    smoke: Option<Handle<StandardMaterial>>,
}

/// Puts a shell of ice around each frozen mob and takes it away as it thaws, and makes the
/// burning ones throw flames.
#[allow(clippy::too_many_arguments)]
pub fn show_hexes(
    mut commands: Commands,
    mobs: Query<(Entity, &Mob, &Transform), Without<IceShell>>,
    mut shells: Query<(Entity, &IceShell, &mut Transform), Without<Mob>>,
    mut looks: Local<HexLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
) {
    let mut shelled: HashMap<Entity, Entity> = HashMap::new();
    for (shell, ice, mut transform) in &mut shells {
        match mobs.get(ice.mob) {
            Ok((_, mob, at)) if mob.hex.frozen > 0 => {
                transform.translation = at.translation;
                transform.rotation = at.rotation;
                shelled.insert(ice.mob, shell);
            }
            _ => commands.entity(shell).despawn(),
        }
    }
    let mut rng = rand::thread_rng();
    let cube = looks
        .cube
        .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
        .clone();
    for (entity, mob, at) in &mobs {
        if mob.hex.frozen > 0 && !shelled.contains_key(&entity) {
            let ice = looks
                .ice
                .get_or_insert_with(|| {
                    materials.add(StandardMaterial {
                        base_color: Color::srgba(0.7, 0.88, 1.0, 0.45),
                        emissive: LinearRgba::rgb(0.08, 0.18, 0.3),
                        perceptual_roughness: 0.1,
                        reflectance: 0.6,
                        alpha_mode: AlphaMode::Blend,
                        ..default()
                    })
                })
                .clone();
            let size = mob.kind.size() * mob.scale + Vec3::splat(0.25);
            commands.spawn((
                IceShell { mob: entity },
                Mesh3d(cube.clone()),
                MeshMaterial3d(ice),
                Transform::from_translation(at.translation)
                    .with_rotation(at.rotation)
                    .with_scale(size),
                NotShadowCaster,
                DespawnOnExit(GameState::Game),
            ));
        }
        if mob.hex.burning > 0 {
            let flame = looks
                .flame
                .get_or_insert_with(|| {
                    materials.add(StandardMaterial {
                        base_color: Color::srgb(1.0, 0.5, 0.1),
                        emissive: LinearRgba::rgb(5.0, 1.8, 0.3),
                        unlit: true,
                        ..default()
                    })
                })
                .clone();
            let smoke = looks
                .smoke
                .get_or_insert_with(|| {
                    materials.add(StandardMaterial {
                        base_color: Color::srgba(0.2, 0.18, 0.17, 0.7),
                        alpha_mode: AlphaMode::Blend,
                        ..default()
                    })
                })
                .clone();
            let size = mob.kind.size() * mob.scale;
            // about 30 flames a second
            let count = (30.0 * time.delta_secs()).ceil() as usize;
            for i in 0..count {
                let spot = at.translation
                    + Vec3::new(
                        rng.gen_range(-0.5..0.5) * size.x,
                        rng.gen_range(-0.5..0.3) * size.y,
                        rng.gen_range(-0.5..0.5) * size.z,
                    );
                let material = if i % 4 == 3 {
                    smoke.clone()
                } else {
                    flame.clone()
                };
                commands.queue(spawn_particle(
                    cube.clone(),
                    material,
                    spot,
                    rng.gen_range(0.3..0.6),
                    rng.gen_range(0.08..0.2),
                    Vec3::new(
                        rng.gen_range(-0.3..0.3),
                        rng.gen_range(1.5..3.0),
                        rng.gen_range(-0.3..0.3),
                    ),
                ));
            }
        }
    }
}
