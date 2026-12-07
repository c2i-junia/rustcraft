//! The TNT and the blasts, as the server tells of them (`shared::world::explosion`): each primed
//! TNT is drawn as its block, blinking white faster as its fuse burns down and swelling at the
//! last moment, with the hiss of its fuse when lit; each blast flashes, throws out fire and
//! smoke, booms, heard from far, and shakes the camera of a player near. The blocks a blast
//! broke come as any block update.

use std::collections::HashMap;

use bevy::prelude::*;
use rand::Rng;
use shared::messages::{PrimedTntView, BLAST_HEARD};
use shared::world::{BlockId, ItemId};

use crate::audio::PlayNamedSound;
use crate::camera::CameraController;
use crate::dropped_items::mesh::{ItemLook, ItemLooks};
use crate::portal::particles::spawn_particle;
use crate::state::{GameSet, GameState};
use crate::world::MaterialResource;

/// A blast the server told of (`ServerToClientMessage::Blast`).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct BlastSeen {
    pub at: Vec3,
    pub power: f32,
}

/// The primed TNT near the player, all of them, as the server last told
/// (`ServerToClientMessage::PrimedTnts`).
#[derive(Message, Clone, Debug, PartialEq)]
pub struct PrimedTntsSeen(pub Vec<PrimedTntView>);

/// A primed TNT drawn: the server's id, and the ticks left as last told.
#[derive(Component, Debug)]
struct PrimedTnt {
    fuse: u32,
    /// Where the server last said it was, which the drawing eases to.
    at: Vec3,
}

/// The white of a primed TNT's blink, a child of it.
#[derive(Component, Debug)]
struct Blink;

/// The light of a blast, which fades in `FLASH_SECONDS`.
#[derive(Component, Debug)]
struct Flash {
    age: f32,
}

/// How long the light of a blast lasts, and how bright it is at first.
const FLASH_SECONDS: f32 = 0.35;
const FLASH_INTENSITY: f32 = 4.0e7;

/// The entity of each primed TNT drawn, by its id.
#[derive(Resource, Default, Debug)]
struct PrimedEntities(HashMap<u32, Entity>);

/// The meshes and materials of the blasts and of the blink, made with the first.
#[derive(Resource, Default)]
struct BlastLooks {
    cube: Option<Handle<Mesh>>,
    smoke: Option<Handle<StandardMaterial>>,
    fire: Option<Handle<StandardMaterial>>,
    blink: Option<Handle<StandardMaterial>>,
}

/// How much the camera shakes, from 0 to 1, falling back to 0 by `SHAKE_DECAY` a second: a
/// blast near adds to it.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct CameraShake {
    pub trauma: f32,
    time: f32,
}

/// How fast the shake fades, a second, and how far it turns the camera at its strongest, in
/// radians.
const SHAKE_DECAY: f32 = 1.4;
const SHAKE_ANGLE: f32 = 0.06;

/// How much a blast of `power` shakes a camera `distance` blocks away: all of it within the
/// power, nothing past six times it.
pub fn shake_of(distance: f32, power: f32) -> f32 {
    let reach = power * 6.0;
    if reach.is_nan() || reach <= 0.0 {
        return 0.0;
    }
    (1.0 - (distance - power).max(0.0) / (reach - power)).clamp(0.0, 1.0)
}

/// How loud a blast `distance` blocks away is heard: fully near, a rumble at `BLAST_HEARD`.
pub fn boom_volume(distance: f32) -> f32 {
    (1.0 - distance / BLAST_HEARD).clamp(0.15, 1.0)
}

/// Whether a primed TNT with `fuse` ticks left shows its white, as Minecraft's: every other 5
/// ticks.
pub fn blinks(fuse: u32) -> bool {
    (fuse / 5).is_multiple_of(2)
}

pub fn tnt_plugin(app: &mut App) {
    app.add_message::<BlastSeen>()
        .add_message::<PrimedTntsSeen>()
        .init_resource::<PrimedEntities>()
        .init_resource::<BlastLooks>()
        .init_resource::<CameraShake>()
        .add_systems(
            Update,
            (show_primed, ease_primed, show_blasts, fade_flashes)
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            // once the camera is placed for the frame
            shake_the_camera
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            OnExit(GameState::Game),
            |mut entities: ResMut<PrimedEntities>, mut shake: ResMut<CameraShake>| {
                entities.0.clear();
                *shake = default();
            },
        );
}

