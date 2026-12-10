//! The giants as the client draws and hears them (`docs/rfcs/giants.md`, Client): their walk
//! at the pace that keeps their feet planted, their attacks played as slowly as the server
//! times them (`Giant::tempo`), their voices heard from afar, a wyrm's breath of fire
//! (`breathe_fire`), and the quakes the server tells of (`Quake`): the camera shakes, a boom
//! comes once the sound did, and a ring of dust rises where the ground was struck. The blocks a
//! quake's giant crushes are not heard one by one (`BreakHush`).

use bevy::prelude::*;
use rand::seq::SliceRandom;
use rand::Rng;
use shared::features::FeatureCodec;
use shared::world::giants::{model_point, GiantPose, Quake, QuakeKind, WYRM_MOUTH};
use shared::world::MobKind;

use super::models::MobClip;
use super::{Mob, MobAnimator};
use crate::audio::PlayNamedSound;
use crate::network::IncomingFeatureMessage;
use crate::portal::particles::spawn_particle;
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::tnt::{shake_of, CameraShake};

/// The speed of sound, in blocks a second: a quake is heard that long after it is felt.
const SOUND_SPEED: f32 = 343.0;
/// How far from the ears a far sound of a giant is played, in blocks: the mix fades every sound
/// out before 48 blocks (`audio::mix`), so one from farther comes from this far toward it,
/// quieter with its distance (`far_sound`).
const NEAR: f32 = 16.0;
/// How far a giant's voice carries: its size times this, in blocks.
const VOICE_REACH: f32 = 8.0;
/// Seconds between two cries of a giant.
const CRY_DELAY: std::ops::Range<f32> = 12.0..30.0;
/// How long the blocks broken near a quake are not heard, in seconds: what its giant crushes
/// changes over a few ticks.
const HUSH_SECONDS: f32 = 1.0;
/// The farthest a ring of dust is raised, in blocks: farther it would not be seen.
const DUST_DISTANCE: f32 = 160.0;

/// Where and how loud a sound of a giant at `at` is played for ears at `ears`, heard as far as
/// `reach` blocks: as it is within `NEAR` blocks; farther, from `NEAR` blocks toward it, its
/// volume falling to nothing at `reach`. `None` beyond.
pub fn far_sound(ears: Vec3, at: Vec3, reach: f32) -> Option<(Vec3, f32)> {
    let distance = ears.distance(at);
    if !distance.is_finite() || distance > reach {
        return None;
    }
    if distance <= NEAR {
        return Some((at, 1.0));
    }
    let toward = ears + (at - ears) / distance * NEAR;
    let fall = (distance - NEAR) / (reach - NEAR).max(1.0);
    Some((toward, (1.0 - fall).clamp(0.0, 1.0).powi(2)))
}

/// How much a quake shakes a camera `distance` blocks away (`CameraShake::trauma`): a footfall
/// gently, a slam or a fall hard, the bigger the giant the farther.
pub fn quake_shake(quake: &Quake, distance: f32) -> f32 {
    let (radius, strength) = match quake.kind {
        QuakeKind::Step => (0.5, 0.35),
        QuakeKind::Land | QuakeKind::Impact => (1.0, 0.6),
        QuakeKind::Slam | QuakeKind::Crash => (1.5, 1.0),
    };
    shake_of(distance, quake.power * radius) * strength
}

/// The sound of a quake (`sounds/giant/`).
fn boom_name(kind: QuakeKind, rng: &mut impl Rng) -> String {
    match kind {
        QuakeKind::Step => format!("giant/step_{}", rng.gen_range(1..=3)),
        QuakeKind::Slam | QuakeKind::Land => "giant/slam".to_string(),
        QuakeKind::Crash => "giant/crash".to_string(),
        QuakeKind::Impact => "giant/impact".to_string(),
    }
}

/// The booms of the quakes on their way to the ears.
#[derive(Resource, Default)]
pub struct Booms(Vec<Boom>);

struct Boom {
    /// Seconds before it is heard.
    left: f32,
    quake: Quake,
}

