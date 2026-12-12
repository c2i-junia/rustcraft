//! The imports of the mods (`crates/modapi/wit/modapi.wit`), on the data of their store.

use bevy::platform::collections::{HashMap, HashSet};
use std::collections::VecDeque;

use bevy::math::IVec3;
use bevy::prelude::*;
use shared::content::content;
use shared::world::enchantments::Enchantment;
use shared::world::rails::RailShape;
use shared::world::trade::OwnOffer;
use shared::world::zipline::{self, LinkRefusal};
use shared::world::{
    global_block_to_chunk_pos, to_local_pos, BlockData, BlockDirection, BlockId, Chunk, ChunkMap,
    DroppedItem, FaceDirectionExt, ItemId, ItemOrigin, ItemStack, ItemType, MobId, PortalColor,
    ServerMob, SEA_LEVEL,
};
use shared::{CHUNK_SIZE, HOTBAR_SLOTS, MAX_INVENTORY_SLOTS};

use super::capabilities::{BOTS, GHOSTS, NETWORK};
use super::network::{NetworkHandle, NetworkInstance};
use super::runtime::rustcraft::modapi::types::{BlockPos, PlayerId, Region, Vec3 as WitVec3};
use super::runtime::rustcraft::modapi::{
    bots, client, content as wit_content, ghosts, log, mobs, network, players, registry, rules,
    terrain, types, world,
};
use super::runtime::{HostState, Outgoing, SharedImports};
use super::{HallPlinth, HallSlot};
use crate::world::data::ServerWorldMap;
use rustcraft_protocol::api::{is_course_id, is_game_id, GameResult, NetworkPhase, RESULT_STATS};
use shared::messages::{
    BossBarColour, CameraShotView, CameraSubjectView, HudEntryView, IntroRuleView, LangText,
    ModBossBarView, ReplayView, ResultRowView, RoundHudView, RoundIntroView, RoundResultsView,
    RoundSeriesView, RoundVerdict, SeriesSideView, ShopOfferView, ShopTabView, ShopView,
    WaitingOptionView, WaitingRoomPlayer, WaitingRoomView, WatchedPlayerView,
};
use shared::players::accessories::{
    accessory_slots, passive_slots, AccessorySlot, ACTIVE_SLOT, BACK_SLOT, PASSIVE_SLOT_START,
};
use shared::players::air_moves::gusts_left;
use shared::players::constants::MAX_PITCH_DEGREES;
use shared::players::effects::EffectKind;
use shared::players::game_mode::{DamageSource, GameMode, MAX_HEALTH};
use shared::players::hunger::MAX_FOOD;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::skin::PlayerSkin;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::WorldRules;

/// The number of air in the contract.
pub(super) const AIR: u16 = 0xFFFF;
/// The most tabs of a shop (`set-shop`), the most offers of a tab, and the longest command.
pub const SHOP_TABS: usize = 8;
pub const SHOP_OFFERS: usize = 27;
pub const SHOP_COMMAND_BYTES: usize = 32;
/// The largest radius `find-nearest` searches, in blocks; a larger one is clamped.
pub const FIND_NEAREST_RADIUS: u32 = 24;
/// The most cells `find-in-box` reads, and the most it returns; past them it stops.
pub const FIND_IN_BOX_CELLS: u64 = 262_144;
pub const FIND_IN_BOX_RESULTS: u32 = 1024;
/// The most cells `flood-remove` removes; a larger limit is clamped.
pub const FLOOD_REMOVE_CELLS: u32 = 4096;
/// How far from where it plays a sound of `play-sound` is sent, in blocks.
pub const SOUND_RADIUS: f32 = 48.0;
/// The most stacks `drop-item` and what `give-item` has no room for drop at once: a backpack,
/// as `/give`.
const DROPPED_STACKS: u32 = MAX_INVENTORY_SLOTS;
/// How far from the origin a position a mod gives may be, on each axis, in blocks. A cell past
/// it is not loaded, a box is cut to it, and a point past it is refused, so that no sum of the
/// host's overflows.
pub const WORLD_EXTENT: i32 = 30_000_000;

/// The most cells one call of `fill` or `copy` writes: past them, it writes none.
pub const FILL_CELLS: u64 = 32_768;
/// The cells of the saved maps a pack may place and reset in one tick (`maps.place`,
/// `maps.reset`): each call spends the cells of its map's box.
pub const MAP_CELLS_PER_TICK: u32 = 1 << 21;
/// The fastest a launch leaves a player, in blocks per second (`Player::launch`).
pub use shared::players::LAUNCH_SPEED;
/// The longest an effect of `add-effect` and a recharge of `set-cooldown` last, in ticks: an
/// hour.
pub const EFFECT_TICKS: u32 = 72_000;
/// The screens of the official network a mod opens for a player (`network.open-screen`): the
/// profile, the Workshop, and the profile on its Carnet des rivalités.
pub const SCREENS: [&str; 3] = ["profile", "workshop", "rivals"];
/// The most plinths of the Hall of Records (`network.set-hall`).
pub const HALL_PLINTHS: usize = 16;
/// The most boxes of `set-build-zones`; those past them are dropped. A game that keeps a few
/// cells free in its build zone needs many boxes: Bed Wars' takes 101 (`common::allowed_zones`).
pub const BUILD_ZONES: usize = 128;
/// A text of the language files: its key, its parameters at most and the bytes of each.
pub const LANG_KEY_BYTES: usize = 128;
pub const LANG_ARGS: usize = 8;
pub const LANG_ARG_BYTES: usize = 128;
/// The bytes of a line of the side panel or of the action bar, colour tags included, before it
/// is cut to the characters it reads.
pub const MARKUP_BYTES: usize = 512;

/// What a pack may push out of its sandbox in one tick. Past a quota, the rest of the tick's is
/// dropped, and the operators are warned, once a minute at most (`Pack::end_tick`). The
/// messages are those to the players: `tell`, `show-title`, `play-sound`, `set-sidebar`,
/// `action-bar`, `set-waiting-room`, `set-round-intro`, `set-round-hud`, `set-round-results`,
/// and those of the second batch (`play-sound-for`, the texts of the language files,
/// `teleport-facing`, `select-slot`, `set-build-zones`, `set-cooldown`, `set-boss-bar`,
/// `set-spectating` and `set-camera-shot`). The
/// cells are those `fill` and `copy` write.
pub const MESSAGES_PER_TICK: u32 = 128;
pub const CELLS_PER_TICK: u32 = 131_072;
pub const SPAWNS_PER_TICK: u32 = 64;
/// The stacks `drop-item` drops, and those `give-item` has no room for.
pub const DROPPED_STACKS_PER_TICK: u32 = 64;
/// The lines `log` writes to the server's log; a worldgen mod has as many per chunk.
pub const LOG_LINES_PER_TICK: u32 = 100;
/// The longest texts a mod sends, in bytes; a longer one is cut. `TEXT_BYTES` is a line of
/// `tell` or the answer of a command, `TITLE_BYTES` a title or the line under it.
pub const TEXT_BYTES: usize = 512;
/// The longest name of a team (`players.set-team`), in bytes; a longer one is cut.
pub const TEAM_BYTES: usize = 64;
pub const TITLE_BYTES: usize = 256;
pub const SOUND_NAME_BYTES: usize = 64;
/// The side panel of `set-sidebar`: its lines at most, and the characters of a line or of its
/// title (a line of the language files is cut by each client once translated). The line of
/// `action-bar`, in characters.
pub const SIDEBAR_LINES: usize = 15;
pub const SIDEBAR_CHARS: usize = 40;
pub const ACTION_BAR_CHARS: usize = 80;
/// The players of a waiting room (`set-waiting-room`) at most; its title and their names are cut
/// to `SIDEBAR_CHARS`.
pub const WAITING_ROOM_PLAYERS: usize = 32;
/// The options of the rules of a waiting room (`set-waiting-room-options`) at most; their ids,
/// labels and values are cut to `SIDEBAR_CHARS`.
pub const WAITING_OPTIONS: usize = 8;
/// The intro card of a round (`set-round-intro`): its title and goal, a rule, in characters, and
/// its rules at most.
pub const INTRO_CHARS: usize = 80;
pub const INTRO_RULE_CHARS: usize = 40;
pub const INTRO_RULES: usize = 5;
/// The bar at the top of a round (`set-round-hud`): its clock and a value, in characters, its
/// scores at most; a label, a name or a key of the lang files, is cut to `SIDEBAR_CHARS`, its
/// objective to `INTRO_CHARS`.
pub const HUD_CHARS: usize = 16;
pub const HUD_ENTRIES: usize = 6;
/// The sides of a series of rounds (`set-round-series`) at most; their labels are cut to
/// `SIDEBAR_CHARS`.
pub const SERIES_SIDES: usize = 6;
/// The results of a round (`set-round-results`): a score, in characters, and its rows at most;
/// the title, the names and the stats (keys of the lang files) are cut to `SIDEBAR_CHARS`.
pub const RESULT_CHARS: usize = 24;
pub const RESULT_ROWS: usize = 8;
/// The players a player who watches may follow (`set-spectating`), at most; their names are cut
/// to `SIDEBAR_CHARS`.
pub const WATCHED_PLAYERS: usize = 16;
/// The keys of the path of a shot of the camera, and the players or the ghosts it turns about,
/// at most.
pub const SHOT_KEYS: usize = 64;
/// How long a shot of the camera lasts, in seconds, at least and at most.
pub const SHOT_SECONDS: (f32, f32) = (0.5, 30.0);
pub const LOG_LINE_BYTES: usize = 1024;

/// A quota of what a pack may push out of its sandbox in one tick.
#[derive(Clone, Copy)]
pub(crate) enum Quota {
    Messages,
    Spawns,
    DroppedStacks,
    LogLines,
    Cells,
    MapCells,
}

impl Quota {
    const ALL: [Self; 6] = [
        Self::Messages,
        Self::Spawns,
        Self::DroppedStacks,
        Self::LogLines,
        Self::Cells,
        Self::MapCells,
    ];

    fn limit(self) -> u32 {
        match self {
            Self::Messages => MESSAGES_PER_TICK,
            Self::Spawns => SPAWNS_PER_TICK,
            Self::DroppedStacks => DROPPED_STACKS_PER_TICK,
            Self::LogLines => LOG_LINES_PER_TICK,
            Self::Cells => CELLS_PER_TICK,
            Self::MapCells => MAP_CELLS_PER_TICK,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Messages => "messages",
            Self::Spawns => "spawns",
            Self::DroppedStacks => "dropped stacks",
            Self::LogLines => "log lines",
            Self::Cells => "cells",
            Self::MapCells => "cells of saved maps",
        }
    }
}

/// What a pack pushed out of its sandbox in the tick, against its quotas.
#[derive(Default)]
pub(crate) struct Spent([u32; 6]);

impl Spent {
    /// Spends one of `quota`: whether there was one left.
    pub(crate) fn spend(&mut self, quota: Quota) -> bool {
        self.spend_many(quota, 1)
    }

    /// Spends `count` of `quota` at once: whether there were as many left. Spent all the same,
    /// so that going past it is told.
    pub(crate) fn spend_many(&mut self, quota: Quota, count: u32) -> bool {
        let spent = &mut self.0[quota as usize];
        *spent = spent.saturating_add(count);
        *spent <= quota.limit()
    }

    /// The quotas it went past, as `128 messages`, joined; `None` when none.
    pub(crate) fn over(&self) -> Option<String> {
        let over: Vec<String> = Quota::ALL
            .into_iter()
            .filter(|&quota| self.0[quota as usize] > quota.limit())
            .map(|quota| format!("{} {}", quota.limit(), quota.name()))
            .collect();
        (!over.is_empty()).then(|| over.join(", "))
    }
}

/// `text` cut to `max` characters at most.
pub(crate) fn cut_chars(mut text: String, max: usize) -> String {
    if let Some((end, _)) = text.char_indices().nth(max) {
        text.truncate(end);
    }
    text
}

/// `text` cut to `max` bytes at most, on a character's boundary.
pub(crate) fn cut(mut text: String, max: usize) -> String {
    text.truncate(text.floor_char_boundary(max));
    text
}

pub(super) fn ivec(pos: BlockPos) -> IVec3 {
    IVec3::new(pos.x, pos.y, pos.z)
}

/// The cell `pos` a mod gave, if it is within `WORLD_EXTENT`.
pub(super) fn in_world(pos: BlockPos) -> Option<IVec3> {
    let extent = -WORLD_EXTENT..=WORLD_EXTENT;
    [pos.x, pos.y, pos.z]
        .iter()
        .all(|axis| extent.contains(axis))
        .then(|| ivec(pos))
}

/// The cell `pos` a mod gave, brought within `WORLD_EXTENT`: a corner of a box.
fn clamped(pos: BlockPos) -> IVec3 {
    ivec(pos).clamp(IVec3::splat(-WORLD_EXTENT), IVec3::splat(WORLD_EXTENT))
}

/// The point `at` a mod gave, if it is finite and within `WORLD_EXTENT`.
pub(super) fn point(at: WitVec3) -> Option<Vec3> {
    let at = vec3(at);
    (at.is_finite() && at.abs().max_element() <= WORLD_EXTENT as f32).then_some(at)
}

/// The shop a mod gave, within `SHOP_TABS` tabs of `SHOP_OFFERS` offers, its texts within the
/// bounds of the texts of the language files; none for a command that is not one
/// (`is_shop_command`). An offer of a number that is no item is left out, and a tab's icon of no
/// item is none.
fn shop_view(shop: client::Shop) -> Option<ShopView> {
    if !is_shop_command(&shop.command) {
        return None;
    }
    let tabs = shop
        .tabs
        .into_iter()
        .take(SHOP_TABS)
        .map(|tab| ShopTabView {
            name: lang_text(tab.name),
            icon: item_of(tab.icon),
            offers: tab
                .offers
                .into_iter()
                .take(SHOP_OFFERS)
                .filter_map(|offer| {
                    Some(ShopOfferView {
                        id: offer.id,
                        goods: item_of(offer.goods)?,
                        goods_count: offer.goods_count,
                        name: lang_text(offer.name),
                        cost: item_of(offer.cost)?,
                        cost_count: offer.cost_count,
                        note: lang_text(offer.note),
                        enabled: offer.enabled,
                        enchanted: offer.enchanted,
                    })
                })
                .collect(),
        })
        .collect();
    Some(ShopView {
        title: lang_text(shop.title),
        command: shop.command,
        tabs,
        open: shop.open,
    })
}

/// Whether `command` may be the command of a shop: 1 to `SHOP_COMMAND_BYTES` of `a-z`, `0-9`,
/// `_` and `-`, so that the line a click sends is always `/<command> <id>`.
pub fn is_shop_command(command: &str) -> bool {
    (1..=SHOP_COMMAND_BYTES).contains(&command.len())
        && command
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// The shot of the camera a mod gave, its keys cut to `SHOT_KEYS` and its length brought into
/// `SHOT_SECONDS`; none when a point is out of the world or not finite, or a length or a
/// distance is not finite.
fn camera_shot(shot: client::CameraShot) -> Option<CameraShotView> {
    let subject = match shot.subject {
        client::CameraSubject::Orbit(orbit) => CameraSubjectView::Orbit {
            centre: point(orbit.centre)?,
            radius: Some(orbit.radius)
                .filter(|r| r.is_finite())?
                .clamp(1.0, 256.0),
            height: Some(orbit.height)
                .filter(|h| h.is_finite())?
                .clamp(-256.0, 256.0),
        },
        client::CameraSubject::Path(keys) => CameraSubjectView::Path(
            keys.into_iter()
                .take(SHOT_KEYS)
                .map(|key| Some((point(key.at)?, point(key.look_at)?)))
                .collect::<Option<_>>()?,
        ),
        client::CameraSubject::Players(players) => {
            CameraSubjectView::Players(players.into_iter().take(SHOT_KEYS).collect())
        }
        client::CameraSubject::Ghosts(playbacks) => {
            CameraSubjectView::Ghosts(playbacks.into_iter().take(SHOT_KEYS).collect())
        }
    };
    let seconds = Some(shot.seconds).filter(|s| s.is_finite())?;
    Some(CameraShotView {
        subject,
        seconds: seconds.clamp(SHOT_SECONDS.0, SHOT_SECONDS.1),
        caption: lang_text(shot.caption),
    })
}

/// `value`, or `or` when it is not finite.
pub(super) fn finite_or(value: f32, or: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        or
    }
}

pub(super) fn block_pos(pos: IVec3) -> BlockPos {
    BlockPos {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    }
}

/// The point `at` as the contract carries it.
pub(super) fn wit_vec3(at: Vec3) -> WitVec3 {
    WitVec3 {
        x: at.x,
        y: at.y,
        z: at.z,
    }
}

fn vec3(at: WitVec3) -> Vec3 {
    Vec3::new(at.x, at.y, at.z)
}

