//! What a mob no camera sees, or seen from far, does not need: its clip played, and its shadow.
//! The clips of a mob out of every view or far from them are frozen, its animation player
//! losing its graph (`MobAnimator::graph` keeps it): Bevy then neither advances them nor moves
//! the bones, which would be laid out, extracted and drawn into the shadows again each frame
//! for nothing. And a mob far from the cameras casts no shadow, as the far chunks do not
//! (`SHADOW_CASTER_DISTANCE`). A giant is neither: it is seen from afar.

use bevy::camera::primitives::{Frustum, Sphere};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::{Mob, MobAnimator, MobModel};

/// Past this distance from every camera, in blocks, a mob's clip is frozen.
const ANIMATION_DISTANCE: f32 = 44.0;
/// Past this distance from every camera, in blocks, a mob casts no shadow.
const SHADOW_DISTANCE: f32 = 32.0;
/// How much nearer than its distance a mob must come back to change again, in blocks: one
/// walking back and forth across it does not change each frame.
const HYSTERESIS: f32 = 3.0;
/// The least radius of the sphere a mob is seen with, in blocks: wide enough that a tall or wide
/// mob, its limbs swinging, never shows frozen at the edge of the screen, the frustum being that
/// of the frame before.
const MIN_RADIUS: f32 = 3.5;

/// A mob that casts no shadow, far from the cameras: its meshes have `NotShadowCaster`.
#[derive(Component)]
pub struct CastsNoShadow;

/// A mob whose model's scene was spawned: its parts exist, and can be shown, hidden or shaded
/// (`show_saddles`, `shade_distant_mobs`).
#[derive(Component)]
pub struct ModelReady;

/// Marks the mob whose model's scene was just spawned.
pub fn mark_ready_models(
    ready: On<WorldInstanceReady>,
    models: Query<&ChildOf, With<MobModel>>,
    mobs: Query<(), With<Mob>>,
    mut commands: Commands,
) {
    let Ok(ChildOf(mob)) = models.get(ready.entity) else {
        return;
    };
    if mobs.contains(*mob) {
        commands.entity(*mob).try_insert(ModelReady);
    }
}

