//! The sounds of electricity near the ears (`docs/rfcs/electricity.md`, Client): the hum of the
//! machines at work, a loop from each of the nearest (`effects::NearBusy`), as the gravity
//! crystals hum (`world::crystals`), an air regenerator a whir of its own
//! (`docs/rfcs/electricity-aboard.md`, A12); and the swish of the blades of the nearest wind
//! turbine turning, louder and higher as it turns faster. The zap of an arc is played where the
//! arc is drawn (`super::receive_power_messages`), the clack of a breaker with the sounds of the
//! blocks (`audio::blocks`), and a strike a rod catches is the server's (`ModSound`).

use std::collections::HashMap;

use bevy::audio::Volume;
use bevy::prelude::*;

use super::effects::{Busy, NearBusy};
use super::rotors::{RotorKind, RotorTurning};
use crate::audio::mix::Bus;
use crate::audio::settings::{AudioSettings, Channel};
use crate::audio::sounds::NamedSounds;
use crate::audio::weather::{ease, sink_gain};
use crate::audio::{Voice, VoiceSink};
use crate::camera::CameraController;
use crate::state::GameState;

/// The loop of a machine at work, how far it is heard, in blocks, how loud right by it, and how
/// many of the nearest hum at once.
pub const HUM_SOUND: &str = "power/hum";
const HUM_DISTANCE: f32 = 16.0;
const HUM_VOLUME: f32 = 0.45;
const HUMS: usize = 3;
/// The loop of an air regenerator at work, heard as a machine's hum is.
pub const REGEN_SOUND: &str = "power/regenerator";
/// The loop of a turbine's blades, how far it is heard, in blocks, how loud right by blades
/// turning at `SWISH_FULL_SPEED` radians a second or faster, and how fast the loop plays then
/// and at a crawl: its pitch.
pub const SWISH_SOUND: &str = "power/swish";
const SWISH_DISTANCE: f32 = 24.0;
const SWISH_VOLUME: f32 = 0.5;
const SWISH_FULL_SPEED: f32 = 4.0;
const SWISH_SLOWEST: f32 = 0.6;
const SWISH_FASTEST: f32 = 1.2;
/// The arc of a Tesla coil, a family of sounds of which only a few play at once
/// (`rc_audio::playback::Family`), and how loud.
pub use crate::audio::playback::ZAP_SOUND;
pub const ZAP_VOLUME: f32 = 0.7;

/// The hum of the machine at `cell`, the loop `sound`, its volume eased toward its target.
#[derive(Component, Debug)]
pub struct MachineHum {
    cell: IVec3,
    sound: &'static str,
    volume: f32,
}

/// The swish of the nearest turbine turning, its volume and its speed eased toward their
/// targets.
#[derive(Component, Debug)]
pub struct BladeSwish {
    volume: f32,
    speed: f32,
}

pub(super) fn sound_plugin(app: &mut App) {
    app.add_systems(
        Update,
        (hum, swish)
            .after(super::effects::find_busy)
            .run_if(in_state(GameState::Game))
            .run_if(crate::features::feature_enabled(
                shared::features::ids::ELECTRICITY,
            )),
    );
}

/// The volume of the hum of a machine `distance` blocks from the ears: loudest by it, nothing
/// past `HUM_DISTANCE`.
pub fn hum_volume(distance: f32) -> f32 {
    let k = (1.0 - distance / HUM_DISTANCE).clamp(0.0, 1.0);
    HUM_VOLUME * k * k
}

/// The loop a machine at work hums: an air regenerator's whir, else the hum.
pub fn hum_sound(busy: Busy) -> &'static str {
    match busy {
        Busy::Breathing => REGEN_SOUND,
        _ => HUM_SOUND,
    }
}

/// The volume and the playback speed of the swish of blades turning at `speed` radians a second,
/// `distance` blocks from the ears: silent while they stand still or out of hearing, louder and
/// higher as they turn faster.
pub fn swish_of(distance: f32, speed: f32) -> (f32, f32) {
    let share = (speed.abs() / SWISH_FULL_SPEED).clamp(0.0, 1.0);
    let near = (1.0 - distance / SWISH_DISTANCE).clamp(0.0, 1.0);
    (
        SWISH_VOLUME * share.sqrt() * near * near,
        SWISH_SLOWEST + (SWISH_FASTEST - SWISH_SLOWEST) * share,
    )
}

/// Hums near the nearest machines at work, `HUMS` at most: a loop from each, louder as the ears
/// come near, which starts when they come within hearing and stops once they are gone.
#[allow(clippy::too_many_arguments)]
fn hum(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AudioSettings>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    near: Res<NearBusy>,
    mut hums: Query<(Entity, &mut MachineHum, Option<&mut VoiceSink>)>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let ears = camera.translation();
    let centre = |cell: IVec3| cell.as_vec3() + Vec3::splat(0.5);
    let mut targets: HashMap<(IVec3, &str), f32> = near
        .0
        .iter()
        .filter(|(_, busy)| busy.hums())
        .map(|&(cell, busy)| {
            let volume = hum_volume(centre(cell).distance(ears));
            ((cell, hum_sound(busy)), volume)
        })
        .filter(|&(_, volume)| volume > 0.0)
        .take(HUMS)
        .collect();
    let secs = time.delta_secs();
    let channel = settings.volume_of(Channel::Effects);
    for (entity, mut hum, sink) in &mut hums {
        let target = targets.remove(&(hum.cell, hum.sound)).unwrap_or(0.0);
        hum.volume = ease(hum.volume, target, secs);
        if hum.volume <= 0.0 && target <= 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(mut sink) = sink {
            let gain = sink_gain(hum.volume, channel);
            sink.set_volume(Volume::Linear(gain));
            if gain > 0.0 && sink.is_paused() {
                sink.play();
            }
        }
    }
    for ((cell, sound), _) in targets {
        let Some(source) = named.get(sound, &asset_server) else {
            continue;
        };
        commands.spawn((
            Name::new("Machine hum"),
            Voice::new(source, Bus::Ambience),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.0))
                .with_spatial(true),
            Transform::from_translation(centre(cell)),
            MachineHum {
                cell,
                sound,
                volume: 0.0,
            },
            DespawnOnExit(GameState::Game),
        ));
    }
}

