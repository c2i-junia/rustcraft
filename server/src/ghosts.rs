//! The ghosts of the races (the interface `ghosts` of the mod API, `docs/MODS.md`): the way of a
//! player, recorded once a tick, played again to chosen players as a translucent player, or as
//! the player itself, whole, in the replay of a moment of a round (`GhostStyle::Replay`).
//!
//! A recording takes a `Sample` of its player at the end of each tick (`ghosts_system`): the
//! centre of its body to a 32nd of a block, its look to a 256th of a turn, its pose, what it does
//! (its blows, the uses of its hands, its hurts) and what it holds and wears, as an index into
//! the ghost's few `gears`. A ghost is kept in memory as its samples, and travels as their
//! encoding (`encode`, `decode`): a header, its gears by the names of their items, the first
//! sample whole, then each one as its difference to the one before, in variable-length numbers,
//! about 7 bytes a tick of a run (25 KB for 3 minutes). A playback sends its viewers, and them
//! alone, the frame of its tick each tick (`ServerToClientMessage::GhostFrames`), which their
//! clients ease between.
//!
//! While something is recorded, the server also keeps the blocks changed in the world, with the
//! block before each (`ChunkMap::keep_journal`), for a minute. A replay draws the world as it
//! was around the ghost (its `Scene`): its viewers are sent the blocks as they were where they
//! changed since, then each change as the replay reaches it, and the blocks as they are once it
//! ends; the world of the server stays as it is.

use bevy::platform::collections::HashMap;
use std::collections::{BTreeMap, VecDeque};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use bevy::math::{IVec3, Vec3};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{
    BlockUpdate, GhostFrame, GhostGear, GhostStyle, GhostView, PlayerId, ServerToClientMessage,
};
use shared::players::hands::HandUses;
use shared::players::skin::{PlayerSkin, BUILT_IN_SKINS};
use shared::players::wings::WingKind;
use shared::players::{Held, Player};
use shared::world::{BlockData, ChunkMap, ItemId};

use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The longest ghost, in ticks: 10 minutes, a slow run of The Skyway's advanced route. A
/// recording stops taking samples past it.
pub const MAX_GHOST_TICKS: u32 = 12_000;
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
/// How long the blocks changed in the world are kept for the replays, in ticks: a minute.
pub const LOG_TICKS: u64 = 1200;
/// The most blocks changed kept for the replays; past them, the oldest go.
pub const MAX_LOG: usize = 65_536;
/// How far from the box of a ghost's way the blocks its replay draws as they were may be.
pub const SCENE_REACH: i32 = 16;
/// The most blocks a replay draws as they were.
pub const MAX_SCENE_BLOCKS: usize = 16_384;
/// A move longer than this between two samples is a teleport: a ghost played slower jumps.
const TELEPORT: f32 = 4.0;
/// The longest name a ghost keeps, in bytes.
const NAME_BYTES: usize = 32;
/// The longest name of an item a ghost keeps, in bytes.
const ITEM_BYTES: usize = 64;
/// The most gears a ghost keeps: past them, a new one is shown as the last kept.
const MAX_GEARS: usize = 256;
/// The milliseconds of a tick, which a sample stands for.
const TICK_MS: u32 = 50;

/// The steps of a block a position is kept to.
const POSITION_STEPS: f32 = 32.0;
/// The steps of a quarter turn the pitch is kept to, either way of level.
const PITCH_STEPS: f32 = 127.0;
/// What an encoding starts with, and its version: 1 had no acts and no gears, 2 no wings on
/// the back.
const MAGIC: &[u8; 2] = b"GH";
const VERSION: u8 = 3;
/// The bit of the encoded acts of a sample that says the index of its gear follows.
const GEAR_FOLLOWS: u8 = 1 << 7;
/// The acts that happen once, at the sample they came in, unlike the states that last.
const ONCE: u8 = GhostFrame::USED_MAIN | GhostFrame::USED_OFF | GhostFrame::HURT;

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
    /// The bits of `GhostFrame::acts`.
    pub acts: u8,
    /// What it holds and wears: its index in `Ghost::gears`, none when they are empty.
    pub gear: u8,
}

impl Sample {
    /// The sample of `player` now, its acts left out (`Recording::sample`).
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
            (player.fencing.guard_ms > 0, GhostFrame::GUARDING),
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
            acts: 0,
            gear: 0,
        }
    }

    pub fn position(&self) -> Vec3 {
        self.at.as_vec3() / POSITION_STEPS
    }

    /// The frame of this sample, for the playback `id`, with no gear.
    pub fn frame(&self, id: u64) -> GhostFrame {
        GhostFrame {
            id,
            position: self.position(),
            yaw: f32::from(self.yaw) / 256.0 * TAU,
            pitch: f32::from(self.pitch) / PITCH_STEPS * FRAC_PI_2,
            pose: self.pose,
            acts: self.acts,
            gear: None,
        }
    }
}

/// What `player` holds in each hand and wears now, as the others see it.
pub fn gear_of(player: &Player) -> GhostGear {
    GhostGear {
        held: player.inventory.in_hand(player.hotbar_slot),
        off_hand: player.inventory.off_hand(),
        worn: player.inventory.worn(),
        wings: player.inventory.wings(),
    }
}