/// The cameras that draw: where each is and what it sees, as of the frame before.
type Cameras<'w, 's> = Query<'w, 's, (&'static Camera, &'static GlobalTransform, &'static Frustum)>;

/// The distance from the nearest camera drawing to `at`, and whether a camera within `distance`
/// of it sees a sphere of `radius` around it.
fn seen(cameras: &Cameras, at: Vec3, radius: f32, distance: f32) -> (f32, bool) {
    let sphere = Sphere {
        center: at.into(),
        radius,
    };
    let mut nearest = f32::INFINITY;
    let mut seen = false;
    for (camera, transform, frustum) in cameras {
        if !camera.is_active {
            continue;
        }
        let away = transform.translation().distance(at);
        nearest = nearest.min(away);
        seen |= away <= distance && frustum.intersects_sphere(&sphere, false);
    }
    (nearest, seen)
}

/// The radius of the sphere `mob` is seen with: a giant's covers its limbs and wings, as wide as
/// its size.
fn radius(mob: &Mob) -> f32 {
    let size = mob.giant.as_ref().map_or(0.0, |giant| giant.size);
    (mob.kind.size().max_element() * mob.scale)
        .max(size)
        .max(MIN_RADIUS)
}

/// Freezes the clips of the mobs no camera sees within `ANIMATION_DISTANCE`, and lets those
/// seen again play on. A corpse, whose mob is gone, plays as it did.
pub fn freeze_unseen_mobs(
    mut commands: Commands,
    cameras: Cameras,
    animators: Query<(Entity, &MobAnimator, Has<AnimationGraphHandle>)>,
    mobs: Query<(&Mob, &GlobalTransform)>,
) {
    shared::perf_scope!("client.mobs.freeze_unseen");
    if cameras.is_empty() {
        return;
    }
    for (entity, animator, playing) in &animators {
        let wanted = match mobs.get(animator.mob) {
            // a giant is seen from afar, and always moves (`super::giants`)
            Ok((mob, _)) if mob.kind.is_giant() => true,
            Ok((mob, transform)) => {
                let distance = if playing {
                    ANIMATION_DISTANCE + HYSTERESIS
                } else {
                    ANIMATION_DISTANCE
                };
                seen(&cameras, transform.translation(), radius(mob), distance).1
            }
            Err(_) => true,
        };
        if wanted && !playing {
            commands
                .entity(entity)
                .insert(AnimationGraphHandle(animator.graph.clone()));
        } else if !wanted && playing {
            commands.entity(entity).remove::<AnimationGraphHandle>();
        }
    }
}

/// Takes the shadows of the mobs farther than `SHADOW_DISTANCE` from every camera away, and
/// gives them back to those that come nearer, as well as to the parts of a model just spawned.
#[allow(clippy::type_complexity)]
pub fn shade_distant_mobs(
    mut commands: Commands,
    cameras: Cameras,
    mobs: Query<(
        Entity,
        &Mob,
        &GlobalTransform,
        Has<CastsNoShadow>,
        Has<ModelReady>,
    )>,
    fresh: Query<(), Added<ModelReady>>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
) {
    shared::perf_scope!("client.mobs.shadows");
    if cameras.is_empty() {
        return;
    }
    for (entity, mob, transform, casts_none, ready) in &mobs {
        let limit = if casts_none {
            SHADOW_DISTANCE - HYSTERESIS
        } else {
            SHADOW_DISTANCE
        };
        let (nearest, _) = seen(&cameras, transform.translation(), radius(mob), 0.0);
        // a giant's shadow falls across the land from afar
        let far = nearest > limit && !mob.kind.is_giant();
        let changed = far != casts_none;
        if changed {
            if far {
                commands.entity(entity).insert(CastsNoShadow);
            } else {
                commands.entity(entity).remove::<CastsNoShadow>();
            }
        }
        // The parts of a model just spawned cast, as a mesh does
        if !ready || !(changed || (far && fresh.contains(entity))) {
            continue;
        }
        for part in children.iter_descendants(entity) {
            if !meshes.contains(part) {
                continue;
            }
            if far {
                commands.entity(part).try_insert(NotShadowCaster);
            } else {
                commands.entity(part).try_remove::<NotShadowCaster>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::primitives::{HalfSpace, ViewFrustum};
    use shared::world::{MobKind, ServerMob};

    /// A camera at the origin looking down -Z, its frustum a box 10 blocks wide and 100 deep.
    fn camera() -> (Camera, GlobalTransform, Frustum) {
        let planes = [
            HalfSpace::new(Vec4::new(1.0, 0.0, 0.0, 5.0)),
            HalfSpace::new(Vec4::new(-1.0, 0.0, 0.0, 5.0)),
            HalfSpace::new(Vec4::new(0.0, 1.0, 0.0, 5.0)),
            HalfSpace::new(Vec4::new(0.0, -1.0, 0.0, 5.0)),
            HalfSpace::new(Vec4::new(0.0, 0.0, -1.0, 0.0)),
            HalfSpace::new(Vec4::new(0.0, 0.0, 1.0, 100.0)),
        ];
        (
            Camera::default(),
            GlobalTransform::IDENTITY,
            Frustum(ViewFrustum {
                half_spaces: planes,
            }),
        )
    }

    fn app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AnimationGraph>()
            .add_systems(Update, (freeze_unseen_mobs, shade_distant_mobs));
        app.world_mut().spawn(camera());
        let graph = app
            .world_mut()
            .resource_mut::<Assets<AnimationGraph>>()
            .add(AnimationGraph::default());
        let mob = app
            .world_mut()
            .spawn((
                Mob::of(1, &ServerMob::new(MobKind::Sheep, Vec3::ZERO)),
                GlobalTransform::from_translation(Vec3::new(0.0, 0.0, -10.0)),
                ModelReady,
            ))
            .id();
        let mesh = app.world_mut().spawn(Mesh3d::default()).id();
        let model = app.world_mut().spawn(MobModel).add_child(mesh).id();
        app.world_mut().entity_mut(mob).add_child(model);
        app.world_mut().entity_mut(model).insert((
            AnimationGraphHandle(graph.clone()),
            MobAnimator::new(mob, graph),
        ));
        (app, mob)
    }

    fn place(app: &mut App, mob: Entity, at: Vec3) {
        app.world_mut()
            .entity_mut(mob)
            .insert(GlobalTransform::from_translation(at));
        app.update();
    }

    fn playing(app: &mut App) -> bool {
        app.world_mut()
            .query_filtered::<(), (With<MobAnimator>, With<AnimationGraphHandle>)>()
            .iter(app.world())
            .count()
            == 1
    }

    fn shadowless(app: &mut App) -> bool {
        app.world_mut()
            .query_filtered::<(), (With<Mesh3d>, With<NotShadowCaster>)>()
            .iter(app.world())
            .count()
            == 1
    }

    #[test]
    fn a_mob_seen_plays_and_one_behind_the_camera_or_far_is_frozen() {
        let (mut app, mob) = app();
        app.update();
        assert!(playing(&mut app));
        // behind the camera, out of the sphere's reach
        place(&mut app, mob, Vec3::new(0.0, 0.0, 10.0));
        assert!(!playing(&mut app));
        place(&mut app, mob, Vec3::new(0.0, 0.0, -20.0));
        assert!(playing(&mut app));
        // in front, but past the distance
        place(&mut app, mob, Vec3::new(0.0, 0.0, -60.0));
        assert!(!playing(&mut app));
        // just inside the distance, but not inside it by the hysteresis: still frozen
        place(&mut app, mob, Vec3::new(0.0, 0.0, -45.0));
        assert!(!playing(&mut app));
        place(&mut app, mob, Vec3::new(0.0, 0.0, -40.0));
        assert!(playing(&mut app));
        // just past the edge of the screen, the sphere still in it
        place(&mut app, mob, Vec3::new(7.0, 0.0, -10.0));
        assert!(playing(&mut app));
    }

    #[test]
    fn a_corpse_plays_wherever_it_is() {
        let (mut app, mob) = app();
        place(&mut app, mob, Vec3::new(0.0, 0.0, 10.0));
        assert!(!playing(&mut app));
        app.world_mut().entity_mut(mob).remove::<Mob>();
        app.update();
        assert!(playing(&mut app));
    }

    #[test]
    fn a_far_mob_casts_no_shadow_until_it_comes_back() {
        let (mut app, mob) = app();
        app.update();
        assert!(!shadowless(&mut app));
        place(&mut app, mob, Vec3::new(0.0, 0.0, 40.0));
        assert!(shadowless(&mut app));
        assert!(app.world().get::<CastsNoShadow>(mob).is_some());
        place(&mut app, mob, Vec3::new(0.0, 0.0, 31.0));
        assert!(shadowless(&mut app));
        place(&mut app, mob, Vec3::new(0.0, 0.0, 20.0));
        assert!(!shadowless(&mut app));
    }
}