/// The places where the blocks broken are not heard one by one for a moment, a quake's boom
/// standing for them: their centre, their radius, and the seconds left.
#[derive(Resource, Default)]
pub struct BreakHush(Vec<(Vec3, f32, f32)>);

impl BreakHush {
    /// Whether a block broken at `at` is hushed.
    pub fn hushes(&self, at: Vec3) -> bool {
        self.0
            .iter()
            .any(|&(centre, radius, _)| centre.distance_squared(at) <= radius * radius)
    }
}

/// The look of the dust of the quakes, made once.
#[derive(Resource, Default)]
pub struct Dust(Option<(Handle<Mesh>, Handle<StandardMaterial>)>);

/// The ears and eyes of the local player: the main camera.
type Ears<'w, 's> =
    Query<'w, 's, &'static GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>;

/// Takes the quakes the server tells of: shakes the camera, sends their booms on their way,
/// hushes the blocks broken around them and raises their dust.
#[allow(clippy::too_many_arguments)]
pub fn feel_quakes(
    mut commands: Commands,
    mut incoming: MessageReader<IncomingFeatureMessage>,
    cameras: Ears,
    mut shake: ResMut<CameraShake>,
    mut booms: ResMut<Booms>,
    mut hush: ResMut<BreakHush>,
    mut dust: ResMut<Dust>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let ears = cameras.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    for IncomingFeatureMessage(message) in incoming.read() {
        if message.feature != Quake::FEATURE {
            continue;
        }
        let Ok(quake) = Quake::decode(message) else {
            continue;
        };
        if !quake.at.is_finite() || !quake.power.is_finite() {
            continue;
        }
        let distance = ears.map_or(0.0, |ears| ears.distance(quake.at));
        shake.trauma = (shake.trauma + quake_shake(&quake, distance)).min(1.0);
        booms.0.push(Boom {
            left: distance / SOUND_SPEED,
            quake,
        });
        hush.0.push((quake.at, quake.power.max(8.0), HUSH_SECONDS));
        if distance <= DUST_DISTANCE {
            ring_of_dust(
                &mut commands,
                &quake,
                &mut dust,
                (&mut meshes, &mut materials),
                &mut rng,
            );
        }
    }
}

/// A ring of dust thrown out along the ground around where a quake struck.
fn ring_of_dust(
    commands: &mut Commands,
    quake: &Quake,
    dust: &mut Dust,
    (meshes, materials): (&mut Assets<Mesh>, &mut Assets<StandardMaterial>),
    rng: &mut impl Rng,
) {
    let (mesh, material) = dust
        .0
        .get_or_insert_with(|| {
            (
                meshes.add(Cuboid::from_length(1.0)),
                materials.add(StandardMaterial {
                    base_color: Color::srgba(0.62, 0.56, 0.47, 0.7),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                }),
            )
        })
        .clone();
    let power = quake.power.clamp(1.0, 128.0);
    let count = (12.0 + power / 2.0).min(48.0) as usize;
    let radius = power * 0.15;
    let rise = dust_rise(quake.kind, power);
    for i in 0..count {
        let angle = i as f32 / count as f32 * std::f32::consts::TAU + rng.gen_range(-0.2..0.2);
        let out = Vec3::new(angle.cos(), 0.0, angle.sin());
        // one puff in three of a blow thrown up high, over the trees about it, and bigger
        let (up, grown) = if i % 3 == 0 && rise > 0.0 {
            (rise * rng.gen_range(0.6..1.0), 2.0)
        } else {
            (rng.gen_range(0.5..1.5), 1.0)
        };
        commands.queue(spawn_particle(
            mesh.clone(),
            material.clone(),
            quake.at + out * radius + Vec3::Y * 0.3,
            rng.gen_range(0.8..1.6),
            (power * 0.04).clamp(0.3, 2.5) * grown * rng.gen_range(0.7..1.3),
            out * power * 0.25 * rng.gen_range(0.6..1.0) + Vec3::Y * up,
        ));
    }
}

