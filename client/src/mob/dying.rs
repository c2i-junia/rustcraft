//! A mob the server says was killed (`MobSlain`) is not drawn as a mob any more: its model is
//! handed to a corpse, which tips over onto its side, red, and vanishes in a puff of smoke a
//! moment later. The corpse is only drawn: it has no `Mob`, so nothing aims at it, hears it or
//! shows it on the maps, and the server let the mob go at once, its loot and its experience
//! with it. A giant fell already, as its `Fall` clip played to its end while the server kept it
//! (`server::mob::giants`): its corpse lies as it fell, its clip held on its last frame, and
//! goes at once in a cloud of dust.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use rand::Rng;

use super::{
    hurt::{dress, HurtMaterials, OwnMaterial},
    sync::model_transform,
    Mob, MobModel,
};
use crate::portal::particles::spawn_particle;
use crate::state::GameState;

/// How long a corpse is drawn, in seconds.
pub const DEATH_SECONDS: f32 = 1.0;
/// How long the corpse of a giant that fell is drawn, in seconds.
pub const LYING_SECONDS: f32 = 0.4;
/// How long a corpse takes to lie on its side, in seconds.
pub const FALL_SECONDS: f32 = 0.625;

/// The puffs of smoke a corpse vanishes in.
const PUFFS: usize = 14;

/// A killed mob drawn falling: where it stood, the middle of its hitbox, turned as it was, half
/// the height and half the width of its hitbox, and the time since it was killed.
#[derive(Component, Debug, Clone, Copy)]
pub struct Corpse {
    centre: Vec3,
    rotation: Quat,
    half_height: f32,
    half_width: f32,
    seconds: f32,
    /// Whether it lies already, as a giant that played its fall: it neither tips nor reddens.
    lying: bool,
}

impl Corpse {
    /// The corpse of `mob`, drawn at `transform`, just killed.
    fn of(mob: &Mob, transform: &Transform) -> Self {
        let size = mob.kind.size() * mob.scale;
        let lying = mob
            .giant
            .as_ref()
            .is_some_and(|giant| giant.pose == shared::world::giants::GiantPose::Fall);
        Self {
            centre: transform.translation,
            rotation: transform.rotation,
            half_height: size.y / 2.0,
            half_width: size.x / 2.0,
            seconds: 0.0,
            lying,
        }
    }

    /// How long it is drawn, in seconds.
    fn lasts(&self) -> f32 {
        if self.lying {
            LYING_SECONDS
        } else {
            DEATH_SECONDS
        }
    }

    /// How far the corpse has tipped over, `seconds` after the mob was killed: fast at first,
    /// on its side after `FALL_SECONDS`, as in Minecraft.
    pub fn tilt(seconds: f32) -> f32 {
        FRAC_PI_2 * (seconds / FALL_SECONDS).clamp(0.0, 1.0).sqrt()
    }

    /// Where the corpse is drawn `seconds` after the mob was killed: turned about the axis it
    /// faced along (its model faces -Z), pivoting on its feet, and raised as it tips so that its
    /// side lies on the ground rather than in it.
    pub fn transform_at(&self, seconds: f32) -> Transform {
        if self.lying {
            return Transform::from_translation(self.centre).with_rotation(self.rotation);
        }
        let angle = Self::tilt(seconds);
        let feet = self.centre - Vec3::Y * self.half_height;
        let rotation = self.rotation * Quat::from_rotation_z(angle);
        let up = self.rotation.inverse() * (self.centre - feet);
        Transform {
            translation: feet + rotation * up + Vec3::Y * self.half_width * angle.sin(),
            rotation,
            scale: Vec3::ONE,
        }
    }
}

/// The mesh and the material of the smoke, made with the first puff.
#[derive(Resource, Default)]
pub struct Smoke(Option<(Handle<Mesh>, Handle<StandardMaterial>)>);

