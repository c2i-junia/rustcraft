//! The bots: players with no connection, which a mod adds to fill a game (`bots` of the mod
//! API). A bot is a `Player` of `ServerWorldMap::players` like any other, with a skin, an
//! inventory and health, under the same rules: the clients are told of it as of a player who
//! joined, and see it move through the usual updates. It is not in the lobby (`ServerLobby`,
//! the clients connected): nothing is sent to it, it has no account, no file and no place on
//! the hub.
//!
//! Its mod gives it orders (`BotOrders`: where to go, whom to strike, what to look at, which
//! block to break or where to lay one), kept until it gives others; each tick, `bots_system`
//! makes of them the input a client would have sent, which goes through the simulation of the
//! players (`handle_player_inputs_system`) with theirs. The way to a goal is found with the
//! pathfinding of the mobs (`mob::path`), searched again as it moves or when it is stuck. A dead
//! bot comes back where it respawns after a while, as a player would click Respawn.
//!
//! Between its orders and its input stands its hand (`hand`, its `BotStyle`): an order takes
//! effect after a reaction time, the camera turns at a person's speed, goes past its target and
//! corrects, the keys go down unevenly, an idle bot fidgets. `BotStyle::exact` takes the hand
//! away, for the tests and the games that need a machine.
//!
//! The same pilot drives a player who is no bot (`Bots::pilot`): Claude, which took the hand of
//! the player who asked it to (`agent::body`). Its input is not simulated at once but handed to
//! the client of that player (`Bots::pilot_frames`), which plays it as its own and sends it
//! back as usual, so that its prediction follows.

mod hand;

use std::collections::{BTreeMap, VecDeque};

use bevy::math::bounding::BoundingVolume;
use bevy::math::{IVec3, Vec2};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{
    NetworkAction, PlayerFrameInput, PlayerId, PlayerSave, PlayerSpawnEvent, ServerToClientMessage,
};
use shared::players::inventory::InventoryAction;
use shared::players::skin::{PlayerSkin, BUILT_IN_SKINS};
use shared::players::{Player, ViewMode, PLAYER_HEIGHT};
use shared::world::{raycast, BlockHitbox, ChunkMap, CombatStyle, FaceDirectionExt, PortalColor};
use shared::{
    fixed_step_ms, MAX_INVENTORY_ACTIONS_PER_INPUT, REALTIME_TICKS_PER_SECOND, TICKS_PER_SECOND,
};

use crate::init::{RealtimeTick, ServerLobby, ServerTime};
use crate::mob::path::{self, Walker};
use crate::mob::rewind::WorldHistory;
use crate::network::broadcast_chat::{system_line, tell_players};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::simulation::PlayerInputsEvent;

pub use hand::BotStyle;
use hand::Hand;

/// The ids of the bots: `BOT_IDS` and the next `MOST_BOTS_EVER` numbers. A client whose id is
/// one of them is refused (`network::handlers`).
pub const BOT_IDS: PlayerId = 0xB07B_0700_0000_0000;
const MOST_BOTS_EVER: PlayerId = 1 << 32;
/// The most bots of a server at once.
pub const MOST_BOTS: usize = 64;
/// The longest name of a bot, in characters, its `Bot ` included.
pub const NAME_CHARS: usize = 16;
/// The ticks a dead bot waits before it respawns, with an exact style (`BotStyle::exact`); the
/// others draw theirs between `BotStyle::respawn_min_ms` and `respawn_max_ms`.
pub const RESPAWN_TICKS: u32 = TICKS_PER_SECOND as u32;
/// How near to its goal a bot stops, in blocks, across.
pub const ARRIVE_DISTANCE: f32 = 0.35;
/// Nearer than this to the player it strikes, across, a bot steps back.
const TOO_CLOSE: f32 = 0.6;
/// How much farther than where it stopped by its target the latter must go for it to walk
/// again, so that it does not start and stop at each of its moves.
const RESUME_MARGIN: f32 = 0.4;
/// The ticks between two searches of a way to the same goal.
const REPATH_TICKS: u32 = 10;
/// The ticks a bot that wants to move may stay in place before it is stuck: it jumps, and
/// searches its way again.
const STUCK_TICKS: u32 = 10;
/// How far a bot strikes, from its eyes to the centre of its target, and how far it breaks and
/// lays blocks, to the centre of the cell.
pub const STRIKE_REACH: f32 = 3.0;
pub const BLOCK_REACH: f32 = 4.5;
/// How a bot walks: two cells tall, it drops three blocks at most and opens no door.
const WALKER: Walker = Walker {
    clearance: 2,
    max_drop: 3,
    opens_doors: false,
};
/// The render distance of a bot: the chunks around it are loaded, and no more.
const RENDER_DISTANCE: u32 = 2;
/// A goal or a point to look at that moves less than this, in blocks, or a facing that turns
/// less than this, in radians, is followed at once: only a change of mind waits for the reaction
/// of the bot (`Bots::order`).
const SAME_GOAL: f32 = 3.0;
const SAME_LOOK: f32 = 2.0;
const SAME_FACING: f32 = 0.45;
/// How near to its point a bot that uses its item looks before it presses, in radians.
const USE_AIM: f32 = 0.1;
/// The most changes of mind a bot holds before it reacts to them.
const MOST_PENDING: usize = 32;

/// Whether `id` is the id of a bot.
pub fn is_bot(id: PlayerId) -> bool {
    id.wrapping_sub(BOT_IDS) < MOST_BOTS_EVER
}

/// What a bot does, until it is told something else. The default stands still.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BotOrders {
    /// Where its feet go, along a way it finds; none stands (but for `attack`).
    pub goal: Option<Vec3>,
    /// Whether it walks straight at `goal`, without a way: over gaps it jumps itself.
    pub direct: bool,
    /// Whether it sprints on its way.
    pub sprint: bool,
    /// Where it looks, when it neither strikes, breaks nor lays a block; none looks ahead.
    pub look_at: Option<Vec3>,
    /// The player it strikes once in reach, looking at it; without a goal it walks to it.
    pub attack: Option<PlayerId>,
    /// Whether it strikes at `look_at` (a mob there), the button held while in reach.
    pub strike: bool,
    /// The block it breaks, looking at it, the button held while in reach.
    pub mine: Option<IVec3>,
    /// The empty cell it lays the block in its hand in, against a block next to it, once in
    /// reach.
    pub place: Option<IVec3>,
    /// Whether it jumps each time it stands on the ground.
    pub jump: bool,
    /// Whether it sneaks.
    pub sneak: bool,
    /// Whether it holds the key of the slide and roll (`NetworkAction::SlideOrRoll`): sprinting
    /// forward on the ground it slides, and a jump in the slide is the long jump; landing hard it
    /// rolls. The moves of The Skyway are made of it.
    pub slide: bool,
    /// Whether it holds the button that uses the item in its hand (a right click) at `look_at`,
    /// or where it looks: a bow drawn while held and shot when let go, a food eaten, an item of
    /// a mod used. Pressed once it looks within a few degrees of `look_at`. `place` wins over it.
    pub use_item: bool,
    /// Whether it holds the key of the accessory of the active slot (`NetworkAction::
    /// UseAccessory`): a chain grapple thrown and held, a rune cast.
    pub use_accessory: bool,
    /// The slot of the hotbar it holds, 0 to 8; none keeps the one it holds.
    pub slot: Option<u32>,
    /// Where it looks when it neither strikes, breaks, lays a block nor looks at a point: a yaw
    /// and a pitch in radians, as `hand::rotation_of` (a yaw of 0 toward -z, a pitch down when
    /// positive). Before the way it walks: a player looks where it likes as it runs.
    pub facing: Option<(f32, f32)>,
}

/// How the orders of a bot go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BotStatus {
    /// It has no goal, or stands at it.
    pub arrived: bool,
    /// It wants to move and has not, for a while.
    pub stuck: bool,
    /// The last search found no way to its goal: it walks to the nearest cell it found, or
    /// straight at the goal.
    pub no_path: bool,
}

/// Whether `to` is a change of mind from `from`, which waits for the bot's reaction: another
/// target, block, action or slot, a goal or a point to look at that jumps far or comes or goes.
/// The rest (a goal or a point that moves a little, the keys `jump`, `sneak`, `sprint`,
/// `direct`) is the hand's, at once.
fn changes_mind(from: &BotOrders, to: &BotOrders) -> bool {
    let far = |a: Option<Vec3>, b: Option<Vec3>, most: f32| match (a, b) {
        (Some(a), Some(b)) => a.distance(b) > most,
        (a, b) => a.is_some() != b.is_some(),
    };
    from.attack != to.attack
        || from.mine != to.mine
        || from.place != to.place
        || from.strike != to.strike
        || from.use_item != to.use_item
        || from.use_accessory != to.use_accessory
        || from.slot != to.slot
        || far(from.goal, to.goal, SAME_GOAL)
        || far(from.look_at, to.look_at, SAME_LOOK)
        || !same_facing(from.facing, to.facing)
}

