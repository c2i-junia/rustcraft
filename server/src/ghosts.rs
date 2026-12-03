//! The ghosts of the races (the interface `ghosts` of the mod API, `docs/MODS.md`): the way of a
//! player, recorded once a tick, played again to chosen players as a translucent player.
//!
//! A recording takes a `Sample` of its player at the end of each tick (`ghosts_system`): the
//! centre of its body to a 32nd of a block, its look to a 256th of a turn and its pose. A ghost
//! is kept in memory as its samples, and travels as their encoding (`encode`, `decode`): a
//! header, the first sample whole, then each one as its difference to the one before, in
//! variable-length numbers, about 6 bytes a tick of a run (22 KB for 3 minutes). A playback sends
//! its viewers, and them alone, the frame of its tick each tick (`ServerToClientMessage::
//! GhostFrames`), which their clients ease between.

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use bevy::math::{IVec3, Vec3};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{GhostFrame, GhostView, PlayerId, ServerToClientMessage};
use shared::players::skin::{PlayerSkin, BUILT_IN_SKINS};
use shared::players::Player;

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The longest ghost, in ticks: 5 minutes. A recording stops taking samples past it.
pub const MAX_GHOST_TICKS: u32 = 6000;
/// The largest encoding of a ghost the server reads, in bytes, which the hub keeps at most.
pub use rustcraft_protocol::api::MAX_GHOST_BYTES;
/// The most ghosts the server holds: past them, the oldest that no playback plays is dropped.
pub const MAX_GHOSTS: usize = 64;
/// The most viewers of a playback; those past them are dropped.
pub const MAX_VIEWERS: usize = 16;
/// The ticks a ghost stands at its last sample once its way is played, before it goes.
pub const LINGER_TICKS: i64 = 40;
/// How far from a ghost's way `time_near` looks for its nearest sample, in blocks.
pub const NEAR_RADIUS: f32 = 8.0;
/// The speeds a ghost plays at, ticks of it a tick, at least and at most.
pub const SPEEDS: (f32, f32) = (0.1, 4.0);
/// A move longer than this between two samples is a teleport: a ghost played slower jumps.
const TELEPORT: f32 = 4.0;
/// The longest name a ghost keeps, in bytes.
const NAME_BYTES: usize = 32;
/// The milliseconds of a tick, which a sample stands for.
const TICK_MS: u32 = 50;

/// The steps of a block a position is kept to.
const POSITION_STEPS: f32 = 32.0;
/// The steps of a quarter turn the pitch is kept to, either way of level.
const PITCH_STEPS: f32 = 127.0;
/// What an encoding starts with, and its version.
const MAGIC: &[u8; 2] = b"GH";
const VERSION: u8 = 1;

/// A player in a tick, as a ghost keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    /// The centre of its body, in 32nds of a block.
    pub at: IVec3,
    /// Its yaw, in 256ths of a turn, as `GhostFrame::yaw` counts it.
    pub yaw: u8,
    /// Its pitch, in 127ths of a quarter turn, positive looking down.
    pub pitch: i8,
    /// The bits of `GhostFrame::pose`.
    pub pose: u8,
}

impl Sample {
    /// The sample of `player` now.
    pub fn of(player: &Player) -> Self {
        let forward = player.camera_transform.rotation * Vec3::NEG_Z;
        let yaw = f32::atan2(-forward.x, -forward.z);
        let pitch = -forward.y.clamp(-1.0, 1.0).asin();
        let mut pose = 0;
        for (on, bit) in [
            (player.on_ground, GhostFrame::ON_GROUND),
            (player.is_sneaking, GhostFrame::SNEAKING),
            (player.is_flying, GhostFrame::FLYING),
            (player.is_swimming, GhostFrame::SWIMMING),
            (
                player.riding.is_some() || player.sitting.is_some(),
                GhostFrame::RIDING,
            ),
        ] {
            if on {
                pose |= bit;
            }
        }
        Self {
            at: (player.position * POSITION_STEPS).round().as_ivec3(),
            yaw: ((yaw.rem_euclid(TAU) / TAU * 256.0).round() as u32 % 256) as u8,
            pitch: (pitch / FRAC_PI_2 * PITCH_STEPS)
                .round()
                .clamp(-PITCH_STEPS, PITCH_STEPS) as i8,
            pose,
        }
    }