/// A set of numbers of blocks, one bit each, which a bulk query reads at every cell: made once
/// per call, so that its cost is the list's once, and not once per cell.
struct Blocks(Box<[u64; 1024]>);

impl Blocks {
    fn of(numbers: &[u16]) -> Self {
        let mut bits = Box::new([0u64; 1024]);
        for &number in numbers {
            bits[usize::from(number) / 64] |= 1 << (number % 64);
        }
        Self(bits)
    }

    fn has(&self, number: u16) -> bool {
        self.0[usize::from(number) / 64] & (1 << (number % 64)) != 0
    }
}

/// The number of the block at `pos` in the contract, air for an empty cell; `None` where the
/// world is not loaded.
fn cell(chunks: &ChunkMap, pos: IVec3) -> Option<u16> {
    if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&pos)) {
        return None;
    }
    Some(number_of(chunks.get_block(pos)))
}

/// The number of the block of a cell in the contract, air for an empty one.
fn number_of(cell: Option<&BlockData>) -> u16 {
    cell.map_or(AIR, |block| block.id.index() as u16)
}

/// The chunks a search reads (`find-in-box`, `find-nearest`), each looked up once, but those
/// not loaded and those that may hold none of `blocks` (`Chunk::may_hold`): a search reads its
/// cells along z, a chunk at a time (`run_end`), not looking up its chunk for each of the
/// hundreds of thousands of cells it may read, nor reading those of a chunk without the blocks
/// it seeks.
struct Searched<'a> {
    chunks: &'a ChunkMap,
    blocks: &'a Blocks,
    seen: HashMap<IVec3, Option<&'a Chunk>>,
}

impl<'a> Searched<'a> {
    fn new(chunks: &'a ChunkMap, blocks: &'a Blocks) -> Self {
        Self {
            chunks,
            blocks,
            seen: HashMap::new(),
        }
    }

    /// The chunk of the cell `pos`, if it is loaded and may hold one of the blocks sought.
    fn chunk_of(&mut self, pos: IVec3) -> Option<&'a Chunk> {
        let (chunks, blocks) = (self.chunks, self.blocks);
        let chunk_pos = global_block_to_chunk_pos(&pos);
        *self.seen.entry(chunk_pos).or_insert_with(|| {
            chunks
                .chunk(chunk_pos)
                .filter(|chunk| chunk.may_hold(|cell| blocks.has(number_of(cell))))
        })
    }
}

/// The last `z` of a run of cells along z from `z` to `last` within the chunk of `z`.
fn run_end(z: i32, last: i32) -> i32 {
    last.min(z.div_euclid(CHUNK_SIZE) * CHUNK_SIZE + CHUNK_SIZE - 1)
}

/// The item of the number `item`, if the content has it.
fn item_of(item: u16) -> Option<ItemId> {
    (usize::from(item) < content().items.len()).then(|| ItemId::from_index(item))
}

/// `count` of `item`, in stacks, a backpack of them at most.
fn stacks(item: ItemId, count: u32) -> impl Iterator<Item = ItemStack> {
    let max_stack = item.get_max_stack().max(1);
    let mut left = count.min(max_stack * DROPPED_STACKS);
    std::iter::from_fn(move || {
        if left == 0 {
            return None;
        }
        let nb = left.min(max_stack);
        left -= nb;
        Some(ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb,
        })
    })
}

/// The imports both worlds have, `gameplay` and `worldgen`, on the data of the store `$state`,
/// which reaches them through `SharedImports`.
macro_rules! shared_imports {
    ($state:ty) => {
        impl types::Host for $state {}

        impl log::Host for $state {
            fn log(&mut self, level: log::Level, message: String) {
                let message = cut(message, LOG_LINE_BYTES);
                if self.spent().spend(Quota::LogLines) {
                    let pack = self.pack();
                    match level {
                        log::Level::Info => info!("Mod {pack}: {message}"),
                        log::Level::Warn => warn!("Mod {pack}: {message}"),
                        log::Level::Error => error!("Mod {pack}: {message}"),
                    }
                }
                // past the quota too: the panic a trap tells
                self.keep_line(level, message);
            }
        }

        impl wit_content::Host for $state {
            fn block(&mut self, name: String) -> Option<u16> {
                content().block_named(&name).map(|id| id.index() as u16)
            }

            fn item(&mut self, name: String) -> Option<u16> {
                content().item_named(&name).map(|id| id.index() as u16)
            }

            fn mob(&mut self, name: String) -> Option<u16> {
                content().mob_named(&name).map(|kind| kind.index() as u16)
            }

            fn item_of(&mut self, block: u16) -> Option<u16> {
                if usize::from(block) >= content().blocks.len() {
                    return None;
                }
                let placed = ItemType::Block(BlockId::from_index(block));
                (0..content().items.len() as u16)
                    .find(|&item| ItemId::from_index(item).get_default_type() == placed)
            }

            fn item_light(&mut self, item: u16) -> u8 {
                match item_of(item).map(|item| item.get_default_type()) {
                    Some(ItemType::Block(block)) => block.light_emission(),
                    _ => 0,
                }
            }
        }

        impl terrain::Host for $state {
            fn seed(&mut self) -> u64 {
                u64::from(self.terrain().seed)
            }

            fn surface_height(&mut self, x: i32, z: i32) -> i32 {
                let (x, z) = (
                    x.clamp(-WORLD_EXTENT, WORLD_EXTENT),
                    z.clamp(-WORLD_EXTENT, WORLD_EXTENT),
                );
                self.terrain().noises().column_shape(x, z).height
            }

            fn sea_level(&mut self) -> i32 {
                SEA_LEVEL
            }

            fn bottom(&mut self) -> i32 {
                self.terrain().bottom()
            }

            fn reserved(&mut self) -> Vec<Region> {
                let boxes = self.terrain().reserved();
                boxes
                    .iter()
                    .map(|&(min, max)| Region {
                        min: block_pos(min),
                        max: block_pos(max),
                    })
                    .collect()
            }
        }
    };
}

shared_imports!(HostState);
shared_imports!(super::worldgen::WorldgenState);

impl HostState {
    /// Fails outside `init`, the only time the registry is open.
    fn registry_open(&self) -> wasmtime::Result<()> {
        if !self.registering {
            wasmtime::bail!("the registry is open during init only");
        }
        Ok(())
    }
}

impl registry::Host for HostState {
    fn command(&mut self, name: String, usage: String) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.commands.push((name, usage));
        Ok(())
    }

    fn command_for_all(&mut self, name: String, usage: String) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.open_commands.push(name.clone());
        self.registered.commands.push((name, usage));
        Ok(())
    }

    fn on_players(&mut self) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.players = true;
        Ok(())
    }

    fn on_blocks(&mut self) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.blocks = true;
        Ok(())
    }

    fn on_chat(&mut self) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.chat = true;
        Ok(())
    }

    fn on_network(&mut self) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.network = true;
        Ok(())
    }

    fn on_use(&mut self, block: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.uses.push(block);
        Ok(())
    }

    fn on_random_tick(&mut self, block: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.random_ticks.push(block);
        Ok(())
    }

    fn locate_place(&mut self, name: String) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.places.push(name);
        Ok(())
    }

    fn every(&mut self, ticks: u32) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.every = Some(ticks);
        Ok(())
    }

    fn think(&mut self, kind: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.thinks.push(kind);
        Ok(())
    }

    fn on_use_item(&mut self, item: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.used_items.push(item);
        Ok(())
    }

    fn on_use_mob(&mut self, kind: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.used_mobs.push(kind);
        Ok(())
    }
}

impl world::Host for HostState {
    fn now(&mut self) -> u64 {
        self.now
    }

    fn is_loaded(&mut self, pos: BlockPos) -> bool {
        in_world(pos).is_some_and(|pos| {
            self.world
                .chunks
                .is_chunk_loaded(global_block_to_chunk_pos(&pos))
        })
    }

    fn get_block(&mut self, pos: BlockPos) -> u16 {
        in_world(pos)
            .and_then(|pos| self.world.chunks.get_block(pos))
            .map_or(AIR, |block| block.id.index() as u16)
    }

    fn set_block(&mut self, pos: BlockPos, block: u16) -> bool {
        let Some(pos) = in_world(pos) else {
            return false;
        };
        let chunks = &mut self.world.chunks;
        if chunks.chunk(global_block_to_chunk_pos(&pos)).is_none() {
            return false;
        }
        if block == AIR {
            chunks.remove_block(pos);
        } else if usize::from(block) < content().blocks.len() {
            chunks.set_block(
                pos,
                BlockData::new(BlockId::from_index(block), BlockDirection::Front),
            );
        } else {
            return false;
        }
        true
    }

    fn find_nearest(&mut self, from: WitVec3, radius: u32, blocks: Vec<u16>) -> Option<BlockPos> {
        let from = point(from)?;
        let blocks = Blocks::of(&blocks);
        let radius = radius.min(FIND_NEAREST_RADIUS) as i32;
        let centre = from.floor().as_ivec3();
        let mut nearest: Option<(f32, IVec3)> = None;
        let mut searched = Searched::new(&self.world.chunks, &blocks);
        for x in -radius..=radius {
            for y in -radius..=radius {
                let mut z = -radius;
                while z <= radius {
                    let start = centre + IVec3::new(x, y, z);
                    let end = run_end(start.z, centre.z + radius) - centre.z;
                    if let Some(chunk) = searched.chunk_of(start) {
                        for z in z..=end {
                            let pos = centre + IVec3::new(x, y, z);
                            let distance = (pos.as_vec3() + Vec3::splat(0.5)).distance(from);
                            if distance > radius as f32
                                || nearest.is_some_and(|(best, _)| best <= distance)
                            {
                                continue;
                            }
                            if blocks.has(number_of(chunk.get(to_local_pos(&pos)))) {
                                nearest = Some((distance, pos));
                            }
                        }
                    }
                    z = end + 1;
                }
            }
        }
        nearest.map(|(_, pos)| block_pos(pos))
    }

    fn find_in_box(&mut self, area: Region, blocks: Vec<u16>, limit: u32) -> Vec<BlockPos> {
        let (a, b) = (clamped(area.min), clamped(area.max));
        let (min, max) = (a.min(b), a.max(b));
        let blocks = Blocks::of(&blocks);
        let limit = limit.min(FIND_IN_BOX_RESULTS) as usize;
        let mut found = Vec::new();
        let mut read = 0;
        let mut searched = Searched::new(&self.world.chunks, &blocks);
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                let mut z = min.z;
                while z <= max.z {
                    if found.len() >= limit || read >= FIND_IN_BOX_CELLS {
                        return found;
                    }
                    // The cells of a chunk, of those that may still be read
                    let end = run_end(z, max.z).min(z + (FIND_IN_BOX_CELLS - read - 1) as i32);
                    if let Some(chunk) = searched.chunk_of(IVec3::new(x, y, z)) {
                        for z in z..=end {
                            if found.len() >= limit {
                                return found;
                            }
                            let pos = IVec3::new(x, y, z);
                            if blocks.has(number_of(chunk.get(to_local_pos(&pos)))) {
                                found.push(block_pos(pos));
                            }
                        }
                    }
                    read += (end - z + 1) as u64;
                    z = end + 1;
                }
            }
        }
        found
    }

    fn flood_remove(&mut self, start: BlockPos, blocks: Vec<u16>, limit: u32) -> u32 {
        let Some(start) = in_world(start) else {
            return 0;
        };
        let limit = limit.min(FLOOD_REMOVE_CELLS);
        let chunks = &mut self.world.chunks;
        let blocks = Blocks::of(&blocks);
        // a cell it removes is within the world, so a step from it is one block past it at most
        let joins = |chunks: &ChunkMap, pos: IVec3| {
            cell(chunks, pos).is_some_and(|id| id != AIR && blocks.has(id))
        };
        let mut removed = 0;
        let mut seen = HashSet::from([start]);
        let mut next = VecDeque::from([start]);
        while let Some(pos) = next.pop_front() {
            if removed >= limit {
                break;
            }
            if !joins(chunks, pos) {
                continue;
            }
            chunks.remove_block(pos);
            removed += 1;
            for step in [
                IVec3::X,
                IVec3::NEG_X,
                IVec3::Y,
                IVec3::NEG_Y,
                IVec3::Z,
                IVec3::NEG_Z,
            ] {
                if seen.insert(pos + step) {
                    next.push_back(pos + step);
                }
            }
        }
        removed
    }

    fn drop_item(&mut self, item: u16, count: u32, at: WitVec3) {
        let (Some(item), Some(at)) = (item_of(item), point(at)) else {
            return;
        };
        if !self
            .world
            .chunks
            .is_chunk_loaded(global_block_to_chunk_pos(&at.floor().as_ivec3()))
        {
            return;
        }
        for stack in stacks(item, count) {
            if !self.spent.spend(Quota::DroppedStacks) {
                return;
            }
            self.world.dropped_items.spawn(DroppedItem {
                origin: ItemOrigin::Placed,
                ..DroppedItem::new(stack, at, Vec3::ZERO)
            });
        }
    }

    fn fill(&mut self, area: Region, block: u16) -> u32 {
        let block = match block {
            AIR => None,
            number if usize::from(number) < content().blocks.len() => Some(BlockData::new(
                BlockId::from_index(number),
                BlockDirection::Front,
            )),
            _ => return 0,
        };
        let Some((min, max)) = self.writable_box(area) else {
            return 0;
        };
        let mut filled = 0;
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    filled +=
                        u32::from(put_cell(&mut self.world.chunks, IVec3::new(x, y, z), block));
                }
            }
        }
        filled
    }

    fn copy(&mut self, src: Region, dest: BlockPos) -> u32 {
        let Some((min, max)) = self.writable_box(src) else {
            return 0;
        };
        let to = clamped(dest);
        if (to + (max - min)).max_element() > WORLD_EXTENT {
            return 0;
        }
        // read whole before a cell is written, so that the boxes may overlap
        let chunks = &self.world.chunks;
        let mut cells = Vec::new();
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    let pos = IVec3::new(x, y, z);
                    if chunks.is_chunk_loaded(global_block_to_chunk_pos(&pos)) {
                        let block = chunks.get_block(pos).map(|block| BlockData {
                            breaking_progress: 0,
                            ..*block
                        });
                        cells.push((pos - min + to, block));
                    }
                }
            }
        }
        let mut written = 0;
        for (pos, block) in cells {
            written += u32::from(put_cell(&mut self.world.chunks, pos, block));
        }
        written
    }

    fn set_time_of_day(&mut self, tick: u32) {
        self.world.day_time_asked = Some(u64::from(tick) % shared::DAY_DURATION_IN_TICKS);
    }

    fn set_rail(&mut self, pos: BlockPos, shape: world::RailShape, powered: bool) -> bool {
        let shape = rail_shape(shape);
        if powered && shape.is_curve() {
            return false;
        }
        let Some(pos) = in_world(pos) else {
            return false;
        };
        let chunks = &mut self.world.chunks;
        if chunks.chunk(global_block_to_chunk_pos(&pos)).is_none() {
            return false;
        }
        let id = if powered {
            BlockId::PoweredRail
        } else {
            BlockId::Rail
        };
        // the signal gives a powered rail its power once the change wakes it
        chunks.set_block(
            pos,
            BlockData {
                level: shape.level(),
                ..BlockData::new(id, BlockDirection::Front)
            },
        );
        true
    }

    fn string_zipline(&mut self, a: BlockPos, b: BlockPos) -> bool {
        let (Some(a), Some(b)) = (in_world(a), in_world(b)) else {
            return false;
        };
        let chunks = &mut self.world.chunks;
        let loaded = |pos: IVec3| chunks.chunk(global_block_to_chunk_pos(&pos)).is_some();
        if !loaded(a) || !loaded(b) {
            return false;
        }
        match zipline::may_link(chunks, a, b) {
            Ok(line) => chunks.ziplines_mut().insert(line),
            Err(refusal) => refusal == LinkRefusal::Linked,
        }
    }

    fn explode(&mut self, blast: world::Blast) -> world::BlastResult {
        let nothing = world::BlastResult {
            broken: Vec::new(),
            hits: Vec::new(),
        };
        let Some(at) = point(blast.at) else {
            return nothing;
        };
        let only = blast.only.map(|cells| {
            cells
                .into_iter()
                .take(BLAST_ONLY_CELLS)
                .filter_map(in_world)
                .collect()
        });
        let outcome = crate::world::explosion::explode(
            &mut self.world,
            &self.rules,
            &crate::world::explosion::Blast {
                at,
                power: blast.power,
                breaks: blast.breaks,
                only,
                hurts: blast.hurts,
                stops: blast
                    .stops
                    .into_iter()
                    .filter(|&id| usize::from(id) < content().blocks.len())
                    .map(BlockId::from_index)
                    .collect(),
            },
            &mut rand::thread_rng(),
        );
        world::BlastResult {
            broken: outcome.broken.into_iter().map(block_pos).collect(),
            hits: outcome
                .hits
                .into_iter()
                .map(|(player, damage)| world::BlastHit { player, damage })
                .collect(),
        }
    }

    fn prime_tnt(&mut self, pos: BlockPos, fuse: u32, blast: bool) -> Option<u32> {
        let pos = in_world(pos)?;
        let chunks = &mut self.world.chunks;
        if chunks.get_block(pos)?.id != BlockId::Tnt {
            return None;
        }
        chunks.remove_block(pos);
        let fuse = fuse.clamp(1, PRIMED_FUSE_TICKS);
        let id = self.world.tnt.prime(pos, fuse, &mut rand::thread_rng());
        if !blast {
            if let Some(primed) = self.world.tnt.primed.get_mut(&id) {
                primed.detonates = false;
            }
        }
        Some(id)
    }

    fn primed_tnt(&mut self, id: u32) -> Option<(WitVec3, u32)> {
        let primed = self.world.tnt.primed.get(&id)?;
        Some((wit_vec3(primed.centre()), primed.fuse))
    }

    fn set_blast_shields(&mut self, zones: Vec<Region>) {
        self.world.tnt.shields = zones
            .into_iter()
            .take(BLAST_SHIELDS)
            .map(|zone| {
                let (a, b) = (clamped(zone.min), clamped(zone.max));
                (a.min(b), a.max(b))
            })
            .collect();
    }

    fn set_chest_team(&mut self, pos: BlockPos, team: Option<String>) -> bool {
        let Some(pos) = in_world(pos) else {
            return false;
        };
        let holds = self
            .world
            .chunks
            .get_block(pos)
            .is_some_and(|block| block.id.is_container());
        if !holds {
            return false;
        }
        let teams = &mut self.world.chest_teams;
        match team
            .map(|team| cut(team, TEAM_BYTES))
            .filter(|team| !team.is_empty())
        {
            Some(team) => {
                if !teams.contains_key(&pos)
                    && teams.len() >= crate::world::private_chests::MOST_TEAM_CHESTS
                {
                    return false;
                }
                teams.insert(pos, team);
            }
            None => {
                teams.remove(&pos);
            }
        }
        true
    }
}