/// How fast the dust of a quake of `kind` and `power` (its giant's size) is thrown up, in blocks
/// a second: a footfall's stays low, a blow's flies over the trees about it, higher the bigger
/// the giant (a particle goes about a quarter of its speed before it stops).
fn dust_rise(kind: QuakeKind, power: f32) -> f32 {
    match kind {
        QuakeKind::Step => 0.0,
        QuakeKind::Slam | QuakeKind::Land | QuakeKind::Impact | QuakeKind::Crash => {
            DUST_OVER_TREES + power * 1.2
        }
    }
}

/// The speed that throws a puff of dust over a forest's trees, in blocks a second.
const DUST_OVER_TREES: f32 = 40.0;

/// Plays each boom once its sound reached the ears, and lets the hushes run out.
pub fn sound_booms(
    time: Res<Time>,
    cameras: Ears,
    mut booms: ResMut<Booms>,
    mut hush: ResMut<BreakHush>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let dt = time.delta_secs();
    hush.0.retain_mut(|(_, _, left)| {
        *left -= dt;
        *left > 0.0
    });
    if booms.0.is_empty() {
        return;
    }
    let ears = cameras.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    booms.0.retain_mut(|boom| {
        boom.left -= dt;
        if boom.left > 0.0 {
            return true;
        }
        let quake = &boom.quake;
        let heard = match ears {
            Some(ears) => far_sound(ears, quake.at, quake.reach()),
            None => Some((quake.at, 1.0)),
        };
        if let Some((at, volume)) = heard {
            // the bigger, the deeper
            let pitch = (16.0 / quake.power.max(1.0)).powf(0.2).clamp(0.55, 1.2);
            sounds.write(PlayNamedSound {
                name: boom_name(quake.kind, &mut rng),
                at: Some(at),
                volume,
                pitch: Some(pitch * rng.gen_range(0.95..1.05)),
            });
        }
        false
    });
}

/// How fast a giant drawn goes over the ground, in blocks a second, smoothed from where it is
/// drawn frame after frame: its walk clip plays at its pace.
#[derive(Component, Default)]
pub struct GiantPace {
    last: Option<Vec3>,
    speed: f32,
}

/// How fast the pace follows the giant's ground speed, a second.
const PACE_EASE: f32 = 4.0;

/// How far a cycle of the behemoth's gallop (its `Charge` clip) carries it at its native size,
/// in blocks (`StoneBehemoth.glb`): its charge plays at the pace that keeps its hooves planted.
const GALLOP: f32 = 8.0;

/// The speed a walk cycle of `stride` blocks lasting `clip_seconds` plays at for a giant going
/// `ground_speed` blocks a second: its feet stay where they land.
pub fn planted_speed(ground_speed: f32, stride: f32, clip_seconds: f32) -> f32 {
    if stride <= 0.0 || clip_seconds <= 0.0 {
        return 1.0;
    }
    (ground_speed / stride * clip_seconds).clamp(0.1, 4.0)
}