    pub fn position(&self) -> Vec3 {
        self.at.as_vec3() / POSITION_STEPS
    }

    /// The frame of this sample, for the playback `id`.
    pub fn frame(&self, id: u64) -> GhostFrame {
        GhostFrame {
            id,
            position: self.position(),
            yaw: f32::from(self.yaw) / 256.0 * TAU,
            pitch: f32::from(self.pitch) / PITCH_STEPS * FRAC_PI_2,
            pose: self.pose,
        }
    }
}

/// A ghost: the name of the player it recorded, the skin it wears, and a sample per tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub name: String,
    pub skin: PlayerSkin,
    pub samples: Vec<Sample>,
}

impl Ghost {
    /// The tick of the sample of the ghost nearest to `at`, within `NEAR_RADIUS` blocks, in
    /// milliseconds from its start; the first of equals.
    pub fn time_near(&self, at: Vec3) -> Option<u32> {
        let mut best: Option<(usize, f32)> = None;
        for (index, sample) in self.samples.iter().enumerate() {
            let distance = sample.position().distance_squared(at);
            if best.is_none_or(|(_, nearest)| distance < nearest) {
                best = Some((index, distance));
            }
        }
        let (index, distance) = best?;
        (distance <= NEAR_RADIUS * NEAR_RADIUS).then_some(index as u32 * TICK_MS)
    }
}

/// Cuts `text` to at most `bytes` bytes, at a character.
fn cut(text: &str, bytes: usize) -> &str {
    let mut end = text.len().min(bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_signed(out: &mut Vec<u8>, value: i64) {
    put_varint(out, zigzag(value));
}

/// The bytes of `ghost`, as the hub keeps them. A custom skin is not kept: it is too large, and
/// the ghost of one wears the default skin once read back.
pub fn encode(ghost: &Ghost) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + ghost.samples.len() * 6);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    let name = cut(&ghost.name, NAME_BYTES);
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
    let skin = match &ghost.skin {
        PlayerSkin::BuiltIn(name) => cut(name, NAME_BYTES),
        PlayerSkin::Custom(_) => "",
    };
    out.push(skin.len() as u8);
    out.extend_from_slice(skin.as_bytes());
    put_varint(&mut out, ghost.samples.len() as u64);
    let mut last = Sample::default();
    for sample in &ghost.samples {
        let moved = sample.at.as_i64vec3() - last.at.as_i64vec3();
        put_signed(&mut out, moved.x);
        put_signed(&mut out, moved.y);
        put_signed(&mut out, moved.z);
        out.push(sample.yaw.wrapping_sub(last.yaw));
        put_signed(&mut out, i64::from(sample.pitch) - i64::from(last.pitch));
        out.push(sample.pose);
        last = *sample;
    }
    out
}

/// Reads the bytes of an encoding, failing on anything out of its shape.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, String> {
        let (&first, rest) = self.bytes.split_first().ok_or("the ghost ends too soon")?;
        self.bytes = rest;
        Ok(first)
    }

    fn take(&mut self, count: usize) -> Result<&[u8], String> {
        if self.bytes.len() < count {
            return Err("the ghost ends too soon".to_string());
        }
        let (taken, rest) = self.bytes.split_at(count);
        self.bytes = rest;
        Ok(taken)
    }

    fn varint(&mut self) -> Result<u64, String> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("a number of the ghost is too long".to_string())
    }

    fn signed(&mut self) -> Result<i64, String> {
        self.varint().map(unzigzag)
    }

    fn text(&mut self) -> Result<String, String> {
        let length = usize::from(self.byte()?);
        if length > NAME_BYTES {
            return Err("a name of the ghost is too long".to_string());
        }
        String::from_utf8(self.take(length)?.to_vec())
            .map_err(|_| "a name of the ghost is not text".to_string())
    }
}