/// Whether two facings are the same to a bot's hand (`SAME_FACING`).
fn same_facing(a: Option<(f32, f32)>, b: Option<(f32, f32)>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let look = |(yaw, pitch)| hand::rotation_of(yaw, pitch) * Vec3::NEG_Z;
            look(a).angle_between(look(b)) <= SAME_FACING
        }
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// The orders `acting` with what of `latest` needs no reaction (`changes_mind`).
fn with_reflexes(mut acting: BotOrders, latest: &BotOrders) -> BotOrders {
    let near = |a: Option<Vec3>, b: Option<Vec3>, most: f32| match (a, b) {
        (Some(a), Some(b)) => a.distance(b) <= most,
        (a, b) => a.is_none() && b.is_none(),
    };
    if near(acting.goal, latest.goal, SAME_GOAL) {
        acting.goal = latest.goal;
    }
    if near(acting.look_at, latest.look_at, SAME_LOOK) {
        acting.look_at = latest.look_at;
    }
    acting.direct = latest.direct;
    acting.sprint = latest.sprint;
    acting.jump = latest.jump;
    acting.sneak = latest.sneak;
    acting.slide = latest.slide;
    if same_facing(acting.facing, latest.facing) {
        acting.facing = latest.facing;
    }
    acting
}

/// A bot: its orders and how they go.
#[derive(Clone, Debug, Default)]
pub struct Bot {
    /// The last orders its mod gave.
    pub orders: BotOrders,
    pub status: BotStatus,
    /// How it plays.
    pub style: BotStyle,
    /// The orders it follows: `orders` once it reacted to them (`Bots::order`).
    acting: BotOrders,
    /// The changes of mind it has yet to react to, each with the tick it does.
    pending: VecDeque<(u64, BotOrders)>,
    /// Its hand, between its orders and its input.
    hand: Hand,
    /// How it looks, when it is a habitant (`spawn_habitant`).
    pub habitant: Option<HabitantLook>,
    /// The cells its feet go through to its goal, the next first.
    path: Vec<IVec3>,
    /// The cell of the goal the way was searched for.
    path_to: Option<IVec3>,
    /// The ticks before the way is searched again.
    repath_in: u32,
    /// Where it was at the last tick, and the ticks it has not moved while it wanted to.
    last_position: Vec3,
    still_ticks: u32,
    /// The actions of its inventory still to send, as a client does: a few each input
    /// (`Bots::queue_actions`).
    actions: VecDeque<InventoryAction>,
    /// Whether it never fidgets when idle: the pilot of a player (`Bots::pilot`), whose view
    /// would shake and who would jump about while it waits.
    still_when_idle: bool,
}

/// The bots of the server, by id, and what the clients are still to be told of them.
#[derive(Default)]
pub struct Bots {
    bots: BTreeMap<PlayerId, Bot>,
    /// The number of the next bot.
    next: PlayerId,
    /// The server's tick of the last `step`.
    now: u64,
    /// The inputs of the last `step`, held for the real-time ticks until the next world tick
    /// (`bots_system`).
    held: Vec<(PlayerId, PlayerFrameInput)>,
    /// The bots added, and those removed, since the clients were last told (`bots_system`).
    pub(crate) added: Vec<PlayerId>,
    pub(crate) removed: Vec<PlayerId>,
    /// The lines of the chat to tell of the habitants that came and left, by their bot.
    pub(crate) lines: Vec<(PlayerId, Line)>,
    /// The players who are no bots driven by the pilot of a bot (`pilot`), by id.
    pilots: BTreeMap<PlayerId, Bot>,
    /// The inputs of the last `step` for the piloted players, held as `held`.
    held_pilots: Vec<(PlayerId, PlayerFrameInput)>,
    /// The inputs of the piloted players made since they were last taken, in their order, for
    /// their clients to play (`take_pilot_frames`).
    pilot_frames: Vec<(PlayerId, PlayerFrameInput)>,
}

/// A line of the chat of a habitant, as of a player: it joined, or left, by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Joined(String),
    Left(String),
}

impl Bots {
    pub fn contains(&self, id: PlayerId) -> bool {
        self.bots.contains_key(&id)
    }

    /// The ids of the bots, in order.
    pub fn ids(&self) -> Vec<PlayerId> {
        self.bots.keys().copied().collect()
    }

    pub fn len(&self) -> usize {
        self.bots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bots.is_empty()
    }

    pub fn get(&self, id: PlayerId) -> Option<&Bot> {
        self.bots.get(&id)
    }

    /// The habitants (`spawn_habitant`), by id, with how they look.
    pub fn habitants(&self) -> impl Iterator<Item = (PlayerId, &HabitantLook)> {
        self.bots
            .iter()
            .filter_map(|(&id, bot)| Some((id, bot.habitant.as_ref()?)))
    }

    /// Gives the bot `id` its orders; false when there is no such bot. A change of mind
    /// (`changes_mind`) takes effect after a reaction time of its style, the rest at once; with
    /// an exact style, all of it at once.
    pub fn order(&mut self, id: PlayerId, orders: BotOrders) -> bool {
        let now = self.now;
        Self::order_bot(self.bots.get_mut(&id), orders, now)
    }

    fn order_bot(bot: Option<&mut Bot>, orders: BotOrders, now: u64) -> bool {
        let Some(bot) = bot else {
            return false;
        };
        if bot.orders.goal != orders.goal {
            bot.status.arrived = orders.goal.is_none();
            bot.status.stuck = false;
        }
        if bot.style.exact {
            bot.pending.clear();
            bot.acting = orders.clone();
        } else {
            let decided = bot.pending.back().map_or(&bot.acting, |(_, orders)| orders);
            if changes_mind(decided, &orders) {
                // in the order they came, the last not before the one before it
                let after = bot.pending.back().map_or(now, |&(at, _)| at);
                let at = (now + bot.hand.reaction_ticks(&bot.style)).max(after);
                if bot.pending.len() >= MOST_PENDING {
                    bot.pending.pop_front();
                }
                bot.pending.push_back((at, orders.clone()));
            }
        }
        bot.orders = orders;
        true
    }

    /// Sets how the bot `id` plays (kept within sense, `BotStyle::sanitized`); false when there
    /// is no such bot. An exact style follows the last orders at once.
    pub fn set_style(&mut self, id: PlayerId, style: BotStyle) -> bool {
        let Some(bot) = self.bots.get_mut(&id) else {
            return false;
        };
        Self::restyle(bot, style);
        true
    }

    fn restyle(bot: &mut Bot, style: BotStyle) {
        bot.style = style.sanitized();
        if bot.style.exact {
            bot.pending.clear();
            bot.acting = bot.orders.clone();
        }
    }

    /// Drives the player `id`, who is no bot, standing at `position`, with the pilot of a bot of
    /// `style`, which stands still until it is given orders (`drive`): its inputs go to its
    /// client (`take_pilot_frames`). False for a bot, or one already driven.
    pub fn pilot(&mut self, id: PlayerId, position: Vec3, style: BotStyle) -> bool {
        if self.bots.contains_key(&id) || self.pilots.contains_key(&id) {
            return false;
        }
        let mut bot = Bot {
            last_position: position,
            status: BotStatus {
                arrived: true,
                ..Default::default()
            },
            hand: Hand::seeded(id),
            still_when_idle: true,
            ..Default::default()
        };
        Self::restyle(&mut bot, style);
        self.pilots.insert(id, bot);
        true
    }

    /// Stops driving the player `id`: whether it was.
    pub fn unpilot(&mut self, id: PlayerId) -> bool {
        self.held_pilots.retain(|(held, _)| *held != id);
        self.pilot_frames.retain(|(framed, _)| *framed != id);
        self.pilots.remove(&id).is_some()
    }

    /// Whether the player `id` is driven by a pilot (`pilot`).
    pub fn is_piloted(&self, id: PlayerId) -> bool {
        self.pilots.contains_key(&id)
    }

    /// The players driven by a pilot.
    pub fn piloted(&self) -> Vec<PlayerId> {
        self.pilots.keys().copied().collect()
    }

    /// The bot, or the pilot of the player, `id`.
    pub fn driver(&self, id: PlayerId) -> Option<&Bot> {
        self.bots.get(&id).or_else(|| self.pilots.get(&id))
    }

    fn driver_mut(&mut self, id: PlayerId) -> Option<&mut Bot> {
        match self.bots.get_mut(&id) {
            Some(bot) => Some(bot),
            None => self.pilots.get_mut(&id),
        }
    }

    /// Gives its orders to the bot, or to the pilot of the player, `id` (`order`).
    pub fn drive(&mut self, id: PlayerId, orders: BotOrders) -> bool {
        if self.pilots.contains_key(&id) {
            let now = self.now;
            Self::order_bot(self.pilots.get_mut(&id), orders, now)
        } else {
            self.order(id, orders)
        }
    }

    /// Queues inventory actions for the bot, or the piloted player, `id`, sent with its next
    /// inputs as a client sends them, a few each: false when it is neither.
    pub fn queue_actions(&mut self, id: PlayerId, actions: Vec<InventoryAction>) -> bool {
        let Some(bot) = self.driver_mut(id) else {
            return false;
        };
        bot.actions.extend(actions);
        true
    }

    /// Whether the bot, or the piloted player, `id` still has inventory actions to send.
    pub fn has_actions(&self, id: PlayerId) -> bool {
        self.driver(id).is_some_and(|bot| !bot.actions.is_empty())
    }