/// Plays the clips of each giant at its pace: a walk or a charge at the speed that keeps its
/// feet planted at its size (`planted_speed`), a bigger one's wing beats slower, and the rest
/// (its attacks, its roar, its fall) as many times slower as the server times them
/// (`Giant::tempo`).
#[allow(clippy::type_complexity)]
pub fn pace_giant_clips(
    mut commands: Commands,
    time: Res<Time>,
    mut mobs: Query<(Entity, &Mob, &Transform, Option<&mut GiantPace>)>,
    mut animators: Query<(&MobAnimator, &mut AnimationPlayer)>,
    graphs: Res<Assets<AnimationGraph>>,
    clips: Res<Assets<AnimationClip>>,
) {
    let dt = time.delta_secs();
    for (entity, mob, transform, pace) in &mut mobs {
        if !mob.kind.is_giant() {
            continue;
        }
        let Some(mut pace) = pace else {
            commands.entity(entity).insert(GiantPace::default());
            continue;
        };
        let at = transform.translation;
        if let Some(last) = pace.last.replace(at) {
            if dt > 0.0 {
                let measured = (at - last).xz().length() / dt;
                let ease = 1.0 - (-PACE_EASE * dt).exp();
                pace.speed += (measured - pace.speed) * ease;
            }
        }
    }
    for (animator, mut player) in &mut animators {
        let Ok((_, mob, _, Some(pace))) = mobs.get(animator.mob) else {
            continue;
        };
        let Some(giant) = &mob.giant else {
            continue;
        };
        let Some(&node) = animator.nodes.get(&animator.playing) else {
            continue;
        };
        let scale = giant.scale(mob.kind);
        let speed = match animator.playing {
            MobClip::Walk | MobClip::Charge => {
                let stride = if animator.playing == MobClip::Charge {
                    GALLOP
                } else {
                    mob.kind.props().giant.map_or(1.0, |props| props.stride)
                };
                let clip_seconds = graphs
                    .get(&animator.graph)
                    .and_then(|graph| graph.get(node))
                    .and_then(|node| match &node.node_type {
                        AnimationNodeType::Clip(clip) => clips.get(clip),
                        _ => None,
                    })
                    .map_or(1.0, AnimationClip::duration);
                planted_speed(pace.speed, stride * scale, clip_seconds)
            }
            MobClip::Fly => scale.max(0.01).powf(-0.5).clamp(0.25, 2.0),
            _ => 1.0 / giant.tempo(mob.kind),
        };
        if let Some(active) = player.animation_mut(node) {
            if (active.speed() - speed).abs() > 0.01 {
                active.set_speed(speed);
            }
        }
    }
}

/// When a giant cries next, the poses it had started when last heard, and when a flyer's wings
/// beat next.
#[derive(Component)]
pub struct GiantVoice {
    poses: u8,
    next_cry: f32,
    next_beat: f32,
}

/// Seconds between two beats of the wings of a flyer at its native size: a bigger one's beat
/// slower, as its clip plays (`pace_giant_clips`).
const WING_BEAT: f32 = 1.1;

/// The voices of the giants, heard as far as their size times `VOICE_REACH`: a cry now and then,
/// a roar as each Roar starts, and the beat of a flyer's wings. Their hurts are heard as any
/// mob's (`hurt`).
pub fn giant_voices(
    mut commands: Commands,
    time: Res<Time>,
    mut mobs: Query<(Entity, &Mob, &Transform, Option<&mut GiantVoice>)>,
    cameras: Ears,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    use crate::audio::sounds::{CreatureCall, Sound};
    let ears = cameras.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    for (entity, mob, transform, voice) in &mut mobs {
        let Some(giant) = &mob.giant else {
            continue;
        };
        let Some(mut voice) = voice else {
            commands.entity(entity).insert(GiantVoice {
                poses: giant.poses,
                next_cry: rng.gen_range(0.0..CRY_DELAY.end),
                next_beat: 0.0,
            });
            continue;
        };
        let reach = giant.size * VOICE_REACH;
        let heard = ears.and_then(|ears| far_sound(ears, transform.translation, reach));
        if giant.pose == GiantPose::Fly {
            voice.next_beat -= time.delta_secs();
            if voice.next_beat <= 0.0 {
                voice.next_beat = WING_BEAT * giant.scale(mob.kind).max(0.01).sqrt();
                if let Some((at, volume)) = heard {
                    sounds.write(PlayNamedSound {
                        name: "giant/wings".to_string(),
                        at: Some(at),
                        volume: volume * 0.7,
                        pitch: Some(voice_pitch(mob.kind, giant.size)),
                    });
                }
            }
        }
        let mut call = None;
        if voice.poses != giant.poses {
            voice.poses = giant.poses;
            call = match giant.pose {
                GiantPose::Roar => Some(CreatureCall::Roar),
                pose if is_attack(pose) => Some(CreatureCall::Attack),
                _ => None,
            };
        }
        voice.next_cry -= time.delta_secs();
        if voice.next_cry <= 0.0 {
            voice.next_cry = rng.gen_range(CRY_DELAY);
            call = call.or(Some(CreatureCall::Cry));
        }
        let (Some(call), Some((at, volume))) = (call, heard) else {
            continue;
        };
        let files = Sound::Creature(mob.kind, call).files();
        let Some(name) = files.choose(&mut rng).and_then(|file| voice_name(file)) else {
            continue;
        };
        sounds.write(PlayNamedSound {
            name,
            at: Some(at),
            volume,
            pitch: Some(voice_pitch(mob.kind, giant.size) * rng.gen_range(0.96..1.04)),
        });
    }
}

