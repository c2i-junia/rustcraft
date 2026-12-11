//! Block sounds: a hit while a block is mined, its break, a placement, the splash of a bucket.
//! The local player's changes are heard as it predicts them; the others' as the server announces
//! them.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::world::{liquid::is_source, BlockData, BlockId};
use shared::HALF_BLOCK;

use super::playback::PlaySound;
use super::sounds::{Sound, SoundMaterial};
use crate::world::BlockChanged;

/// How long after the local player changed a block the server's updates of that block are
/// taken as the echo of that change, and not as another player's: the server confirms the
/// change, and may first restate the block as it was a few inputs earlier.
const ECHO_WINDOW_SECS: f32 = 1.0;

/// Shortest time between two mining sounds: the block takes a hit every `HIT_MS`, too often to
/// play each one.
const DIG_INTERVAL_SECS: f32 = 0.2;

/// The most sounds of blocks changed by others heard in one frame: a disaster or a blast changes
/// hundreds at once, and only the nearest of them are heard.
const MOST_HEARD_PER_FRAME: usize = 4;

/// The sound of a block going from `before` to `after`.
fn block_sound(
    before: Option<BlockData>,
    after: Option<BlockData>,
    by_local_player: bool,
) -> Option<Sound> {
    // The slabs of the ether bridges come and go without a sound of their own
    if [before, after]
        .iter()
        .any(|block| block.is_some_and(|b| b.id == BlockId::EtherSlab))
    {
        return None;
    }
    // The flow never makes nor takes a source: one that comes or goes amid water or air is a
    // bucket's
    if let Some(sound) = signal_sound(before, after).or_else(|| power_sound(before, after)) {
        return sound;
    }
    // A fire the local player puts out puffs out; one that burns out, or that another player
    // puts out, goes silently, as it always did
    if before.is_some_and(|b| b.id == BlockId::Fire) && after.is_none() {
        return by_local_player.then_some(Sound::Extinguish);
    }
    let water_or_air = |block: Option<BlockData>| block.is_none_or(|b| b.id == BlockId::Water);
    let source = |block: Option<BlockData>| block.is_some_and(|b| is_source(&b));
    if water_or_air(before) && water_or_air(after) && source(before) != source(after) {
        return Some(Sound::Splash);
    }
    let (sound, block): (fn(SoundMaterial) -> Sound, _) = match (before, after) {
        (Some(before), None) => (Sound::Break, before.id),
        (Some(before), Some(after)) if before.id != after.id => (Sound::Place, after.id),
        // Only the local player's mining is heard: the server sends the others' progress
        // in bursts, at its tick rate
        (Some(before), Some(after))
            if by_local_player && after.breaking_progress > before.breaking_progress =>
        {
            (Sound::Dig, before.id)
        }
        // A block that reappears half mined is restated by the server, not placed
        (None, Some(after)) if after.breaking_progress == 0 => (Sound::Place, after.id),
        _ => return None,
    };
    SoundMaterial::of(block).map(sound)
}

/// The sound of a block of the signal changing its state, `Some(None)` for a change that is
/// heard as nothing: a wire, a lamp or a diode changing, the head of a ram coming or going.
fn signal_sound(before: Option<BlockData>, after: Option<BlockData>) -> Option<Option<Sound>> {
    use shared::world::{signal::state, SignalKind};
    let kind = |block: Option<BlockData>| block.and_then(|b| b.id.signal_kind());
    let (was, now) = (kind(before), kind(after));
    if matches!(was, Some(SignalKind::RamHead { .. }))
        || matches!(now, Some(SignalKind::RamHead { .. }))
    {
        return Some(None);
    }
    let (Some(before), Some(after)) = (before, after) else {
        return None;
    };
    let (Some(was), Some(now)) = (was, now) else {
        return None;
    };
    // placed in place of another, or broken: as any block
    if before.breaking_progress != after.breaking_progress {
        return None;
    }
    let flipped = |bit: u8| (before.level ^ after.level) & bit != 0;
    Some(match now {
        SignalKind::Lever | SignalKind::Button { .. } | SignalKind::PressurePlate
            if flipped(state::ON) =>
        {
            Some(Sound::SignalClick)
        }
        SignalKind::Ram { .. } if flipped(state::EXTENDED) => Some(Sound::RamMove),
        SignalKind::Ejector | SignalKind::Harvester
            if after.level & state::TRIGGERED != 0 && flipped(state::TRIGGERED) =>
        {
            Some(Sound::EjectorFire)
        }
        // a sensor inverted, a relay's delay, a gauge's mode: a click too
        SignalKind::LightSensor { .. } if was != now => Some(Sound::SignalClick),
        SignalKind::Relay if flipped(state::DELAY) => Some(Sound::SignalClick),
        SignalKind::Gauge if flipped(state::SUBTRACT) => Some(Sound::SignalClick),
        _ if was == now
            || matches!(
                (was, now),
                (SignalKind::Lamp { .. }, SignalKind::Lamp { .. })
            ) =>
        {
            None
        }
        _ => return None,
    })
}