/// The ghost of `bytes`, as `encode` wrote it; why not.
pub fn decode(bytes: &[u8]) -> Result<Ghost, String> {
    if bytes.len() > MAX_GHOST_BYTES {
        return Err(format!("a ghost is at most {MAX_GHOST_BYTES} bytes"));
    }
    let mut reader = Reader { bytes };
    if reader.take(MAGIC.len())? != MAGIC {
        return Err("these bytes are not a ghost".to_string());
    }
    if reader.byte()? != VERSION {
        return Err("the ghost is of another version".to_string());
    }
    let name = reader.text()?;
    let skin = reader.text()?;
    let skin = if BUILT_IN_SKINS.contains(&skin.as_str()) {
        PlayerSkin::BuiltIn(skin)
    } else {
        PlayerSkin::default()
    };
    let count = reader.varint()?;
    if count > u64::from(MAX_GHOST_TICKS) {
        return Err(format!("a ghost is at most {MAX_GHOST_TICKS} ticks"));
    }
    let mut samples = Vec::with_capacity(count as usize);
    let mut last = Sample::default();
    let within = |value: i64| i32::try_from(value).map_err(|_| "the ghost goes too far");
    for _ in 0..count {
        let x = last.at.x as i64 + reader.signed()?;
        let y = last.at.y as i64 + reader.signed()?;
        let z = last.at.z as i64 + reader.signed()?;
        let yaw = last.yaw.wrapping_add(reader.byte()?);
        let pitch = i64::from(last.pitch) + reader.signed()?;
        let pose = reader.byte()?;
        let pitch = i8::try_from(pitch)
            .ok()
            .filter(|pitch| pitch.unsigned_abs() <= PITCH_STEPS as u8)
            .ok_or("a look of the ghost is out of range")?;
        last = Sample {
            at: IVec3::new(within(x)?, within(y)?, within(z)?),
            yaw,
            pitch,
            pose,
        };
        samples.push(last);
    }
    if !reader.bytes.is_empty() {
        return Err("the ghost has bytes past its end".to_string());
    }
    Ok(Ghost {
        name,
        skin,
        samples,
    })
}

/// A ghost the server holds, with the size of its encoding.
struct Held {
    ghost: Arc<Ghost>,
    bytes: usize,
}

/// A ghost being played to some players.
struct Playback {
    ghost: Arc<Ghost>,
    viewers: Vec<PlayerId>,
    /// The tick of the ghost the next frame shows, between two samples when it plays slower:
    /// below 0 it waits at its first sample.
    cursor: f64,
    /// The ticks of the ghost a tick of the server plays: 1 as it ran, 0.5 slowed down.
    speed: f64,
    color: u32,
    /// Whether its viewers were told of it (`GhostStart`).
    started: bool,
}

/// The ghosts of the server: those it holds, the recordings running and the playbacks.
#[derive(Default)]
pub struct Ghosts {
    /// By id, the oldest first.
    held: BTreeMap<u64, Held>,
    last_ghost: u64,
    recordings: HashMap<PlayerId, Ghost>,
    /// The recordings that keep their last samples alone, and how many (`record_last`).
    windows: HashMap<PlayerId, usize>,
    playbacks: BTreeMap<u64, Playback>,
    last_playback: u64,
    /// The playbacks stopped since the last tick, with the viewers they were told to.
    stopped: Vec<(u64, Vec<PlayerId>)>,
}

impl Ghosts {
    /// Starts recording `player`, over a recording of it running.
    pub fn record_start(&mut self, player: &Player) {
        self.windows.remove(&player.id);
        self.recordings.insert(
            player.id,
            Ghost {
                name: cut(&player.name, NAME_BYTES).to_string(),
                skin: player.skin.clone(),
                samples: Vec::new(),
            },
        );
    }