/// The mob `entity`, drawn at `transform`, was killed: its models (`MobModel`) among `children`
/// go to a corpse that falls in its place, and the mob is despawned.
pub(super) fn fall(
    commands: &mut Commands,
    entity: Entity,
    mob: &Mob,
    transform: &Transform,
    (children, models): (&Query<&Children>, &Query<(), With<MobModel>>),
) {
    let corpse = commands
        .spawn((
            Corpse::of(mob, transform),
            *transform,
            Visibility::default(),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    for child in children.get(entity).into_iter().flatten() {
        if models.contains(*child) {
            // The model keeps its own place under the corpse: standing, as it stood
            commands
                .entity(*child)
                .insert((ChildOf(corpse), model_transform(mob.kind, mob.scale, false)));
        }
    }
    commands.entity(entity).despawn();
}

/// Tips each corpse over, red, its clip stopped, and despawns it with a puff of smoke once
/// `DEATH_SECONDS` have passed.
#[allow(clippy::too_many_arguments)]
pub fn fall_corpses(
    mut commands: Commands,
    time: Res<Time>,
    mut corpses: Query<(Entity, &mut Corpse, &mut Transform)>,
    children: Query<&Children>,
    mut meshes: Query<(&mut MeshMaterial3d<StandardMaterial>, Option<&OwnMaterial>)>,
    mut players: Query<&mut AnimationPlayer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut red: ResMut<HurtMaterials>,
    mut smoke: ResMut<Smoke>,
    mesh_assets: Option<ResMut<Assets<Mesh>>>,
) {
    let mut mesh_assets = mesh_assets;
    for (entity, mut corpse, mut transform) in &mut corpses {
        corpse.seconds += time.delta_secs();
        if corpse.seconds >= corpse.lasts() {
            if let Some(meshes) = mesh_assets.as_deref_mut() {
                let at = corpse.transform_at(corpse.seconds).translation;
                puff(
                    &mut commands,
                    at,
                    corpse.half_width,
                    &mut smoke,
                    meshes,
                    &mut materials,
                );
            }
            commands.entity(entity).despawn();
            continue;
        }
        *transform = corpse.transform_at(corpse.seconds);
        if corpse.lying {
            // its fall is over: its clip holds its last frame
            continue;
        }
        dress(
            &mut commands,
            entity,
            true,
            &children,
            &mut meshes,
            (&mut materials, &mut red),
        );
        for descendant in children.iter_descendants(entity) {
            if let Ok(mut player) = players.get_mut(descendant) {
                if !player.all_paused() {
                    player.pause_all();
                }
            }
        }
    }
}

/// A puff of smoke at `at`, as wide as a corpse of half width `half_width`: the bigger, the
/// more and the bigger its puffs (a giant's cloud of dust).
fn puff(
    commands: &mut Commands,
    at: Vec3,
    half_width: f32,
    smoke: &mut Smoke,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let (mesh, material) = smoke
        .0
        .get_or_insert_with(|| {
            (
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(StandardMaterial {
                    base_color: Color::srgba(0.85, 0.85, 0.85, 0.8),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                }),
            )
        })
        .clone();
    let mut rng = rand::thread_rng();
    // as a mob's for a mob's width, more and bigger for a giant's
    let grown = half_width.max(1.0).powf(0.8);
    let puffs = (PUFFS as f32 * grown.sqrt()).min(64.0) as usize;
    for _ in 0..puffs {
        let out = Vec3::new(
            rng.gen_range(-1.0..1.0),
            rng.gen_range(-0.3..1.0),
            rng.gen_range(-1.0..1.0),
        );
        commands.queue(spawn_particle(
            mesh.clone(),
            material.clone(),
            at + out * half_width.max(0.3),
            rng.gen_range(0.5..0.9) * grown.sqrt(),
            rng.gen_range(0.1..0.2) * grown,
            (out * 0.8 + Vec3::Y * 0.6) * grown.sqrt(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::{MobKind, ServerMob};
    use web_time::Duration;

    fn corpse() -> Corpse {
        Corpse {
            centre: Vec3::new(3.0, 10.45, -2.0),
            rotation: Quat::from_rotation_y(0.7),
            half_height: 0.45,
            half_width: 0.45,
            seconds: 0.0,
            lying: false,
        }
    }

    #[test]
    fn a_corpse_tips_over_onto_its_side_in_a_moment() {
        let corpse = corpse();
        assert_eq!(Corpse::tilt(0.0), 0.0);
        let half = Corpse::tilt(FALL_SECONDS / 2.0);
        assert!(half > FRAC_PI_2 / 2.0 && half < FRAC_PI_2, "{half}");
        assert_eq!(Corpse::tilt(FALL_SECONDS), FRAC_PI_2);
        assert_eq!(Corpse::tilt(DEATH_SECONDS), FRAC_PI_2);
        const { assert!(FALL_SECONDS < DEATH_SECONDS) };

        // Killed, it stands as it stood
        let standing = corpse.transform_at(0.0);
        assert!(standing.translation.distance(corpse.centre) < 1e-5);
        assert!(standing.rotation.angle_between(corpse.rotation) < 1e-5);

        // On its side, its up lies flat, across the way it faced, and its side on the ground
        let lying = corpse.transform_at(FALL_SECONDS);
        let up = lying.rotation * Vec3::Y;
        assert!(up.y.abs() < 1e-5, "{up}");
        assert!(up.dot(corpse.rotation * Vec3::Z).abs() < 1e-5);
        let ground = corpse.centre.y - corpse.half_height;
        assert!((lying.translation.y - (ground + corpse.half_width)).abs() < 1e-5);
    }

    #[test]
    fn a_giant_that_played_its_fall_stays_lying_as_its_clip_left_it() {
        let giant = Corpse {
            lying: true,
            ..corpse()
        };
        for seconds in [0.0, FALL_SECONDS, giant.lasts()] {
            let drawn = giant.transform_at(seconds);
            assert!(drawn.translation.distance(giant.centre) < 1e-5);
            assert!(drawn.rotation.angle_between(giant.rotation) < 1e-5);
        }
        assert!(
            giant.lasts() < corpse().lasts(),
            "it goes as soon as it lies"
        );
    }

    #[test]
    fn a_killed_mob_falls_red_then_vanishes() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<HurtMaterials>()
            .init_resource::<Smoke>()
            .add_systems(Update, fall_corpses);
        let white = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::from_color(Color::WHITE));
        let mesh = app.world_mut().spawn(MeshMaterial3d(white.clone())).id();
        let model = app.world_mut().spawn(MobModel).add_child(mesh).id();
        let mob = Mob::of(0, &ServerMob::new(MobKind::Pig, Vec3::ZERO));
        let at = Transform::from_xyz(1.0, 5.0, 1.0);
        let pig = app.world_mut().spawn((mob, at)).add_child(model).id();
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mobs: Query<(&Mob, &Transform)>,
                      children: Query<&Children>,
                      models: Query<(), With<MobModel>>| {
                    let (mob, transform) = mobs.get(pig).unwrap();
                    fall(&mut commands, pig, mob, transform, (&children, &models));
                },
            )
            .unwrap();
        // The mob is gone, its model lies under the corpse
        assert!(app.world().get_entity(pig).is_err());
        let corpse = app.world().get::<ChildOf>(model).unwrap().parent();
        assert!(app.world().get::<Corpse>(corpse).is_some());

        let advance = |app: &mut App, seconds: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(seconds));
            app.update();
        };
        advance(&mut app, 0.0);
        let worn = app.world().get::<MeshMaterial3d<StandardMaterial>>(mesh);
        assert_ne!(worn.unwrap().0, white, "red as it falls");
        advance(&mut app, FALL_SECONDS);
        let tipped = app.world().get::<Transform>(corpse).unwrap().rotation;
        assert!((tipped * Vec3::Y).y.abs() < 1e-3, "on its side");
        advance(&mut app, DEATH_SECONDS - FALL_SECONDS - 0.05);
        assert!(app.world().get_entity(corpse).is_ok());
        advance(&mut app, 0.1);
        assert!(app.world().get_entity(corpse).is_err());
        assert!(app.world().get_entity(mesh).is_err());
    }
}