    /// The inputs made for the piloted players since the last call, in their order.
    pub fn take_pilot_frames(&mut self) -> Vec<(PlayerId, PlayerFrameInput)> {
        std::mem::take(&mut self.pilot_frames)
    }
}

/// The name of a bot asked as `asked`: `Bot ` and the name, cut to `NAME_CHARS` characters,
/// letters, digits, spaces and `_` only; another player's name gets a number.
fn bot_name(world_map: &ServerWorldMap, asked: &str) -> String {
    let asked: String = asked
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == ' ')
        .collect();
    let asked = asked.trim();
    let base = match asked.strip_prefix("Bot ") {
        Some(rest) if !rest.trim().is_empty() => format!("Bot {}", rest.trim()),
        _ if asked.is_empty() || asked == "Bot" => "Bot".to_string(),
        _ => format!("Bot {asked}"),
    };
    let base: String = base.chars().take(NAME_CHARS).collect();
    let taken = |name: &str| {
        world_map
            .players
            .values()
            .any(|player| player.name.eq_ignore_ascii_case(name))
    };
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let kept: String = base
                .chars()
                .take(NAME_CHARS - suffix.chars().count())
                .collect();
            format!("{kept}{suffix}")
        })
        .find(|name| !taken(name))
        .unwrap_or(base)
}

/// Adds a bot named after `name` (`bot_name`) with its feet at `feet`, in the game mode of the
/// world, in a skin of the game: its id, or none when the server has `MOST_BOTS` already. The
/// clients are told of it at the next tick.
pub fn spawn(world_map: &mut ServerWorldMap, name: &str, feet: Vec3) -> Option<PlayerId> {
    if world_map.bots.len() >= MOST_BOTS || !feet.is_finite() {
        return None;
    }
    let id = next_id(world_map);
    let name = bot_name(world_map, name);
    // the skins of the game in turn, the first (a player's who chose none) left out
    let skin = 1 + (id - BOT_IDS) as usize % (BUILT_IN_SKINS.len() - 1);
    add(world_map, id, name, feet, skin, None);
    Some(id)
}

/// How a habitant looks to the players (`spawn_habitant`): the skin of the game it wears (an
/// index of `BUILT_IN_SKINS`), the level shown before its name, and the title under it (a title
/// of the Workshop, by its id), as an account's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HabitantLook {
    pub skin: usize,
    pub level: u32,
    pub title: Option<String>,
}

/// Why a habitant was not added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HabitantRefusal {
    /// Its name is not one an account could have: 3 to 20 letters, digits or `_`.
    BadName,
    /// A player of the world has it already, whatever the case.
    NameTaken,
    /// No skin of the game has this index.
    NoSuchSkin,
    /// The server has `MOST_BOTS` bots already, or the point is not one.
    Full,
}

impl HabitantRefusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::BadName => "a name is 3 to 20 letters, digits or _",
            Self::NameTaken => "the name is taken",
            Self::NoSuchSkin => "no skin of the game has this index",
            Self::Full => "no more bots",
        }
    }
}

/// Whether `name` is one an account of the hub could have: 3 to 20 ASCII letters, digits or
/// `_` (as `hub::password`).
pub fn is_account_name(name: &str) -> bool {
    (3..=20).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Adds a habitant: a bot that looks like a player in all a player sees, named `name` exactly
/// (an account's name, `is_account_name`, which no player of the world has), with its feet at
/// `feet`, looking as `look` says. The chat says it joined, as of a player, unless `quiet`, and
/// that it left when it is taken away (`remove`); its level and title show over its head as an
/// account's (`network::party`), and `/list` names it. It is a bot still, for the rules
/// (`is_bot`): no account, no reward. The clients are told of it at the next tick.
pub fn spawn_habitant(
    world_map: &mut ServerWorldMap,
    name: &str,
    feet: Vec3,
    look: HabitantLook,
    quiet: bool,
) -> Result<PlayerId, HabitantRefusal> {
    if !is_account_name(name) {
        return Err(HabitantRefusal::BadName);
    }
    if world_map
        .players
        .values()
        .any(|player| player.name.eq_ignore_ascii_case(name))
    {
        return Err(HabitantRefusal::NameTaken);
    }
    if look.skin >= BUILT_IN_SKINS.len() {
        return Err(HabitantRefusal::NoSuchSkin);
    }
    if world_map.bots.len() >= MOST_BOTS || !feet.is_finite() {
        return Err(HabitantRefusal::Full);
    }
    let id = next_id(world_map);
    let skin = look.skin;
    add(world_map, id, name.to_string(), feet, skin, Some(look));
    if !quiet {
        world_map
            .bots
            .lines
            .push((id, Line::Joined(name.to_string())));
    }
    Ok(id)
}

/// The id of the next bot.
fn next_id(world_map: &mut ServerWorldMap) -> PlayerId {
    loop {
        let id = BOT_IDS + world_map.bots.next % MOST_BOTS_EVER;
        world_map.bots.next += 1;
        if !world_map.players.contains_key(&id) {
            break id;
        }
    }
}

/// Adds the bot `id`, its player named `name` with its feet at `feet`, in the skin `skin` of
/// the game, a habitant when it has a `look`.
fn add(
    world_map: &mut ServerWorldMap,
    id: PlayerId,
    name: String,
    feet: Vec3,
    skin: usize,
    look: Option<HabitantLook>,
) {
    let position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
    let mut player = Player::new(id, name, position, Transform::default());
    player.game_mode = world_map.game_mode;
    player.skin = PlayerSkin::BuiltIn(BUILT_IN_SKINS[skin].to_string());
    world_map.players.insert(id, player);
    world_map
        .render_distances
        .set(id, RENDER_DISTANCE, RENDER_DISTANCE);
    world_map.bots.bots.insert(
        id,
        Bot {
            last_position: position,
            status: BotStatus {
                arrived: true,
                ..Default::default()
            },
            hand: Hand::seeded(id),
            habitant: look,
            ..Default::default()
        },
    );
    world_map.bots.added.push(id);
}

/// Removes the bot `id` from the world, and all that was kept of it; the clients are told at
/// the next tick. False when there is no such bot.
pub fn remove(world_map: &mut ServerWorldMap, id: PlayerId) -> bool {
    let Some(bot) = world_map.bots.bots.remove(&id) else {
        return false;
    };
    let player = world_map.players.remove(&id);
    world_map.sent_chunks.remove(&id);
    world_map.sent_items.remove(&id);
    world_map.sent_mobs.remove(&id);
    world_map.sent_players.remove(&id);
    for sent in world_map.sent_players.values_mut() {
        sent.forget(id);
    }
    world_map.render_distances.remove(id);
    world_map.trades.end(id);
    world_map.mod_spawns.remove(&id);
    world_map
        .mod_cooldowns
        .retain(|(player, _), _| *player != id);
    world_map.duels.set_team(id, None);
    for color in [PortalColor::Blue, PortalColor::Orange] {
        world_map.chunks.portals_mut().remove(id, color);
    }
    // one never announced is never taken away
    if let Some(at) = world_map.bots.added.iter().position(|&added| added == id) {
        world_map.bots.added.remove(at);
        world_map.bots.lines.retain(|(bot, _)| *bot != id);
    } else {
        world_map.bots.removed.push(id);
        // a habitant leaves as a player
        if let (Some(_), Some(player)) = (bot.habitant, player) {
            world_map.bots.lines.push((id, Line::Left(player.name)));
        }
    }
    true
}

/// The point in the middle of the cell `cell`.
fn centre(cell: IVec3) -> Vec3 {
    cell.as_vec3() + Vec3::splat(0.5)
}

/// Whether the block of `cell` is one to stand on, or to lay a block against.
fn is_solid(chunks: &ChunkMap, cell: IVec3) -> bool {
    chunks
        .get_block(cell)
        .is_some_and(|block| !matches!(block.id.get_hitbox(), BlockHitbox::None))
}

/// Whether a step of a bot of width `width` from `feet` along `step` (across, of length one)
/// lands on ground: a block to step up on, or one under it, at most the drop a bot takes
/// (`WALKER.max_drop`) below its feet.
fn ground_after_step(chunks: &ChunkMap, feet: Vec3, step: Vec2, width: f32) -> bool {
    let reach = width / 2.0 + 0.5;
    let x = (feet.x + step.x * reach).floor() as i32;
    let z = (feet.z + step.y * reach).floor() as i32;
    let y = (feet.y + 0.01).floor() as i32;
    (0..=WALKER.max_drop + 1).any(|down| is_solid(chunks, IVec3::new(x, y - down, z)))
}

/// The point a bot aims at to lay a block in the empty cell `cell`: the middle of the face of a
/// solid block next to it, the one under it first, then those beside it, then the one over it.
fn place_aim(chunks: &ChunkMap, cell: IVec3, eyes: Vec3) -> Option<Vec3> {
    let mut beside = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
    // the faces turned to the eyes first
    beside.sort_by(|a, b| {
        let away = |d: &IVec3| (centre(cell) + d.as_vec3() * 0.5).distance(eyes);
        away(a).total_cmp(&away(b))
    });
    // a face is aimed at only from its side: from behind it, the ray meets another face of its
    // block, and the block would go elsewhere
    std::iter::once(IVec3::NEG_Y)
        .chain(beside)
        .chain(std::iter::once(IVec3::Y))
        .filter(|&step| is_solid(chunks, cell + step))
        .map(|step| (step, centre(cell) + step.as_vec3() * 0.5))
        .find(|&(step, face)| (eyes - face).dot(step.as_vec3()) < 0.0)
        .map(|(_, face)| face)
}

/// A camera at `eyes` looking along `look`, which may be straight up or down.
pub(crate) fn camera_at(eyes: Vec3, look: Vec3, yaw_hint: Vec3) -> Transform {
    let look = if look.length_squared() < 1e-6 {
        yaw_hint
    } else {
        look.normalize()
    };
    // a look straight up or down keeps a little of the yaw, for the camera's frame
    let flat = Vec2::new(look.x, look.z);
    let look = if flat.length() < 1e-3 {
        let hint = Vec2::new(yaw_hint.x, yaw_hint.z).normalize_or(Vec2::NEG_Y);
        (look + Vec3::new(hint.x, 0.0, hint.y) * 0.01).normalize()
    } else {
        look
    };
    Transform::from_translation(eyes).looking_to(look, Vec3::Y)
}

/// A living player a bot attacks, as the bot sees it: where it was `BotStyle::perception_ms`
/// ago (`WorldHistory::seen_box`), as a player's eyes see the others late.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    pub position: Vec3,
    pub height: f32,
}