    /// Starts recording `player` as `record_start` does, keeping its last `ticks` samples alone
    /// (1 to `MAX_GHOST_TICKS`): the seconds before a moment, for its replay.
    pub fn record_last(&mut self, player: &Player, ticks: u32) {
        self.record_start(player);
        let window = ticks.clamp(1, MAX_GHOST_TICKS) as usize;
        self.windows.insert(player.id, window);
    }

    /// Stops recording `player`: the id of the ghost it made, none when it was not recorded.
    /// `now`, the player as it is, is its last sample: a run stopped on the finish ends there.
    pub fn record_stop(&mut self, player: PlayerId, now: Option<&Player>) -> Option<u64> {
        let mut ghost = self.recordings.remove(&player)?;
        let window = self.windows.remove(&player);
        if let Some(now) = now {
            if window.is_some() || ghost.samples.len() < MAX_GHOST_TICKS as usize {
                ghost.samples.push(Sample::of(now));
            }
        }
        if let Some(window) = window {
            let over = ghost.samples.len().saturating_sub(window);
            ghost.samples.drain(..over);
        }
        Some(self.hold(ghost))
    }

    /// Holds `ghost`, and gives its id. Past `MAX_GHOSTS`, the oldest that is not played is
    /// dropped.
    pub fn hold(&mut self, ghost: Ghost) -> u64 {
        while self.held.len() >= MAX_GHOSTS {
            let played = |id: &u64| {
                let ghost = &self.held[id].ghost;
                self.playbacks
                    .values()
                    .any(|playback| Arc::ptr_eq(&playback.ghost, ghost))
            };
            let oldest = self
                .held
                .keys()
                .copied()
                .find(|id| !played(id))
                .or_else(|| self.held.keys().next().copied());
            match oldest {
                Some(id) => self.held.remove(&id),
                None => break,
            };
        }
        self.last_ghost += 1;
        let bytes = encode(&ghost).len();
        self.held.insert(
            self.last_ghost,
            Held {
                ghost: Arc::new(ghost),
                bytes,
            },
        );
        self.last_ghost
    }

    /// The ghost `id`, and the size of its encoding.
    pub fn get(&self, id: u64) -> Option<(&Ghost, usize)> {
        self.held.get(&id).map(|held| (&*held.ghost, held.bytes))
    }

    /// Drops the ghost `id`; its playbacks go on.
    pub fn forget(&mut self, id: u64) {
        self.held.remove(&id);
    }

    /// Plays the ghost `id` to `viewers`, from its tick `start`: the id of the playback, none
    /// for no ghost, a ghost of no sample or no viewer.
    pub fn play(&mut self, viewers: &[PlayerId], id: u64, start: i32, color: u32) -> Option<u64> {
        self.play_at_speed(viewers, id, start, color, 1.0)
    }

    /// `play`, `speed` ticks of the ghost a tick (`SPEEDS`, 1 as it ran): slowed down, its
    /// frames are eased between its samples.
    pub fn play_at_speed(
        &mut self,
        viewers: &[PlayerId],
        id: u64,
        start: i32,
        color: u32,
        speed: f32,
    ) -> Option<u64> {
        let ghost = self.held.get(&id)?.ghost.clone();
        let mut viewers: Vec<PlayerId> = viewers.to_vec();
        viewers.sort_unstable();
        viewers.dedup();
        viewers.truncate(MAX_VIEWERS);
        if ghost.samples.is_empty() || viewers.is_empty() {
            return None;
        }
        self.last_playback += 1;
        self.playbacks.insert(
            self.last_playback,
            Playback {
                ghost,
                viewers,
                cursor: f64::from(start),
                speed: f64::from(speed.clamp(SPEEDS.0, SPEEDS.1)),
                color: color & 0xFF_FFFF,
                started: false,
            },
        );
        Some(self.last_playback)
    }

    /// Stops the playback `id`; its viewers are told at the next tick.
    pub fn stop(&mut self, id: u64) {
        if let Some(playback) = self.playbacks.remove(&id) {
            if playback.started {
                self.stopped.push((id, playback.viewers));
            }
        }
    }