/// The most cells of the list `only` of `explode`, and the most boxes of `set-blast-shields`.
pub const BLAST_ONLY_CELLS: usize = 4096;
pub const BLAST_SHIELDS: usize = 32;
/// The longest fuse of `prime-tnt`, in ticks: a minute.
pub const PRIMED_FUSE_TICKS: u32 = 1200;

/// The engine's shape of a rail that `shape` names.
fn rail_shape(shape: world::RailShape) -> RailShape {
    use world::RailShape as Wit;
    match shape {
        Wit::NorthSouth => RailShape::NorthSouth,
        Wit::EastWest => RailShape::EastWest,
        Wit::AscendingEast => RailShape::AscendingEast,
        Wit::AscendingWest => RailShape::AscendingWest,
        Wit::AscendingNorth => RailShape::AscendingNorth,
        Wit::AscendingSouth => RailShape::AscendingSouth,
        Wit::SouthEast => RailShape::SouthEast,
        Wit::SouthWest => RailShape::SouthWest,
        Wit::NorthWest => RailShape::NorthWest,
        Wit::NorthEast => RailShape::NorthEast,
    }
}

impl HostState {
    /// The box `area` a mod gave, its corners in order, when it holds at most `FILL_CELLS`
    /// cells and the tick has as many left of its quota of cells, which it spends.
    fn writable_box(&mut self, area: Region) -> Option<(IVec3, IVec3)> {
        let (a, b) = (clamped(area.min), clamped(area.max));
        let (min, max) = (a.min(b), a.max(b));
        let size = (max - min).as_i64vec3() + bevy::math::I64Vec3::ONE;
        let cells = (size.x * size.y * size.z) as u64;
        if cells > FILL_CELLS {
            return None;
        }
        self.spent
            .spend_many(Quota::Cells, cells as u32)
            .then_some((min, max))
    }
}

/// Puts `block` at `pos`, removes what is there for none: whether its chunk is loaded.
fn put_cell(chunks: &mut ChunkMap, pos: IVec3, block: Option<BlockData>) -> bool {
    if chunks.chunk(global_block_to_chunk_pos(&pos)).is_none() {
        return false;
    }
    match block {
        Some(block) => chunks.set_block(pos, block),
        None => {
            chunks.remove_block(pos);
        }
    }
    true
}

impl HostState {
    /// Whether the pack's manifest grants `capability` (`PackCapabilities`): when it does not,
    /// the call is refused, and the first refusal of each capability is warned of.
    fn granted(&mut self, capability: &'static str) -> bool {
        if self.capabilities.allows(capability) {
            return true;
        }
        if self.denied.insert(capability) {
            warn!(
                "[{}] the pack's manifest does not grant \"{capability}\": its calls to \
                 `{capability}` are refused (add it to `capabilities` in its pack.toml)",
                self.pack
            );
        }
        false
    }

    /// `granted`, as the error of a call that returns one.
    fn require(&mut self, capability: &'static str) -> Result<(), String> {
        if self.granted(capability) {
            Ok(())
        } else {
            Err(format!(
                "the pack's manifest does not grant the \"{capability}\" capability"
            ))
        }
    }

    /// Whether a message may go to `player`: never to a bot, which no one plays, and while the
    /// quota of the messages of the tick lasts.
    fn message_to(&mut self, player: PlayerId) -> bool {
        !crate::bots::is_bot(player) && self.spent.spend(Quota::Messages)
    }
}

impl bots::Host for HostState {
    fn spawn(&mut self, name: String, at: WitVec3) -> Option<PlayerId> {
        if !self.granted(BOTS) {
            return None;
        }
        let feet = point(at)?;
        crate::bots::spawn(&mut self.world, &name, feet)
    }

    fn spawn_habitant(
        &mut self,
        name: String,
        at: WitVec3,
        look: bots::HabitantLook,
        quiet: bool,
    ) -> Result<PlayerId, String> {
        self.require(BOTS)?;
        let feet = point(at).unwrap_or(Vec3::NAN);
        let look = crate::bots::HabitantLook {
            skin: usize::try_from(look.skin).unwrap_or(usize::MAX),
            level: look.level,
            title: look.title,
        };
        crate::bots::spawn_habitant(&mut self.world, &name, feet, look, quiet)
            .map_err(|refusal| refusal.reason().to_string())
    }

    fn remove(&mut self, bot: PlayerId) -> bool {
        if !self.granted(BOTS) {
            return false;
        }
        crate::bots::remove(&mut self.world, bot)
    }

    fn is_bot(&mut self, player: PlayerId) -> bool {
        self.world.bots.contains(player)
    }

    fn all(&mut self) -> Vec<PlayerId> {
        self.world.bots.ids()
    }

    fn order(&mut self, bot: PlayerId, orders: bots::BotOrders) -> bool {
        if !self.granted(BOTS) {
            return false;
        }
        let orders = crate::bots::BotOrders {
            goal: orders.goal.and_then(point),
            direct: orders.direct,
            sprint: orders.sprint,
            look_at: orders.look_at.and_then(point),
            attack: orders.attack,
            strike: orders.strike,
            mine: orders.mine.map(clamped),
            place: orders.place.map(clamped),
            jump: orders.jump,
            sneak: orders.sneak,
            slide: orders.slide,
            use_item: orders.use_item,
            use_accessory: orders.use_accessory,
            slot: orders
                .slot
                .map(u32::from)
                .filter(|&slot| slot < HOTBAR_SLOTS),
            facing: orders
                .facing
                .filter(|(yaw, pitch)| yaw.is_finite() && pitch.is_finite())
                .map(|(yaw, pitch)| {
                    let pitch = pitch.clamp(-MAX_PITCH_DEGREES, MAX_PITCH_DEGREES);
                    (yaw.to_radians(), pitch.to_radians())
                }),
        };
        self.world.bots.order(bot, orders)
    }

    fn status(&mut self, bot: PlayerId) -> Option<bots::BotStatus> {
        let status = self.world.bots.get(bot)?.status;
        Some(bots::BotStatus {
            arrived: status.arrived,
            stuck: status.stuck,
            no_path: status.no_path,
        })
    }

    fn say(&mut self, bot: PlayerId, text: String) -> bool {
        if !self.granted(BOTS) {
            return false;
        }
        if !self.world.bots.contains(bot) || !crate::network::broadcast_chat::chat_text_fits(&text)
        {
            return false;
        }
        self.outbox.push(Outgoing::Say { bot, text });
        true
    }

    fn set_style(&mut self, bot: PlayerId, style: bots::BotStyle) -> bool {
        if !self.granted(BOTS) {
            return false;
        }
        let style = crate::bots::BotStyle {
            exact: style.exact,
            skill: style.skill,
            reaction_ms: style.reaction_ms,
            aim_error: style.aim_error,
            overshoot: style.overshoot,
            settle_ms: style.settle_ms,
            turn_speed: style.turn_speed,
            shake: style.shake,
            fidget: style.fidget,
            respawn_min_ms: style.respawn_min_ms,
            respawn_max_ms: style.respawn_max_ms,
        };
        self.world.bots.set_style(bot, style)
    }

    fn style_of_skill(&mut self, skill: f32) -> bots::BotStyle {
        let style = crate::bots::BotStyle::of_skill(skill);
        bots::BotStyle {
            exact: style.exact,
            skill: style.skill,
            reaction_ms: style.reaction_ms,
            aim_error: style.aim_error,
            overshoot: style.overshoot,
            settle_ms: style.settle_ms,
            turn_speed: style.turn_speed,
            shake: style.shake,
            fidget: style.fidget,
            respawn_min_ms: style.respawn_min_ms,
            respawn_max_ms: style.respawn_max_ms,
        }
    }
}