/// Whether a giant cries out as it takes `pose`: one of its attacks.
fn is_attack(pose: GiantPose) -> bool {
    matches!(
        pose,
        GiantPose::Stomp
            | GiantPose::Sweep
            | GiantPose::Throw
            | GiantPose::Breath
            | GiantPose::Charge
            | GiantPose::Bite
    )
}

/// The name a voice's file is played by (`PlayNamedSound`): `mob/cairn_titan/roar` for
/// `sounds/mob/cairn_titan/roar.ogg`.
fn voice_name(file: &str) -> Option<String> {
    let name = file.strip_prefix("sounds/")?.strip_suffix(".ogg")?;
    Some(name.to_string())
}

/// The pitch of the voice of a giant of `kind` and `size`: deeper the bigger it is than its
/// model as built.
fn voice_pitch(kind: MobKind, size: f32) -> f32 {
    let native = kind.native_size().unwrap_or(size).max(1.0);
    (native / size.max(1.0)).powf(0.25).clamp(0.6, 1.25)
}

/// How far a wyrm's breath goes at its native size, in blocks (as the server's): its flames are
/// thrown that far.
const BREATH_REACH: f32 = 26.0;
/// The flames and the puffs of smoke of a breath, a second, at its native size.
const FLAMES_PER_SECOND: f32 = 90.0;
const SMOKE_PER_SECOND: f32 = 24.0;
/// The seconds between two plays of the breath's loop (`sounds/giant/breath.ogg`, 3 s long):
/// a little less, so that they join.
const BREATH_LOOP: f32 = 2.8;
/// How bright the light of a breath is at its native size, and how far it lights.
const BREATH_LIGHT: f32 = 6.0e6;
const BREATH_LIGHT_RANGE: f32 = 24.0;

/// The look of a breath, made once: a cube, a flame, an ember and a smoke.
#[derive(Resource, Default)]
pub struct BreathLook(Option<BreathAssets>);

#[derive(Clone)]
struct BreathAssets {
    cube: Handle<Mesh>,
    flame: Handle<StandardMaterial>,
    ember: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
}

/// A wyrm that breathes fire: the light of its breath, the flames and the smoke it owes since
/// the last frame, and when its breath is heard again.
#[derive(Component)]
pub struct Breathing {
    light: Entity,
    owed: (f32, f32),
    next_sound: f32,
}

/// The light of a breath, flickering, and the wyrm that breathes it.
#[derive(Component)]
pub struct BreathLight(Entity);