    /// Whether `player` is recorded.
    pub fn is_recording(&self, player: PlayerId) -> bool {
        self.recordings.contains_key(&player)
    }

    /// A tick: each recording takes a sample of its player, and each playback the frame of its
    /// tick, for its viewers still connected. Gives the messages for each player: the ghosts
    /// that start, their frames, and those that ended.
    pub fn tick(
        &mut self,
        players: &HashMap<PlayerId, Player>,
    ) -> Vec<(PlayerId, ServerToClientMessage)> {
        let windows = &mut self.windows;
        self.recordings.retain(|id, recording| {
            let Some(player) = players.get(id) else {
                windows.remove(id);
                return false;
            };
            match windows.get(id) {
                Some(&window) => {
                    if recording.samples.len() >= window {
                        recording.samples.remove(0);
                    }
                    recording.samples.push(Sample::of(player));
                }
                None if recording.samples.len() < MAX_GHOST_TICKS as usize => {
                    recording.samples.push(Sample::of(player));
                }
                None => {}
            }
            true
        });

        let mut messages = Vec::new();
        for (id, viewers) in self.stopped.drain(..) {
            for viewer in viewers {
                if players.contains_key(&viewer) {
                    messages.push((viewer, ServerToClientMessage::GhostStop(id)));
                }
            }
        }
        let mut frames: BTreeMap<PlayerId, Vec<GhostFrame>> = BTreeMap::new();
        self.playbacks.retain(|&id, playback| {
            playback
                .viewers
                .retain(|viewer| players.contains_key(viewer));
            if playback.viewers.is_empty() {
                return false;
            }
            let last = playback.ghost.samples.len() as f64 - 1.0;
            if playback.cursor > last + LINGER_TICKS as f64 * playback.speed {
                for &viewer in &playback.viewers {
                    messages.push((viewer, ServerToClientMessage::GhostStop(id)));
                }
                return false;
            }
            if !playback.started {
                playback.started = true;
                // The skin the player wears now, when it is here
                let name = &playback.ghost.name;
                let skin = players
                    .values()
                    .find(|player| &player.name == name)
                    .map_or_else(|| playback.ghost.skin.clone(), |p| p.skin.clone());
                let view = GhostView {
                    id,
                    name: name.clone(),
                    skin,
                    color: playback.color,
                };
                for &viewer in &playback.viewers {
                    messages.push((viewer, ServerToClientMessage::GhostStart(view.clone())));
                }
            }
            let frame = frame_at(
                &playback.ghost.samples,
                playback.cursor.clamp(0.0, last),
                id,
            );
            for &viewer in &playback.viewers {
                frames.entry(viewer).or_default().push(frame);
            }
            playback.cursor += playback.speed;
            true
        });
        for (viewer, frames) in frames {
            messages.push((viewer, ServerToClientMessage::GhostFrames(frames)));
        }
        messages
    }
}

/// The frame of `samples` at the tick `at` (within them), for the playback `id`: between two
/// samples, eased from the one to the other, a jump of a teleport left as it is.
fn frame_at(samples: &[Sample], at: f64, id: u64) -> GhostFrame {
    let index = at.floor() as usize;
    let from = samples[index].frame(id);
    let t = (at - index as f64) as f32;
    let Some(next) = samples.get(index + 1).filter(|_| t > 1e-4) else {
        return from;
    };
    let to = next.frame(id);
    if from.position.distance(to.position) > TELEPORT {
        return from;
    }
    let turn = (to.yaw - from.yaw + PI).rem_euclid(TAU) - PI;
    GhostFrame {
        position: from.position.lerp(to.position, t),
        yaw: (from.yaw + turn * t).rem_euclid(TAU),
        pitch: from.pitch + (to.pitch - from.pitch) * t,
        ..from
    }
}

