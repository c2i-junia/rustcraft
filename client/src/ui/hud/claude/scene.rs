//! The work of Claude, shown in the world (`crew`): Claude's spark, a little amber diamond that
//! floats over the shoulder of the player, beats while Claude works, lights up at each of its
//! texts and turns toward what it looks at; the builders of its agents (`builders`), with a soft
//! sound at each layer they lay; and the marks of their sites on the minimap (`marks`). Settings →
//! Interface → "Claude in the world" hides all of it.
//!
//! All of it is on `CLAUDE_LAYER`, which the player's camera alone draws: the pictures Claude asks
//! for never show it. It adds no light, and casts no shadow.

use std::f32::consts::{PI, TAU};

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::claude::{ThreadId, ThreadLine, MAIN_THREAD};
use shared::players::constants::EYE_HEIGHT;
use shared::players::ViewMode;
use web_time::Instant;

use super::builders::{self, BuilderBeam, BuilderName, ClaudeBuilder};
use super::crew::Crew;
use super::marks::{self, SiteMark};
use super::threads::ClaudeThreads;
use super::ClaudeActivity;
use crate::audio::PlayNamedSound;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::render_layers::CLAUDE_LAYER;
use crate::state::{GameSet, GameState};
use crate::ui::settings::{claude_in_world, ClaudeInWorldChoice, InterfaceSettings};
use crate::ui::theme;

/// Where the spark rests from the eye of the player, in the frame of where it looks (x to the
/// right, y up, z behind): over its right shoulder, out of the view in first person.
const SPARK_REST: Vec3 = Vec3::new(0.7, 0.5, 0.45);
/// How far it slides toward what Claude looks at.
const SPARK_GLIDE: f32 = 0.3;
/// How quickly it follows the turns of the player and its own slides: the part of the way left
/// it goes in a second is `1 - e^-ease`.
const SPARK_TURN_EASE: f32 = 10.0;
const SPARK_GLIDE_EASE: f32 = 3.0;
/// How high it bobs, in blocks, and how often, in turns a second.
const SPARK_BOB: f32 = 0.04;
const SPARK_BOB_RATE: f32 = 0.35;
/// How fast it beats while Claude works, in turns a second.
const SPARK_BEAT_RATE: f32 = 0.8;
/// How long the light of a text lasts, in seconds.
const FLASH_SECONDS: f32 = 0.6;
/// The side of the diamond, and of its halo.
const SPARK_SIZE: f32 = 0.14;
const HALO_SIZE: f32 = 0.42;

/// The sound of a layer laid: the placing of a wooden block (`place/wood1` to `wood6`), low and
/// a little higher than a block placed, at most once in `LAYER_SOUND_GAP` seconds a builder.
const LAYER_SOUND: &str = "place/wood";
const LAYER_SOUND_VARIANTS: u32 = 6;
const LAYER_SOUND_VOLUME: f32 = 0.3;
const LAYER_SOUND_PITCH: f32 = 1.15;
const LAYER_SOUND_GAP: f32 = 0.25;

/// Claude's spark.
#[derive(Component, Debug)]
pub struct ClaudeSpark {
    /// The way it faces, about the vertical, eased after where the player looks.
    yaw: f32,
    /// Where it is from the eye, in the frame of `yaw`, eased.
    offset: Vec3,
    /// How lit it is by the last text of Claude, from 1 down to 0.
    flash: f32,
    /// The lines of Claude's thread it has seen.
    seen: usize,
}

/// The diamond of the spark, and its halo.
#[derive(Component)]
pub struct SparkCore;
#[derive(Component)]
pub struct SparkHalo;

/// The meshes and the materials of the scene, made once.
#[derive(Resource, Clone)]
pub struct SceneLooks {
    diamond: Handle<Mesh>,
    halo: Handle<Mesh>,
    core: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
}

impl FromWorld for SceneLooks {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let diamond = meshes.add(Cuboid::from_length(SPARK_SIZE));
        let halo = meshes.add(Sphere::new(HALO_SIZE / 2.0).mesh().ico(2).unwrap());
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let core = materials.add(StandardMaterial {
            base_color: theme::accent(),
            unlit: true,
            fog_enabled: false,
            ..default()
        });
        let glow = materials.add(glow(theme::accent(), 0.0));
        Self {
            diamond,
            halo,
            core,
            glow,
        }
    }
}

/// A material that adds its light to what is behind it, `strength` strong.
pub(super) fn glow(color: Color, strength: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::from(LinearRgba::from(color) * strength),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        cull_mode: None,
        double_sided: true,
        fog_enabled: false,
        ..default()
    }
}