/// The breath of each wyrm whose pose is `Breath`: a stream of flames and smoke from its mouth
/// along its aim (`Giant::aim`), a flickering orange light, and the roar of the fire
/// (`sounds/giant/breath.ogg`) heard as far as its voice.
#[allow(clippy::too_many_arguments)]
pub fn breathe_fire(
    mut commands: Commands,
    time: Res<Time>,
    mut mobs: Query<(Entity, &Mob, &Transform, Option<&mut Breathing>)>,
    mut lights: Query<(Entity, &BreathLight, &mut PointLight, &mut Transform), Without<Mob>>,
    cameras: Ears,
    mut look: ResMut<BreathLook>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let dt = time.delta_secs();
    let ears = cameras.iter().next().map(GlobalTransform::translation);
    let mut rng = rand::thread_rng();
    // a wyrm gone out of sight as it breathed leaves no light behind
    for (light, BreathLight(wyrm), ..) in &lights {
        if !mobs.contains(*wyrm) {
            commands.entity(light).despawn();
        }
    }
    for (entity, mob, transform, breathing) in &mut mobs {
        let Some(giant) = &mob.giant else {
            continue;
        };
        let breathes = giant.pose == GiantPose::Breath && giant.aim.length_squared() > 0.25;
        let Some(mut breathing) = breathing else {
            if breathes {
                let light = commands
                    .spawn((
                        BreathLight(entity),
                        PointLight {
                            color: Color::srgb(1.0, 0.55, 0.2),
                            intensity: 0.0,
                            range: BREATH_LIGHT_RANGE,
                            shadow_maps_enabled: false,
                            ..default()
                        },
                        Transform::from_translation(transform.translation),
                        DespawnOnExit(GameState::Game),
                    ))
                    .id();
                commands.entity(entity).insert(Breathing {
                    light,
                    owed: (0.0, 0.0),
                    next_sound: 0.0,
                });
            }
            continue;
        };
        if !breathes {
            commands.entity(breathing.light).despawn();
            commands.entity(entity).remove::<Breathing>();
            continue;
        }
        let scale = giant.scale(mob.kind);
        let feet = transform.translation - Vec3::Y * mob.kind.size().y * mob.scale / 2.0;
        let mouth = model_point(feet, transform.rotation, scale, WYRM_MOUTH);
        let aim = giant.aim.normalize_or(transform.rotation * Vec3::Z);
        let reach = BREATH_REACH * scale;
        // the light, at the heart of the flames, flickering
        if let Ok((_, _, mut light, mut placed)) = lights.get_mut(breathing.light) {
            placed.translation = mouth + aim * reach * 0.3;
            light.intensity = BREATH_LIGHT * scale * rng.gen_range(0.7..1.1);
            light.range = BREATH_LIGHT_RANGE * scale;
        }
        // its roar, heard as far as its voice
        breathing.next_sound -= dt;
        if breathing.next_sound <= 0.0 {
            breathing.next_sound = BREATH_LOOP;
            let heard = ears.and_then(|ears| far_sound(ears, mouth, giant.size * VOICE_REACH));
            if let Some((at, volume)) = heard {
                sounds.write(PlayNamedSound {
                    name: "giant/breath".to_string(),
                    at: Some(at),
                    volume,
                    pitch: Some(voice_pitch(mob.kind, giant.size)),
                });
            }
        }
        // the flames and the smoke: thrown along its aim, they slow down within its reach
        let assets = look
            .0
            .get_or_insert_with(|| breath_assets(&mut meshes, &mut materials))
            .clone();
        let grown = scale.max(0.1).sqrt();
        breathing.owed.0 += FLAMES_PER_SECOND * grown * dt;
        breathing.owed.1 += SMOKE_PER_SECOND * grown * dt;
        let spread = 0.3;
        let throw = |rng: &mut rand::rngs::ThreadRng, speed: f32| {
            let jitter = Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
            ) * spread;
            (aim + jitter).normalize_or(aim) * speed
        };
        // a particle slows down four times its speed a second: thrown at four times the reach,
        // it comes to rest at the end of it
        while breathing.owed.0 >= 1.0 {
            breathing.owed.0 -= 1.0;
            let ember = rng.gen_bool(0.3);
            let speed = 4.0 * reach * rng.gen_range(0.6..1.0);
            commands.queue(spawn_particle(
                assets.cube.clone(),
                if ember {
                    assets.ember.clone()
                } else {
                    assets.flame.clone()
                },
                mouth + aim * rng.gen_range(0.0..1.0) * scale,
                rng.gen_range(0.4..0.8),
                rng.gen_range(0.4..0.9) * grown,
                throw(&mut rng, speed),
            ));
        }
        while breathing.owed.1 >= 1.0 {
            breathing.owed.1 -= 1.0;
            let along = rng.gen_range(0.2..0.9);
            commands.queue(spawn_particle(
                assets.cube.clone(),
                assets.smoke.clone(),
                mouth + aim * reach * along,
                rng.gen_range(1.0..1.8),
                rng.gen_range(0.8..1.6) * grown,
                throw(&mut rng, reach * 0.5) + Vec3::Y * 3.0 * grown,
            ));
        }
    }
}