/// A ghost: the name of the player it recorded, the skin it wears, what it held and wore, and a
/// sample per tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    pub name: String,
    pub skin: PlayerSkin,
    /// Each thing held and worn of its way, once, which its samples name by index.
    pub gears: Vec<GhostGear>,
    pub samples: Vec<Sample>,
    /// The ticks of the server it was recorded over, for the blocks its replay draws: that of
    /// its first sample, and the first whose changes it did not see. None for a ghost read from
    /// bytes, which draws the world as it is.
    pub ticks: Option<(u64, u64)>,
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

    /// The gear of `sample`, if the ghost kept any.
    fn gear(&self, sample: &Sample) -> Option<GhostGear> {
        self.gears.get(usize::from(sample.gear)).copied()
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

fn put_text(out: &mut Vec<u8>, text: &str) {
    out.push(text.len() as u8);
    out.extend_from_slice(text.as_bytes());
}

/// The name an item is kept by, empty for none: its name, which outlives the numbers of the
/// items as the content changes.
fn put_item(out: &mut Vec<u8>, item: Option<ItemId>) {
    let name = item.map(|item| item.name()).unwrap_or_default();
    // A name too long is not kept, rather than kept cut to another item's
    let name = if name.len() > ITEM_BYTES { "" } else { &name };
    put_text(out, name);
}

/// The bytes of `ghost`, as the hub keeps them. A custom skin is not kept: it is too large, and
/// the ghost of one wears the default skin once read back.
pub fn encode(ghost: &Ghost) -> Vec<u8> {
    encode_as(ghost, VERSION)
}

/// The bytes of `ghost` in `version`, 2 or later.
fn encode_as(ghost: &Ghost, version: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + ghost.samples.len() * 7);
    out.extend_from_slice(MAGIC);
    out.push(version);
    put_text(&mut out, cut(&ghost.name, NAME_BYTES));
    let skin = match &ghost.skin {
        PlayerSkin::BuiltIn(name) => cut(name, NAME_BYTES),
        PlayerSkin::Custom(_) => "",
    };
    put_text(&mut out, skin);
    let gears = &ghost.gears[..ghost.gears.len().min(MAX_GEARS)];
    put_varint(&mut out, gears.len() as u64);
    for gear in gears {
        let enchanted = |held: Option<Held>| held.is_some_and(|held| held.enchanted);
        out.push(u8::from(enchanted(gear.held)) | u8::from(enchanted(gear.off_hand)) << 1);
        put_item(&mut out, gear.held.map(|held| held.item));
        put_item(&mut out, gear.off_hand.map(|held| held.item));
        for piece in gear.worn.0 {
            put_item(&mut out, piece);
        }
        if version >= 3 {
            put_item(&mut out, gear.wings.map(WingKind::item));
        }
    }
    put_varint(&mut out, ghost.samples.len() as u64);
    let mut last = Sample::default();
    for (index, sample) in ghost.samples.iter().enumerate() {
        let moved = sample.at.as_i64vec3() - last.at.as_i64vec3();
        put_signed(&mut out, moved.x);
        put_signed(&mut out, moved.y);
        put_signed(&mut out, moved.z);
        out.push(sample.yaw.wrapping_sub(last.yaw));
        put_signed(&mut out, i64::from(sample.pitch) - i64::from(last.pitch));
        out.push(sample.pose);
        let gear_changed = index == 0 || sample.gear != last.gear;
        if gear_changed && !gears.is_empty() {
            out.push(sample.acts & !GEAR_FOLLOWS | GEAR_FOLLOWS);
            out.push(sample.gear);
        } else {
            out.push(sample.acts & !GEAR_FOLLOWS);
        }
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

    fn text_of(&mut self, most: usize) -> Result<String, String> {
        let length = usize::from(self.byte()?);
        if length > most {
            return Err("a name of the ghost is too long".to_string());
        }
        String::from_utf8(self.take(length)?.to_vec())
            .map_err(|_| "a name of the ghost is not text".to_string())
    }

    fn text(&mut self) -> Result<String, String> {
        self.text_of(NAME_BYTES)
    }

    /// An item by its name: none for none, and for a name no item has any more.
    fn item(&mut self) -> Result<Option<ItemId>, String> {
        let name = self.text_of(ITEM_BYTES)?;
        Ok((!name.is_empty())
            .then(|| ItemId::from_name(&name))
            .flatten())
    }

    fn gear(&mut self, version: u8) -> Result<GhostGear, String> {
        let enchanted = self.byte()?;
        let held = |item: Option<ItemId>, bit: u8| {
            item.map(|item| Held {
                item,
                enchanted: enchanted & bit != 0,
            })
        };
        let main = self.item()?;
        let off = self.item()?;
        let mut gear = GhostGear {
            held: held(main, 1),
            off_hand: held(off, 2),
            ..GhostGear::default()
        };
        for piece in &mut gear.worn.0 {
            *piece = self.item()?;
        }
        if version >= 3 {
            gear.wings = self.item()?.and_then(WingKind::of);
        }
        Ok(gear)
    }
}

/// The ghost of `bytes`, as `encode` wrote it, or its first version; why not.
pub fn decode(bytes: &[u8]) -> Result<Ghost, String> {
    if bytes.len() > MAX_GHOST_BYTES {
        return Err(format!("a ghost is at most {MAX_GHOST_BYTES} bytes"));
    }
    let mut reader = Reader { bytes };
    if reader.take(MAGIC.len())? != MAGIC {
        return Err("these bytes are not a ghost".to_string());
    }
    let version = reader.byte()?;
    if !(1..=VERSION).contains(&version) {
        return Err("the ghost is of another version".to_string());
    }
    let name = reader.text()?;
    let skin = reader.text()?;
    let skin = if BUILT_IN_SKINS.contains(&skin.as_str()) {
        PlayerSkin::BuiltIn(skin)
    } else {
        PlayerSkin::default()
    };
    let mut gears = Vec::new();
    if version >= 2 {
        let count = reader.varint()?;
        if count > MAX_GEARS as u64 {
            return Err(format!("a ghost has at most {MAX_GEARS} gears"));
        }
        for _ in 0..count {
            gears.push(reader.gear(version)?);
        }
    }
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
        let (mut acts, mut gear) = (0, last.gear);
        if version >= 2 {
            acts = reader.byte()?;
            if acts & GEAR_FOLLOWS != 0 {
                gear = reader.byte()?;
                if usize::from(gear) >= gears.len() {
                    return Err("a gear of the ghost is out of range".to_string());
                }
            }
            acts &= !GEAR_FOLLOWS;
        }
        let pitch = i8::try_from(pitch)
            .ok()
            .filter(|pitch| pitch.unsigned_abs() <= PITCH_STEPS as u8)
            .ok_or("a look of the ghost is out of range")?;
        last = Sample {
            at: IVec3::new(within(x)?, within(y)?, within(z)?),
            yaw,
            pitch,
            pose,
            acts,
            gear,
        };
        samples.push(last);
    }
    if !reader.bytes.is_empty() {
        return Err("the ghost has bytes past its end".to_string());
    }
    Ok(Ghost {
        name,
        skin,
        gears,
        samples,
        ticks: None,
    })
}