pub(super) fn plugin(app: &mut App) {
    builders::plugin(app);
    app.init_resource::<Crew>()
        .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
            commands.insert_resource(Crew::default())
        })
        .add_systems(
            Update,
            (
                follow_the_crew,
                (
                    (show_spark, move_spark).chain(),
                    (
                        builders::show_builders,
                        builders::fly_builders,
                        builders::name_builders,
                        builders::show_beams,
                        builders::draw_sites,
                    )
                        .chain(),
                    marks::place_site_marks,
                )
                    .run_if(claude_in_world),
                hide_all.run_if(not(claude_in_world)),
            )
                .chain()
                .after(super::receive_news)
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        );
}

/// Follows the threads and what they do, whether it shows or not; a soft sound at the builder
/// at each layer laid, when it shows.
#[allow(clippy::too_many_arguments)]
fn follow_the_crew(
    threads: Res<ClaudeThreads>,
    mut activities: MessageReader<ClaudeActivity>,
    mut crew: ResMut<Crew>,
    time: Res<Time>,
    settings: Res<InterfaceSettings>,
    builders: Query<(&ClaudeBuilder, &Transform)>,
    mut sounds: MessageWriter<PlayNamedSound>,
    mut last_sound: Local<HashMap<ThreadId, f32>>,
) {
    crew.follow(&threads);
    let now = time.elapsed_secs();
    let heard = settings.claude_in_world == ClaudeInWorldChoice::On;
    for ClaudeActivity(activity) in activities.read() {
        let state = threads.get(activity.thread).map(|thread| thread.head.state);
        let laid = crew.take(activity, state);
        let last = last_sound.get(&activity.thread).copied();
        if !laid || !heard || last.is_some_and(|last| now - last < LAYER_SOUND_GAP) {
            continue;
        }
        last_sound.insert(activity.thread, now);
        let builder = builders.iter().find(|(b, _)| b.thread == activity.thread);
        let at = builder.map_or(Vec3::from(activity.at), |(_, at)| at.translation);
        let variant = (now * 7.0) as u32 % LAYER_SOUND_VARIANTS + 1;
        sounds.write(PlayNamedSound {
            name: format!("{LAYER_SOUND}{variant}"),
            at: Some(at),
            volume: LAYER_SOUND_VOLUME,
            pitch: Some(LAYER_SOUND_PITCH),
        });
    }
    last_sound.retain(|thread, _| crew.builder(*thread).is_some());
    crew.tick(time.delta_secs());
}

/// Takes the spark, the builders, the beams and the marks away while the player hides them.
#[allow(clippy::type_complexity)]
fn hide_all(
    shown: Query<
        Entity,
        Or<(
            With<ClaudeSpark>,
            With<ClaudeBuilder>,
            With<BuilderName>,
            With<BuilderBeam>,
            With<SiteMark>,
        )>,
    >,
    mut commands: Commands,
) {
    for entity in &shown {
        commands.entity(entity).despawn();
    }
}

/// The eye of the local player, and the way it looks about the vertical.
fn eye_of(
    player: Option<&Transform>,
    camera: &Query<&GlobalTransform, With<CameraController>>,
    view: Option<&ViewMode>,
) -> Option<(Vec3, f32)> {
    let eye = player?.translation + Vec3::Y * EYE_HEIGHT;
    let forward = camera.single().ok().map_or(Vec3::NEG_Z, |camera| {
        let forward = camera.forward().as_vec3();
        view.copied().unwrap_or_default().look_direction(forward)
    });
    let flat = forward.xz().try_normalize().unwrap_or(Vec2::NEG_Y);
    Some((eye, f32::atan2(-flat.x, -flat.y)))
}

/// Spawns the spark once Claude was spoken to, and takes it away with its threads.
#[allow(clippy::too_many_arguments)]
fn show_spark(
    threads: Res<ClaudeThreads>,
    looks: Option<Res<SceneLooks>>,
    sparks: Query<Entity, With<ClaudeSpark>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    view: Option<Res<ViewMode>>,
    mut commands: Commands,
) {
    let wanted = Crew::spark_shows(&threads, Instant::now());
    if !wanted {
        for spark in &sparks {
            commands.entity(spark).despawn();
        }
        return;
    }
    if !sparks.is_empty() {
        return;
    }
    let Some(looks) = looks else {
        commands.init_resource::<SceneLooks>();
        return;
    };
    let Some((eye, yaw)) = eye_of(player.single().ok(), &camera, view.as_deref()) else {
        return;
    };
    let seen = threads
        .get(MAIN_THREAD)
        .map_or(0, |claude| claude.lines_from(0).1);
    let layer = RenderLayers::layer(CLAUDE_LAYER);
    commands
        .spawn((
            Name::new("Claude's spark"),
            ClaudeSpark {
                yaw,
                offset: SPARK_REST,
                flash: 0.0,
                seen,
            },
            Transform::from_translation(eye + Quat::from_rotation_y(yaw) * SPARK_REST),
            Visibility::default(),
            DespawnOnExit(GameState::Game),
        ))
        .with_children(|spark| {
            spark.spawn((
                SparkCore,
                Mesh3d(looks.diamond.clone()),
                MeshMaterial3d(looks.core.clone()),
                // a diamond: a cube on one of its corners
                Transform::from_rotation(
                    Quat::from_rotation_x(PI / 4.0) * Quat::from_rotation_z(PI / 4.0),
                ),
                NotShadowCaster,
                layer.clone(),
            ));
            spark.spawn((
                SparkHalo,
                Mesh3d(looks.halo.clone()),
                MeshMaterial3d(looks.glow.clone()),
                Transform::default(),
                NotShadowCaster,
                layer,
            ));
        });
}