/// The cube, the flame, the ember and the smoke of the breaths.
fn breath_assets(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> BreathAssets {
    let glowing = |colour: Color, glow: LinearRgba| StandardMaterial {
        base_color: colour,
        emissive: glow,
        unlit: true,
        ..default()
    };
    BreathAssets {
        cube: meshes.add(Cuboid::from_length(1.0)),
        flame: materials.add(glowing(
            Color::srgb(1.0, 0.62, 0.15),
            LinearRgba::rgb(6.0, 2.4, 0.4),
        )),
        ember: materials.add(glowing(
            Color::srgb(1.0, 0.3, 0.05),
            LinearRgba::rgb(5.0, 1.0, 0.1),
        )),
        smoke: materials.add(StandardMaterial {
            base_color: Color::srgba(0.22, 0.2, 0.19, 0.6),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_far_giant_is_heard_from_near_toward_it_softer_and_not_past_its_reach() {
        let ears = Vec3::ZERO;
        let near = Vec3::new(5.0, 0.0, 0.0);
        assert_eq!(far_sound(ears, near, 100.0), Some((near, 1.0)));
        let far = Vec3::new(0.0, 0.0, -80.0);
        let (at, volume) = far_sound(ears, far, 100.0).unwrap();
        assert!(
            (at.length() - NEAR).abs() < 1e-3,
            "played near the ears: {at}"
        );
        assert!(at.normalize().dot(far.normalize()) > 0.999, "from its way");
        assert!(volume > 0.0 && volume < 1.0);
        let farther = far_sound(ears, far * 1.2, 100.0).unwrap().1;
        assert!(farther < volume, "softer the farther");
        assert_eq!(far_sound(ears, far * 2.0, 100.0), None);
    }

    #[test]
    fn a_walk_plays_faster_the_faster_the_giant_goes_and_slower_the_longer_its_stride() {
        let walk = planted_speed(4.0, 8.0, 1.0);
        assert!(planted_speed(8.0, 8.0, 1.0) > walk);
        assert!(planted_speed(4.0, 16.0, 1.0) < walk);
        assert!(
            planted_speed(0.0, 8.0, 1.0) > 0.0,
            "a giant that stops still moves"
        );
    }

    #[test]
    fn a_slam_shakes_harder_than_a_step_and_a_far_quake_not_at_all() {
        let quake = |kind| Quake {
            at: Vec3::ZERO,
            power: 32.0,
            kind,
        };
        let step = quake(QuakeKind::Step);
        assert!(quake_shake(&quake(QuakeKind::Slam), 10.0) > quake_shake(&step, 10.0));
        assert!(quake_shake(&step, 0.0) > 0.0);
        assert_eq!(quake_shake(&step, 10_000.0), 0.0);
    }

    #[test]
    fn the_dust_of_a_blow_flies_higher_than_a_step_and_the_higher_the_bigger_the_giant() {
        assert!(dust_rise(QuakeKind::Slam, 32.0) > dust_rise(QuakeKind::Step, 32.0));
        assert!(dust_rise(QuakeKind::Impact, 64.0) > dust_rise(QuakeKind::Impact, 16.0));
    }

    #[test]
    fn a_giant_cries_out_at_its_attacks_and_not_as_it_walks_or_idles() {
        assert!(is_attack(GiantPose::Stomp) && is_attack(GiantPose::Breath));
        assert!(!is_attack(GiantPose::Walk) && !is_attack(GiantPose::Idle));
        assert!(
            !is_attack(GiantPose::Fall),
            "its fall is heard as its crash"
        );
    }

    #[test]
    fn a_bigger_giant_has_a_deeper_voice() {
        let native = MobKind::Titan.native_size().unwrap();
        assert!(voice_pitch(MobKind::Titan, native * 4.0) < voice_pitch(MobKind::Titan, native));
        assert_eq!(
            voice_name("sounds/mob/cairn_titan/roar.ogg").as_deref(),
            Some("mob/cairn_titan/roar")
        );
    }
}