impl Seen {
    /// `target` as a bot of `style` sees it now, from the boxes the players were at
    /// (`history`, by real-time tick).
    fn of(target: &Player, style: &BotStyle, history: &WorldHistory) -> Self {
        let late = f64::from(style.perception_ms()) * REALTIME_TICKS_PER_SECOND as f64 / 1000.0;
        let seen = history.seen_box(target, history.now().map(|now| now as f64 - late), late);
        Self {
            position: seen.center().into(),
            height: target.height,
        }
    }
}

/// The input of the bot `bot`, whose player is `player`, at `time_ms`: where it goes, along the
/// way it searches when it has to (spending the nodes of `nodes_left`), what it looks at, and
/// whether it strikes, breaks or lays a block. `target` is the player it attacks, if any.
pub(crate) fn input_of(
    bot: &mut Bot,
    player: &Player,
    target: Option<Seen>,
    chunks: &ChunkMap,
    time_ms: u64,
    nodes_left: &mut usize,
) -> PlayerFrameInput {
    let orders = bot.acting.clone();
    let style = bot.style;
    let half = player.height / 2.0;
    let feet = player.position - Vec3::Y * half;
    let feet_cell = (feet + Vec3::Y * 0.01).floor().as_ivec3();
    let goal = orders
        .goal
        .or_else(|| target.map(|target| target.position - Vec3::Y * target.height / 2.0));

    // Where it walks
    let mut wish: Option<Vec2> = None;
    let mut jump = orders.jump;
    match goal {
        None => {
            bot.status.arrived = true;
            bot.path.clear();
            bot.path_to = None;
        }
        Some(goal) => {
            let flat = Vec2::new(goal.x - feet.x, goal.z - feet.z);
            // a target is not walked into: it is struck from a step away
            let near = if orders.goal.is_none() {
                match bot.status.arrived {
                    true => 1.2 + RESUME_MARGIN,
                    false => 1.2,
                }
            } else {
                ARRIVE_DISTANCE
            };
            if orders.goal.is_none() && flat.length() < TOO_CLOSE && (goal.y - feet.y).abs() < 1.5 {
                // in its target, its strikes would leave from inside it: a step back, or aside,
                // where there is ground (a person looks before stepping back off a ledge)
                bot.status.arrived = true;
                bot.path.clear();
                let away = Vec2::new(-flat.x, -flat.y).normalize_or(Vec2::X);
                wish = [away, away.perp(), -away.perp()]
                    .into_iter()
                    .find(|&step| ground_after_step(chunks, feet, step, player.width));
            } else if flat.length() < near && (goal.y - feet.y).abs() < 1.5 {
                bot.status.arrived = true;
                bot.path.clear();
            } else if orders.direct {
                bot.status.arrived = false;
                bot.path.clear();
                bot.path_to = None;
                wish = Some(flat.normalize_or_zero()).filter(|wish| *wish != Vec2::ZERO);
            } else {
                bot.status.arrived = false;
                let goal_cell = (goal + Vec3::Y * 0.01).floor().as_ivec3();
                let due = bot.path_to != Some(goal_cell) || bot.repath_in == 0;
                if due && *nodes_left >= path::MAX_NODES / 4 {
                    let most = path::MAX_NODES.min(*nodes_left);
                    let (found, spent) =
                        path::find_path(feet_cell, goal_cell, WALKER, most, |at| {
                            path::cell_at(chunks, at)
                        });
                    *nodes_left = nodes_left.saturating_sub(spent);
                    bot.status.no_path = !found.as_ref().is_some_and(|found| found.reaches);
                    bot.path = found.map(|found| found.cells).unwrap_or_default();
                    bot.path_to = Some(goal_cell);
                    bot.repath_in = REPATH_TICKS;
                } else {
                    bot.repath_in = bot.repath_in.saturating_sub(1);
                }
                // the cells reached are behind
                while let Some(&next) = bot.path.first() {
                    let to = centre(next);
                    let across = Vec2::new(to.x - feet.x, to.z - feet.z).length();
                    if across < 0.4 && (next.y - feet_cell.y).abs() <= 1 {
                        bot.path.remove(0);
                    } else {
                        break;
                    }
                }
                let waypoint = match bot.path.first() {
                    Some(&next) => {
                        // a step up is jumped
                        let to = centre(next);
                        let across = Vec2::new(to.x - feet.x, to.z - feet.z).length();
                        if next.y > feet_cell.y && across < 1.6 {
                            jump = true;
                        }
                        to
                    }
                    None => goal,
                };
                let flat = Vec2::new(waypoint.x - feet.x, waypoint.z - feet.z);
                wish = Some(flat.normalize_or_zero()).filter(|wish| *wish != Vec2::ZERO);
                // a target no way reaches (thrown over the void, flying) is not followed off a
                // ledge: the bot waits at its edge
                if orders.goal.is_none() {
                    wish = wish.filter(|&step| ground_after_step(chunks, feet, step, player.width));
                }
            }
        }
    }

    // A hand that stopped a little short or long stands in the cell it fills: a step back out
    // of it, as a player does (an exact bot stops where it was told)
    if let (Some(cell), false) = (orders.place, style.exact) {
        let half = player.width / 2.0 + 0.05;
        let low = cell.as_vec3();
        let inside = feet.x + half > low.x
            && feet.x - half < low.x + 1.0
            && feet.z + half > low.z
            && feet.z - half < low.z + 1.0
            && feet.y < low.y + 1.0
            && feet.y + player.height > low.y;
        if inside && chunks.get_block(cell).is_none() {
            let away = Vec2::new(feet.x - centre(cell).x, feet.z - centre(cell).z);
            wish = Some(away.normalize_or(Vec2::X));
        }
    }

    // Stuck: in place for a while though it wants to move
    let moved = Vec2::new(
        player.position.x - bot.last_position.x,
        player.position.z - bot.last_position.z,
    )
    .length();
    bot.last_position = player.position;
    if wish.is_some() && moved < 0.02 {
        bot.still_ticks += 1;
        if bot.still_ticks >= STUCK_TICKS {
            bot.status.stuck = true;
            bot.still_ticks = 0;
            bot.repath_in = 0;
            jump = true;
        }
    } else {
        bot.still_ticks = 0;
        if moved >= 0.02 {
            bot.status.stuck = false;
        }
    }

    // What it looks at, and its buttons
    let eyes = player.standing_eyes();
    let mut left = false;
    let mut right = false;
    let look_point = if let Some(cell) = orders.mine {
        let at = centre(cell);
        left = is_solid(chunks, cell) && eyes.distance(at) <= BLOCK_REACH;
        Some(at)
    } else if let Some(cell) = orders.place {
        let aim = place_aim(chunks, cell, eyes);
        let empty = chunks.get_block(cell).is_none();
        right = empty && aim.is_some() && eyes.distance(centre(cell)) <= BLOCK_REACH;
        aim.or(Some(centre(cell)))
    } else if let Some(target) = target {
        left = eyes.distance(target.position) <= STRIKE_REACH;
        Some(target.position)
    } else {
        left = orders.strike
            && orders
                .look_at
                .is_some_and(|at| eyes.distance(at) <= STRIKE_REACH);
        orders.look_at
    };
    let ahead = player.camera_transform.forward().as_vec3();
    let slot = orders.slot.unwrap_or(player.hotbar_slot);
    // an idle bot fidgets, a busy one never
    let busy = wish.is_some()
        || left
        || right
        || orders.attack.is_some()
        || orders.mine.is_some()
        || orders.place.is_some()
        || orders.strike
        || orders.use_item
        || orders.use_accessory
        || orders.slide;
    let fidget = if style.exact || bot.still_when_idle {
        hand::Fidget::default()
    } else {
        bot.hand.fidget(&style, !busy, slot)
    };
    let towards = |(yaw, pitch): (f32, f32)| hand::rotation_of(yaw, pitch) * Vec3::NEG_Z;
    let look = match (look_point, orders.facing, wish) {
        (Some(point), _, _) => Some(point - eyes),
        (None, Some(facing), _) => Some(towards(facing)),
        (None, None, Some(wish)) => Some(Vec3::new(wish.x, 0.0, wish.y)),
        (None, None, None) => fidget.look.map(towards),
    };
    let camera = if style.exact {
        camera_at(eyes, look.unwrap_or(ahead), ahead)
    } else {
        let quick = look_point.is_none() && orders.facing.is_none() && wish.is_some();
        bot.hand
            .aim(&style, eyes, &player.camera_transform, look, quick)
    };
    // a block is laid only where the ray of the camera puts it: through a bed or another block
    // in the way, the click would go there (and a bed used asks the button let go before the
    // next block). Sneaking, as a player does, lays against a block that is used otherwise.
    let mut sneak = orders.sneak || fidget.sneak;
    if let (true, Some(cell)) = (right, orders.place) {
        let hit = raycast::raycast(chunks, &camera, &player.position, ViewMode::FirstPerson);
        right = hit.is_some_and(|hit| hit.position + hit.face.to_ivec3() == cell);
        sneak |= right;
    }
    // a hand that turns breaks only once its ray meets the block, not those it sweeps over
    if let (true, Some(cell), false) = (left, orders.mine, style.exact) {
        let hit = raycast::raycast(chunks, &camera, &player.position, ViewMode::FirstPerson);
        left = hit.is_some_and(|hit| hit.position == cell);
    }
    // the item in hand, used where it looks, once it looks near enough to its point
    if orders.use_item && orders.place.is_none() {
        right = style.exact
            || bot.hand.using()
            || orders
                .look_at
                .is_none_or(|at| camera.forward().as_vec3().angle_between(at - eyes) <= USE_AIM);
    }
    bot.hand.set_using(right && orders.use_item);

    let mut inputs = bevy::platform::collections::HashSet::default();
    if let Some(wish) = wish {
        let forward = Vec2::new(camera.forward().x, camera.forward().z).normalize_or_zero();
        let side = Vec2::new(camera.right().x, camera.right().z).normalize_or_zero();
        let (ahead, aside) = (wish.dot(forward), wish.dot(side));
        let [forward, backward, rightward, leftward] = if style.exact {
            [ahead > 0.38, ahead < -0.38, aside > 0.38, aside < -0.38]
        } else {
            let running = orders.sprint || orders.direct;
            bot.hand.keys(&style, ahead, aside, running)
        };
        if forward {
            inputs.insert(NetworkAction::MoveForward);
            if orders.sprint && !orders.sneak {
                inputs.insert(NetworkAction::Sprint);
            }
        } else if backward {
            inputs.insert(NetworkAction::MoveBackward);
        }
        if rightward {
            inputs.insert(NetworkAction::MoveRight);
        } else if leftward {
            inputs.insert(NetworkAction::MoveLeft);
        }
    } else if !style.exact {
        // the keys let go
        bot.hand.keys(&style, 0.0, 0.0, false);
    }
    if (jump || fidget.jump) && player.on_ground {
        inputs.insert(NetworkAction::JumpOrFlyUp);
    }
    if sneak {
        inputs.insert(NetworkAction::SneakOrFlyDown);
    }
    // Under crossing blades a held button no longer strikes again: a bot that fights clicks
    // again in time for its next blow, as a hand does (one that mines holds on)
    let clicks_again = orders.mine.is_none()
        && player.combat == CombatStyle::Crossed
        && player.fencing.wants_release();
    if left && !clicks_again {
        inputs.insert(NetworkAction::LeftClick);
    }
    if right {
        inputs.insert(NetworkAction::RightClick);
    }
    if orders.slide {
        inputs.insert(NetworkAction::SlideOrRoll);
    }
    if orders.use_accessory {
        inputs.insert(NetworkAction::UseAccessory);
    }
    let sent = bot.actions.len().min(MAX_INVENTORY_ACTIONS_PER_INPUT);
    PlayerFrameInput {
        time_ms,
        delta_ms: 1000 / TICKS_PER_SECOND,
        inputs,
        camera,
        hotbar_slot: fidget.slot.unwrap_or(slot),
        inventory_actions: bot.actions.drain(..sent).collect(),
        ..Default::default()
    }
}