/// The item of the TNT, whose look its primed body takes.
fn tnt_item() -> Option<ItemId> {
    BlockId::Tnt.name().and_then(ItemId::from_name)
}

/// Draws the primed TNT the server lists, and forgets those it no longer does.
#[allow(clippy::too_many_arguments)]
fn show_primed(
    mut commands: Commands,
    mut seen: MessageReader<PrimedTntsSeen>,
    mut entities: ResMut<PrimedEntities>,
    mut drawn: Query<&mut PrimedTnt>,
    mut looks: ResMut<ItemLooks>,
    mut blast_looks: ResMut<BlastLooks>,
    material_resource: Res<MaterialResource>,
    (mut meshes, images, mut materials): (
        ResMut<Assets<Mesh>>,
        Res<Assets<Image>>,
        ResMut<Assets<StandardMaterial>>,
    ),
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let Some(list) = seen.read().last().cloned() else {
        return;
    };
    let listed: HashMap<u32, PrimedTntView> = list.0.iter().map(|v| (v.id, *v)).collect();
    entities.0.retain(|id, entity| {
        let kept = listed.contains_key(id);
        if !kept {
            commands.entity(*entity).despawn();
        }
        kept
    });
    for (id, view) in listed {
        if let Some(entity) = entities.0.get(&id) {
            if let Ok(mut tnt) = drawn.get_mut(*entity) {
                tnt.fuse = view.fuse;
                tnt.at = view.at;
            }
            continue;
        }
        let cube = blast_looks
            .cube
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone();
        let white = blast_looks
            .blink
            .get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgba(1.0, 1.0, 1.0, 0.55),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                })
            })
            .clone();
        let mut entity = commands.spawn((
            PrimedTnt {
                fuse: view.fuse,
                at: view.at,
            },
            Transform::from_translation(view.at),
            Visibility::default(),
            DespawnOnExit(GameState::Game),
        ));
        let block =
            tnt_item().and_then(|item| looks.get(item, &material_resource, &mut meshes, &images));
        entity.with_children(|parent| {
            // the block, a unit cube about its middle, half a block up
            match block {
                Some(ItemLook::Cube(mesh, material)) => {
                    parent.spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::from_translation(Vec3::Y * 0.5).with_scale(Vec3::splat(0.98)),
                    ));
                }
                _ => {
                    parent.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(materials.add(Color::srgb(0.75, 0.2, 0.12))),
                        Transform::from_translation(Vec3::Y * 0.5).with_scale(Vec3::splat(0.98)),
                    ));
                }
            }
            parent.spawn((
                Blink,
                Mesh3d(cube),
                MeshMaterial3d(white),
                Transform::from_translation(Vec3::Y * 0.5).with_scale(Vec3::splat(1.0)),
                Visibility::Hidden,
            ));
        });
        entities.0.insert(id, entity.id());
        sounds.write(PlayNamedSound {
            name: "tnt/fuse".to_string(),
            at: Some(view.at),
            volume: 0.8,
            pitch: None,
        });
    }
}