/// Takes the samples of the recordings and sends the frames of the playbacks, at the end of the
/// tick, once the players moved and the mods were called.
pub fn ghosts_system(mut world: ResMut<ServerWorldMap>, mut server: ResMut<RenetServer>) {
    let world = &mut *world;
    if world.ghosts.recordings.is_empty()
        && world.ghosts.playbacks.is_empty()
        && world.ghosts.stopped.is_empty()
    {
        return;
    }
    for (player, message) in world.ghosts.tick(&world.players) {
        server.send_game_message(player, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: PlayerId, name: &str, at: Vec3) -> Player {
        Player {
            id,
            name: name.to_string(),
            position: at,
            ..Player::default()
        }
    }

    /// A run of `ticks` along a parkour: sprinting jumps east, a turn of the head now and then,
    /// a sneak, a fall and a teleport back.
    fn run(ticks: u32) -> Ghost {
        let mut samples = Vec::new();
        let mut at = Vec3::new(1000.5, 65.9, -3000.5);
        for tick in 0..ticks {
            let t = tick as f32 / 20.0;
            at.x += 0.28;
            at.y = 65.9 + (t * 4.0).sin().abs() * 1.2;
            at.z += (t * 0.3).sin() * 0.05;
            if tick % 900 == 899 {
                at.y -= 20.0;
            }
            if tick % 900 == 0 && tick > 0 {
                at.x -= 30.0;
            }
            let mut p = player(1, "Alice", at);
            p.camera_transform.rotation = Quat::from_rotation_y((t * 0.7).sin() * 2.0)
                * Quat::from_rotation_x((t * 1.3).cos() * 0.6);
            p.on_ground = tick % 12 < 3;
            p.is_sneaking = tick % 300 < 10;
            samples.push(Sample::of(&p));
        }
        Ghost {
            name: "Alice".to_string(),
            skin: PlayerSkin::BuiltIn("Miner".to_string()),
            samples,
        }
    }

    #[test]
    fn a_ghost_reads_back_as_it_was_written() {
        let ghost = run(1200);
        let bytes = encode(&ghost);
        assert_eq!(decode(&bytes).unwrap(), ghost);
        let empty = Ghost {
            name: String::new(),
            skin: PlayerSkin::default(),
            samples: vec![],
        };
        assert_eq!(decode(&encode(&empty)).unwrap(), empty);
    }

    #[test]
    fn a_run_of_three_minutes_takes_a_few_tens_of_kilobytes() {
        let bytes = encode(&run(3 * 60 * 20)).len();
        assert!(bytes < 32 * 1024, "{bytes} bytes");
        // the longest, sprinting all along, fits the hub's bound with room to spare
        let bytes = encode(&run(MAX_GHOST_TICKS)).len();
        assert!(bytes < MAX_GHOST_BYTES / 2, "{bytes} bytes");
    }

    #[test]
    fn a_sample_keeps_the_place_and_the_look_closely() {
        let mut p = player(1, "Alice", Vec3::new(-12.34, 70.01, 5.5));
        p.camera_transform.rotation = Quat::from_rotation_y(2.5) * Quat::from_rotation_x(-0.4);
        p.is_flying = true;
        p.on_ground = false;
        let frame = Sample::of(&p).frame(9);
        assert!(frame.position.distance(p.position) < 1.0 / 32.0);
        assert!((frame.yaw - 2.5).abs() < TAU / 256.0, "{frame:?}");
        assert!((frame.pitch - 0.4).abs() < 0.02, "{frame:?}");
        assert!(frame.has(GhostFrame::FLYING) && !frame.has(GhostFrame::ON_GROUND));
        assert_eq!(frame.id, 9);
    }

    #[test]
    fn bytes_out_of_shape_are_refused_never_read_wrong() {
        let bytes = encode(&run(100));
        assert!(decode(b"not a ghost").is_err());
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
        assert!(decode(&vec![0; MAX_GHOST_BYTES + 1]).is_err());
        // whatever the bytes, the reader fails or reads a ghost, and never panics
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..2000 {
            let mut garbled = bytes.clone();
            for _ in 0..4 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let at = seed as usize % garbled.len();
                garbled[at] = (seed >> 32) as u8;
            }
            let _ = decode(&garbled);
        }
        // a custom skin is not kept, an unknown one reads as the default
        let mut ghost = run(3);
        ghost.skin = PlayerSkin::Custom(vec![0; 16]);
        assert_eq!(decode(&encode(&ghost)).unwrap().skin, PlayerSkin::default());
    }

    #[test]
    fn the_time_near_a_point_is_that_of_the_nearest_sample() {
        let ghost = run(200);
        let at = ghost.samples[120].position() + Vec3::new(0.0, 0.5, 0.1);
        assert_eq!(ghost.time_near(at), Some(120 * 50));
        assert_eq!(ghost.time_near(at + Vec3::Y * 50.0), None);
    }

    #[test]
    fn a_recording_samples_its_player_each_tick_up_to_its_bound() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Alice", Vec3::new(0.5, 65.9, 0.5)));
        ghosts.record_start(&players[&1]);
        for tick in 0..5 {
            players.get_mut(&1).unwrap().position.x = 0.5 + tick as f32;
            assert!(ghosts.tick(&players).is_empty());
        }
        let id = ghosts.record_stop(1, None).unwrap();
        let (ghost, bytes) = ghosts.get(id).unwrap();
        assert_eq!(ghost.samples.len(), 5);
        assert_eq!(ghost.samples[4].position().x, 4.5);
        assert_eq!(bytes, encode(ghost).len());
        assert_eq!(ghosts.record_stop(1, None), None);

        ghosts.record_start(&players[&1]);
        for _ in 0..MAX_GHOST_TICKS + 10 {
            ghosts.tick(&players);
        }
        let id = ghosts.record_stop(1, None).unwrap();
        assert_eq!(
            ghosts.get(id).unwrap().0.samples.len(),
            MAX_GHOST_TICKS as usize
        );

        // a player who leaves loses its recording
        ghosts.record_start(&players[&1]);
        ghosts.tick(&HashMap::new());
        assert_eq!(ghosts.record_stop(1, None), None);
    }

    #[test]
    fn a_playback_shows_its_frames_to_its_viewers_alone_then_ends() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        for (id, name) in [(1, "Alice"), (2, "Bea"), (3, "Cy")] {
            players.insert(id, player(id, name, Vec3::ZERO));
        }
        let ghost = ghosts.hold(run(10));
        let playback = ghosts.play(&[2, 2, 9], ghost, -2, 0xFF6A1A).unwrap();
        let mut seen = Vec::new();
        for _ in 0..10 + 2 + LINGER_TICKS as usize + 1 {
            seen.push(ghosts.tick(&players));
        }
        assert!(seen.iter().flatten().all(|(viewer, _)| *viewer == 2));
        let ServerToClientMessage::GhostStart(view) = &seen[0][0].1 else {
            panic!("{:?}", seen[0]);
        };
        assert_eq!(
            (view.id, view.name.as_str(), view.color),
            (playback, "Alice", 0xFF6A1A)
        );
        // Alice is here: her ghost wears her skin of now
        assert_eq!(view.skin, PlayerSkin::default());
        let frame = |tick: usize| match &seen[tick].last().unwrap().1 {
            ServerToClientMessage::GhostFrames(frames) => frames[0],
            other => panic!("{other:?}"),
        };
        let first = run(10).samples[0].frame(playback);
        assert_eq!(frame(0), first, "held at its first sample before its start");
        assert_eq!(frame(2), first);
        assert_eq!(frame(5), run(10).samples[3].frame(playback));
        assert_eq!(frame(13), run(10).samples[9].frame(playback), "it lingers");
        assert!(matches!(
            seen.last().unwrap()[..],
            [(2, ServerToClientMessage::GhostStop(id))] if id == playback
        ));
        assert!(ghosts.tick(&players).is_empty());

        // stopped, it ends at the next tick; a ghost of no sample or no viewer plays not
        let playback = ghosts.play(&[1, 3], ghost, 0, 0).unwrap();
        assert_eq!(ghosts.tick(&players).len(), 4);
        ghosts.stop(playback);
        let ended = ghosts.tick(&players);
        assert!(ended
            .iter()
            .all(|(_, message)| matches!(message, ServerToClientMessage::GhostStop(id) if *id == playback)));
        assert_eq!(ended.len(), 2);
        let empty = ghosts.hold(Ghost {
            name: "Nobody".into(),
            skin: PlayerSkin::default(),
            samples: vec![],
        });
        assert_eq!(ghosts.play(&[1], empty, 0, 0), None);
        assert_eq!(ghosts.play(&[], ghost, 0, 0), None);
        assert_eq!(ghosts.play(&[1], 999, 0, 0), None);
    }

    #[test]
    fn a_recording_of_the_last_ticks_keeps_them_alone() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Alice", Vec3::new(0.5, 65.9, 0.5)));
        ghosts.record_last(&players[&1], 4);
        for tick in 0..10 {
            players.get_mut(&1).unwrap().position.x = tick as f32;
            ghosts.tick(&players);
        }
        // the last 4, where it stands now the last of them
        players.get_mut(&1).unwrap().position.x = 10.0;
        let id = ghosts.record_stop(1, Some(&players[&1])).unwrap();
        let xs: Vec<f32> = ghosts
            .get(id)
            .unwrap()
            .0
            .samples
            .iter()
            .map(|s| s.position().x)
            .collect();
        assert_eq!(xs, [7.0, 8.0, 9.0, 10.0]);
        // a recording started over keeps everything again
        ghosts.record_last(&players[&1], 4);
        ghosts.record_start(&players[&1]);
        for _ in 0..10 {
            ghosts.tick(&players);
        }
        let id = ghosts.record_stop(1, None).unwrap();
        assert_eq!(ghosts.get(id).unwrap().0.samples.len(), 10);
    }

    #[test]
    fn a_ghost_played_at_half_speed_eases_between_its_samples_for_twice_as_long() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Alice", Vec3::ZERO));
        let ghost = ghosts.hold(run(10));
        let playback = ghosts.play_at_speed(&[1], ghost, 0, 0, 0.5).unwrap();
        let mut frames = Vec::new();
        let mut ticks = 0;
        loop {
            let messages = ghosts.tick(&players);
            ticks += 1;
            for (_, message) in &messages {
                if let ServerToClientMessage::GhostFrames(sent) = message {
                    frames.push(sent[0]);
                }
            }
            if messages
                .iter()
                .any(|(_, m)| matches!(m, ServerToClientMessage::GhostStop(id) if *id == playback))
            {
                break;
            }
            assert!(ticks < 200, "it never ended");
        }
        let samples = run(10).samples;
        assert_eq!(frames[0], samples[0].frame(playback));
        assert_eq!(frames[2], samples[1].frame(playback));
        // halfway between two samples
        let (a, b) = (samples[1].position(), samples[2].position());
        assert!(
            frames[3].position.distance((a + b) / 2.0) < 1e-4,
            "{:?}",
            frames[3]
        );
        assert_eq!(frames[18], samples[9].frame(playback));
        // its linger is as long as at full speed
        assert_eq!(frames.len(), 19 + LINGER_TICKS as usize);
    }

    #[test]
    fn past_its_bound_the_store_drops_its_oldest_ghost_not_played() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Alice", Vec3::ZERO));
        let first = ghosts.hold(run(2));
        ghosts.play(&[1], first, 0, 0).unwrap();
        let second = ghosts.hold(run(2));
        for _ in 2..MAX_GHOSTS {
            ghosts.hold(run(2));
        }
        let newest = ghosts.hold(run(2));
        assert!(ghosts.get(first).is_some(), "played, it stays");
        assert!(ghosts.get(second).is_none());
        assert!(ghosts.get(newest).is_some());
        ghosts.forget(newest);
        assert!(ghosts.get(newest).is_none());
    }
}