/// A ghost the server holds, with the size of its encoding.
struct HeldGhost {
    ghost: Arc<Ghost>,
    bytes: usize,
}

/// A player being recorded: its ghost so far, what it was the tick before (its health, the uses
/// of its hands), and how many of its last samples it keeps, if it keeps only those.
struct Recording {
    ghost: Ghost,
    health: u32,
    uses: HandUses,
    window: Option<usize>,
    /// The tick of the server of its first sample.
    first: u64,
}

impl Recording {
    fn of(player: &Player, window: Option<usize>, now: u64) -> Self {
        Self {
            ghost: Ghost {
                name: cut(&player.name, NAME_BYTES).to_string(),
                skin: player.skin.clone(),
                gears: Vec::new(),
                samples: Vec::new(),
                ticks: None,
            },
            health: player.health,
            uses: player.hand_uses,
            window,
            first: now,
        }
    }

    /// The sample of `player` now: what it did since the last, and the index of what it holds
    /// and wears in the gears of the ghost.
    fn sample(&mut self, player: &Player) -> Sample {
        let mut sample = Sample::of(player);
        let uses = player.hand_uses;
        for (on, bit) in [
            (player.is_swinging, GhostFrame::SWINGING),
            (uses.main != self.uses.main, GhostFrame::USED_MAIN),
            (uses.off != self.uses.off, GhostFrame::USED_OFF),
            (player.health < self.health, GhostFrame::HURT),
            (player.bow_draw_ms > 0, GhostFrame::DRAWING),
            (player.is_sprinting, GhostFrame::SPRINTING),
        ] {
            if on {
                sample.acts |= bit;
            }
        }
        (self.health, self.uses) = (player.health, uses);
        let gear = gear_of(player);
        let gears = &mut self.ghost.gears;
        let index = match gears.iter().position(|kept| *kept == gear) {
            Some(index) => index,
            None if gears.len() < MAX_GEARS => {
                gears.push(gear);
                gears.len() - 1
            }
            None => gears.len() - 1,
        };
        sample.gear = index as u8;
        sample
    }

    /// Adds `sample`, of the tick `now`, the oldest dropped past its window.
    fn push(&mut self, sample: Sample, now: u64) {
        let samples = &mut self.ghost.samples;
        match self.window {
            Some(window) => {
                if samples.len() >= window {
                    samples.remove(0);
                    self.first += 1;
                }
            }
            None if samples.len() >= MAX_GHOST_TICKS as usize => return,
            None => {}
        }
        if samples.is_empty() {
            self.first = now;
        }
        samples.push(sample);
    }
}

/// A block changed in the world, in the tick `tick`: where, and the block there before.
#[derive(Clone, Copy, Debug)]
struct Change {
    tick: u64,
    at: IVec3,
    before: Option<BlockData>,
}

/// The world around a ghost played as a replay: the blocks as they were where they changed
/// since, sent first, then each change, by the index of the sample it came with, and the places
/// to send as they are once it ends.
struct Scene {
    first: Vec<BlockUpdate>,
    steps: Vec<(u32, BlockUpdate)>,
    /// The steps sent so far.
    sent: usize,
    places: Vec<IVec3>,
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
    style: GhostStyle,
    /// Whether its viewers were told of it (`GhostStart`).
    started: bool,
    /// The last sample whose acts of a moment were shown: shown once, even played slower.
    acted: i64,
    /// The gear last shown, by its index.
    geared: Option<u8>,
    scene: Option<Scene>,
}