/// Eases each primed TNT to where the server said it is, blinks it, and swells it in its last
/// ticks.
fn ease_primed(
    time: Res<Time>,
    mut primed: Query<(&PrimedTnt, &mut Transform, &Children)>,
    mut blinks_q: Query<&mut Visibility, With<Blink>>,
) {
    let ease = 1.0 - (-time.delta_secs() * 20.0).exp();
    for (tnt, mut transform, children) in &mut primed {
        transform.translation = transform.translation.lerp(tnt.at, ease);
        let swell = if tnt.fuse < 10 {
            1.0 + (10 - tnt.fuse) as f32 * 0.03
        } else {
            1.0
        };
        transform.scale = Vec3::splat(swell);
        for child in children.iter() {
            if let Ok(mut visibility) = blinks_q.get_mut(child) {
                *visibility = if blinks(tnt.fuse) {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
}

/// Shows each blast: its light, its fire and smoke, its boom, and the shake of the camera.
#[allow(clippy::too_many_arguments)]
fn show_blasts(
    mut commands: Commands,
    mut blasts: MessageReader<BlastSeen>,
    mut looks: ResMut<BlastLooks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut shake: ResMut<CameraShake>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let eye = camera.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    for blast in blasts.read() {
        let distance = eye.map_or(0.0, |eye| eye.distance(blast.at));
        sounds.write(PlayNamedSound {
            name: "tnt/explode".to_string(),
            at: Some(blast.at),
            volume: boom_volume(distance),
            pitch: Some(rng.gen_range(0.85..1.05)),
        });
        shake.trauma = (shake.trauma + shake_of(distance, blast.power)).min(1.0);
        commands.spawn((
            Flash { age: 0.0 },
            PointLight {
                color: Color::srgb(1.0, 0.75, 0.45),
                intensity: FLASH_INTENSITY,
                range: blast.power * 5.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(blast.at),
            DespawnOnExit(GameState::Game),
        ));
        let cube = looks
            .cube
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone();
        let smoke = looks
            .smoke
            .get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgba(0.32, 0.31, 0.3, 0.8),
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                })
            })
            .clone();
        let fire = looks
            .fire
            .get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.55, 0.15),
                    emissive: LinearRgba::rgb(4.0, 1.6, 0.3),
                    unlit: true,
                    ..default()
                })
            })
            .clone();
        let size = blast.power / 4.0;
        for i in 0..48 {
            let out = Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-0.4..1.2),
                rng.gen_range(-1.0..1.0),
            )
            .normalize_or(Vec3::Y);
            let (material, lifetime, scale, speed) = if i % 3 == 0 {
                (fire.clone(), rng.gen_range(0.2..0.45), 0.25, 9.0)
            } else {
                (smoke.clone(), rng.gen_range(0.8..1.8), 0.6, 4.0)
            };
            commands.queue(spawn_particle(
                cube.clone(),
                material,
                blast.at + out * rng.gen_range(0.0..blast.power * 0.5),
                lifetime,
                scale * size * rng.gen_range(0.6..1.4),
                out * speed * size * rng.gen_range(0.5..1.2),
            ));
        }
    }
}

/// Fades the light of the blasts, then takes it away.
fn fade_flashes(
    mut commands: Commands,
    time: Res<Time>,
    mut flashes: Query<(Entity, &mut Flash, &mut PointLight)>,
) {
    for (entity, mut flash, mut light) in &mut flashes {
        flash.age += time.delta_secs();
        let left = 1.0 - flash.age / FLASH_SECONDS;
        if left <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            light.intensity = FLASH_INTENSITY * left * left;
        }
    }
}

/// Turns the camera a little each way while it shakes, once it is placed for the frame: it is
/// placed again from the look at the next, so the shake never adds up.
fn shake_the_camera(
    time: Res<Time>,
    mut shake: ResMut<CameraShake>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    if shake.trauma <= 0.0 {
        return;
    }
    let dt = time.delta_secs();
    shake.time += dt;
    let strength = shake.trauma * shake.trauma * SHAKE_ANGLE;
    let t = shake.time;
    let (yaw, pitch, roll) = (
        (t * 37.0).sin() * strength,
        (t * 41.0 + 1.3).sin() * strength,
        (t * 29.0 + 2.1).sin() * strength * 0.5,
    );
    for mut transform in &mut camera {
        transform.rotation *= Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll);
    }
    shake.trauma = (shake.trauma - SHAKE_DECAY * dt).max(0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blast_shakes_the_camera_near_it_and_not_far_away() {
        assert_eq!(shake_of(0.0, 4.0), 1.0);
        assert_eq!(shake_of(4.0, 4.0), 1.0);
        assert!(shake_of(12.0, 4.0) > 0.0 && shake_of(12.0, 4.0) < 1.0);
        assert_eq!(shake_of(24.0, 4.0), 0.0);
        assert_eq!(shake_of(100.0, 4.0), 0.0);
    }

    #[test]
    fn a_blast_is_heard_from_far_softer_with_the_distance() {
        assert_eq!(boom_volume(0.0), 1.0);
        assert!(boom_volume(80.0) < boom_volume(10.0));
        assert_eq!(boom_volume(BLAST_HEARD * 2.0), 0.15);
    }

    #[test]
    fn a_primed_tnt_blinks_every_other_five_ticks() {
        assert!(blinks(80));
        assert!(!blinks(75));
        assert!(blinks(70));
        assert!(blinks(0));
    }
}