impl players::Host for HostState {
    fn all(&mut self) -> Vec<PlayerId> {
        let mut ids: Vec<PlayerId> = self.world.players.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    fn name(&mut self, player: PlayerId) -> Option<String> {
        self.world.players.get(&player).map(|p| p.name.clone())
    }

    fn position(&mut self, player: PlayerId) -> Option<WitVec3> {
        self.world.players.get(&player).map(|p| WitVec3 {
            x: p.position.x,
            y: p.position.y,
            z: p.position.z,
        })
    }

    fn nearest(&mut self, from: WitVec3, radius: f32) -> Option<PlayerId> {
        let from = vec3(from);
        self.world
            .players
            .values()
            .map(|player| (player.position.distance(from), player.id))
            .filter(|(distance, _)| *distance <= radius)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    fn count_item(&mut self, player: PlayerId, item: u16) -> u32 {
        let (Some(player), Some(item)) = (self.world.players.get(&player), item_of(item)) else {
            return 0;
        };
        (0..MAX_INVENTORY_SLOTS)
            .chain(accessory_slots())
            .filter_map(|slot| player.inventory.inner.get(&slot))
            .filter(|stack| stack.item_id == item)
            .map(|stack| stack.nb)
            .sum()
    }

    fn take_item(&mut self, player: PlayerId, item: u16, count: u32) -> u32 {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return 0;
        };
        let inventory = &mut player.inventory;
        let mut taken = 0;
        for slot in (0..MAX_INVENTORY_SLOTS).chain(accessory_slots()) {
            if taken == count {
                break;
            }
            if inventory
                .inner
                .get(&slot)
                .is_some_and(|stack| stack.item_id == item)
            {
                taken += inventory.remove_item_from_stack(slot, count - taken);
            }
        }
        taken
    }

    fn give_item(&mut self, player: PlayerId, item: u16, count: u32) {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return;
        };
        let left = player.inventory.add_item_to_inventory(ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: count,
        });
        for stack in stacks(item, left) {
            if !self.spent.spend(Quota::DroppedStacks) {
                return;
            }
            self.world.dropped_items.drop_from_player(stack, player);
        }
    }

    fn tell(&mut self, player: PlayerId, message: String) {
        if self.message_to(player) {
            self.outbox.push(Outgoing::Tell {
                player,
                text: cut(message, TEXT_BYTES),
            });
        }
    }

    fn account(&mut self, player: PlayerId) -> Option<String> {
        self.world
            .players
            .contains_key(&player)
            .then(|| self.world.accounts.get(&player))
            .flatten()
            .map(|account| account.hyphenated().to_string())
    }

    fn party(&mut self, player: PlayerId) -> Option<String> {
        let account = self.account_of(player).ok()?;
        let party = self.world.parties.get(&account)?;
        Some(party.hyphenated().to_string())
    }

    fn teleport(&mut self, player: PlayerId, to: WitVec3) -> bool {
        let (Some(player), Some(feet)) = (self.world.players.get_mut(&player), point(to)) else {
            return false;
        };
        teleport_feet(player, feet);
        true
    }

    fn health(&mut self, player: PlayerId) -> Option<u32> {
        self.world.players.get(&player).map(|player| player.health)
    }

    fn parries(&mut self, player: PlayerId) -> Option<u32> {
        let player = self.world.players.get(&player)?;
        Some(u32::from(player.parries))
    }

    fn set_health(&mut self, player: PlayerId, health: u32) {
        let Some(player) = self.world.players.get_mut(&player) else {
            return;
        };
        if player.is_dead() {
            return;
        }
        if health == 0 {
            player.hurt(player.health, DamageSource::Void);
        } else {
            player.health = health.min(MAX_HEALTH);
        }
    }

    fn set_damage_immune(&mut self, player: PlayerId, immune: bool) {
        if let Some(player) = self.world.players.get_mut(&player) {
            player.damage_immune = immune;
        }
    }

    fn set_hunger(&mut self, player: PlayerId, food: u32) {
        let Some(player) = self.world.players.get_mut(&player) else {
            return;
        };
        player.food = food.min(u32::from(MAX_FOOD)) as u8;
        player.saturation = player.saturation.min(f32::from(player.food));
    }

    fn clear_inventory(&mut self, player: PlayerId) {
        if let Some(player) = self.world.players.get_mut(&player) {
            // The accessories are the accessory functions': a player's own are never lost here
            let kept = accessory_slots();
            player.inventory.inner.retain(|slot, _| kept.contains(slot));
        }
    }

    fn clear_ender_chest(&mut self, player: PlayerId) {
        self.world.ender_chests.remove(&player);
    }

    fn portals(&mut self, player: PlayerId) -> Vec<players::PlacedPortal> {
        let portals = self.world.chunks.portals();
        [PortalColor::Blue, PortalColor::Orange]
            .into_iter()
            .filter_map(|color| portals.get(player, color))
            .map(|portal| {
                let facing = portal.face.to_ivec3();
                players::PlacedPortal {
                    orange: portal.color == PortalColor::Orange,
                    anchor: block_pos(portal.anchor),
                    facing: block_pos(facing),
                }
            })
            .collect()
    }

    fn clear_portals(&mut self, player: PlayerId) -> bool {
        let portals = self.world.chunks.portals_mut();
        let blue = portals.remove(player, PortalColor::Blue).is_some();
        let orange = portals.remove(player, PortalColor::Orange).is_some();
        blue || orange
    }

    fn mode(&mut self, player: PlayerId) -> Option<types::GameMode> {
        self.world
            .players
            .get(&player)
            .map(|player| match player.game_mode {
                GameMode::Survival => types::GameMode::Survival,
                GameMode::Creative => types::GameMode::Creative,
                GameMode::Adventure => types::GameMode::Adventure,
                // the mods' API knows no spectator: the mode that flies and is not hurt
                GameMode::Spectator => types::GameMode::Creative,
            })
    }

    fn set_game_mode(&mut self, player: PlayerId, mode: types::GameMode) {
        let Some(player) = self.world.players.get_mut(&player) else {
            return;
        };
        // the simulation lands a player that may no longer fly, as after `/gamemode`
        player.game_mode = match mode {
            types::GameMode::Survival => GameMode::Survival,
            types::GameMode::Creative => GameMode::Creative,
            types::GameMode::Adventure => GameMode::Adventure,
        };
    }

    fn set_spawn(&mut self, player: PlayerId, at: Option<WitVec3>) {
        if !self.world.players.contains_key(&player) {
            return;
        }
        match at.map(point) {
            Some(Some(feet)) => {
                self.world.mod_spawns.insert(player, feet);
            }
            Some(None) => {}
            None => {
                self.world.mod_spawns.remove(&player);
            }
        }
    }
    fn set_team(&mut self, player: PlayerId, team: Option<String>) {
        if self.world.players.contains_key(&player) {
            let team = team.map(|team| cut(team, TEAM_BYTES));
            self.world.duels.set_team(player, team);
        }
    }

    fn team(&mut self, player: PlayerId) -> Option<String> {
        self.world.duels.team(player).map(str::to_owned)
    }

    fn equip(&mut self, player: PlayerId, item: u16) -> bool {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return false;
        };
        if player.is_dead() {
            return false;
        }
        // The wings go on the back, a grapple or a rune in the active slot, a passive accessory
        // in the first free open passive slot, else the first; locked or not
        let inventory = &player.inventory;
        let slot = match (item.worn_piece(), item.accessory().map(|a| a.slot)) {
            (Some(piece), _) => piece.slot(),
            (None, Some(AccessorySlot::Back)) => BACK_SLOT,
            (None, Some(AccessorySlot::Active)) => ACTIVE_SLOT,
            (None, Some(AccessorySlot::Passive)) => {
                // An accessory is worn once
                if passive_slots().any(|slot| {
                    inventory
                        .inner
                        .get(&slot)
                        .is_some_and(|s| s.item_id == item)
                }) {
                    return true;
                }
                passive_slots()
                    .find(|slot| {
                        !inventory.inner.contains_key(slot)
                            && inventory.accessory_slot_fits(*slot, item)
                    })
                    .unwrap_or(PASSIVE_SLOT_START)
            }
            (None, None) => return false,
        };
        let lent = AccessorySlot::of(slot).is_some() && inventory.accessories_locked();
        let worn = player.inventory.inner.insert(
            slot,
            ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
        );
        // A lent accessory replaced was the game's
        if let Some(worn) = worn.filter(|_| !lent) {
            put_back_worn(player, worn, &mut self.spent, &mut self.world.dropped_items);
        }
        true
    }

    fn respawn(&mut self, player: PlayerId) -> bool {
        crate::world::home::respawn(&mut self.world, player)
    }

    fn tell_lang(&mut self, player: PlayerId, text: types::LangText) {
        if self.message_to(player) {
            let text = lang_text(text);
            self.outbox.push(Outgoing::LangChat { player, text });
        }
    }

    fn launch(&mut self, player: PlayerId, velocity: WitVec3) {
        if let Some(player) = self.world.players.get_mut(&player) {
            player.launch(vec3(velocity));
        }
    }

    fn recharge_moves(&mut self, player: PlayerId) -> bool {
        match self.world.players.get_mut(&player) {
            Some(player) if !player.is_dead() => {
                shared::players::air_moves::recharge(player);
                true
            }
            _ => false,
        }
    }

    fn air_moves(&mut self, player: PlayerId) -> Option<players::AirState> {
        let player = self.world.players.get(&player)?;
        let footwork = &player.footwork;
        Some(players::AirState {
            on_ground: player.on_ground,
            velocity: wit_vec3(player.velocity),
            slamming: footwork.slamming,
            slams: footwork.slams,
            gusts: footwork.gusts,
            air_jumps: footwork.air_jumped,
            gusts_left: gusts_left(footwork.gust_spent_ms) as u8,
        })
    }

    fn add_effect(&mut self, player: PlayerId, kind: players::Effect, level: u8, ticks: u32) {
        if let Some(player) = self.world.players.get_mut(&player) {
            player.take_effect(effect_kind(kind), level, ticks.min(EFFECT_TICKS));
        }
    }

    fn clear_effects(&mut self, player: PlayerId) {
        if let Some(player) = self.world.players.get_mut(&player) {
            player.clear_effects();
        }
    }

    fn set_cooldown(&mut self, player: PlayerId, item: u16, ticks: u32) {
        let Some(item) = item_of(item).filter(|_| self.world.players.contains_key(&player)) else {
            return;
        };
        let ticks = ticks.min(EFFECT_TICKS);
        if ticks == 0 {
            self.world.mod_cooldowns.remove(&(player, item));
        } else {
            let end = self.now + u64::from(ticks);
            self.world.mod_cooldowns.insert((player, item), end);
        }
        if self.message_to(player) {
            self.outbox.push(Outgoing::Cooldown {
                player,
                item,
                ticks,
            });
        }
    }

    fn set_build_zones(&mut self, player: PlayerId, zones: Option<Vec<Region>>) {
        let Some(found) = self.world.players.get_mut(&player) else {
            return;
        };
        let zones: Option<Vec<(IVec3, IVec3)>> = zones.map(|zones| {
            zones
                .into_iter()
                .take(BUILD_ZONES)
                .map(|zone| {
                    let (a, b) = (clamped(zone.min), clamped(zone.max));
                    (a.min(b), a.max(b))
                })
                .collect()
        });
        found.build_zones.clone_from(&zones);
        if self.message_to(player) {
            self.outbox.push(Outgoing::BuildZones { player, zones });
        }
    }

    fn teleport_facing(&mut self, player: PlayerId, to: WitVec3, yaw: f32, pitch: f32) -> bool {
        let (Some(found), Some(feet)) = (self.world.players.get_mut(&player), point(to)) else {
            return false;
        };
        if !yaw.is_finite() || !pitch.is_finite() {
            return false;
        }
        teleport_feet(found, feet);
        let yaw = yaw.to_radians().rem_euclid(std::f32::consts::TAU);
        let pitch = pitch
            .clamp(-MAX_PITCH_DEGREES, MAX_PITCH_DEGREES)
            .to_radians();
        // as the client's camera turns: the yaw around y, then the pitch, a positive one down
        found.camera_transform.rotation =
            Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        if self.message_to(player) {
            self.outbox.push(Outgoing::Look { player, yaw, pitch });
        }
        true
    }

    fn set_slot(&mut self, player: PlayerId, slot: u8, item: u16, count: u32) -> bool {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return false;
        };
        let slot = match u32::from(slot) {
            slot if slot < MAX_INVENTORY_SLOTS => slot,
            // the slot after the inventory's is the off hand
            MAX_INVENTORY_SLOTS => OFFHAND_SLOT,
            _ => return false,
        };
        if count == 0 {
            player.inventory.inner.remove(&slot);
        } else {
            let stack = ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: count.min(item.get_max_stack().max(1)),
            };
            player.inventory.inner.insert(slot, stack);
        }
        true
    }

    fn select_slot(&mut self, player: PlayerId, slot: u8) {
        let Some(found) = self.world.players.get_mut(&player) else {
            return;
        };
        if u32::from(slot) >= HOTBAR_SLOTS {
            return;
        }
        found.hotbar_slot = u32::from(slot);
        if self.message_to(player) {
            self.outbox.push(Outgoing::SelectSlot { player, slot });
        }
    }

    fn held(&mut self, player: PlayerId) -> Option<u16> {
        let player = self.world.players.get(&player)?;
        let held = player.inventory.in_hand(player.hotbar_slot)?;
        Some(held.item.index() as u16)
    }

    fn off_hand(&mut self, player: PlayerId) -> Option<u16> {
        let held = self.world.players.get(&player)?.inventory.off_hand()?;
        Some(held.item.index() as u16)
    }

    fn look(&mut self, player: PlayerId) -> Option<WitVec3> {
        let forward = self.world.players.get(&player)?.camera_transform.forward();
        Some(WitVec3 {
            x: forward.x,
            y: forward.y,
            z: forward.z,
        })
    }

    fn open_trade(
        &mut self,
        player: PlayerId,
        mob: types::MobId,
        offers: Vec<players::TradeOffer>,
    ) -> bool {
        let id = mob_id(mob);
        let customer = self.world.players.get(&player);
        if customer.is_none_or(|customer| customer.is_dead()) || !self.world.mobs.contains_key(&id)
        {
            return false;
        }
        let own: Option<Vec<OwnOffer>> = offers
            .into_iter()
            .map(|offer| {
                let counted =
                    |item: u16, count: u32| (count > 0).then_some((item_of(item)?, count));
                Some(OwnOffer {
                    cost: counted(offer.cost, offer.cost_count)?,
                    goods: counted(offer.goods, offer.goods_count)?,
                })
            })
            .collect();
        let Some(own) = own else {
            return false;
        };
        self.world.trades.open_own(player, id, own);
        true
    }

    fn enchant(
        &mut self,
        player: PlayerId,
        item: u16,
        enchantment: players::Enchantment,
        level: u8,
    ) -> u32 {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return 0;
        };
        let enchantment = enchantment_kind(enchantment);
        if !enchantment.fits(item) {
            return 0;
        }
        let mut changed = 0;
        for stack in player.inventory.inner.values_mut() {
            if stack.item_id != item {
                continue;
            }
            let kind = stack.item_type;
            stack.item_type = ItemType::worked(
                kind.wear().unwrap_or(0),
                kind.enchantments()
                    .with(enchantment, u32::from(level.min(3))),
                kind.repairs(),
                kind.name(),
            );
            changed += 1;
        }
        changed
    }

    fn accessories(&mut self, player: PlayerId) -> Option<players::WornAccessories> {
        let player = self.world.players.get(&player)?;
        let inventory = &player.inventory;
        let item = |slot| {
            inventory
                .inner
                .get(&slot)
                .map(|stack| stack.item_id.index() as u16)
        };
        Some(players::WornAccessories {
            back: item(BACK_SLOT),
            active: item(ACTIVE_SLOT),
            passives: passive_slots().map(item).collect(),
            open_passives: inventory.open_passives(player.game_mode.is_creative()) as u8,
            locked: inventory.accessories_locked(),
        })
    }

    fn set_accessory(&mut self, player: PlayerId, slot: u8, item: Option<u16>) -> bool {
        let Some(player) = self.world.players.get_mut(&player) else {
            return false;
        };
        let item = match item.map(item_of) {
            Some(None) => return false,
            Some(Some(item)) => Some(item),
            None => None,
        };
        if player.is_dead() {
            return false;
        }
        let slot = BACK_SLOT + u32::from(slot);
        let inventory = &mut player.inventory;
        // A creative player has every passive slot open
        inventory.in_creative = player.game_mode.is_creative();
        let set = inventory.set_accessory(slot, item);
        inventory.in_creative = false;
        let Ok(worn) = set else {
            return false;
        };
        // A lent accessory taken off was the game's
        if let Some(worn) = worn.filter(|_| !inventory.accessories_locked()) {
            put_back_worn(player, worn, &mut self.spent, &mut self.world.dropped_items);
        }
        true
    }

    fn set_glyphs(&mut self, player: PlayerId, glyphs: Vec<String>) -> bool {
        use shared::players::spells::{Glyph, GlyphSet};
        let Some(glyphs) = glyphs
            .iter()
            .map(|name| Glyph::from_name(name))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(player) = self.world.players.get_mut(&player) else {
            return false;
        };
        let mut known = GlyphSet::default();
        for glyph in glyphs {
            known.insert(glyph);
        }
        player.spellbook.known = known;
        true
    }

    fn set_ether(&mut self, player: PlayerId, ether: f32) -> bool {
        let Some(player) = self.world.players.get_mut(&player) else {
            return false;
        };
        if !ether.is_finite() {
            return false;
        }
        player.spellbook.ether = ether.clamp(0.0, shared::players::spells::SCEPTRE_ETHER);
        player.spellbook.rest_ms = 0;
        true
    }

    fn lock_accessories(&mut self, player: PlayerId, loadout: Vec<u16>) -> bool {
        let Some(player) = self.world.players.get_mut(&player) else {
            return false;
        };
        let Some(loadout) = loadout.into_iter().map(item_of).collect::<Option<Vec<_>>>() else {
            return false;
        };
        player.inventory.lock_accessories(&loadout).is_ok()
    }

    fn data_get(&mut self, player: PlayerId, key: String) -> Option<String> {
        let player = self.world.players.get(&player)?;
        player.mod_data_get(&self.pack, &key).map(str::to_string)
    }

    fn data_set(&mut self, player: PlayerId, key: String, value: String) -> Result<(), String> {
        let Some(player) = self.world.players.get_mut(&player) else {
            return Err(format!("no player {player} is connected"));
        };
        player.mod_data_set(&self.pack, &key, &value)
    }

    fn data_remove(&mut self, player: PlayerId, key: String) -> bool {
        self.world
            .players
            .get_mut(&player)
            .is_some_and(|player| player.mod_data_remove(&self.pack, &key))
    }

    fn unlock_accessories(&mut self, player: PlayerId) -> bool {
        self.world
            .players
            .get_mut(&player)
            .is_some_and(|player| player.inventory.unlock_accessories())
    }
}

/// Puts `worn`, taken off `player` by a mod, in its inventory, or at its feet without room.
fn put_back_worn(
    player: &mut Player,
    worn: ItemStack,
    spent: &mut Spent,
    dropped_items: &mut crate::world::dropped_items::DroppedItems,
) {
    let left = player.inventory.add_item_to_inventory(worn);
    if left > 0 && spent.spend(Quota::DroppedStacks) {
        let stack = ItemStack { nb: left, ..worn };
        dropped_items.drop_from_player(stack, player);
    }
}

/// The enchantment of the engine that `kind` names.
fn enchantment_kind(kind: players::Enchantment) -> Enchantment {
    match kind {
        players::Enchantment::Sharpness => Enchantment::Sharpness,
        players::Enchantment::Protection => Enchantment::Protection,
        players::Enchantment::Efficiency => Enchantment::Efficiency,
        players::Enchantment::Power => Enchantment::BowPower,
        players::Enchantment::Knockback => Enchantment::Knockback,
    }
}

/// The effect of the engine that `kind` names.
fn effect_kind(kind: players::Effect) -> EffectKind {
    use players::Effect;
    match kind {
        Effect::Poison => EffectKind::Poison,
        Effect::Burn => EffectKind::Burn,
        Effect::Slowness => EffectKind::Slowness,
        Effect::Weakness => EffectKind::Weakness,
        Effect::Regeneration => EffectKind::Regeneration,
        Effect::Healing => EffectKind::Healing,
        Effect::NightVision => EffectKind::NightVision,
        Effect::WaterBreathing => EffectKind::WaterBreathing,
        Effect::FireResistance => EffectKind::FireResistance,
        Effect::Swiftness => EffectKind::Swiftness,
        Effect::Strength => EffectKind::Strength,
        Effect::JumpBoost => EffectKind::JumpBoost,
    }
}

/// `text`, a text of the language files a mod gave, within `LANG_KEY_BYTES`, `LANG_ARGS` and
/// `LANG_ARG_BYTES`.
pub(super) fn lang_text(text: types::LangText) -> LangText {
    LangText {
        key: cut(text.key, LANG_KEY_BYTES),
        args: text
            .args
            .into_iter()
            .take(LANG_ARGS)
            .map(|arg| cut(arg, LANG_ARG_BYTES))
            .collect(),
    }
}

/// A line of the side panel or of the action bar a mod gave, its colour tags read: within
/// `MARKUP_BYTES`, then `chars` characters of what it reads.
fn markup_line(text: String, chars: usize) -> String {
    shared::markup::cut_visible(cut(text, MARKUP_BYTES), chars)
}

/// A line of `set-sidebar` cut to `SIDEBAR_CHARS`; one that is a text of the language files
/// (`shared::markup::LANG_MARK`) only to `MARKUP_BYTES`, each client cutting it once translated.
fn sidebar_line(line: String) -> String {
    if shared::markup::parse_lang_line(&line).is_some() {
        cut(line, MARKUP_BYTES)
    } else {
        markup_line(line, SIDEBAR_CHARS)
    }
}

/// Moves `player` so that its feet are at `feet`, still, as `/tp` does.
fn teleport_feet(player: &mut Player, feet: Vec3) {
    player.teleport(
        feet + Vec3::Y * PLAYER_HEIGHT / 2.0,
        shared::gravity::Gravity::Down,
    );
}

impl rules::Host for HostState {
    fn get(&mut self, name: String) -> Option<bool> {
        self.rules.get(&name)
    }

    fn set(&mut self, name: String, value: bool) -> bool {
        let Some(&name) = WorldRules::NAMES.iter().find(|known| **known == name) else {
            return false;
        };
        self.rules.set(name, value);
        self.rule_sets.push((name, value));
        true
    }

    fn get_number(&mut self, name: String) -> Option<u32> {
        self.rules.get_number(&name)
    }

    fn set_number(&mut self, name: String, value: u32) -> bool {
        let Some(&name) = WorldRules::NUMBER_NAMES
            .iter()
            .find(|known| **known == name)
        else {
            return false;
        };
        self.rules.set_number(name, value);
        self.number_sets.push((name, value));
        true
    }

    fn get_choice(&mut self, name: String) -> Option<String> {
        self.rules.get_choice(&name).map(str::to_string)
    }

    fn set_choice(&mut self, name: String, value: String) -> bool {
        let Some(&name) = WorldRules::CHOICE_NAMES
            .iter()
            .find(|known| **known == name)
        else {
            return false;
        };
        let Some(&value) =
            WorldRules::choices(name).and_then(|words| words.iter().find(|word| **word == value))
        else {
            return false;
        };
        self.rules.set_choice(name, value);
        self.choice_sets.push((name, value));
        true
    }
}

/// The engine's id of the mob `mob`.
pub(super) fn mob_id(mob: types::MobId) -> MobId {
    (u128::from(mob.hi) << 64) | u128::from(mob.lo)
}