/// The sound of an electrical block changing its state, `Some(None)` for a change heard as
/// nothing: a breaker thrown clacks; a shore socket, or a ship plug, whose energy starts or stops
/// flowing (`state::LIVE`) clicks, its plug going in or out; a generator or a furnace lit or out,
/// a rod hot or cool, a cable live and a battery's bars are the power's doing, silent.
///
/// Only the world's blocks come here (`BlockChanged`): those of a vehicle's grid change in
/// `VehicleNews::Blocks`, unheard, so a plug aboard is heard by the socket it rests against.
fn power_sound(before: Option<BlockData>, after: Option<BlockData>) -> Option<Option<Sound>> {
    use shared::world::power::{is_open, state, PowerKind};
    let (before, after) = (before?, after?);
    let kind = before.id.power()?;
    if after.id.power() != Some(kind) || before.breaking_progress != after.breaking_progress {
        return None;
    }
    let flipped = |bit: u8| (before.level ^ after.level) & bit != 0;
    Some(match kind {
        PowerKind::Breaker if is_open(before.level) != is_open(after.level) => {
            Some(Sound::BreakerClack)
        }
        PowerKind::Plug | PowerKind::Socket if flipped(state::LIVE) => Some(Sound::PlugClick),
        _ => None,
    })
}