/// Plays the swish of the blades of the nearest turbine heard turning, from its rotor: one loop,
/// which follows the nearest, and pauses while none turns within hearing.
#[allow(clippy::too_many_arguments)]
fn swish(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AudioSettings>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    camera: Query<&GlobalTransform, With<CameraController>>,
    rotors: Query<(&RotorTurning, &GlobalTransform)>,
    mut loops: Query<(&mut BladeSwish, &mut Transform, Option<&mut VoiceSink>)>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let ears = camera.translation();
    let loudest = rotors
        .iter()
        .filter(|(turning, _)| matches!(turning.rotor.kind, RotorKind::Blades { .. }))
        .map(|(turning, at)| {
            let at = at.translation();
            (swish_of(at.distance(ears), turning.speed()), at)
        })
        .max_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    let ((target, speed), at) = loudest.unwrap_or(((0.0, SWISH_SLOWEST), ears));
    let secs = time.delta_secs();
    let channel = settings.volume_of(Channel::Effects);
    let mut any = false;
    for (mut swish, mut transform, sink) in &mut loops {
        any = true;
        swish.volume = ease(swish.volume, target, secs);
        swish.speed = ease(swish.speed, speed, secs);
        if target > 0.0 {
            transform.translation = at;
        }
        let Some(mut sink) = sink else {
            continue;
        };
        let gain = sink_gain(swish.volume, channel);
        if gain <= 0.0 {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        sink.set_volume(Volume::Linear(gain));
        sink.set_speed(swish.speed);
        if sink.is_paused() {
            sink.play();
        }
    }
    if any || target <= 0.0 {
        return;
    }
    let Some(source) = named.get(SWISH_SOUND, &asset_server) else {
        return;
    };
    commands.spawn((
        Name::new("Turbine swish"),
        Voice::new(source, Bus::Ambience),
        PlaybackSettings::LOOP
            .with_volume(Volume::Linear(0.0))
            .with_speed(speed)
            .with_spatial(true),
        Transform::from_translation(at),
        BladeSwish { volume: 0.0, speed },
        DespawnOnExit(GameState::Game),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hum_is_louder_nearer() {
        let (near, mid, far) = (0.0, HUM_DISTANCE / 4.0, HUM_DISTANCE * 3.0 / 4.0);
        assert!(hum_volume(near) > hum_volume(mid));
        assert!(hum_volume(mid) > hum_volume(far));
        assert!(hum_volume(far) > 0.0, "heard within its distance");
        assert_eq!(hum_volume(HUM_DISTANCE + 1.0), 0.0);
    }

    #[test]
    fn the_swish_is_louder_and_higher_as_the_blades_turn_faster_and_silent_at_rest() {
        let near = SWISH_DISTANCE / 12.0;
        let (still, _) = swish_of(near, 0.0);
        assert_eq!(still, 0.0);
        // both below the speed past which it is the same
        let (slow, fast) = (SWISH_FULL_SPEED / 4.0, SWISH_FULL_SPEED * 3.0 / 4.0);
        let (slow, fast) = (swish_of(near, slow), swish_of(near, fast));
        assert!(slow.0 > 0.0);
        assert!(fast.0 > slow.0 && fast.1 > slow.1);
        // nearer is louder, out of hearing silent, the pitch the same
        let far = swish_of(SWISH_DISTANCE / 2.0, SWISH_FULL_SPEED * 3.0 / 4.0);
        assert!(far.0 < fast.0 && far.1 == fast.1);
        assert_eq!(swish_of(SWISH_DISTANCE + 1.0, SWISH_FULL_SPEED).0, 0.0);
    }

    /// The bug caught: a regenerator heard while it does nothing, or not by its own loop.
    #[test]
    fn an_air_regenerator_is_heard_only_while_it_works_by_its_own_loop() {
        use shared::world::power::state;
        use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

        use super::super::effects::{busy_devices, MAX_BUSY};

        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(15, 15, 15));
        let regenerator = |level| BlockData {
            level,
            ..BlockData::new(BlockId::AirRegenerator, BlockDirection::Front)
        };
        let (idle, working) = (IVec3::X, IVec3::NEG_X * 2);
        world.set_block(idle, regenerator(0));
        world.set_block(working, regenerator(state::WORKING));
        let found = busy_devices(&world, Vec3::splat(0.5), HUM_DISTANCE, MAX_BUSY);
        let heard: Vec<(IVec3, &str)> = found
            .iter()
            .filter(|(_, busy)| busy.hums())
            .map(|&(at, busy)| (at, hum_sound(busy)))
            .collect();
        assert_eq!(heard, [(working, REGEN_SOUND)]);
    }

    /// A sound the client cannot load ends at once (`rc_audio`): it is never heard.
    #[test]
    fn every_sound_of_electricity_is_a_file_of_the_game() {
        for name in [HUM_SOUND, REGEN_SOUND, SWISH_SOUND, ZAP_SOUND] {
            let file = shared::paths::source_assets().join(format!("sounds/{name}.ogg"));
            assert!(file.is_file(), "missing {}", file.display());
        }
    }
}