impl mobs::Host for HostState {
    fn spawn(&mut self, kind: u16, at: WitVec3) -> Option<types::MobId> {
        let kind = content().mob_kind(usize::from(kind))?;
        // a guardian comes, for a mod's own fight (no blow ends it: the mod removes it at 0
        // health); the boss is one of a kind
        if kind.is_projectile() || kind.is_boss() {
            return None;
        }
        let feet = point(at)?;
        if !self
            .world
            .chunks
            .is_chunk_loaded(global_block_to_chunk_pos(&feet.floor().as_ivec3()))
        {
            return None;
        }
        if !self.spent.spend(Quota::Spawns) {
            return None;
        }
        let mob = ServerMob::new(kind, ServerMob::standing_at(kind, feet.x, feet.y, feet.z));
        let world = &mut self.world;
        let id = crate::mob::add_mob(&mut world.mobs, &mut world.changed_mobs, mob);
        Some(types::MobId {
            hi: (id >> 64) as u64,
            lo: id as u64,
        })
    }

    fn remove(&mut self, mob: types::MobId) {
        let id = mob_id(mob);
        self.world.mobs.remove(&id);
        self.world.changed_mobs.remove(&id);
        self.world.fireball_bursts.remove(&id);
    }

    fn health(&mut self, mob: types::MobId) -> Option<mobs::MobHealth> {
        let mob = self.world.mobs.get(&mob_id(mob))?;
        let max = mob.max_health();
        Some(mobs::MobHealth {
            health: max.saturating_sub(mob.damage),
            max,
        })
    }

    fn position(&mut self, mob: types::MobId) -> Option<WitVec3> {
        let at = self.world.mobs.get(&mob_id(mob))?.position;
        Some(WitVec3 {
            x: at.x,
            y: at.y,
            z: at.z,
        })
    }

    fn touched_by(&mut self, mob: types::MobId) -> Option<(PlayerId, u32)> {
        let mob = self.world.mobs.get(&mob_id(mob))?;
        mob.touched.filter(|_| mob.kind.is_orb())
    }

    fn pin(&mut self, mob: types::MobId, pinned: bool) -> bool {
        let id = mob_id(mob);
        let Some(found) = self.world.mobs.get_mut(&id) else {
            return false;
        };
        if found.kind.is_projectile() || found.kind.is_boss() {
            return false;
        }
        if found.pinned != pinned {
            found.pinned = pinned;
            if pinned {
                found.velocity = Vec3::ZERO;
                found.route = None;
            }
            self.world.changed_mobs.insert(id);
        }
        true
    }

    fn count(&mut self, kind: u16, around: WitVec3, radius: f32) -> u32 {
        let around = vec3(around);
        let count = self
            .world
            .mobs
            .values()
            .filter(|mob| mob.kind.index() == usize::from(kind) && mob.hatched.is_none())
            .filter(|mob| mob.position.distance(around) <= radius)
            .count();
        count as u32
    }

    fn hatched(&mut self, mob: types::MobId) -> Option<WitVec3> {
        let at = self.world.mobs.get(&mob_id(mob))?.hatched?;
        Some(WitVec3 {
            x: at.x,
            y: at.y,
            z: at.z,
        })
    }

    fn summon_boss(&mut self, at: WitVec3) -> Option<types::MobId> {
        let feet = point(at)?;
        let has_lair = !self.terrain.reserved().is_empty();
        if !self.spent.spend(Quota::Spawns) {
            return None;
        }
        let id = crate::mob::boss::summon(&mut self.world, has_lair, feet)?;
        Some(types::MobId {
            hi: (id >> 64) as u64,
            lo: id as u64,
        })
    }

    fn launch_fireball(
        &mut self,
        owner: PlayerId,
        at: WitVec3,
        velocity: WitVec3,
        life: u32,
    ) -> Option<types::MobId> {
        let at = point(at)?;
        let velocity = vec3(velocity);
        if !velocity.is_finite()
            || !self.world.players.contains_key(&owner)
            || !self
                .world
                .chunks
                .is_chunk_loaded(global_block_to_chunk_pos(&at.floor().as_ivec3()))
            || !self.spent.spend(Quota::Spawns)
        {
            return None;
        }
        let id = crate::mob::fireball::launch(&mut self.world, owner, at, velocity, life);
        Some(types::MobId {
            hi: (id >> 64) as u64,
            lo: id as u64,
        })
    }

    fn fireball(&mut self, mob: types::MobId) -> Option<mobs::FireballFlight> {
        use crate::mob::fireball::FireballState;
        let (at, burst) = match crate::mob::fireball::state(&self.world, mob_id(mob))? {
            FireballState::Flying(at) => (at, false),
            FireballState::Burst(at) => (at, true),
        };
        Some(mobs::FireballFlight {
            at: WitVec3 {
                x: at.x,
                y: at.y,
                z: at.z,
            },
            burst,
        })
    }

    fn ride(&mut self, mob: types::MobId, player: PlayerId) -> bool {
        let id = mob_id(mob);
        let ServerWorldMap {
            players,
            mobs,
            changed_mobs,
            ..
        } = &mut self.world;
        let (Some(rider), Some(mount)) = (players.get_mut(&player), mobs.get_mut(&id)) else {
            return false;
        };
        if rider.is_dead() {
            return false;
        }
        if rider.riding.is_some_and(|riding| riding.mob == id) {
            return true;
        }
        crate::mob::riding::mount(rider, id, mount, &mut rand::thread_rng());
        changed_mobs.insert(id);
        rider.riding.is_some_and(|riding| riding.mob == id)
    }

    fn tame(&mut self, mob: types::MobId, owner: Option<PlayerId>) -> bool {
        let id = mob_id(mob);
        let ServerWorldMap {
            players,
            mobs,
            changed_mobs,
            chunks,
            ..
        } = &mut self.world;
        let Some(found) = mobs.get_mut(&id) else {
            return false;
        };
        if !found.kind.is_scripted() && !found.kind.is_tameable() {
            return false;
        }
        let name = match owner {
            Some(owner) => match players.get(&owner) {
                Some(owner) => Some(owner.name.clone()),
                None => return false,
            },
            None => None,
        };
        if name.is_none() {
            // Untamed, it carries no one
            for player in players.values_mut() {
                if player.riding.is_some_and(|riding| riding.mob == id) {
                    shared::players::riding::dismount(player, chunks);
                }
            }
            found.riders = [None; 2];
        }
        found.owner = name;
        changed_mobs.insert(id);
        true
    }

    fn owner(&mut self, mob: types::MobId) -> Option<String> {
        self.world.mobs.get(&mob_id(mob))?.owner.clone()
    }
}

impl client::Host for HostState {
    fn play_sound(&mut self, name: String, at: WitVec3, volume: f32) {
        let Some(at) = point(at) else {
            return;
        };
        if self.spent.spend(Quota::Messages) {
            self.outbox.push(Outgoing::Sound {
                name: cut(name, SOUND_NAME_BYTES),
                at,
                volume: finite_or(volume, 0.0).clamp(0.0, 1.0),
            });
        }
    }

    fn show_title(&mut self, player: PlayerId, title: String, subtitle: String) {
        if self.message_to(player) {
            self.outbox.push(Outgoing::Title {
                player,
                title: cut(title, TITLE_BYTES),
                subtitle: cut(subtitle, TITLE_BYTES),
            });
        }
    }

    fn set_sidebar(&mut self, player: PlayerId, title: String, lines: Vec<String>) {
        if self.message_to(player) {
            self.outbox.push(Outgoing::Sidebar {
                player,
                title: markup_line(title, SIDEBAR_CHARS),
                lines: lines
                    .into_iter()
                    .take(SIDEBAR_LINES)
                    .map(sidebar_line)
                    .collect(),
            });
        }
    }

    fn action_bar(&mut self, player: PlayerId, text: String) {
        if self.message_to(player) {
            self.outbox.push(Outgoing::ActionBar {
                player,
                text: markup_line(text, ACTION_BAR_CHARS),
            });
        }
    }

    fn play_sound_for(&mut self, player: PlayerId, name: String, volume: f32, pitch: f32) {
        if self.message_to(player) {
            self.outbox.push(Outgoing::SoundHere {
                player,
                name: cut(name, SOUND_NAME_BYTES),
                volume: finite_or(volume, 0.0).clamp(0.0, 1.0),
                pitch: finite_or(pitch, 1.0).clamp(0.5, 2.0),
            });
        }
    }

    fn show_title_lang(
        &mut self,
        player: PlayerId,
        title: types::LangText,
        subtitle: types::LangText,
    ) {
        if self.message_to(player) {
            self.outbox.push(Outgoing::LangTitle {
                player,
                title: lang_text(title),
                subtitle: lang_text(subtitle),
            });
        }
    }

    fn action_bar_lang(&mut self, player: PlayerId, text: types::LangText) {
        if self.message_to(player) {
            let text = lang_text(text);
            self.outbox.push(Outgoing::LangActionBar { player, text });
        }
    }

    fn set_waiting_room(&mut self, player: PlayerId, room: Option<client::WaitingRoom>) {
        self.set_waiting_room_options(player, room, Vec::new());
    }

    fn set_waiting_room_options(
        &mut self,
        player: PlayerId,
        room: Option<client::WaitingRoom>,
        options: Vec<client::WaitingOption>,
    ) {
        if self.message_to(player) {
            let room = room.map(|room| WaitingRoomView {
                title: cut_chars(room.title, SIDEBAR_CHARS),
                players: room
                    .players
                    .into_iter()
                    .take(WAITING_ROOM_PLAYERS)
                    .map(|waiting| WaitingRoomPlayer {
                        name: cut_chars(waiting.name, SIDEBAR_CHARS),
                        ready: waiting.ready,
                    })
                    .collect(),
                ready: room.ready,
                countdown: room.countdown,
                options: options
                    .into_iter()
                    .take(WAITING_OPTIONS)
                    .map(|option| WaitingOptionView {
                        id: cut_chars(option.id, SIDEBAR_CHARS),
                        label: cut_chars(option.label, SIDEBAR_CHARS),
                        value: cut_chars(option.value, SIDEBAR_CHARS),
                    })
                    .collect(),
            });
            self.outbox.push(Outgoing::WaitingRoom { player, room });
        }
    }

    fn set_round_intro(&mut self, player: PlayerId, intro: Option<client::RoundIntro>) {
        if self.message_to(player) {
            let view = intro.map(|intro| RoundIntroView {
                title: cut_chars(intro.title, INTRO_CHARS),
                goal: cut_chars(intro.goal, INTRO_CHARS),
                rules: intro
                    .rules
                    .into_iter()
                    .take(INTRO_RULES)
                    .map(|rule| IntroRuleView {
                        icon: cut_chars(rule.icon, SIDEBAR_CHARS),
                        text: cut_chars(rule.text, INTRO_RULE_CHARS),
                    })
                    .collect(),
                countdown: intro.countdown,
            });
            self.outbox.push(Outgoing::RoundIntro { player, view });
        }
    }

    fn set_round_hud(&mut self, player: PlayerId, hud: Option<client::RoundHud>) {
        if self.message_to(player) {
            let view = hud.map(|hud| RoundHudView {
                clock: cut_chars(hud.clock, HUD_CHARS),
                urgent: hud.urgent,
                entries: hud
                    .entries
                    .into_iter()
                    .take(HUD_ENTRIES)
                    .map(|entry| HudEntryView {
                        label: cut_chars(entry.label, SIDEBAR_CHARS),
                        value: cut_chars(entry.value, HUD_CHARS),
                        color: entry.color & 0xFF_FFFF,
                        you: entry.you,
                        out: entry.out,
                    })
                    .collect(),
                objective: cut_chars(hud.objective, INTRO_CHARS),
            });
            self.outbox.push(Outgoing::RoundHud { player, view });
        }
    }

    fn set_round_series(&mut self, player: PlayerId, series: Option<client::RoundSeries>) {
        if self.message_to(player) {
            let view = series.map(|series| RoundSeriesView {
                best_of: series.best_of,
                round: series.round,
                sides: series
                    .sides
                    .into_iter()
                    .take(SERIES_SIDES)
                    .map(|side| SeriesSideView {
                        label: cut_chars(side.label, SIDEBAR_CHARS),
                        wins: side.wins,
                        color: side.color & 0xFF_FFFF,
                        you: side.you,
                        won: side.won,
                    })
                    .collect(),
                over: series.over,
            });
            self.outbox.push(Outgoing::RoundSeries { player, view });
        }
    }

    fn set_round_results(&mut self, player: PlayerId, results: Option<client::RoundResults>) {
        if self.message_to(player) {
            let view = results.map(|results| RoundResultsView {
                title: cut_chars(results.title, SIDEBAR_CHARS),
                verdict: match results.verdict {
                    client::Verdict::Victory => RoundVerdict::Victory,
                    client::Verdict::Defeat => RoundVerdict::Defeat,
                    client::Verdict::Draw => RoundVerdict::Draw,
                    client::Verdict::Over => RoundVerdict::Over,
                },
                rows: results
                    .rows
                    .into_iter()
                    .take(RESULT_ROWS)
                    .map(|row| ResultRowView {
                        placement: row.placement,
                        name: cut_chars(row.name, SIDEBAR_CHARS),
                        score: cut_chars(row.score, RESULT_CHARS),
                        stat: cut_chars(row.stat, SIDEBAR_CHARS),
                        color: row.color & 0xFF_FFFF,
                        you: row.you,
                    })
                    .collect(),
                shards: results.shards,
                again: results.again,
                players: results.players,
                chosen: results.chosen,
                seconds: results.seconds,
                progress: None,
            });
            self.outbox.push(Outgoing::RoundResults { player, view });
        }
    }

    fn set_boss_bar(&mut self, player: PlayerId, bar: Option<client::BossBar>) {
        if self.message_to(player) {
            let view = bar.map(|bar| ModBossBarView {
                title: lang_text(bar.title),
                fraction: finite_or(bar.fraction, 0.0).clamp(0.0, 1.0),
                colour: match bar.colour {
                    client::BossColour::Braise => BossBarColour::Braise,
                    client::BossColour::Givre => BossBarColour::Givre,
                    client::BossColour::Neutral => BossBarColour::Neutral,
                },
                music: bar.music,
            });
            self.outbox.push(Outgoing::BossBar { player, view });
        }
    }

    fn set_spectating(&mut self, player: PlayerId, players: Option<Vec<client::WatchedPlayer>>) {
        if self.message_to(player) {
            let view = players.map(|players| {
                players
                    .into_iter()
                    .take(WATCHED_PLAYERS)
                    .map(|watched| WatchedPlayerView {
                        id: watched.id,
                        name: cut_chars(watched.name, SIDEBAR_CHARS),
                        color: watched.color & 0xFF_FFFF,
                    })
                    .collect()
            });
            self.outbox.push(Outgoing::Spectating { player, view });
        }
    }

    fn set_camera_shot(&mut self, player: PlayerId, shot: Option<client::CameraShot>) {
        if self.message_to(player) {
            let view = shot.and_then(camera_shot);
            self.outbox.push(Outgoing::CameraShot { player, view });
        }
    }

    fn set_replay(&mut self, player: PlayerId, replay: Option<client::Replay>) {
        if self.message_to(player) {
            let view = replay.and_then(|replay| {
                let speed = Some(replay.speed).filter(|s| s.is_finite())?;
                Some(ReplayView {
                    // the ticks of the world: `flush_system` makes them the real-time ticks the
                    // clients know
                    from: replay.start.min(replay.end),
                    to: replay.end.max(replay.start),
                    speed: speed.clamp(0.1, 4.0),
                    focus: replay.focus.into_iter().take(WATCHED_PLAYERS).collect(),
                    passes: replay.passes.clamp(1, 10),
                    votes: replay.votes,
                    voters: replay.voters,
                    voted: replay.voted,
                    caption: lang_text(replay.caption),
                })
            });
            self.outbox.push(Outgoing::Replay { player, view });
        }
    }

    fn set_shop(&mut self, player: PlayerId, shop: Option<client::Shop>) {
        if self.message_to(player) {
            let view = shop.and_then(shop_view);
            self.outbox.push(Outgoing::Shop { player, view });
        }
    }
}

/// What a call of `network` answers off the official network.
const UNAVAILABLE: &str = "unavailable";

impl HostState {
    /// The link to the hub, or `unavailable`.
    fn network(&self) -> Result<&NetworkHandle, String> {
        self.network.as_ref().ok_or_else(|| UNAVAILABLE.to_string())
    }

    /// `set-phase` and `set-phase-max`: the phase, the players connected now (no bot) and the
    /// most the round takes, when the mod says.
    fn send_phase(&self, phase: network::Phase, max_players: Option<u32>) -> Result<(), String> {
        let phase = match phase {
            network::Phase::Waiting => NetworkPhase::Waiting,
            network::Phase::Playing => NetworkPhase::Playing,
            network::Phase::Ending => NetworkPhase::Ending,
        };
        // the players, not the bots nor the habitants: the hub counts those apart
        let humans = (self.world.players.keys())
            .filter(|&&player| !crate::bots::is_bot(player))
            .count();
        let players = u32::try_from(humans).unwrap_or(u32::MAX);
        self.network()?.set_phase(phase, players, max_players)
    }