/// Tells the clients of the bots added and removed, brings back the bots dead for
/// `RESPAWN_TICKS`, and hands the input of each living bot to the simulation, as a client's.
/// Runs with the messages of the clients, before the simulation, at every real-time tick: the
/// bots decide at the world ticks (`step`, their timers count world ticks) and their keys stay
/// held through the real-time ticks until the next, in the slot each holds then, each input one
/// fixed step long, as a client's (`shared::fixed_step_ms`). Without real-time ticks (an app of
/// the tests that counts none), every run is a world tick of one input of a world tick.
pub fn bots_system(
    server: Option<ResMut<RenetServer>>,
    lobby: Option<Res<ServerLobby>>,
    mut world_map: ResMut<ServerWorldMap>,
    (time, realtime): (Res<ServerTime>, Option<Res<RealtimeTick>>),
    mut inputs: MessageWriter<PlayerInputsEvent>,
) {
    let world_map = world_map.as_mut();
    if world_map.bots.is_empty()
        && world_map.bots.pilots.is_empty()
        && world_map.bots.added.is_empty()
        && world_map.bots.removed.is_empty()
        && world_map.bots.lines.is_empty()
    {
        return;
    }
    shared::perf_scope!("server.bots");
    let added = std::mem::take(&mut world_map.bots.added);
    let removed = std::mem::take(&mut world_map.bots.removed);
    let lines = std::mem::take(&mut world_map.bots.lines);
    if let Some(mut server) = server {
        // a habitant comes and goes in the chat as a player
        if let Some(lobby) = &lobby {
            for (_, line) in lines {
                let line = match line {
                    Line::Joined(name) => system_line("joined", &[&name]),
                    Line::Left(name) => system_line("left", &[&name]),
                };
                tell_players(&mut server, lobby, &line, &[]);
            }
        }
        for id in removed {
            server.broadcast_game_message(ServerToClientMessage::PlayerLeft(id));
        }
        for id in added {
            let Some(player) = world_map.players.get(&id) else {
                continue;
            };
            server.broadcast_game_message(ServerToClientMessage::PlayerSpawn(PlayerSpawnEvent {
                id,
                name: player.name.clone(),
                data: PlayerSave {
                    position: player.position,
                    camera_transform: player.camera_transform,
                    is_flying: player.is_flying,
                },
                skin: player.skin.clone(),
            }));
        }
    }
    let realtime = realtime.map(|tick| *tick);
    let decided = if realtime.is_none_or(RealtimeTick::is_world_tick) {
        let decided = step(world_map, time.0);
        let bots = &mut world_map.bots;
        let (held_pilots, held) = decided
            .iter()
            .map(|(id, input)| (*id, held_keys(input)))
            .partition(|(id, _)| bots.pilots.contains_key(id));
        bots.held = held;
        bots.held_pilots = held_pilots;
        decided
    } else {
        let players = &world_map.players;
        let bots = &world_map.bots;
        bots.held
            .iter()
            .chain(&bots.held_pilots)
            .filter_map(|(id, input)| {
                let player = players.get(id).filter(|player| !player.is_dead())?;
                // in the slot it holds now: one its mod selected since it decided
                // (`select_slot`), as a client told so takes it
                let hotbar_slot = player.hotbar_slot;
                Some((
                    *id,
                    PlayerFrameInput {
                        hotbar_slot,
                        ..input.clone()
                    },
                ))
            })
            .collect()
    };
    for (id, mut input) in decided {
        if let Some(tick) = realtime {
            input.delta_ms = fixed_step_ms(tick.0);
            input.time_ms = tick.0 * 1000 / REALTIME_TICKS_PER_SECOND;
        }
        // a piloted player's client plays it, and sends it back as its own
        if world_map.bots.pilots.contains_key(&id) {
            world_map.bots.pilot_frames.push((id, input));
            continue;
        }
        inputs.write(PlayerInputsEvent {
            client_id: id,
            input,
        });
    }
}

/// `input` held on: its keys and its aim, without what it does once (the presses of a key, the
/// inventory actions, a cast).
fn held_keys(input: &PlayerFrameInput) -> PlayerFrameInput {
    let mut held = input.clone();
    held.inputs
        .retain(|action| !matches!(action, NetworkAction::Glide | NetworkAction::ToggleFlyMode));
    held.inventory_actions.clear();
    held.cast = None;
    held
}