/// The ghosts of the server: those it holds, the recordings running and the playbacks.
#[derive(Default)]
pub struct Ghosts {
    /// By id, the oldest first.
    held: BTreeMap<u64, HeldGhost>,
    last_ghost: u64,
    recordings: HashMap<PlayerId, Recording>,
    playbacks: BTreeMap<u64, Playback>,
    last_playback: u64,
    /// The playbacks stopped since the last tick, with the viewers they were told to and the
    /// places of their scene.
    stopped: Vec<(u64, Vec<PlayerId>, Vec<IVec3>)>,
    /// The tick of the server, counted by `tick`.
    now: u64,
    /// The blocks changed in the last `LOG_TICKS`, the oldest first.
    log: VecDeque<Change>,
}

impl Ghosts {
    /// Starts recording `player`, over a recording of it running.
    pub fn record_start(&mut self, player: &Player) {
        let recording = Recording::of(player, None, self.now);
        self.recordings.insert(player.id, recording);
    }

    /// Starts recording `player` as `record_start` does, keeping its last `ticks` samples alone
    /// (1 to `MAX_GHOST_TICKS`): the seconds before a moment, for its replay.
    pub fn record_last(&mut self, player: &Player, ticks: u32) {
        let window = ticks.clamp(1, MAX_GHOST_TICKS) as usize;
        let recording = Recording::of(player, Some(window), self.now);
        self.recordings.insert(player.id, recording);
    }