    /// The account of the connected `player`, or why none.
    fn account_of(&self, player: PlayerId) -> Result<uuid::Uuid, String> {
        if !self.world.players.contains_key(&player) {
            return Err(format!("no player {player} is connected"));
        }
        self.world
            .accounts
            .get(&player)
            .copied()
            .ok_or_else(|| format!("the player {player} has no account of the hub"))
    }
}

impl network::Host for HostState {
    fn instance(&mut self) -> Option<network::InstanceKind> {
        Some(match self.network.as_ref()?.instance() {
            NetworkInstance::Lobby => network::InstanceKind::Lobby,
            NetworkInstance::Game(game) => network::InstanceKind::Game(game.clone()),
        })
    }

    fn bench(&mut self) -> bool {
        self.network.as_ref().is_some_and(NetworkHandle::bench)
    }

    fn queue(&mut self, player: PlayerId, game: String) -> Result<(), String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        if !is_game_id(&game) {
            return Err(format!("{game} is not the id of a game"));
        }
        let account = self.account_of(player)?;
        handle.place(&self.pack, player, account, Some(game))
    }

    fn to_lobby(&mut self, player: PlayerId) -> Result<(), String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        let account = self.account_of(player)?;
        handle.place(&self.pack, player, account, None)
    }

    fn set_phase(&mut self, phase: network::Phase) -> Result<(), String> {
        self.require(NETWORK)?;
        self.send_phase(phase, None)
    }

    fn set_phase_max(&mut self, phase: network::Phase, max_players: u32) -> Result<(), String> {
        self.require(NETWORK)?;
        self.send_phase(phase, Some(max_players))
    }

    fn report(&mut self, results: Vec<network::GameResult>) -> Result<(), String> {
        self.report_stats(results, Vec::new())
    }

    fn report_stats(
        &mut self,
        results: Vec<network::GameResult>,
        stats: Vec<network::RoundStat>,
    ) -> Result<(), String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        let account_of = |account: &str| {
            uuid::Uuid::parse_str(account)
                .map_err(|_| format!("{account} is not the uuid of an account"))
        };
        let mut results = results
            .into_iter()
            .map(|result| {
                Ok(GameResult {
                    account: account_of(&result.account)?,
                    placement: result.placement,
                    won: result.won,
                    score: result.score,
                    time_ms: result.time_ms,
                    stats: Default::default(),
                    skin: None,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        for stat in stats {
            let named = (1..=32).contains(&stat.name.len())
                && stat
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_');
            if !named {
                return Err(format!("{} is not the name of a stat", stat.name));
            }
            let account = account_of(&stat.account)?;
            let result = results
                .iter_mut()
                .find(|result| result.account == account)
                .ok_or_else(|| format!("{account} has no result"))?;
            if result.stats.len() >= RESULT_STATS && !result.stats.contains_key(&stat.name) {
                return Err(format!("{account} has more than {RESULT_STATS} stats"));
            }
            result.stats.insert(stat.name, stat.value);
        }
        // the skin each player still here wears, for its statue in the Hall of Records
        for (player, account) in &self.world.accounts {
            let Some(result) = results.iter_mut().find(|result| result.account == *account) else {
                continue;
            };
            if let Some(PlayerSkin::BuiltIn(name)) =
                self.world.players.get(player).map(|player| &player.skin)
            {
                result.skin = Some(name.clone());
            }
        }
        handle.report(&self.pack, results)
    }

    fn profile(&mut self, player: PlayerId) -> Result<(), String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        let account = self.account_of(player)?;
        handle.profile(&self.pack, player, account)
    }

    fn games(&mut self) -> Result<(), String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        handle.games(&self.pack)
    }

    fn save_ghost(
        &mut self,
        ghost: u64,
        course: String,
        account: String,
        time_ms: u64,
    ) -> Result<(), String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        if !is_course_id(&course) {
            return Err(format!("{course} is not the id of a course"));
        }
        let account = uuid::Uuid::parse_str(&account)
            .map_err(|_| format!("{account} is not the uuid of an account"))?;
        let (ghost, _) = self
            .world
            .ghosts
            .get(ghost)
            .ok_or_else(|| format!("no ghost {ghost} is held"))?;
        let bytes = crate::ghosts::encode(ghost);
        handle.save_ghost(&self.pack, course, account, time_ms, &bytes)
    }

    fn load_ghost(&mut self, course: String, account: Option<String>) -> Result<u64, String> {
        self.require(NETWORK)?;
        let handle = self.network()?.clone();
        if !is_course_id(&course) {
            return Err(format!("{course} is not the id of a course"));
        }
        let account = account
            .map(|account| {
                uuid::Uuid::parse_str(&account)
                    .map_err(|_| format!("{account} is not the uuid of an account"))
            })
            .transpose()?;
        handle.load_ghost(&self.pack, course, account)
    }

    fn start_night(&mut self, player: PlayerId) -> Result<(), String> {
        self.require(NETWORK)?;
        self.network()?;
        self.account_of(player)?;
        self.outbox.push(Outgoing::StartNight { player });
        Ok(())
    }

    fn open_screen(&mut self, player: PlayerId, screen: String) -> Result<(), String> {
        self.require(NETWORK)?;
        self.network()?;
        self.account_of(player)?;
        if !SCREENS.contains(&screen.as_str()) {
            return Err(format!("there is no screen {screen}"));
        }
        self.outbox.push(Outgoing::OpenScreen { player, screen });
        Ok(())
    }

    fn set_hall(&mut self, plinths: Vec<network::Plinth>) -> Result<(), String> {
        self.require(NETWORK)?;
        if self.network()?.instance() != &NetworkInstance::Lobby {
            return Err("the Hall of Records stands in the lobby only".to_string());
        }
        if plinths.len() > HALL_PLINTHS {
            return Err(format!("more than {HALL_PLINTHS} plinths"));
        }
        let plinths = plinths
            .into_iter()
            .map(|plinth| {
                let (Some(at), true) = (point(plinth.at), plinth.yaw.is_finite()) else {
                    return Err("a plinth is not finite".to_string());
                };
                Ok(HallPlinth {
                    at,
                    yaw: plinth.yaw.to_radians().rem_euclid(std::f32::consts::TAU),
                    slot: match plinth.slot {
                        network::HallSlot::GameRecord(game) => HallSlot::Record(game),
                        network::HallSlot::Crown(rank) => HallSlot::Crown(rank),
                    },
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.outbox.push(Outgoing::SetHall(plinths));
        Ok(())
    }

    fn season(&mut self) -> Option<network::SeasonWeek> {
        let season = self.network.as_ref()?.season()?;
        Some(network::SeasonWeek {
            number: season.number,
            week: season.week,
            featured: season.featured,
        })
    }

    fn habitants_policy(&mut self) -> network::HabitantPolicy {
        let policy = self
            .network
            .as_ref()
            .map(NetworkHandle::habitants_policy)
            .unwrap_or_default();
        network::HabitantPolicy {
            enabled: policy.enabled,
            population_factor: if policy.population_factor.is_finite() {
                policy.population_factor.clamp(0.0, 3.0)
            } else {
                1.0
            },
            excluded: policy.excluded,
        }
    }

    fn report_habitants(&mut self, ids: Vec<u32>) {
        if !self.granted(NETWORK) {
            return;
        }
        if let Some(network) = &self.network {
            network.report_habitants(ids);
        }
    }
}

impl ghosts::Host for HostState {
    fn record_start(&mut self, player: PlayerId) -> bool {
        if !self.granted(GHOSTS) {
            return false;
        }
        let world = &mut self.world;
        match world.players.get(&player) {
            Some(player) => {
                world.ghosts.record_start(player);
                true
            }
            None => false,
        }
    }

    fn record_last(&mut self, player: PlayerId, ticks: u32) -> bool {
        if !self.granted(GHOSTS) {
            return false;
        }
        let world = &mut self.world;
        match world.players.get(&player) {
            Some(player) => {
                world.ghosts.record_last(player, ticks);
                true
            }
            None => false,
        }
    }

    fn record_stop(&mut self, player: PlayerId) -> Option<u64> {
        if !self.granted(GHOSTS) {
            return None;
        }
        let world = &mut self.world;
        world.ghosts.record_stop(player, world.players.get(&player))
    }

    fn info(&mut self, ghost: u64) -> Option<ghosts::GhostInfo> {
        let (ghost, bytes) = self.world.ghosts.get(ghost)?;
        Some(ghosts::GhostInfo {
            name: ghost.name.clone(),
            ticks: ghost.samples.len() as u32,
            bytes: bytes as u32,
        })
    }

    fn time_near(&mut self, ghost: u64, at: WitVec3) -> Option<u32> {
        let at = vec3(at);
        if !at.is_finite() {
            return None;
        }
        self.world.ghosts.get(ghost)?.0.time_near(at)
    }

    /// A message a tick to each viewer while it plays, which the quota of the call counts once.
    fn play(
        &mut self,
        viewers: Vec<PlayerId>,
        ghost: u64,
        start_tick: i32,
        options: ghosts::PlayOptions,
    ) -> Option<u64> {
        if !self.granted(GHOSTS) || !self.spent.spend(Quota::Messages) {
            return None;
        }
        self.world
            .ghosts
            .play(&viewers, ghost, start_tick, options.color)
    }

    /// As `play`; a speed not finite plays at 1.
    fn play_at_speed(
        &mut self,
        viewers: Vec<PlayerId>,
        ghost: u64,
        start_tick: i32,
        options: ghosts::PlayOptions,
        speed: f32,
    ) -> Option<u64> {
        if !self.granted(GHOSTS) || !self.spent.spend(Quota::Messages) {
            return None;
        }
        let speed = finite_or(speed, 1.0);
        self.world
            .ghosts
            .play_at_speed(&viewers, ghost, start_tick, options.color, speed)
    }

    /// As `play_at_speed`, drawn as the player itself, with the blocks around it as they were.
    fn play_replay(
        &mut self,
        viewers: Vec<PlayerId>,
        ghost: u64,
        start_tick: i32,
        options: ghosts::PlayOptions,
        speed: f32,
    ) -> Option<u64> {
        if !self.granted(GHOSTS) || !self.spent.spend(Quota::Messages) {
            return None;
        }
        let speed = finite_or(speed, 1.0);
        let world = &mut self.world;
        world.ghosts.play_replay(
            &viewers,
            ghost,
            start_tick,
            options.color,
            speed,
            &mut world.chunks,
        )
    }

    fn stop(&mut self, playback: u64) {
        if !self.granted(GHOSTS) {
            return;
        }
        self.world.ghosts.stop(playback);
    }

    fn forget(&mut self, ghost: u64) {
        if !self.granted(GHOSTS) {
            return;
        }
        self.world.ghosts.forget(ghost);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::capabilities::PackCapabilities;
    use crate::mods::runtime::Terrain;
    use crate::mods::ModLimits;
    use shared::players::Player;

    /// The data of a store over a world of empty chunks around the origin, from -16 to 31.
    fn state() -> HostState {
        let terrain = Terrain::of_seed(0, &shared::world::WorldGenSettings::default());
        let mut state = HostState::new("probe", &ModLimits::default(), terrain);
        state.world.chunks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(31));
        state
    }

    #[test]
    fn a_line_of_the_language_files_is_not_cut_to_the_characters_of_the_panel() {
        let long = shared::markup::lang_line("a.key.longer.than.the.panel", &["an argument", "x"]);
        assert_eq!(sidebar_line(long.clone()), long);
        let plain = "a".repeat(SIDEBAR_CHARS + 5);
        assert_eq!(sidebar_line(plain).chars().count(), SIDEBAR_CHARS);
    }

    fn number(id: BlockId) -> u16 {
        id.index() as u16
    }

    fn at(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    fn put(state: &mut HostState, pos: BlockPos, id: BlockId) {
        state.world.chunks.fill_box(ivec(pos), ivec(pos), id);
    }

    #[test]
    fn find_nearest_gives_the_closest_of_the_listed_blocks_and_clamps_its_radius() {
        let mut state = state();
        put(&mut state, at(5, 0, 0), BlockId::Stone);
        put(&mut state, at(0, 3, 0), BlockId::Glass);
        put(&mut state, at(0, 0, -2), BlockId::Dirt);
        put(&mut state, at(30, 0, 0), BlockId::Sand);
        let from = WitVec3 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
        };
        let find = |state: &mut HostState, radius, blocks: &[BlockId]| {
            let blocks = blocks.iter().copied().map(number).collect();
            world::Host::find_nearest(state, from, radius, blocks).map(ivec)
        };

        let listed = [BlockId::Stone, BlockId::Glass];
        assert_eq!(
            find(&mut state, 10, &listed),
            Some(IVec3::new(0, 3, 0)),
            "dirt is not listed"
        );
        assert_eq!(find(&mut state, 2, &listed), None, "within the radius only");
        // 30 blocks away: past the 24 a radius is clamped to
        assert_eq!(find(&mut state, 1000, &[BlockId::Sand]), None);
        put(&mut state, at(24, 0, 0), BlockId::Sand);
        assert_eq!(
            find(&mut state, 1000, &[BlockId::Sand]),
            Some(IVec3::new(24, 0, 0))
        );
    }

    #[test]
    fn find_in_box_stops_at_its_limit() {
        let mut state = state();
        state
            .world
            .chunks
            .fill_box(IVec3::ZERO, IVec3::new(9, 0, 9), BlockId::Stone);
        let stone = vec![number(BlockId::Stone)];
        let area = Region {
            min: at(9, 0, 9),
            max: at(0, 0, 0),
        };

        let find = |state: &mut HostState, limit| -> Vec<IVec3> {
            let found = world::Host::find_in_box(state, area, stone.clone(), limit);
            found.into_iter().map(ivec).collect()
        };
        let all = find(&mut state, 1000);
        assert_eq!(all.len(), 100, "the corners may come in any order");
        assert_eq!(all[0], IVec3::ZERO);
        assert_eq!(find(&mut state, 7), all[..7]);
        assert_eq!(find(&mut state, u32::MAX).len(), 100);

        // A box of more cells than are read: 1024 a step along x, so past x = 255 it stops
        for chunk_x in 0..=17 {
            for (y, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let chunk_pos = IVec3::new(chunk_x, y, z);
                if !state.world.chunks.is_chunk_loaded(chunk_pos) {
                    state
                        .world
                        .chunks
                        .insert_chunk(chunk_pos, Default::default());
                }
            }
        }
        put(&mut state, at(255, 31, 31), BlockId::Glass);
        put(&mut state, at(256, 0, 0), BlockId::Glass);
        let glass = vec![number(BlockId::Glass)];
        let long = Region {
            min: at(0, 0, 0),
            max: at(270, 31, 31),
        };
        let found = world::Host::find_in_box(&mut state, long, glass, u32::MAX);
        assert_eq!(
            found.into_iter().map(ivec).collect::<Vec<_>>(),
            [IVec3::new(255, 31, 31)]
        );
    }

    #[test]
    fn flood_remove_takes_the_connected_cells_only_and_at_most_its_limit() {
        let mut state = state();
        // the seal: a 3x3 disc, and one cell two cells away from it
        let seal = BlockId::Stone;
        state
            .world
            .chunks
            .fill_box(IVec3::ZERO, IVec3::new(2, 0, 2), seal);
        put(&mut state, at(4, 0, 0), seal);
        put(&mut state, at(1, 1, 1), BlockId::Glass);
        state.world.chunks.take_changed_blocks();

        let removed = world::Host::flood_remove(&mut state, at(1, 0, 1), vec![number(seal)], 4096);

        assert_eq!(removed, 9);
        let block = |state: &HostState, x, y, z| {
            state
                .world
                .chunks
                .get_block(IVec3::new(x, y, z))
                .map(|b| b.id)
        };
        assert_eq!(block(&state, 0, 0, 0), None);
        assert_eq!(block(&state, 4, 0, 0), Some(seal), "the far one stays");
        assert_eq!(block(&state, 1, 1, 1), Some(BlockId::Glass), "not listed");
        assert_eq!(state.world.chunks.take_changed_blocks().len(), 9, "logged");

        // A wall of 48x48x3 cells, of which 4096 at most go
        state
            .world
            .chunks
            .fill_box(IVec3::new(-16, -16, 0), IVec3::new(31, 31, 2), seal);
        let removed =
            world::Host::flood_remove(&mut state, at(0, 0, 0), vec![number(seal)], u32::MAX);
        assert_eq!(removed, FLOOD_REMOVE_CELLS);
        let removed = world::Host::flood_remove(&mut state, at(0, 0, 0), vec![number(seal)], 5);
        assert_eq!(removed, 0, "where it started is gone");
    }

    #[test]
    fn take_item_takes_what_the_player_has_and_says_how_many() {
        let mut state = state();
        let mut player = Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        for (slot, nb) in [(0, 5), (4, 3)] {
            player.inventory.inner.insert(
                slot,
                ItemStack {
                    item_id: ItemId::Stone,
                    item_type: ItemId::Stone.get_default_type(),
                    nb,
                },
            );
        }
        state.world.players.insert(1, player);
        let stone = ItemId::Stone.index() as u16;
        let dirt = ItemId::Dirt.index() as u16;

        assert_eq!(players::Host::count_item(&mut state, 1, stone), 8);
        assert_eq!(players::Host::take_item(&mut state, 1, stone, 6), 6);
        assert_eq!(players::Host::count_item(&mut state, 1, stone), 2);
        assert_eq!(players::Host::take_item(&mut state, 1, stone, 10), 2);
        assert_eq!(players::Host::take_item(&mut state, 1, stone, 1), 0);
        assert_eq!(players::Host::take_item(&mut state, 1, dirt, 1), 0);
        assert_eq!(
            players::Host::take_item(&mut state, 2, stone, 1),
            0,
            "no such player"
        );
        assert!(state.world.players[&1].inventory.inner.is_empty());
    }

    #[test]
    fn a_list_of_a_million_numbers_costs_its_length_once_per_query() {
        let mut state = state();
        put(&mut state, at(5, 5, 5), BlockId::Glass);
        // a number of no block, a million times, then glass
        let mut blocks = vec![60_000; 1_000_000];
        blocks.push(number(BlockId::Glass));
        // every loaded cell, 48 cubed
        let area = Region {
            min: at(-16, -16, -16),
            max: at(31, 31, 31),
        };
        let from = WitVec3 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
        };
        let start = std::time::Instant::now();

        let found = world::Host::find_in_box(&mut state, area, blocks.clone(), 1024);
        let nearest = world::Host::find_nearest(&mut state, from, 24, blocks.clone());
        let removed = world::Host::flood_remove(&mut state, at(5, 5, 5), blocks, 4096);

        let found: Vec<IVec3> = found.into_iter().map(ivec).collect();
        assert_eq!(found, [IVec3::new(5, 5, 5)]);
        assert_eq!(nearest.map(ivec), Some(IVec3::new(5, 5, 5)));
        assert_eq!(removed, 1);
        let took = start.elapsed();
        assert!(
            took.as_secs_f32() < 2.0,
            "{took:?}: once per cell, it took minutes"
        );
    }

    #[test]
    fn positions_at_the_edge_of_the_numbers_do_not_overflow() {
        let mut state = state();
        // a loaded chunk at the largest cell, which holds stone
        let edge = IVec3::splat(i32::MAX);
        let chunk_pos = global_block_to_chunk_pos(&edge);
        state
            .world
            .chunks
            .insert_chunk(chunk_pos, Default::default());
        state.world.chunks.fill_box(edge, edge, BlockId::Stone);
        let stone = vec![number(BlockId::Stone)];
        let far = |x: f32| WitVec3 { x, y: x, z: x };

        for x in [3e9, i32::MAX as f32, -3e9, i32::MIN as f32] {
            let found = world::Host::find_nearest(&mut state, far(x), 24, stone.clone());
            assert!(found.is_none(), "{x}");
        }
        let removed = world::Host::flood_remove(&mut state, block_pos(edge), stone.clone(), 10);
        assert_eq!(removed, 0, "past the world, nothing is loaded");
        let corner = Region {
            min: at(i32::MAX - 3, i32::MAX - 3, i32::MAX - 3),
            max: block_pos(edge),
        };
        assert!(world::Host::find_in_box(&mut state, corner, stone.clone(), 10).is_empty());
        assert_eq!(world::Host::get_block(&mut state, block_pos(edge)), AIR);
        assert!(!world::Host::is_loaded(&mut state, block_pos(edge)));
        assert!(!world::Host::set_block(&mut state, block_pos(edge), AIR));
        let min = at(i32::MIN, i32::MIN, i32::MIN);
        assert_eq!(world::Host::flood_remove(&mut state, min, stone, 10), 0);
        let _ = terrain::Host::surface_height(&mut state, i32::MAX, i32::MIN);

        // the edge of the world itself is within it
        let last = IVec3::splat(WORLD_EXTENT);
        state
            .world
            .chunks
            .insert_chunk(global_block_to_chunk_pos(&last), Default::default());
        state.world.chunks.fill_box(last, last, BlockId::Stone);
        let stone = vec![number(BlockId::Stone)];
        assert_eq!(
            world::Host::flood_remove(&mut state, block_pos(last), stone, 10),
            1
        );
    }

    #[test]
    fn reserved_gives_the_boxes_of_the_terrain() {
        let mut state = state();
        let noises = std::sync::Arc::new(shared::world::TerrainNoises::new(0));
        let lair = (IVec3::new(-36, -100, 200), IVec3::new(36, -46, 272));
        state.terrain = Terrain::new(0, noises, -64, vec![lair]);
        let boxes = terrain::Host::reserved(&mut state);
        let corners: Vec<(IVec3, IVec3)> = boxes
            .into_iter()
            .map(|region| (ivec(region.min), ivec(region.max)))
            .collect();
        assert_eq!(corners, [lair]);
    }

    fn sheep() -> u16 {
        content().mob_named("sheep").expect("a sheep").index() as u16
    }

    #[test]
    fn a_spawn_or_a_drop_at_a_nan_or_in_unloaded_ground_does_nothing() {
        let mut state = state();
        let nan = WitVec3 {
            x: f32::NAN,
            y: 1.0,
            z: 1.0,
        };
        let unloaded = WitVec3 {
            x: 1000.5,
            y: 1.0,
            z: 1.0,
        };
        let here = WitVec3 {
            x: 1.5,
            y: 1.0,
            z: 1.5,
        };
        let stone = ItemId::Stone.index() as u16;

        for at in [nan, unloaded] {
            assert!(mobs::Host::spawn(&mut state, sheep(), at).is_none());
            world::Host::drop_item(&mut state, stone, 1, at);
        }
        assert!(state.world.mobs.is_empty());
        assert!(state.world.dropped_items.to_saved().is_empty());

        assert!(mobs::Host::spawn(&mut state, sheep(), here).is_some());
        world::Host::drop_item(&mut state, stone, 1, here);
        assert_eq!(state.world.mobs.len(), 1);
        assert_eq!(state.world.dropped_items.to_saved().len(), 1);
    }

    #[test]
    fn a_mod_spawns_a_guardian_but_never_the_boss() {
        let mut state = state();
        let kind = |name| content().mob_named(name).expect("a mob").index() as u16;
        let here = WitVec3 {
            x: 1.5,
            y: 1.0,
            z: 1.5,
        };
        assert!(mobs::Host::spawn(&mut state, kind("ember_mother"), here).is_none());
        let king = mobs::Host::spawn(&mut state, kind("hollow_king"), here).unwrap();
        let health = mobs::Host::health(&mut state, king).unwrap();
        assert!(health.health > 0 && health.health == health.max);
        assert_eq!(state.world.mobs.len(), 1);
    }

    #[test]
    fn a_mod_pins_a_mob_and_unpins_it() {
        let mut state = state();
        let kind = |name| content().mob_named(name).expect("a mob").index() as u16;
        let here = WitVec3 {
            x: 1.5,
            y: 1.0,
            z: 1.5,
        };
        let host = mobs::Host::spawn(&mut state, kind("librarian"), here).unwrap();
        assert!(mobs::Host::pin(&mut state, host, true));
        assert!(state.world.mobs[&mob_id(host)].pinned);
        assert!(mobs::Host::pin(&mut state, host, false));
        assert!(!state.world.mobs[&mob_id(host)].pinned);
        mobs::Host::remove(&mut state, host);
        assert!(!mobs::Host::pin(&mut state, host, true), "gone");
    }

    #[test]
    fn a_rail_is_laid_in_its_shape_and_a_curved_powered_one_is_refused() {
        let mut state = state();
        let shape = world::RailShape::NorthEast;
        assert!(world::Host::set_rail(&mut state, at(2, 1, 2), shape, false));
        let rail = *state.world.chunks.get_block(IVec3::new(2, 1, 2)).unwrap();
        assert_eq!(rail.id, BlockId::Rail);
        assert_eq!(shared::world::rails::shape(&rail), RailShape::NorthEast);

        let slope = world::RailShape::AscendingWest;
        assert!(world::Host::set_rail(&mut state, at(3, 1, 2), slope, true));
        let powered = *state.world.chunks.get_block(IVec3::new(3, 1, 2)).unwrap();
        assert_eq!(powered.id, BlockId::PoweredRail);
        assert_eq!(
            shared::world::rails::shape(&powered),
            RailShape::AscendingWest
        );
        // a powered rail is never curved, and the world must be loaded
        assert!(!world::Host::set_rail(&mut state, at(4, 1, 2), shape, true));
        assert!(!world::Host::set_rail(
            &mut state,
            at(1000, 1, 2),
            slope,
            false
        ));
        assert!(state.world.chunks.get_block(IVec3::new(4, 1, 2)).is_none());
    }

    #[test]
    fn a_zipline_is_strung_between_two_posts_in_sight_once() {
        let mut state = state();
        let post = BlockData::new(BlockId::ZiplinePost, BlockDirection::Front);
        let (a, b) = (IVec3::new(0, 10, 0), IVec3::new(20, 6, 0));
        for cell in [a, b] {
            state.world.chunks.set_block(cell, post);
        }
        let pos = |cell: IVec3| at(cell.x, cell.y, cell.z);
        assert!(world::Host::string_zipline(&mut state, pos(a), pos(b)));
        assert!(state
            .world
            .chunks
            .ziplines()
            .contains(&zipline::Zipline::new(a, b)));
        // strung already: still there, once
        assert!(world::Host::string_zipline(&mut state, pos(b), pos(a)));
        assert_eq!(state.world.chunks.ziplines().iter().count(), 1);
        // no post, a block in the way, or a chunk not loaded
        assert!(!world::Host::string_zipline(
            &mut state,
            pos(a),
            at(20, 6, 5)
        ));
        let c = IVec3::new(0, 10, 20);
        state.world.chunks.set_block(c, post);
        state.world.chunks.set_block(
            IVec3::new(0, 10, 10),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        assert!(!world::Host::string_zipline(&mut state, pos(a), pos(c)));
        assert!(!world::Host::string_zipline(
            &mut state,
            pos(a),
            at(1000, 10, 0)
        ));
    }

    #[test]
    fn a_player_rides_a_minecart_once_and_not_a_sheep() {
        let mut state = state();
        let kind = |name| content().mob_named(name).expect("a mob").index() as u16;
        let here = WitVec3 {
            x: 1.5,
            y: 1.0,
            z: 1.5,
        };
        let cart = mobs::Host::spawn(&mut state, kind("minecart"), here).unwrap();
        let sheep = mobs::Host::spawn(&mut state, kind("sheep"), here).unwrap();
        let player = Player::new(
            1,
            "steve".into(),
            Vec3::new(5.0, 2.0, 5.0),
            Default::default(),
        );
        state.world.players.insert(1, player);

        assert!(!mobs::Host::ride(&mut state, sheep, 1), "no seat");
        assert!(!mobs::Host::ride(&mut state, cart, 2), "nobody");
        assert!(mobs::Host::ride(&mut state, cart, 1));
        let riding = state.world.players[&1].riding.expect("seated");
        assert_eq!(riding.mob, mob_id(cart));
        // seated where the minecart is, and seated again it stays so
        let seat = state.world.mobs[&mob_id(cart)].position + riding.seat_offset();
        assert!(state.world.players[&1].position.distance(seat) < 1e-4);
        assert!(mobs::Host::ride(&mut state, cart, 1));
        mobs::Host::remove(&mut state, cart);
        assert!(!mobs::Host::ride(&mut state, cart, 1), "gone");
    }

    #[test]
    fn a_sound_of_a_nan_is_not_sent_and_its_volume_is_finite() {
        let mut state = state();
        let at = WitVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        for volume in [f32::NAN, f32::INFINITY, 2.0, -1.0] {
            client::Host::play_sound(&mut state, "ui/depth".into(), at, volume);
        }
        let nan = WitVec3 { x: f32::NAN, ..at };
        client::Host::play_sound(&mut state, "ui/depth".into(), nan, 1.0);

        let volumes: Vec<f32> = state
            .outbox
            .iter()
            .map(|outgoing| match outgoing {
                Outgoing::Sound { volume, .. } => *volume,
                _ => panic!("a sound"),
            })
            .collect();
        assert_eq!(volumes, [0.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn what_leaves_the_sandbox_in_a_tick_stops_at_its_quotas_and_texts_are_cut() {
        let mut state = state();
        let mut player = Player::new(
            1,
            "steve".into(),
            Vec3::new(1.5, 1.0, 1.5),
            Default::default(),
        );
        // a full backpack: what `give-item` gives is dropped
        for slot in 0..MAX_INVENTORY_SLOTS {
            player.inventory.inner.insert(
                slot,
                ItemStack {
                    item_id: ItemId::Dirt,
                    item_type: ItemId::Dirt.get_default_type(),
                    nb: ItemId::Dirt.get_max_stack(),
                },
            );
        }
        state.world.players.insert(1, player);
        let here = WitVec3 {
            x: 1.5,
            y: 1.0,
            z: 1.5,
        };
        let stone = ItemId::Stone.index() as u16;
        let long = "é".repeat(1000);

        for _ in 0..1000 {
            players::Host::tell(&mut state, 1, long.clone());
            mobs::Host::spawn(&mut state, sheep(), here);
            world::Host::drop_item(&mut state, stone, 1, here);
            players::Host::give_item(&mut state, 1, stone, 1);
            log::Host::log(&mut state, log::Level::Info, long.clone());
        }

        assert_eq!(state.outbox.len(), MESSAGES_PER_TICK as usize);
        let Outgoing::Tell { text, .. } = &state.outbox[0] else {
            panic!("a line");
        };
        assert_eq!(
            text.len(),
            TEXT_BYTES,
            "cut between two characters of 2 bytes"
        );
        assert_eq!(state.world.mobs.len(), SPAWNS_PER_TICK as usize);
        let dropped = state.world.dropped_items.to_saved().len();
        assert_eq!(dropped, DROPPED_STACKS_PER_TICK as usize);
        assert_eq!(
            state.spent.over().as_deref(),
            Some("128 messages, 64 spawns, 64 dropped stacks, 100 log lines")
        );

        let mut state = self::state();
        client::Host::show_title(&mut state, 1, long.clone(), long);
        client::Host::play_sound(&mut state, "a".repeat(100), here, 1.0);
        let [Outgoing::Title {
            title, subtitle, ..
        }, Outgoing::Sound { name, .. }] = &state.outbox[..]
        else {
            panic!("a title and a sound");
        };
        assert_eq!((title.len(), subtitle.len()), (TITLE_BYTES, TITLE_BYTES));
        assert_eq!(name.len(), SOUND_NAME_BYTES);
        assert_eq!(state.spent.over(), None);
    }

    fn region(min: BlockPos, max: BlockPos) -> Region {
        Region { min, max }
    }

    #[test]
    fn fill_and_copy_write_loaded_cells_within_their_box_and_the_quota_of_the_tick() {
        let mut state = state();
        let stone = number(BlockId::Stone);
        // 8 cells, 2 of them past the loaded chunks (x below -16): 6 written
        assert_eq!(
            world::Host::fill(&mut state, region(at(-15, 0, 0), at(-18, 1, 0)), stone),
            4
        );
        assert_eq!(
            world::Host::fill(&mut state, region(at(0, 0, 0), at(1, 1, 1)), stone),
            8
        );
        assert_eq!(
            state.world.chunks.get_block(IVec3::ONE).unwrap().id,
            BlockId::Stone
        );
        assert_eq!(
            world::Host::fill(&mut state, region(at(0, 0, 0), at(1, 1, 1)), 60_000),
            0,
            "no such block"
        );
        // a copy reads the whole box before it writes, so that the two may overlap
        put(&mut state, at(2, 0, 0), BlockId::Dirt);
        assert_eq!(
            world::Host::copy(&mut state, region(at(0, 0, 0), at(2, 0, 0)), at(1, 0, 0)),
            3
        );
        let id = |state: &HostState, x| {
            state
                .world
                .chunks
                .get_block(IVec3::new(x, 0, 0))
                .map(|b| b.id)
        };
        assert_eq!(
            [id(&state, 0), id(&state, 1), id(&state, 2), id(&state, 3)],
            [
                Some(BlockId::Stone),
                Some(BlockId::Stone),
                Some(BlockId::Stone),
                Some(BlockId::Dirt)
            ]
        );
        assert_eq!(
            world::Host::fill(&mut state, region(at(0, 0, 0), at(3, 0, 0)), AIR),
            4
        );
        assert!(
            state.world.chunks.get_block(IVec3::ZERO).is_none(),
            "air removes"
        );
        // a box past the cells of a call is refused whole
        let big = region(at(-16, -16, -16), at(31, 31, 31));
        assert_eq!(world::Host::fill(&mut state, big, stone), 0);
        assert_eq!(state.spent.over(), None);

        // the cells of the tick: 4 boxes of 32 768, then nothing
        let mut state = self::state();
        let full = region(at(-16, -16, -16), at(15, 15, 15));
        for _ in 0..(CELLS_PER_TICK / FILL_CELLS as u32) {
            assert_eq!(
                world::Host::fill(&mut state, full, stone),
                FILL_CELLS as u32
            );
        }
        assert_eq!(
            world::Host::fill(&mut state, region(at(0, 0, 0), at(0, 0, 0)), stone),
            0
        );
        assert_eq!(
            world::Host::copy(&mut state, region(at(0, 0, 0), at(0, 0, 0)), at(1, 1, 1)),
            0
        );
        assert_eq!(state.spent.over().as_deref(), Some("131072 cells"));
    }

    #[test]
    fn the_air_moves_are_read_and_a_recharge_shows_in_them() {
        use shared::players::constants::GUST_CHARGES;
        let mut state = state();
        let mut player = Player::new(1, "steve".into(), Vec3::ONE, Default::default());
        player.on_ground = false;
        player.velocity = Vec3::new(0.0, -35.0, 0.0);
        player.footwork.slamming = true;
        player.footwork.slams = 255;
        player.footwork.gust_spent_ms = u32::MAX / 2;
        state.world.players.insert(1, player);

        let moves = players::Host::air_moves(&mut state, 1).unwrap();
        assert!(moves.slamming && !moves.on_ground);
        assert_eq!(moves.velocity.y, -35.0);
        assert_eq!(moves.slams, 255);
        assert_eq!(moves.gusts_left, 0, "every charge spent");
        assert!(
            players::Host::air_moves(&mut state, 2).is_none(),
            "not connected"
        );

        assert!(players::Host::recharge_moves(&mut state, 1));
        let moves = players::Host::air_moves(&mut state, 1).unwrap();
        assert_eq!(u32::from(moves.gusts_left), GUST_CHARGES, "every gust back");
    }

    #[test]
    fn a_launch_is_bounded_and_effects_slots_and_zones_change_the_player() {
        let mut state = state();
        let player = Player::new(
            1,
            "steve".into(),
            Vec3::new(1.5, 1.0, 1.5),
            Default::default(),
        );
        state.world.players.insert(1, player);
        let v = |x, y, z| WitVec3 { x, y, z };

        players::Host::launch(&mut state, 1, v(0.0, 10.0, 0.0));
        assert_eq!(state.world.players[&1].velocity, Vec3::new(0.0, 10.0, 0.0));
        assert!(!state.world.players[&1].on_ground);
        players::Host::launch(&mut state, 1, v(1e9, 0.0, 0.0));
        assert!(state.world.players[&1].velocity.length() <= LAUNCH_SPEED + 1e-3);
        players::Host::launch(&mut state, 1, v(f32::NAN, 0.0, 0.0));
        assert!(state.world.players[&1].velocity.is_finite());

        players::Host::add_effect(&mut state, 1, players::Effect::JumpBoost, 2, u32::MAX);
        let effect = state.world.players[&1]
            .effects
            .get(EffectKind::JumpBoost)
            .unwrap();
        assert_eq!(effect.level, 2);
        assert_eq!(effect.ticks_left, EFFECT_TICKS, "at most an hour");
        players::Host::clear_effects(&mut state, 1);
        assert!(state.world.players[&1].effects.is_empty());

        let stone = ItemId::Stone.index() as u16;
        assert!(players::Host::set_slot(&mut state, 1, 3, stone, 1000));
        let stack = state.world.players[&1].inventory.inner[&3];
        assert_eq!(
            (stack.item_id, stack.nb),
            (ItemId::Stone, ItemId::Stone.get_max_stack())
        );
        assert!(players::Host::set_slot(&mut state, 1, 3, stone, 0));
        assert!(!state.world.players[&1].inventory.inner.contains_key(&3));
        // the slot after the inventory's is the off hand
        assert!(players::Host::set_slot(&mut state, 1, 36, stone, 1));
        let held = state.world.players[&1]
            .inventory
            .off_hand()
            .map(|held| held.item);
        assert_eq!(held, Some(ItemId::Stone));
        assert!(!players::Host::set_slot(&mut state, 1, 37, stone, 1));
        assert!(
            !players::Host::set_slot(&mut state, 1, 200, stone, 1),
            "no such slot"
        );
        assert!(
            !players::Host::set_slot(&mut state, 1, 0, 60_000, 1),
            "no such item"
        );
        players::Host::select_slot(&mut state, 1, 4);
        players::Host::select_slot(&mut state, 1, 9);
        assert_eq!(
            state.world.players[&1].hotbar_slot, 4,
            "9 is past the hotbar"
        );

        // the corners of a zone in order; 128 zones at most
        let zone = region(at(5, 0, 5), at(0, 3, 0));
        players::Host::set_build_zones(&mut state, 1, Some(vec![zone; BUILD_ZONES + 8]));
        let zones = state.world.players[&1].build_zones.clone().unwrap();
        assert_eq!(zones.len(), BUILD_ZONES);
        assert_eq!(zones[0], (IVec3::ZERO, IVec3::new(5, 3, 5)));
        assert!(state.world.players[&1].may_build_at(IVec3::new(5, 3, 5)));
        assert!(!state.world.players[&1].may_build_at(IVec3::new(6, 0, 0)));
        players::Host::set_build_zones(&mut state, 1, None);
        assert_eq!(state.world.players[&1].build_zones, None);

        assert!(players::Host::teleport_facing(
            &mut state,
            1,
            v(10.0, 20.0, 30.0),
            90.0,
            120.0
        ));
        let steve = &state.world.players[&1];
        let feet = steve.position - Vec3::Y * PLAYER_HEIGHT / 2.0;
        assert!(feet.distance(Vec3::new(10.0, 20.0, 30.0)) < 1e-4);
        // a yaw of 90 looks toward -x, as the client's camera; the pitch is held short of down
        let forward = steve.camera_transform.forward();
        assert!(
            forward.x < -0.01 && forward.y < -0.99 && forward.z.abs() < 1e-3,
            "{forward}"
        );
        // and the way it looks, for a mod, follows its camera
        let look = players::Host::look(&mut state, 1).unwrap();
        assert!(
            (Vec3::new(look.x, look.y, look.z) - forward.as_vec3()).length() < 1e-5,
            "{look:?}"
        );
        assert!(players::Host::look(&mut state, 99).is_none(), "nobody");
        assert!(!players::Host::teleport_facing(
            &mut state,
            1,
            v(0.0, 0.0, 0.0),
            f32::NAN,
            0.0
        ));

        let zones_sent = state
            .outbox
            .iter()
            .filter(|out| matches!(out, Outgoing::BuildZones { .. }))
            .count();
        assert_eq!(zones_sent, 2);
        assert!(state.outbox.iter().any(|out| matches!(
            out,
            Outgoing::Look { yaw, pitch, .. }
                if (*yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5
                    && (*pitch - MAX_PITCH_DEGREES.to_radians()).abs() < 1e-5
        )));
        assert!(state
            .outbox
            .iter()
            .any(|out| matches!(out, Outgoing::SelectSlot { slot: 4, .. })));
    }

    #[test]
    fn a_bot_says_a_line_that_fits_and_no_one_else_does() {
        let mut state = state();
        let bot = crate::bots::spawn(&mut state.world, "Ada", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        let player = Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        state.world.players.insert(1, player);
        assert!(bots::Host::say(&mut state, bot, "salut".into()));
        assert!(!bots::Host::say(&mut state, 1, "salut".into()));
        assert!(!bots::Host::say(&mut state, bot, " ".into()));
        let too_long = "a".repeat(shared::messages::CHAT_MAX_MESSAGE_LENGTH + 1);
        assert!(!bots::Host::say(&mut state, bot, too_long));
        let said: Vec<_> = state
            .outbox
            .iter()
            .filter_map(|out| match out {
                Outgoing::Say { bot, text } => Some((*bot, text.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(said, vec![(bot, "salut".to_string())]);
    }

    #[test]
    fn a_cooldown_ends_at_its_tick_and_0_takes_it_away() {
        let mut state = state();
        let player = Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        state.world.players.insert(1, player);
        state.now = 100;
        let stick = ItemId::Stick.index() as u16;
        players::Host::set_cooldown(&mut state, 1, stick, 40);
        assert_eq!(state.world.mod_cooldowns[&(1, ItemId::Stick)], 140);
        players::Host::set_cooldown(&mut state, 2, stick, 40);
        assert_eq!(state.world.mod_cooldowns.len(), 1, "no such player");
        players::Host::set_cooldown(&mut state, 1, stick, 0);
        assert!(state.world.mod_cooldowns.is_empty());
        let ticks: Vec<u32> = state
            .outbox
            .iter()
            .map(|out| match out {
                Outgoing::Cooldown { ticks, .. } => *ticks,
                _ => panic!("a cooldown"),
            })
            .collect();
        assert_eq!(ticks, [40, 0]);
    }

    #[test]
    fn the_texts_of_the_language_files_and_the_colour_tags_are_cut_what_reads_counted() {
        let mut state = state();
        let text = types::LangText {
            key: "k".repeat(1000),
            args: vec!["a".repeat(1000); 20],
        };
        players::Host::tell_lang(&mut state, 1, text);
        client::Host::play_sound_for(&mut state, 1, "ui/depth".into(), f32::NAN, 9.0);
        // 80 characters that read, the tags not counted
        let tagged = "{ember}".to_owned() + &"x".repeat(100);
        client::Host::action_bar(&mut state, 1, tagged);
        let [Outgoing::LangChat { text, .. }, Outgoing::SoundHere { volume, pitch, .. }, Outgoing::ActionBar { text: bar, .. }] =
            &state.outbox[..]
        else {
            panic!("a text, a sound and a line");
        };
        assert_eq!(text.key.len(), LANG_KEY_BYTES);
        assert_eq!(text.args.len(), LANG_ARGS);
        assert!(text.args.iter().all(|arg| arg.len() == LANG_ARG_BYTES));
        assert_eq!((*volume, *pitch), (0.0, 2.0));
        assert_eq!(bar, &("{ember}".to_owned() + &"x".repeat(ACTION_BAR_CHARS)));
    }

    #[test]
    fn each_pack_reads_and_writes_only_its_own_data_on_a_player() {
        let mut state = state();
        let player = Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        state.world.players.insert(1, player);

        state.pack = "a".into();
        assert_eq!(players::Host::data_get(&mut state, 1, "score".into()), None);
        players::Host::data_set(&mut state, 1, "score".into(), "3".into()).unwrap();
        state.pack = "b".into();
        assert_eq!(players::Host::data_get(&mut state, 1, "score".into()), None);
        players::Host::data_set(&mut state, 1, "score".into(), "7".into()).unwrap();
        assert!(players::Host::data_set(&mut state, 1, "".into(), "x".into()).is_err());
        assert!(players::Host::data_set(&mut state, 2, "score".into(), "1".into()).is_err());
        assert_eq!(players::Host::data_get(&mut state, 2, "score".into()), None);
        assert!(!players::Host::data_remove(&mut state, 2, "score".into()));

        let text = ron::ser::to_string(&state.world.players[&1]).unwrap();
        let saved: Player = ron::de::from_str(&text).unwrap();
        assert_eq!(saved.mod_data_get("a", "score"), Some("3"));
        assert_eq!(saved.mod_data_get("b", "score"), Some("7"));

        assert!(players::Host::data_remove(&mut state, 1, "score".into()));
        assert_eq!(players::Host::data_get(&mut state, 1, "score".into()), None);
        state.pack = "a".into();
        assert_eq!(
            players::Host::data_get(&mut state, 1, "score".into()).as_deref(),
            Some("3"),
            "b's removal left a's key"
        );
    }

    #[test]
    fn a_pack_restricted_by_its_manifest_is_refused_the_privileged_interfaces() {
        let mut state = state();
        let player = Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        state.world.players.insert(1, player);
        state.capabilities = PackCapabilities::from_list(&["world", "players"]);

        assert_eq!(
            bots::Host::spawn(
                &mut state,
                "Ada".into(),
                WitVec3 {
                    x: 0.5,
                    y: 1.0,
                    z: 0.5
                }
            ),
            None
        );
        assert!(state.world.bots.ids().is_empty());
        assert!(!ghosts::Host::record_start(&mut state, 1));
        let err = network::Host::games(&mut state).unwrap_err();
        assert!(err.contains("\"network\" capability"), "{err}");
        assert_eq!(
            state.denied.iter().copied().collect::<Vec<_>>(),
            vec![BOTS, GHOSTS, NETWORK]
        );
        // the interfaces it was granted answer as ever
        assert_eq!(players::Host::all(&mut state), vec![1]);

        state.capabilities = PackCapabilities::from_list(&["gameplay"]);
        assert!(ghosts::Host::record_start(&mut state, 1));
        assert!(bots::Host::spawn(
            &mut state,
            "Ada".into(),
            WitVec3 {
                x: 0.5,
                y: 1.0,
                z: 0.5
            }
        )
        .is_some());
    }

    #[test]
    fn a_mod_reads_the_portals_of_a_player_and_closes_them() {
        use shared::world::{FaceDirection, Portal};
        let mut state = state();
        let portal = |owner, color, y| Portal {
            owner,
            color,
            anchor: IVec3::new(2, y, -3),
            face: FaceDirection::PlusY,
            up: FaceDirection::PlusZ,
        };
        assert!(players::Host::portals(&mut state, 1).is_empty());
        assert!(
            !players::Host::clear_portals(&mut state, 1),
            "none to close"
        );
        let portals = state.world.chunks.portals_mut();
        portals.insert(portal(1, PortalColor::Orange, 5));
        portals.insert(portal(1, PortalColor::Blue, 9));
        portals.insert(portal(2, PortalColor::Blue, 7));
        portals.take_changed();

        let seen = players::Host::portals(&mut state, 1);
        let seen: Vec<(bool, IVec3, IVec3)> = seen
            .into_iter()
            .map(|placed| (placed.orange, ivec(placed.anchor), ivec(placed.facing)))
            .collect();
        assert_eq!(
            seen,
            [
                (false, IVec3::new(2, 9, -3), IVec3::Y),
                (true, IVec3::new(2, 5, -3), IVec3::Y)
            ],
            "the blue first, facing up off a floor"
        );

        // Closed, both go and the clients are told; the other player's stays
        assert!(players::Host::clear_portals(&mut state, 1));
        assert!(players::Host::portals(&mut state, 1).is_empty());
        let portals = state.world.chunks.portals_mut();
        assert!(portals.take_changed());
        assert!(portals.get(2, PortalColor::Blue).is_some());
        assert!(!players::Host::clear_portals(&mut state, 1));
    }

    /// The searches of a mod (Skyblock's winds, the Abyss's count around a player) over a box of
    /// 64 x 64 x 64 cells, the most `find-in-box` reads, half stone and half air, for a block
    /// found in one cell only: `find-in-box` over the whole box, and `find-nearest` at its
    /// largest radius from its middle, which finds none. Run it in release:
    ///
    /// ```sh
    /// cargo test -p server --release --no-default-features bench_mod_find_in_box -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "benchmark: run it in release with --ignored"]
    fn bench_mod_find_in_box() {
        use std::time::Instant;
        let mut state = state();
        state.world.chunks = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        state
            .world
            .chunks
            .fill_box(IVec3::splat(-32), IVec3::new(31, -1, 31), BlockId::Stone);
        put(&mut state, at(30, -20, 29), BlockId::GoldBlock);
        let gold = vec![number(BlockId::GoldBlock)];
        let area = Region {
            min: at(-32, -32, -32),
            max: at(31, 31, 31),
        };
        let from = WitVec3 {
            x: -20.5,
            y: 0.5,
            z: -20.5,
        };
        let median = |run: &mut dyn FnMut()| {
            let mut samples: Vec<f64> = (0..50)
                .map(|_| {
                    let start = Instant::now();
                    run();
                    start.elapsed().as_secs_f64() * 1e6
                })
                .collect();
            samples.sort_by(f64::total_cmp);
            samples[samples.len() / 2]
        };
        let mut found = Vec::new();
        let in_box = median(&mut || {
            found = world::Host::find_in_box(&mut state, area, gold.clone(), u32::MAX);
        });
        let mut nearest = None;
        let near = median(&mut || {
            nearest =
                world::Host::find_nearest(&mut state, from, FIND_NEAREST_RADIUS, gold.clone());
        });
        assert_eq!(
            found.into_iter().map(ivec).collect::<Vec<_>>(),
            [IVec3::new(30, -20, 29)]
        );
        assert!(nearest.is_none());
        println!(
            "mod searches, a box of 64^3 cells: find-in-box {in_box:.0} µs, find-nearest (radius \
             {FIND_NEAREST_RADIUS}) {near:.0} µs"
        );
    }
}