/// One tick of the bots at the server's tick `now`: the dead ones respawn once they waited
/// `RESPAWN_TICKS`, and the inputs of the living ones, by id.
pub fn step(world_map: &mut ServerWorldMap, now: u64) -> Vec<(PlayerId, PlayerFrameInput)> {
    let time_ms = now * 1000 / TICKS_PER_SECOND;
    world_map.bots.now = now;
    let mut nodes_left = path::TICK_NODES;
    let mut inputs = Vec::new();
    for id in world_map.bots.ids() {
        let Some(player) = world_map.players.get(&id) else {
            continue;
        };
        let bot = world_map.bots.bots.get_mut(&id).expect("listed");
        // the changes of mind it reacted to by now, with what needs no reaction
        while bot.pending.front().is_some_and(|&(at, _)| at <= now) {
            if let Some((_, orders)) = bot.pending.pop_front() {
                bot.acting = orders;
            }
        }
        bot.acting = with_reflexes(std::mem::take(&mut bot.acting), &bot.orders);
        if player.is_dead() {
            let wait = if bot.style.exact {
                RESPAWN_TICKS
            } else {
                bot.hand.respawn_ticks(&bot.style)
            };
            bot.hand.dead_ticks += 1;
            if bot.hand.dead_ticks >= wait {
                bot.hand.respawned();
                bot.path.clear();
                crate::world::home::respawn(world_map, id);
            }
            continue;
        }
        bot.hand.respawned();
        // its target where it saw it, a moment ago
        let target = bot
            .acting
            .attack
            .and_then(|id| world_map.players.get(&id))
            .filter(|target| !target.is_dead())
            .map(|target| Seen::of(target, &bot.style, &world_map.history));
        inputs.push((
            id,
            input_of(
                bot,
                player,
                target,
                &world_map.chunks,
                time_ms,
                &mut nodes_left,
            ),
        ));
        // a goal it has yet to react to is not reached
        if bot.acting.goal != bot.orders.goal && bot.orders.goal.is_some() {
            bot.status.arrived = false;
        }
    }
    // the players driven by a pilot: those gone are let go, the dead wait for their own click
    world_map
        .bots
        .pilots
        .retain(|id, _| world_map.players.contains_key(id));
    for id in world_map.bots.piloted() {
        let Some(player) = world_map.players.get(&id) else {
            continue;
        };
        let bot = world_map.bots.pilots.get_mut(&id).expect("listed");
        while bot.pending.front().is_some_and(|&(at, _)| at <= now) {
            if let Some((_, orders)) = bot.pending.pop_front() {
                bot.acting = orders;
            }
        }
        bot.acting = with_reflexes(std::mem::take(&mut bot.acting), &bot.orders);
        if player.is_dead() {
            continue;
        }
        let target = bot
            .acting
            .attack
            .and_then(|id| world_map.players.get(&id))
            .filter(|target| !target.is_dead())
            .map(|target| Seen::of(target, &bot.style, &world_map.history));
        let input = input_of(
            bot,
            player,
            target,
            &world_map.chunks,
            time_ms,
            &mut nodes_left,
        );
        inputs.push((id, input));
        if bot.acting.goal != bot.orders.goal && bot.orders.goal.is_some() {
            bot.status.arrived = false;
        }
    }
    inputs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::simulation::{handle_player_inputs_system, tick_damage_timers_system};
    use shared::players::game_mode::{GameMode, MAX_HEALTH};
    use shared::world::{BlockId, WorldSeed};

    /// A bot sees the player it attacks where it was a moment ago, as a player's eyes do: an
    /// average hand 117 ms late, between 100 ms (a very good one) and 150 ms (a beginner); a
    /// machine sees it where it is.
    #[test]
    fn a_bot_sees_its_target_where_it_was_a_moment_ago() {
        assert_eq!(BotStyle::of_skill(0.5).perception_ms(), 117.0);
        assert_eq!(BotStyle::of_skill(1.0).perception_ms(), 100.0);
        assert!((BotStyle::of_skill(0.0).perception_ms() - 148.5).abs() < 1e-3);
        assert_eq!(BotStyle::exact().perception_ms(), 0.0);
        // A target running a block a real-time tick east, at the ticks 10 to 19; the present is
        // tick 20, and 117 ms are 7.02 real-time ticks
        let mut target = Player::new(9, "target".into(), Vec3::ZERO, Transform::default());
        let mut history = WorldHistory::default();
        for tick in 10..20 {
            target.position.x = tick as f32;
            history.record(tick, [&target]);
        }
        target.position.x = 20.0;
        let seen = |style: BotStyle| Seen::of(&target, &style, &history).position.x;
        assert!((seen(BotStyle::of_skill(0.5)) - (20.0 - 7.02)).abs() < 1e-3);
        assert!((seen(BotStyle::of_skill(1.0)) - 14.0).abs() < 1e-3);
        assert_eq!(seen(BotStyle::exact()), 20.0);
    }

    /// A floor of stone at y = 0 over x, z in -12..12, loaded around, and the bots' systems.
    fn app() -> App {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31)),
            ..Default::default()
        };
        world_map.chunks.fill_box(
            IVec3::new(-12, 0, -12),
            IVec3::new(12, 0, 12),
            BlockId::Stone,
        );
        world_map.game_mode = GameMode::Survival;
        let mut app = App::new();
        app.insert_resource(world_map)
            .insert_resource(WorldSeed(1))
            .insert_resource(ServerTime(0))
            .add_message::<PlayerInputsEvent>()
            .add_systems(
                Update,
                (
                    tick_damage_timers_system,
                    bots_system,
                    handle_player_inputs_system,
                )
                    .chain(),
            );
        app
    }

    fn map(app: &mut App) -> Mut<'_, ServerWorldMap> {
        app.world_mut().resource_mut::<ServerWorldMap>()
    }

    fn ticks(app: &mut App, n: u64) {
        for _ in 0..n {
            app.world_mut().resource_mut::<ServerTime>().0 += 1;
            app.update();
        }
    }

    fn feet(app: &mut App, id: PlayerId) -> Vec3 {
        let player = &map(app).players[&id];
        player.position - Vec3::Y * player.height / 2.0
    }

    /// A bot that stopped by the player it attacks stays still while that one shifts about: it
    /// walks again only once it is clearly out of its step.
    #[test]
    fn a_bot_at_its_target_does_not_start_and_stop_at_every_move_of_it() {
        let mut app = app();
        let (bot, target) = {
            let mut map = map(&mut app);
            let bot = spawn(&mut map, "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
            let target = spawn(&mut map, "Bob", Vec3::new(1.5, 1.0, 0.5)).unwrap();
            // its strikes do not throw it away
            map.players.get_mut(&target).unwrap().game_mode = GameMode::Creative;
            map.bots.set_style(bot, BotStyle::exact());
            map.bots.order(
                bot,
                BotOrders {
                    attack: Some(target),
                    ..Default::default()
                },
            );
            (bot, target)
        };
        ticks(&mut app, 20);
        let stopped = feet(&mut app, bot);
        let move_target = |app: &mut App, away: f32| {
            map(app).players.get_mut(&target).unwrap().position.x = stopped.x + away;
        };
        for away in [1.3, 1.1, 1.4, 1.15, 1.45] {
            move_target(&mut app, away);
            ticks(&mut app, 3);
            let moved = feet(&mut app, bot).x - stopped.x;
            assert!(moved.abs() < 0.05, "{away}: it moved {moved}");
        }
        move_target(&mut app, 2.5);
        ticks(&mut app, 5);
        assert!(feet(&mut app, bot).x - stopped.x > 0.3, "it follows");
    }

    #[test]
    fn a_bot_is_a_player_with_an_id_and_a_name_of_its_own() {
        let mut app = app();
        let mut map = map(&mut app);
        let a = spawn(&mut map, "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        let b = spawn(&mut map, "Ann", Vec3::new(2.5, 1.0, 0.5)).unwrap();
        let c = spawn(&mut map, "Bot Cat", Vec3::new(4.5, 1.0, 0.5)).unwrap();
        assert!(is_bot(a) && is_bot(b) && a != b);
        assert!(!is_bot(7) && !is_bot(0) && !is_bot(u64::MAX));
        assert_eq!(map.players[&a].name, "Bot Ann");
        assert_eq!(map.players[&b].name, "Bot Ann 2");
        assert_eq!(map.players[&c].name, "Bot Cat");
        assert_eq!(map.players[&a].game_mode, GameMode::Survival);
        assert_eq!(map.players[&a].health, MAX_HEALTH);
        assert_eq!(map.bots.ids(), vec![a, b, c]);
        assert_eq!(map.bots.added, vec![a, b, c]);
        // one never announced is never taken away
        assert!(remove(&mut map, b));
        assert!(!remove(&mut map, b));
        assert!(!map.players.contains_key(&b));
        assert_eq!(map.bots.added, vec![a, c]);
        assert!(map.bots.removed.is_empty());
    }

    #[test]
    fn a_bot_walks_round_a_wall_to_its_goal() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        // a wall two blocks high across the way, with a gap at x = 5
        for x in -6..=4 {
            for y in 1..=2 {
                map(&mut app).chunks.fill_box(
                    IVec3::new(x, y, 3),
                    IVec3::new(x, y, 3),
                    BlockId::Stone,
                );
            }
        }
        let goal = Vec3::new(0.5, 1.0, 6.5);
        map(&mut app).bots.order(
            bot,
            BotOrders {
                goal: Some(goal),
                ..Default::default()
            },
        );
        ticks(&mut app, 200);
        let at = feet(&mut app, bot);
        assert!(
            Vec2::new(at.x - goal.x, at.z - goal.z).length() < 0.6 && (at.y - 1.0).abs() < 0.1,
            "{at}"
        );
        assert!(map(&mut app).bots.get(bot).unwrap().status.arrived);
    }

    #[test]
    fn a_bot_jumps_up_a_step_on_its_way() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        map(&mut app)
            .chunks
            .fill_box(IVec3::new(-12, 1, 4), IVec3::new(12, 1, 12), BlockId::Stone);
        map(&mut app).bots.order(
            bot,
            BotOrders {
                goal: Some(Vec3::new(0.5, 2.0, 7.5)),
                sprint: true,
                ..Default::default()
            },
        );
        ticks(&mut app, 120);
        let at = feet(&mut app, bot);
        assert!((at.y - 2.0).abs() < 0.1 && at.z > 6.5, "{at}");
    }

    #[test]
    fn a_bot_told_direct_runs_straight_and_jumps_a_gap() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, -8.5)).unwrap();
        // a gap of two blocks across the floor, which no way of the pathfinding crosses
        for x in -12..=12 {
            for z in -1..=0 {
                map(&mut app).chunks.remove_block(IVec3::new(x, 0, z));
            }
        }
        let goal = Vec3::new(0.5, 1.0, 6.5);
        let mut jumped = false;
        for _ in 0..80 {
            let at = feet(&mut app, bot);
            // the game jumps it at the edge, as `bot_ai::leap` does
            let edge = (-2.6..-1.0).contains(&at.z);
            map(&mut app).bots.order(
                bot,
                BotOrders {
                    goal: Some(goal),
                    direct: true,
                    sprint: true,
                    jump: edge,
                    ..Default::default()
                },
            );
            jumped |= edge;
            ticks(&mut app, 1);
        }
        let at = feet(&mut app, bot);
        assert!(jumped);
        assert!((at.y - 1.0).abs() < 0.1 && at.z > 5.5, "over the gap: {at}");
    }

    /// A bot in the player it attacks steps back out of it, but never off a ledge: at the edge
    /// of the floor, with its target on the inside, it steps aside and stays on the floor.
    #[test]
    fn a_bot_too_close_to_its_target_steps_back_but_not_off_a_ledge() {
        // the floor ends at x = 13: the bot stands on its last block, its target just inside
        let step_back = |at_x: f32| {
            let mut app = app();
            let (bot, target) = {
                let mut map = map(&mut app);
                let bot = spawn(&mut map, "Ann", Vec3::new(at_x, 1.0, 0.5)).unwrap();
                let target = spawn(&mut map, "Bob", Vec3::new(at_x - 0.3, 1.0, 0.5)).unwrap();
                map.players.get_mut(&target).unwrap().game_mode = GameMode::Creative;
                map.bots.set_style(bot, BotStyle::exact());
                map.bots.set_style(target, BotStyle::exact());
                map.bots.order(
                    bot,
                    BotOrders {
                        attack: Some(target),
                        ..Default::default()
                    },
                );
                (bot, target)
            };
            let start = feet(&mut app, bot);
            for _ in 0..40 {
                ticks(&mut app, 1);
                // the target stays where it is, as close
                let at = Vec3::new(at_x - 0.3, 1.0 + PLAYER_HEIGHT / 2.0, 0.5);
                map(&mut app).players.get_mut(&target).unwrap().position = at;
            }
            (start, feet(&mut app, bot))
        };
        let (start, end) = step_back(0.6);
        assert!(end.x - start.x > 0.1, "on open ground it steps back: {end}");
        let (_, end) = step_back(12.7);
        assert!(
            end.y > 0.5 && end.x < 13.0,
            "at the edge it stays on the floor: {end}"
        );
    }

    /// A bot does not follow the player it attacks off a ledge: thrown over the void, out of
    /// reach of any way, it is waited for at the edge.
    #[test]
    fn a_bot_does_not_follow_its_target_off_a_ledge() {
        let mut app = app();
        // the floor ends at x = 13; the target hangs over the void beyond it
        let over_the_void = Vec3::new(17.5, 2.0 + PLAYER_HEIGHT / 2.0, 0.5);
        let (bot, target) = {
            let mut map = map(&mut app);
            let bot = spawn(&mut map, "Ann", Vec3::new(8.5, 1.0, 0.5)).unwrap();
            let target = spawn(&mut map, "Bob", Vec3::new(17.5, 2.0, 0.5)).unwrap();
            map.players.get_mut(&target).unwrap().game_mode = GameMode::Creative;
            map.bots.set_style(bot, BotStyle::exact());
            map.bots.set_style(target, BotStyle::exact());
            map.bots.order(
                bot,
                BotOrders {
                    attack: Some(target),
                    ..Default::default()
                },
            );
            (bot, target)
        };
        for _ in 0..80 {
            ticks(&mut app, 1);
            map(&mut app).players.get_mut(&target).unwrap().position = over_the_void;
        }
        let end = feet(&mut app, bot);
        assert!(end.x > 11.0, "it goes after it to the edge: {end}");
        assert!(end.y > 0.5 && end.x < 13.0, "it stays on the floor: {end}");
    }

    #[test]
    fn a_bot_strikes_the_player_it_attacks_until_it_dies() {
        let mut app = app();
        map(&mut app).duels.pvp = true;
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        let mut prey = Player::new(
            5,
            "prey".into(),
            Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, 6.5),
            Transform::default(),
        );
        prey.game_mode = GameMode::Survival;
        map(&mut app).players.insert(5, prey);
        map(&mut app).bots.order(
            bot,
            BotOrders {
                attack: Some(5),
                ..Default::default()
            },
        );
        ticks(&mut app, 400);
        assert!(map(&mut app).players[&5].is_dead(), "struck down");
    }

    #[test]
    fn a_bot_lays_a_block_in_a_cell_and_breaks_another() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        {
            let mut map = map(&mut app);
            let player = map.players.get_mut(&bot).unwrap();
            player
                .inventory
                .add_item_to_inventory(shared::world::ItemStack {
                    item_id: shared::world::ItemId::from_name("cobblestone").unwrap(),
                    item_type: shared::world::ItemType::Block(BlockId::Cobblestone),
                    nb: 4,
                });
            player.hotbar_slot = 0;
        }
        let cell = IVec3::new(2, 1, 0);
        map(&mut app).bots.order(
            bot,
            BotOrders {
                place: Some(cell),
                ..Default::default()
            },
        );
        // a reaction, the turn of the camera, then the click
        ticks(&mut app, 30);
        assert_eq!(
            map(&mut app).chunks.get_block(cell).map(|block| block.id),
            Some(BlockId::Cobblestone)
        );
        // and only that one
        assert!(map(&mut app).chunks.get_block(cell + IVec3::Y).is_none());
        map(&mut app).bots.order(
            bot,
            BotOrders {
                mine: Some(cell),
                ..Default::default()
            },
        );
        let mut took = 0;
        while map(&mut app).chunks.get_block(cell).is_some() && took < 600 {
            ticks(&mut app, 1);
            took += 1;
        }
        // cobblestone by hand, after a reaction and a turn of the camera
        assert!(took < 260, "broken in {took} ticks");
    }

    /// The slot its mod selects for a bot after it decided (`select_slot`, after the simulation
    /// of a world tick) is the one it holds through the real-time ticks until the next, not the
    /// one of the keys it holds on.
    #[test]
    fn a_slot_selected_between_two_world_ticks_is_held_until_the_next() {
        let mut app = app();
        app.init_resource::<RealtimeTick>();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        map(&mut app).bots.set_style(bot, BotStyle::exact());
        app.update();
        assert_eq!(map(&mut app).players[&bot].hotbar_slot, 0);
        map(&mut app).players.get_mut(&bot).unwrap().hotbar_slot = 8;
        for _ in 1..shared::WORLD_TICK_RATIO {
            app.world_mut().resource_mut::<RealtimeTick>().0 += 1;
            app.update();
            assert_eq!(map(&mut app).players[&bot].hotbar_slot, 8);
        }
    }

    #[test]
    fn a_dead_bot_comes_back_where_it_respawns() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        map(&mut app).bots.set_style(bot, BotStyle::exact());
        map(&mut app)
            .mod_spawns
            .insert(bot, Vec3::new(5.5, 1.0, 5.5));
        {
            let mut map = map(&mut app);
            let player = map.players.get_mut(&bot).unwrap();
            player.hurt(
                player.health,
                shared::players::game_mode::DamageSource::Void,
            );
        }
        ticks(&mut app, u64::from(RESPAWN_TICKS) - 1);
        assert!(map(&mut app).players[&bot].is_dead());
        ticks(&mut app, 2);
        assert!(!map(&mut app).players[&bot].is_dead());
        let at = feet(&mut app, bot);
        assert!(at.distance(Vec3::new(5.5, 1.0, 5.5)) < 0.1, "{at}");
    }

    /// Kills the bot `bot`.
    fn kill(app: &mut App, bot: PlayerId) {
        let mut map = map(app);
        let player = map.players.get_mut(&bot).unwrap();
        player.hurt(
            player.health,
            shared::players::game_mode::DamageSource::Void,
        );
    }

    /// The angle, in degrees, between where `bot` looks and the point `at`.
    fn off_by(app: &mut App, bot: PlayerId, at: Vec3) -> f32 {
        let player = &map(app).players[&bot];
        let look = player.camera_transform.forward().as_vec3();
        look.angle_between(at - player.standing_eyes()).to_degrees()
    }

    #[test]
    fn a_human_bot_respawns_after_one_to_three_seconds_and_a_half() {
        let mut app = app();
        let mut waits = Vec::new();
        for n in 0..6 {
            let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(n as f32, 1.0, 0.5)).unwrap();
            kill(&mut app, bot);
            let mut dead = 0;
            while map(&mut app).players[&bot].is_dead() {
                ticks(&mut app, 1);
                dead += 1;
                assert!(dead < 100, "never back");
            }
            waits.push(dead);
            remove(&mut map(&mut app), bot);
        }
        assert!(
            waits.iter().all(|wait| (20..=72).contains(wait)),
            "{waits:?}"
        );
        // not all alike
        assert!(waits.iter().any(|&wait| wait != waits[0]), "{waits:?}");
    }

    #[test]
    fn a_human_bot_turns_to_what_it_looks_at_over_a_few_ticks() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        ticks(&mut app, 1);
        // a point to its side
        let at = Vec3::new(8.5, 1.6, 0.5);
        let before = off_by(&mut app, bot, at);
        assert!(before > 60.0, "{before}");
        map(&mut app).bots.order(
            bot,
            BotOrders {
                look_at: Some(at),
                ..Default::default()
            },
        );
        ticks(&mut app, 2);
        // it has not reacted yet
        assert!(off_by(&mut app, bot, at) > 60.0);
        ticks(&mut app, 8);
        let turning = off_by(&mut app, bot, at);
        ticks(&mut app, 30);
        let settled = off_by(&mut app, bot, at);
        assert!(
            turning < before && settled < 3.0,
            "{before} {turning} {settled}"
        );
        // never quite still
        let mut looks = Vec::new();
        for _ in 0..10 {
            ticks(&mut app, 1);
            looks.push(map(&mut app).players[&bot].camera_transform.rotation);
        }
        assert!(looks.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn an_order_takes_effect_after_a_reaction_and_an_exact_bot_at_once() {
        let mut map = ServerWorldMap::default();
        let human = spawn(&mut map, "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        let exact = spawn(&mut map, "Bob", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        map.bots.set_style(exact, BotStyle::exact());
        let mut prey = Player::new(
            5,
            "prey".into(),
            Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, 1.5),
            Transform::default(),
        );
        prey.game_mode = GameMode::Survival;
        map.players.insert(5, prey);
        let attack = BotOrders {
            attack: Some(5),
            ..Default::default()
        };
        map.bots.order(human, attack.clone());
        map.bots.order(exact, attack);
        let strikes = |inputs: &[(PlayerId, PlayerFrameInput)], id: PlayerId| {
            inputs
                .iter()
                .any(|(bot, input)| *bot == id && input.is_pressed(NetworkAction::LeftClick))
        };
        let mut first_strike = None;
        for now in 0..30 {
            let inputs = step(&mut map, now);
            if now == 0 {
                assert!(strikes(&inputs, exact), "at once");
            }
            if first_strike.is_none() && strikes(&inputs, human) {
                first_strike = Some(now);
            }
        }
        // 260 ms is about 5 ticks
        let first = first_strike.expect("it struck");
        assert!((2..=12).contains(&first), "{first}");
    }

    #[test]
    fn the_hand_of_a_bot_does_the_same_on_every_run() {
        let run = || {
            let mut app = app();
            let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
            let mut looks = Vec::new();
            for goal in [Vec3::new(6.5, 1.0, 2.5), Vec3::new(-4.5, 1.0, -5.5)] {
                map(&mut app).bots.order(
                    bot,
                    BotOrders {
                        goal: Some(goal),
                        ..Default::default()
                    },
                );
                for _ in 0..60 {
                    ticks(&mut app, 1);
                    let player = &map(&mut app).players[&bot];
                    looks.push((player.position, player.camera_transform.rotation));
                }
            }
            looks
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn an_idle_bot_fidgets_and_takes_back_its_slot() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        map(&mut app).players.get_mut(&bot).unwrap().hotbar_slot = 2;
        let mut gestures = 0;
        let mut last = map(&mut app).players[&bot].clone();
        for _ in 0..(TICKS_PER_SECOND * 90) {
            ticks(&mut app, 1);
            let now = map(&mut app).players[&bot].clone();
            let turned = last
                .camera_transform
                .forward()
                .angle_between(*now.camera_transform.forward());
            if turned > 0.05
                || now.hotbar_slot != last.hotbar_slot
                || (now.position.y - last.position.y).abs() > 0.05
            {
                gestures += 1;
            }
            last = now;
        }
        assert!(gestures > 0, "it never moved");
        // given something to do, it holds its own slot again
        map(&mut app).bots.order(
            bot,
            BotOrders {
                goal: Some(Vec3::new(5.5, 1.0, 5.5)),
                ..Default::default()
            },
        );
        ticks(&mut app, 20);
        assert_eq!(map(&mut app).players[&bot].hotbar_slot, 2);
    }

    #[test]
    fn a_bot_slides_uses_its_item_and_accessory_holds_a_slot_and_looks_where_told() {
        let mut map = ServerWorldMap::default();
        let human = spawn(&mut map, "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        let exact = spawn(&mut map, "Bob", Vec3::new(0.5, 1.0, 0.5)).unwrap();
        map.bots.set_style(exact, BotStyle::exact());
        let facing = (90f32.to_radians(), 20f32.to_radians());
        let orders = BotOrders {
            slide: true,
            use_item: true,
            use_accessory: true,
            slot: Some(3),
            facing: Some(facing),
            ..Default::default()
        };
        map.bots.order(human, orders.clone());
        map.bots.order(exact, orders);
        let wanted = hand::rotation_of(facing.0, facing.1) * Vec3::NEG_Z;
        let mut last = Vec::new();
        for now in 0..40 {
            last = step(&mut map, now);
            // the simulation would take the camera; here, as it would
            for (id, input) in &last {
                map.players.get_mut(id).unwrap().camera_transform = input.camera;
            }
            if now == 0 {
                let (_, input) = last.iter().find(|(id, _)| *id == exact).unwrap();
                assert!(input.camera.forward().angle_between(wanted) < 1e-3);
            }
        }
        for (id, input) in &last {
            for action in [
                NetworkAction::SlideOrRoll,
                NetworkAction::RightClick,
                NetworkAction::UseAccessory,
            ] {
                assert!(input.inputs.contains(&action), "{id:x} {action:?}");
            }
            assert_eq!(input.hotbar_slot, 3);
            let off = input.camera.forward().angle_between(wanted).to_degrees();
            assert!(off < 3.0, "{id:x}: {off}");
        }
    }

    #[test]
    fn a_habitant_has_an_account_s_name_or_none() {
        let mut map = ServerWorldMap::default();
        map.players.insert(
            7,
            Player::new(7, "Steve".into(), Vec3::ZERO, Transform::default()),
        );
        let feet = Vec3::new(0.5, 1.0, 0.5);
        let look = HabitantLook {
            skin: 3,
            level: 12,
            title: Some("title_wanderer".into()),
        };
        let try_name = |map: &mut ServerWorldMap, name: &str| {
            spawn_habitant(map, name, feet, look.clone(), false)
        };
        for bad in [
            "Bot Ada",
            "ab",
            "a_name_far_too_long_1",
            "Zoé",
            "",
            "dash-ed",
        ] {
            assert_eq!(
                try_name(&mut map, bad),
                Err(HabitantRefusal::BadName),
                "{bad}"
            );
        }
        assert_eq!(try_name(&mut map, "steve"), Err(HabitantRefusal::NameTaken));
        let ada = try_name(&mut map, "Ada_17").unwrap();
        assert_eq!(
            try_name(&mut map, "ADA_17"),
            Err(HabitantRefusal::NameTaken)
        );
        assert!(is_bot(ada));
        assert_eq!(map.players[&ada].name, "Ada_17");
        assert_eq!(
            map.players[&ada].skin,
            PlayerSkin::BuiltIn(BUILT_IN_SKINS[3].to_string())
        );
        let no_skin = HabitantLook {
            skin: BUILT_IN_SKINS.len(),
            ..Default::default()
        };
        assert_eq!(
            spawn_habitant(&mut map, "Bea", feet, no_skin, false),
            Err(HabitantRefusal::NoSuchSkin)
        );
        // the old bots are no habitants
        let old = spawn(&mut map, "Cat", feet).unwrap();
        let habitants: Vec<_> = map
            .bots
            .habitants()
            .map(|(id, look)| (id, look.level))
            .collect();
        assert_eq!(habitants, vec![(ada, 12)]);
        assert_eq!(map.bots.lines, vec![(ada, Line::Joined("Ada_17".into()))]);
        remove(&mut map, old);
        assert_eq!(map.bots.lines.len(), 1);
    }

    #[test]
    fn a_habitant_joins_and_leaves_in_the_chat_unless_quiet() {
        let mut map = ServerWorldMap::default();
        let feet = Vec3::new(0.5, 1.0, 0.5);
        let quiet = spawn_habitant(&mut map, "Quiet", feet, HabitantLook::default(), true).unwrap();
        let loud = spawn_habitant(&mut map, "Loud", feet, HabitantLook::default(), false).unwrap();
        assert_eq!(map.bots.lines, vec![(loud, Line::Joined("Loud".into()))]);
        // one taken away before it was announced was never there
        remove(&mut map, loud);
        assert!(map.bots.lines.is_empty());
        // announced, then taken away: it left
        map.bots.added.clear();
        remove(&mut map, quiet);
        assert_eq!(map.bots.lines, vec![(quiet, Line::Left("Quiet".into()))]);
    }
}