/// Plays the sounds of the blocks changed, but of those broken where a giant's quake came a
/// moment ago, whose boom stands for them (`mob::giants::BreakHush`).
pub fn block_sounds(
    mut changes: MessageReader<BlockChanged>,
    mut sounds: MessageWriter<PlaySound>,
    time: Res<Time>,
    hush: Option<Res<crate::mob::BreakHush>>,
    ears: Query<&GlobalTransform, With<SpatialListener>>,
    // When the local player last changed each block
    mut local_changes: Local<HashMap<IVec3, f32>>,
    mut last_dig: Local<Option<f32>>,
) {
    let now = time.elapsed_secs();
    local_changes.retain(|_, at| now - *at < ECHO_WINDOW_SECS);

    let mut others = Vec::new();
    for change in changes.read() {
        if change.by_local_player {
            local_changes.insert(change.position, now);
        } else if local_changes.contains_key(&change.position) {
            continue;
        }

        let Some(sound) = block_sound(change.before, change.after, change.by_local_player) else {
            continue;
        };
        if let Sound::Dig(_) = sound {
            if last_dig.is_some_and(|last| now - last < DIG_INTERVAL_SECS) {
                continue;
            }
            *last_dig = Some(now);
        }
        let at = change.position.as_vec3() + HALF_BLOCK;
        let crushed = matches!(sound, Sound::Break(_)) && !change.by_local_player;
        if crushed && hush.as_deref().is_some_and(|hush| hush.hushes(at)) {
            continue;
        }
        if change.by_local_player {
            sounds.write(PlaySound::at(sound, at));
        } else {
            others.push((sound, at));
        }
    }
    if others.len() > MOST_HEARD_PER_FRAME {
        if let Some(ears) = ears.iter().next().map(GlobalTransform::translation) {
            others.sort_by(|a, b| {
                a.1.distance_squared(ears)
                    .total_cmp(&b.1.distance_squared(ears))
            });
        }
        others.truncate(MOST_HEARD_PER_FRAME);
    }
    for (sound, at) in others {
        sounds.write(PlaySound::at(sound, at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::BlockDirection;

    fn block(id: BlockId, breaking_progress: u8) -> Option<BlockData> {
        Some(BlockData {
            breaking_progress,
            ..BlockData::new(id, BlockDirection::Front)
        })
    }

    #[test]
    fn a_removed_block_breaks_and_a_new_one_is_placed() {
        let stone = SoundMaterial::Stone;
        for by_local_player in [true, false] {
            let breaks = block_sound(block(BlockId::Cobblestone, 3), None, by_local_player);
            assert_eq!(breaks, Some(Sound::Break(stone)));
            let placed = block_sound(None, block(BlockId::Stone, 0), by_local_player);
            assert_eq!(placed, Some(Sound::Place(stone)));
        }
    }

    #[test]
    fn only_the_local_player_mining_is_heard() {
        let (before, after) = (block(BlockId::OakLog, 1), block(BlockId::OakLog, 2));
        let wood = SoundMaterial::Wood;
        assert_eq!(block_sound(before, after, true), Some(Sound::Dig(wood)));
        assert_eq!(block_sound(before, after, false), None);
    }

    #[test]
    fn a_fire_put_out_by_the_local_player_puffs_and_one_burnt_out_is_silent() {
        let fire = block(BlockId::Fire, 0);
        assert_eq!(block_sound(fire, None, true), Some(Sound::Extinguish));
        assert_eq!(block_sound(fire, None, false), None);
    }

    #[test]
    fn a_block_restated_half_mined_is_not_placed() {
        assert_eq!(block_sound(None, block(BlockId::Dirt, 4), false), None);
    }

    #[test]
    fn flowing_water_makes_no_block_sound() {
        let flowing = |level| {
            Some(BlockData {
                level,
                ..BlockData::new(BlockId::Water, BlockDirection::Front)
            })
        };
        for local in [true, false] {
            assert_eq!(block_sound(flowing(3), None, local), None);
            assert_eq!(block_sound(None, flowing(1), local), None);
            assert_eq!(block_sound(flowing(1), flowing(2), local), None);
        }
    }

    #[test]
    fn a_source_taken_or_poured_by_a_bucket_splashes() {
        let source = block(BlockId::Water, 0);
        let flowing = Some(BlockData {
            level: 2,
            ..BlockData::new(BlockId::Water, BlockDirection::Front)
        });
        for local in [true, false] {
            assert_eq!(block_sound(source, None, local), Some(Sound::Splash));
            assert_eq!(block_sound(None, source, local), Some(Sound::Splash));
            assert_eq!(block_sound(flowing, source, local), Some(Sound::Splash));
            assert_eq!(block_sound(source, source, local), None);
        }
        // A block placed into a source sounds like that block
        let dirt = block(BlockId::Dirt, 0);
        assert_eq!(
            block_sound(source, dirt, true),
            Some(Sound::Place(SoundMaterial::Dirt))
        );
    }

    #[test]
    fn a_breaker_thrown_clacks_and_a_power_block_changing_its_state_is_silent() {
        use shared::world::power::state;
        let with = |id: BlockId, level: u8| {
            Some(BlockData {
                level,
                ..BlockData::new(id, BlockDirection::Front)
            })
        };
        for local in [true, false] {
            let (closed, open) = (
                with(BlockId::Breaker, 0),
                with(BlockId::Breaker, state::MANUAL_OPEN),
            );
            let by_signal = with(BlockId::Breaker, state::SIGNAL_OPEN);
            for (before, after) in [(closed, open), (open, closed), (closed, by_signal)] {
                assert_eq!(block_sound(before, after, local), Some(Sound::BreakerClack));
            }
            // the signal opening one opened by hand moves nothing
            let both = with(BlockId::Breaker, state::MANUAL_OPEN | state::SIGNAL_OPEN);
            assert_eq!(block_sound(open, both, local), None);
            // lit, hot, live, its bars: the power changes them, not a hand
            for (before, after) in [
                (
                    BlockId::CombustionGenerator,
                    BlockId::LitCombustionGenerator,
                ),
                (BlockId::LitInductionFurnace, BlockId::InductionFurnace),
                (BlockId::LightningRod, BlockId::HotLightningRod),
            ] {
                assert_eq!(block_sound(with(before, 0), with(after, 0), local), None);
            }
            let cable = |level| with(BlockId::PowerCable, level);
            assert_eq!(block_sound(cable(0), cable(state::LIVE), local), None);
            let battery = |level| with(BlockId::Battery, level);
            assert_eq!(block_sound(battery(1), battery(2), local), None);
        }
        // placed and broken as any block
        assert!(matches!(
            block_sound(None, with(BlockId::Breaker, 0), true),
            Some(Sound::Place(_))
        ));
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_message::<BlockChanged>()
            .add_message::<PlaySound>()
            .init_resource::<Time>()
            .add_systems(Update, block_sounds);
        app
    }

    fn heard(app: &mut App) -> Vec<Sound> {
        app.world_mut()
            .resource_mut::<Messages<PlaySound>>()
            .drain()
            .map(|request| request.sound)
            .collect()
    }

    fn change(before: Option<BlockData>, after: Option<BlockData>, local: bool) -> BlockChanged {
        BlockChanged {
            position: IVec3::new(1, 2, 3),
            before,
            after,
            by_local_player: local,
        }
    }

    #[test]
    fn the_server_echo_of_a_local_break_is_not_heard_again() {
        let mut app = app();
        let sand = block(BlockId::Sand, 4);
        app.world_mut().write_message(change(sand, None, true));
        app.update();
        assert_eq!(heard(&mut app), vec![Sound::Break(SoundMaterial::Sand)]);

        // The server restates the block one input before it broke, then confirms the break
        app.world_mut().write_message(change(None, sand, false));
        app.world_mut().write_message(change(sand, None, false));
        app.update();
        assert!(heard(&mut app).is_empty());
    }

    /// A tornado breaks hundreds of blocks a second: the client plays a few each frame, the
    /// nearest to the ears, and not hundreds of breaks at once.
    #[test]
    fn a_burst_of_blocks_broken_by_others_is_heard_nearest_first_and_capped() {
        let mut app = app();
        app.world_mut()
            .spawn((SpatialListener::default(), GlobalTransform::default()));
        let stone = block(BlockId::Stone, 0);
        let burst = MOST_HEARD_PER_FRAME * 10;
        for i in 0..burst {
            let mut far = change(stone, None, false);
            far.position = IVec3::new(20 + i as i32, 0, 0);
            app.world_mut().write_message(far);
        }
        let mut near = change(block(BlockId::Sand, 0), None, false);
        near.position = IVec3::ZERO;
        app.world_mut().write_message(near);
        app.update();
        let heard = heard(&mut app);
        assert!(!heard.is_empty() && heard.len() <= MOST_HEARD_PER_FRAME);
        assert_eq!(heard[0], Sound::Break(SoundMaterial::Sand));
    }

    /// The bugs caught: a ship plug going into its shore socket, or out of it, never heard or
    /// heard more than once; or a click while the energy keeps flowing, or keeps not flowing,
    /// through them.
    #[test]
    fn a_plug_going_in_or_out_of_its_socket_clicks_once_and_one_left_as_it_was_is_silent() {
        use shared::world::power::state;
        let with = |id: BlockId, level: u8| {
            Some(BlockData {
                level,
                ..BlockData::new(id, BlockDirection::Front)
            })
        };
        for id in [BlockId::ShoreSocket, BlockId::ShipPlug] {
            let (out, plugged) = (with(id, 0), with(id, state::LIVE));
            let mut app = app();
            for (before, after) in [(out, plugged), (plugged, out)] {
                app.world_mut().write_message(change(before, after, false));
                app.update();
                assert_eq!(heard(&mut app), vec![Sound::PlugClick], "{id:?}");
            }
            for unchanged in [out, plugged] {
                app.world_mut()
                    .write_message(change(unchanged, unchanged, false));
                app.update();
                assert!(heard(&mut app).is_empty(), "{id:?}");
            }
        }
    }

    #[test]
    fn mining_hits_are_spaced_out() {
        let mut app = app();
        for progress in 0..5 {
            let before = block(BlockId::Stone, progress);
            let after = block(BlockId::Stone, progress + 1);
            app.world_mut().write_message(change(before, after, true));
        }
        app.update();
        assert_eq!(heard(&mut app), vec![Sound::Dig(SoundMaterial::Stone)]);
    }
}