    /// Stops recording `player`: the id of the ghost it made, none when it was not recorded.
    /// `now`, the player as it is, is its last sample: a run stopped on the finish ends there.
    /// The last seconds of a player (`record_last`, for a replay) teleported away since its last
    /// sample end where it was, not where the end of a round sent it.
    pub fn record_stop(&mut self, player: PlayerId, now: Option<&Player>) -> Option<u64> {
        let mut recording = self.recordings.remove(&player)?;
        if let Some(now) = now {
            let sample = recording.sample(now);
            let jumped = recording.window.is_some()
                && recording
                    .ghost
                    .samples
                    .last()
                    .is_some_and(|last| last.position().distance(sample.position()) > TELEPORT);
            if !jumped {
                recording.push(sample, self.now);
            }
        }
        let mut ghost = recording.ghost;
        // The changes of this tick came after its last whole sample
        ghost.ticks = Some((recording.first, self.now));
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
            HeldGhost {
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
        self.start_playback(viewers, id, start, color, speed, GhostStyle::Ghost)
            .map(|(playback, _)| playback)
    }

    /// `play_at_speed` as a replay: the player drawn whole (`GhostStyle::Replay`), and the
    /// blocks around its way as they were when it was recorded, from `chunks`, whose changes
    /// since its last tick are read first.
    #[allow(clippy::too_many_arguments)]
    pub fn play_replay(
        &mut self,
        viewers: &[PlayerId],
        id: u64,
        start: i32,
        color: u32,
        speed: f32,
        chunks: &mut ChunkMap,
    ) -> Option<u64> {
        self.read_journal(chunks);
        let (playback, ghost) =
            self.start_playback(viewers, id, start, color, speed, GhostStyle::Replay)?;
        let scene = self.scene(&ghost, start.max(0) as usize, chunks);
        if let Some(playback) = self.playbacks.get_mut(&playback) {
            playback.scene = scene;
        }
        Some(playback)
    }

    fn start_playback(
        &mut self,
        viewers: &[PlayerId],
        id: u64,
        start: i32,
        color: u32,
        speed: f32,
        style: GhostStyle,
    ) -> Option<(u64, Arc<Ghost>)> {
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
                ghost: ghost.clone(),
                viewers,
                cursor: f64::from(start),
                speed: f64::from(speed.clamp(SPEEDS.0, SPEEDS.1)),
                color: color & 0xFF_FFFF,
                style,
                started: false,
                acted: i64::from(start.max(0)) - 1,
                geared: None,
                scene: None,
            },
        );
        Some((self.last_playback, ghost))
    }

    /// Stops the playback `id`; its viewers are told at the next tick.
    pub fn stop(&mut self, id: u64) {
        if let Some(playback) = self.playbacks.remove(&id) {
            if playback.started {
                let places = playback.scene.map(|scene| scene.places).unwrap_or_default();
                self.stopped.push((id, playback.viewers, places));
            }
        }
    }

    /// Whether `player` is recorded.
    pub fn is_recording(&self, player: PlayerId) -> bool {
        self.recordings.contains_key(&player)
    }

    /// Moves the blocks changed in `chunks` since the last call into the log, as changes of
    /// this tick, and drops those too old. The world keeps its changes only while something is
    /// recorded.
    fn read_journal(&mut self, chunks: &mut ChunkMap) {
        let now = self.now;
        for (at, before) in chunks.take_journal() {
            self.log.push_back(Change {
                tick: now,
                at,
                before,
            });
        }
        let old = now.saturating_sub(LOG_TICKS);
        while self
            .log
            .front()
            .is_some_and(|change| change.tick < old || self.log.len() > MAX_LOG)
        {
            self.log.pop_front();
        }
        chunks.keep_journal(!self.recordings.is_empty());
    }

    /// The world around `ghost` as it was, from its sample `start`: the blocks changed since,
    /// within `SCENE_REACH` of the box of its way, as they were then, and the changes up to its
    /// last sample. None for a ghost not recorded here, or nothing changed.
    fn scene(&self, ghost: &Ghost, start: usize, chunks: &ChunkMap) -> Option<Scene> {
        let (first, end) = ghost.ticks?;
        let shown = ghost.samples.get(start..).filter(|s| !s.is_empty())?;
        let from = first + start as u64;
        let (mut min, mut max) = (IVec3::MAX, IVec3::MIN);
        for sample in shown {
            let at = sample.position().floor().as_ivec3();
            (min, max) = (min.min(at), max.max(at));
        }
        let (min, max) = (
            min - IVec3::splat(SCENE_REACH),
            max + IVec3::splat(SCENE_REACH),
        );
        let inside = |at: IVec3| at.cmpge(min).all() && at.cmple(max).all();
        let changes: Vec<&Change> = self
            .log
            .iter()
            .filter(|change| change.tick >= from && inside(change.at))
            .collect();
        // Each place as it was, then after each change: the block before the next change of
        // the place, or the block there now
        let mut places: HashMap<IVec3, Option<BlockData>> = HashMap::new();
        let mut order = Vec::new();
        for change in &changes {
            if order.len() >= MAX_SCENE_BLOCKS {
                continue;
            }
            if let bevy::platform::collections::hash_map::Entry::Vacant(place) =
                places.entry(change.at)
            {
                order.push(change.at);
                place.insert(change.before);
            }
        }
        if order.is_empty() {
            return None;
        }
        let mut next: HashMap<IVec3, Option<BlockData>> = HashMap::new();
        let mut steps = Vec::new();
        for change in changes.iter().rev() {
            if !places.contains_key(&change.at) {
                continue;
            }
            let after = match next.get(&change.at) {
                Some(after) => *after,
                None => chunks.get_block(change.at).copied(),
            };
            next.insert(change.at, change.before);
            if change.tick < end {
                let index = (change.tick - first - start as u64) as u32;
                let update = BlockUpdate {
                    position: change.at,
                    block: after,
                    generation: None,
                };
                steps.push((index, update));
            }
        }
        steps.reverse();
        let first = order
            .iter()
            .map(|&at| BlockUpdate {
                position: at,
                block: places[&at],
                generation: None,
            })
            .collect();
        Some(Scene {
            first,
            steps,
            sent: 0,
            places: order,
        })
    }

    /// A tick, without the world: as `tick_world`, the blocks of the replays left out.
    pub fn tick(
        &mut self,
        players: &HashMap<PlayerId, Player>,
    ) -> Vec<(PlayerId, ServerToClientMessage)> {
        self.tick_world(players, None)
    }

    /// A tick: each recording takes a sample of its player, and each playback the frame of its
    /// tick, for its viewers still connected, with the blocks of its scene from `chunks`. Gives
    /// the messages for each player: the ghosts that start, the blocks, their frames, and those
    /// that ended.
    pub fn tick_world(
        &mut self,
        players: &HashMap<PlayerId, Player>,
        mut chunks: Option<&mut ChunkMap>,
    ) -> Vec<(PlayerId, ServerToClientMessage)> {
        let now = self.now;
        self.recordings.retain(|id, recording| {
            let Some(player) = players.get(id) else {
                return false;
            };
            let sample = recording.sample(player);
            recording.push(sample, now);
            true
        });
        if let Some(chunks) = chunks.as_deref_mut() {
            self.read_journal(chunks);
        }

        let mut messages = Vec::new();
        let mut blocks: BTreeMap<PlayerId, Vec<BlockUpdate>> = BTreeMap::new();
        let as_they_are = |places: &[IVec3], chunks: &Option<&mut ChunkMap>| -> Vec<BlockUpdate> {
            let Some(chunks) = chunks else {
                return Vec::new();
            };
            places
                .iter()
                .map(|&at| BlockUpdate {
                    position: at,
                    block: chunks.get_block(at).copied(),
                    generation: None,
                })
                .collect()
        };
        for (id, viewers, places) in std::mem::take(&mut self.stopped) {
            let restored = as_they_are(&places, &chunks);
            for viewer in viewers {
                if players.contains_key(&viewer) {
                    blocks.entry(viewer).or_default().extend(restored.clone());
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
            let ghost = &playback.ghost;
            let last = ghost.samples.len() as f64 - 1.0;
            if playback.cursor > last + LINGER_TICKS as f64 * playback.speed {
                let places = playback.scene.as_ref().map(|s| &s.places[..]);
                let restored = as_they_are(places.unwrap_or_default(), &chunks);
                for &viewer in &playback.viewers {
                    blocks.entry(viewer).or_default().extend(restored.clone());
                    messages.push((viewer, ServerToClientMessage::GhostStop(id)));
                }
                return false;
            }
            if !playback.started {
                playback.started = true;
                // The skin the player wears now, when it is here
                let name = &ghost.name;
                let skin = players
                    .values()
                    .find(|player| &player.name == name)
                    .map_or_else(|| ghost.skin.clone(), |p| p.skin.clone());
                let view = GhostView {
                    id,
                    name: name.clone(),
                    skin,
                    color: playback.color,
                    style: playback.style,
                };
                let first = playback.scene.as_ref().map(|s| &s.first[..]);
                for &viewer in &playback.viewers {
                    messages.push((viewer, ServerToClientMessage::GhostStart(view.clone())));
                    if let Some(first) = first {
                        blocks.entry(viewer).or_default().extend_from_slice(first);
                    }
                }
            }
            let at = playback.cursor.clamp(0.0, last);
            let index = at.floor() as i64;
            let mut frame = frame_at(&ghost.samples, at, id);
            // The acts of a moment once, those that last as the sample shown
            frame.acts &= !ONCE;
            for acted in playback.acted + 1..=index {
                frame.acts |= ghost.samples[acted as usize].acts & ONCE;
            }
            playback.acted = playback.acted.max(index);
            let sample = &ghost.samples[index as usize];
            if playback.geared != Some(sample.gear) {
                if let Some(gear) = ghost.gear(sample) {
                    frame.gear = Some(gear);
                    playback.geared = Some(sample.gear);
                }
            }
            if let Some(scene) = &mut playback.scene {
                let due = scene.steps[scene.sent..]
                    .iter()
                    .take_while(|(step, _)| i64::from(*step) <= index)
                    .count();
                let updates = &scene.steps[scene.sent..scene.sent + due];
                if !updates.is_empty() {
                    for &viewer in &playback.viewers {
                        let viewer_blocks = blocks.entry(viewer).or_default();
                        viewer_blocks.extend(updates.iter().map(|(_, update)| update.clone()));
                    }
                }
                scene.sent += due;
            }
            for &viewer in &playback.viewers {
                frames.entry(viewer).or_default().push(frame);
            }
            playback.cursor += playback.speed;
            true
        });
        for (viewer, updates) in blocks {
            if !updates.is_empty() {
                // as the broadcast's, they tell the viewer's last input played
                let ack_input_seq = players.get(&viewer).map_or(0, |p| p.last_input_seq);
                messages.push((
                    viewer,
                    ServerToClientMessage::BlockUpdates(shared::messages::BlockUpdates {
                        ack_input_seq,
                        updates,
                    }),
                ));
            }
        }
        for (viewer, frames) in frames {
            messages.push((viewer, ServerToClientMessage::GhostFrames(frames)));
        }
        self.now += 1;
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
    let ghosts = &mut world.ghosts;
    if ghosts.recordings.is_empty()
        && ghosts.playbacks.is_empty()
        && ghosts.stopped.is_empty()
        && ghosts.log.is_empty()
    {
        // The clock goes on, for the ticks of the changes kept
        ghosts.now += 1;
        return;
    }
    for (player, message) in ghosts.tick_world(&world.players, Some(&mut world.chunks)) {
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
            let mut sample = Sample::of(&p);
            if tick % 40 < 4 {
                sample.acts |= GhostFrame::SWINGING;
            }
            if tick % 97 == 0 {
                sample.acts |= GhostFrame::HURT;
            }
            sample.gear = u8::from(tick % 600 >= 300);
            samples.push(sample);
        }
        let sword = Held {
            item: ItemId::IronSword,
            enchanted: true,
        };
        let mut armoured = GhostGear::default();
        armoured.worn.0[1] = Some(ItemId::IronChestplate);
        armoured.wings = Some(WingKind::Storm);
        armoured.off_hand = Some(Held {
            item: ItemId::Shield,
            enchanted: false,
        });
        Ghost {
            name: "Alice".to_string(),
            skin: PlayerSkin::BuiltIn("Miner".to_string()),
            gears: vec![
                GhostGear {
                    held: Some(sword),
                    ..armoured
                },
                armoured,
            ],
            samples,
            ticks: None,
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
            gears: vec![],
            samples: vec![],
            ticks: None,
        };
        assert_eq!(decode(&encode(&empty)).unwrap(), empty);
    }

    #[test]
    fn a_run_of_three_minutes_takes_a_few_tens_of_kilobytes() {
        let bytes = encode(&run(3 * 60 * 20)).len();
        assert!(bytes < 32 * 1024, "{bytes} bytes");
        // the longest, sprinting all along, fits the hub's bound with room to spare
        let bytes = encode(&run(MAX_GHOST_TICKS)).len();
        assert!(bytes < MAX_GHOST_BYTES * 3 / 4, "{bytes} bytes");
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
        // what it holds and wears comes with its first frame
        assert_eq!(frame(0).gear, Some(run(10).gears[0]));
        assert_eq!(
            frame(0),
            GhostFrame {
                gear: frame(0).gear,
                ..first
            },
            "held at its first sample before its start"
        );
        assert_eq!(
            frame(2),
            GhostFrame {
                acts: first.acts & !ONCE,
                ..first
            }
        );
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
            gears: vec![],
            samples: vec![],
            ticks: None,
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
        assert_eq!(frames[0].gear, Some(run(10).gears[0]));
        assert_eq!(frames[0].position, samples[0].frame(playback).position);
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

    /// The bytes of `ghost` as the first version wrote them: no gears, no acts.
    fn encode_v1(ghost: &Ghost) -> Vec<u8> {
        let mut out = b"GH\x01".to_vec();
        put_text(&mut out, &ghost.name);
        put_text(&mut out, "");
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

    #[test]
    fn a_ghost_of_the_second_version_still_reads_with_no_wings() {
        let ghost = run(50);
        let old = decode(&encode_as(&ghost, 2)).unwrap();
        assert_eq!(old.samples, ghost.samples);
        let wingless: Vec<_> = ghost
            .gears
            .iter()
            .map(|gear| GhostGear {
                wings: None,
                ..*gear
            })
            .collect();
        assert_eq!(old.gears, wingless);
    }

    #[test]
    fn a_ghost_of_the_first_version_still_reads_with_no_acts_and_no_gear() {
        let ghost = run(50);
        let old = decode(&encode_v1(&ghost)).unwrap();
        assert!(old.gears.is_empty());
        assert_eq!(old.samples.len(), 50);
        for (read, kept) in old.samples.iter().zip(&ghost.samples) {
            assert_eq!(
                (read.at, read.yaw, read.pose),
                (kept.at, kept.yaw, kept.pose)
            );
            assert_eq!((read.acts, read.gear), (0, 0));
        }
        assert_eq!(old.gear(&old.samples[0]), None);
        // and it reads the same once written again
        assert_eq!(decode(&encode(&old)).unwrap(), old);
    }

    #[test]
    fn a_recording_keeps_the_blows_the_uses_the_hurts_and_what_is_held() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        let mut alice = player(1, "Alice", Vec3::new(0.5, 65.9, 0.5));
        alice.health = 20;
        let sword = shared::world::ItemStack {
            item_id: ItemId::IronSword,
            item_type: ItemId::IronSword.get_default_type(),
            nb: 1,
        };
        alice.inventory.inner.insert(0, sword);
        players.insert(1, alice);
        ghosts.record_last(&players[&1], 100);
        let mut step = |change: &dyn Fn(&mut Player)| {
            change(players.get_mut(&1).unwrap());
            ghosts.tick(&players);
        };
        // its health and its uses as they are when it starts count for nothing
        step(&|_| {});
        step(&|p| p.is_swinging = true);
        step(&|p| {
            p.is_swinging = false;
            p.health = 14;
        });
        step(&|p| p.hand_uses.count(shared::players::hands::Hand::Off));
        step(&|p| {
            p.hotbar_slot = 1;
            p.is_sprinting = true;
            p.bow_draw_ms = 300;
        });
        step(&|p| p.hotbar_slot = 0);
        let id = ghosts.record_stop(1, None).unwrap();
        let ghost = ghosts.get(id).unwrap().0;
        let acts: Vec<u8> = ghost.samples.iter().map(|s| s.acts).collect();
        assert_eq!(
            acts,
            [
                0,
                GhostFrame::SWINGING,
                GhostFrame::HURT,
                GhostFrame::USED_OFF,
                GhostFrame::SPRINTING | GhostFrame::DRAWING,
                GhostFrame::SPRINTING | GhostFrame::DRAWING,
            ]
        );
        // the sword, then nothing in hand, then the sword again: two gears
        let gears: Vec<u8> = ghost.samples.iter().map(|s| s.gear).collect();
        assert_eq!(gears, [0, 0, 0, 0, 1, 0]);
        assert_eq!(ghost.gears.len(), 2);
        assert_eq!(
            ghost.gears[0].held.map(|held| held.item),
            Some(ItemId::IronSword)
        );
        assert_eq!(ghost.gears[1].held, None);
        assert_eq!(decode(&encode(ghost)).unwrap().samples, ghost.samples);
    }

    #[test]
    fn a_player_teleported_away_ends_its_ghost_where_it_was() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Alice", Vec3::new(0.5, 40.0, 0.5)));
        ghosts.record_last(&players[&1], 60);
        for _ in 0..3 {
            players.get_mut(&1).unwrap().position.y -= 1.0;
            ghosts.tick(&players);
        }
        // knocked out: sent to the gallery in the tick the round ends
        players.get_mut(&1).unwrap().position = Vec3::new(30.5, 70.0, 0.5);
        let id = ghosts.record_stop(1, Some(&players[&1])).unwrap();
        let ghost = ghosts.get(id).unwrap().0;
        assert_eq!(ghost.samples.len(), 3);
        assert_eq!(ghost.samples[2].position().y, 37.0);
    }

    #[test]
    fn a_replay_shows_its_acts_once_and_its_gear_as_it_changes() {
        let mut ghosts = Ghosts::default();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Bea", Vec3::ZERO));
        let mut ghost = run(4);
        for sample in &mut ghost.samples {
            sample.acts = 0;
            sample.gear = 0;
        }
        ghost.samples[1].acts = GhostFrame::USED_MAIN | GhostFrame::SWINGING;
        ghost.samples[2].gear = 1;
        let id = ghosts.hold(ghost);
        let mut chunks = ChunkMap::default();
        let playback = ghosts
            .play_replay(&[1], id, 0, 0x5FE1FF, 0.5, &mut chunks)
            .unwrap();
        let mut frames = Vec::new();
        let mut start = None;
        for _ in 0..8 {
            for (_, message) in ghosts.tick_world(&players, Some(&mut chunks)) {
                match message {
                    ServerToClientMessage::GhostFrames(sent) => frames.push(sent[0]),
                    ServerToClientMessage::GhostStart(view) => start = Some(view),
                    _ => {}
                }
            }
        }
        let start = start.unwrap();
        assert_eq!((start.id, start.style), (playback, GhostStyle::Replay));
        let acts: Vec<u8> = frames.iter().map(|f| f.acts).collect();
        // at half speed the sample of the use shows twice, its use once, its swing twice
        let (swing, use_) = (GhostFrame::SWINGING, GhostFrame::USED_MAIN);
        assert_eq!(acts, [0, 0, swing | use_, swing, 0, 0, 0, 0]);
        let gears: Vec<bool> = frames.iter().map(|f| f.gear.is_some()).collect();
        // the first, then the other one of its third sample, then the first again
        assert_eq!(gears, [true, false, false, false, true, false, true, false]);
        assert_eq!(frames[4].gear, Some(run(4).gears[1]));
        assert_eq!(frames[6].gear, Some(run(4).gears[0]));
    }

    /// A map of one chunk of stone at y 64, whose blocks over x and z 0 to 15 form a floor.
    fn floor() -> ChunkMap {
        let mut chunks = ChunkMap::default();
        for y in [0, 1, 2, 3, 4] {
            chunks.insert_chunk(IVec3::new(0, y, 0), shared::world::Chunk::new());
        }
        for x in 0..16 {
            for z in 0..16 {
                chunks.set_block(IVec3::new(x, 64, z), stone());
            }
        }
        chunks.take_changed_blocks();
        chunks
    }

    fn stone() -> BlockData {
        BlockData::new(
            shared::world::BlockId::Stone,
            shared::world::BlockDirection::Front,
        )
    }

    #[test]
    fn a_replay_draws_the_world_as_it_was_then_as_it_changed_then_as_it_is() {
        let mut ghosts = Ghosts::default();
        let mut chunks = floor();
        let mut players = HashMap::new();
        players.insert(1, player(1, "Alice", Vec3::new(4.5, 65.9, 4.5)));
        players.insert(2, player(2, "Bea", Vec3::new(8.5, 65.9, 8.5)));
        ghosts.record_last(&players[&1], 10);
        let crumbled = IVec3::new(5, 64, 4);
        let far = IVec3::new(4, 64, 4) + IVec3::X * 200;
        for tick in 0..6 {
            if tick == 3 {
                // the snow under the player crumbles
                chunks.remove_block(crumbled);
                chunks.set_block(far, stone());
            }
            ghosts.tick_world(&players, Some(&mut chunks));
        }
        // the round ends: its moment kept, the floor cleared in the same tick, then the replay
        let id = ghosts.record_stop(1, Some(&players[&1])).unwrap();
        let cleared = IVec3::new(10, 64, 10);
        chunks.remove_block(cleared);
        chunks.remove_block(IVec3::new(4, 64, 4));
        let playback = ghosts
            .play_replay(&[2], id, 0, 0xFF6A1A, 1.0, &mut chunks)
            .unwrap();
        let mut seen: Vec<Vec<BlockUpdate>> = Vec::new();
        let mut ended = false;
        for _ in 0..7 + LINGER_TICKS as usize + 1 {
            let mut updates = Vec::new();
            for (viewer, message) in ghosts.tick_world(&players, Some(&mut chunks)) {
                assert_eq!(viewer, 2);
                match message {
                    ServerToClientMessage::BlockUpdates(sent) => updates = sent.updates,
                    ServerToClientMessage::GhostStop(stopped) => ended = stopped == playback,
                    _ => {}
                }
            }
            seen.push(updates);
        }
        assert!(ended);
        let at = |updates: &[BlockUpdate], position: IVec3| {
            updates
                .iter()
                .find(|update| update.position == position)
                .map(|update| update.block)
        };
        // first the floor whole, the far block left out
        assert_eq!(at(&seen[0], crumbled), Some(Some(stone())));
        assert_eq!(at(&seen[0], cleared), Some(Some(stone())));
        assert_eq!(at(&seen[0], far), None);
        // the snow crumbles at the sample of its tick, the clearing after its end is never shown
        let crumbles = seen.iter().position(|u| at(u, crumbled) == Some(None));
        assert_eq!(crumbles, Some(3));
        assert!(seen[1..seen.len() - 1]
            .iter()
            .all(|u| at(u, cleared).is_none()));
        // once over, the world as it is
        let last = seen.last().unwrap();
        assert_eq!(at(last, cleared), Some(None));
        assert_eq!(at(last, crumbled), Some(None));
        // a ghost played as a ghost draws no world
        let plain = ghosts.play(&[2], id, 0, 0).unwrap();
        let messages = ghosts.tick_world(&players, Some(&mut chunks));
        assert!(messages
            .iter()
            .all(|(_, m)| !matches!(m, ServerToClientMessage::BlockUpdates(_))));
        ghosts.stop(plain);
    }
}