/// The part of the way left that something easing at `ease` goes in `seconds`.
fn eased(ease: f32, seconds: f32) -> f32 {
    1.0 - (-ease * seconds).exp()
}

/// Moves the spark over the shoulder of the player, and lights it as Claude works and writes.
#[allow(clippy::too_many_arguments)]
fn move_spark(
    threads: Res<ClaudeThreads>,
    crew: Res<Crew>,
    time: Res<Time>,
    looks: Option<Res<SceneLooks>>,
    player: Query<&Transform, (With<CurrentPlayerMarker>, Without<ClaudeSpark>)>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    view: Option<Res<ViewMode>>,
    mut sparks: Query<(&mut ClaudeSpark, &mut Transform, &Children)>,
    mut parts: Query<
        &mut Transform,
        (
            Or<(With<SparkCore>, With<SparkHalo>)>,
            Without<ClaudeSpark>,
            Without<CurrentPlayerMarker>,
        ),
    >,
    halos: Query<(), With<SparkHalo>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok((mut spark, mut transform, children)) = sparks.single_mut() else {
        return;
    };
    let Some((eye, yaw)) = eye_of(player.single().ok(), &camera, view.as_deref()) else {
        return;
    };
    let (dt, t) = (time.delta_secs(), time.elapsed_secs());
    let claude = threads.get(MAIN_THREAD);

    // a new text of Claude lights it up
    if let Some(claude) = claude {
        let (lines, end) = claude.lines_from(spark.seen);
        if lines.iter().any(|line| matches!(line, ThreadLine::Said(_))) {
            spark.flash = 1.0;
        }
        spark.seen = end;
    }
    spark.flash = (spark.flash - dt / FLASH_SECONDS).max(0.0);

    // it follows the turns of the player the short way round
    let turn = (yaw - spark.yaw + PI).rem_euclid(TAU) - PI;
    spark.yaw += turn * eased(SPARK_TURN_EASE, dt);
    let frame = Quat::from_rotation_y(spark.yaw);
    // and slides a little toward what Claude looks at, staying behind the eye
    let toward = crew
        .look
        .and_then(|look| (frame.inverse() * (look - eye)).try_normalize());
    let mut wanted = SPARK_REST + toward.map_or(Vec3::ZERO, |way| way * SPARK_GLIDE);
    wanted.z = wanted.z.max(SPARK_REST.z / 2.0);
    let offset = spark.offset;
    spark.offset = offset.lerp(wanted, eased(SPARK_GLIDE_EASE, dt));
    let bob = Vec3::Y * SPARK_BOB * (t * SPARK_BOB_RATE * TAU).sin();
    transform.translation = eye + frame * spark.offset + bob;
    // the diamond spins slowly, faster while Claude works, and faces what it looks at
    let working = claude.is_some_and(|claude| claude.is_working());
    let facing = match crew.look {
        Some(look) => {
            let way = (look - transform.translation).xz();
            f32::atan2(-way.x, -way.y)
        }
        None => t * if working { 1.6 } else { 0.5 },
    };
    transform.rotation = Quat::from_rotation_y(facing);

    let beat = match working {
        true => 0.5 + 0.5 * (t * SPARK_BEAT_RATE * TAU).sin(),
        false => 0.0,
    };
    let flash = spark.flash * spark.flash;
    for child in children.iter() {
        let Ok(mut part) = parts.get_mut(child) else {
            continue;
        };
        let scale = match halos.contains(child) {
            true => 0.8 + 0.25 * beat + 0.5 * flash,
            false => 1.0 + 0.35 * flash,
        };
        part.scale = Vec3::splat(scale);
    }
    if let Some(looks) = looks {
        let strength = 0.12 + 0.18 * beat + 0.5 * flash;
        let glow = Color::from(LinearRgba::from(theme::accent()) * strength);
        let core = theme::accent().mix(&theme::accent_hi(), flash);
        // written only as they change: a material written is sent to the GPU again
        for (handle, color) in [(&looks.glow, glow), (&looks.core, core)] {
            if materials.get(handle).is_some_and(|m| m.base_color != color) {
                if let Some(mut material) = materials.get_mut(handle) {
                    material.base_color = color;
                }
            }
        }
    }
}
