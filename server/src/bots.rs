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
//! bot comes back where it respawns after `RESPAWN_TICKS`, as a player would click Respawn.

use std::collections::BTreeMap;

use bevy::math::{IVec3, Vec2};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::{
    NetworkAction, PlayerFrameInput, PlayerId, PlayerSave, PlayerSpawnEvent, ServerToClientMessage,
};
use shared::players::skin::{PlayerSkin, BUILT_IN_SKINS};
use shared::players::{Player, ViewMode, PLAYER_HEIGHT};
use shared::world::{raycast, BlockHitbox, ChunkMap, FaceDirectionExt, PortalColor};
use shared::TICKS_PER_SECOND;

use crate::init::ServerTime;
use crate::mob::path::{self, Walker};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;
use crate::world::simulation::PlayerInputsEvent;

/// The ids of the bots: `BOT_IDS` and the next `MOST_BOTS_EVER` numbers. A client whose id is
/// one of them is refused (`network::handlers`).
pub const BOT_IDS: PlayerId = 0xB07B_0700_0000_0000;
const MOST_BOTS_EVER: PlayerId = 1 << 32;
/// The most bots of a server at once.
pub const MOST_BOTS: usize = 64;
/// The longest name of a bot, in characters, its `Bot ` included.
pub const NAME_CHARS: usize = 16;
/// The ticks a dead bot waits before it respawns.
pub const RESPAWN_TICKS: u32 = TICKS_PER_SECOND as u32;
/// How near to its goal a bot stops, in blocks, across.
pub const ARRIVE_DISTANCE: f32 = 0.35;
/// Nearer than this to the player it strikes, across, a bot steps back.
const TOO_CLOSE: f32 = 0.6;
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

/// A bot: its orders and how they go.
#[derive(Clone, Debug, Default)]
pub struct Bot {
    pub orders: BotOrders,
    pub status: BotStatus,
    /// The cells its feet go through to its goal, the next first.
    path: Vec<IVec3>,
    /// The cell of the goal the way was searched for.
    path_to: Option<IVec3>,
    /// The ticks before the way is searched again.
    repath_in: u32,
    /// Where it was at the last tick, and the ticks it has not moved while it wanted to.
    last_position: Vec3,
    still_ticks: u32,
    /// The ticks it has been dead.
    dead_ticks: u32,
}

/// The bots of the server, by id, and what the clients are still to be told of them.
#[derive(Default)]
pub struct Bots {
    bots: BTreeMap<PlayerId, Bot>,
    /// The number of the next bot.
    next: PlayerId,
    /// The bots added, and those removed, since the clients were last told (`bots_system`).
    pub(crate) added: Vec<PlayerId>,
    pub(crate) removed: Vec<PlayerId>,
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

    /// Gives the bot `id` its orders; false when there is no such bot.
    pub fn order(&mut self, id: PlayerId, orders: BotOrders) -> bool {
        let Some(bot) = self.bots.get_mut(&id) else {
            return false;
        };
        if bot.orders.goal != orders.goal {
            bot.status.arrived = orders.goal.is_none();
            bot.status.stuck = false;
        }
        bot.orders = orders;
        true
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
    let id = loop {
        let id = BOT_IDS + world_map.bots.next % MOST_BOTS_EVER;
        world_map.bots.next += 1;
        if !world_map.players.contains_key(&id) {
            break id;
        }
    };
    let name = bot_name(world_map, name);
    let position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
    let mut player = Player::new(id, name, position, Transform::default());
    player.game_mode = world_map.game_mode;
    // the skins of the game in turn, the first (a player's who chose none) left out
    let skin = 1 + (id - BOT_IDS) as usize % (BUILT_IN_SKINS.len() - 1);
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
            ..Default::default()
        },
    );
    world_map.bots.added.push(id);
    Some(id)
}

/// Removes the bot `id` from the world, and all that was kept of it; the clients are told at
/// the next tick. False when there is no such bot.
pub fn remove(world_map: &mut ServerWorldMap, id: PlayerId) -> bool {
    if world_map.bots.bots.remove(&id).is_none() {
        return false;
    }
    world_map.players.remove(&id);
    world_map.sent_chunks.remove(&id);
    world_map.sent_items.remove(&id);
    world_map.sent_mobs.remove(&id);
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
    } else {
        world_map.bots.removed.push(id);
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
fn camera_at(eyes: Vec3, look: Vec3, yaw_hint: Vec3) -> Transform {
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

/// The input of the bot `bot`, whose player is `player`, at `time_ms`: where it goes, along the
/// way it searches when it has to (spending the nodes of `nodes_left`), what it looks at, and
/// whether it strikes, breaks or lays a block. `target` is the player it attacks, if any.
pub(crate) fn input_of(
    bot: &mut Bot,
    player: &Player,
    target: Option<&Player>,
    chunks: &ChunkMap,
    time_ms: u64,
    nodes_left: &mut usize,
) -> PlayerFrameInput {
    let orders = bot.orders.clone();
    let half = player.height / 2.0;
    let feet = player.position - Vec3::Y * half;
    let feet_cell = (feet + Vec3::Y * 0.01).floor().as_ivec3();
    let target = target.filter(|target| !target.is_dead());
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
                1.2
            } else {
                ARRIVE_DISTANCE
            };
            if orders.goal.is_none() && flat.length() < TOO_CLOSE && (goal.y - feet.y).abs() < 1.5 {
                // in its target, its strikes would leave from inside it: a step back
                bot.status.arrived = true;
                bot.path.clear();
                let away = Vec2::new(-flat.x, -flat.y).normalize_or(Vec2::X);
                wish = Some(away);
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
            }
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
    let look = match (look_point, wish) {
        (Some(point), _) => point - eyes,
        (None, Some(wish)) => Vec3::new(wish.x, 0.0, wish.y),
        (None, None) => ahead,
    };
    let camera = camera_at(eyes, look, ahead);
    // a block is laid only where the ray of the camera puts it: through a bed or another block
    // in the way, the click would go there (and a bed used asks the button let go before the
    // next block). Sneaking, as a player does, lays against a block that is used otherwise.
    let mut sneak = orders.sneak;
    if let (true, Some(cell)) = (right, orders.place) {
        let hit = raycast::raycast(chunks, &camera, &player.position, ViewMode::FirstPerson);
        right = hit.is_some_and(|hit| hit.position + hit.face.to_ivec3() == cell);
        sneak |= right;
    }

    let mut inputs = bevy::platform::collections::HashSet::default();
    if let Some(wish) = wish {
        let forward = Vec2::new(camera.forward().x, camera.forward().z).normalize_or_zero();
        let side = Vec2::new(camera.right().x, camera.right().z).normalize_or_zero();
        let (ahead, aside) = (wish.dot(forward), wish.dot(side));
        if ahead > 0.38 {
            inputs.insert(NetworkAction::MoveForward);
            if orders.sprint && !orders.sneak {
                inputs.insert(NetworkAction::Sprint);
            }
        } else if ahead < -0.38 {
            inputs.insert(NetworkAction::MoveBackward);
        }
        if aside > 0.38 {
            inputs.insert(NetworkAction::MoveRight);
        } else if aside < -0.38 {
            inputs.insert(NetworkAction::MoveLeft);
        }
    }
    if jump && player.on_ground {
        inputs.insert(NetworkAction::JumpOrFlyUp);
    }
    if sneak {
        inputs.insert(NetworkAction::SneakOrFlyDown);
    }
    if left {
        inputs.insert(NetworkAction::LeftClick);
    }
    if right {
        inputs.insert(NetworkAction::RightClick);
    }
    PlayerFrameInput {
        time_ms,
        delta_ms: 1000 / TICKS_PER_SECOND,
        inputs,
        camera,
        hotbar_slot: player.hotbar_slot,
        ..Default::default()
    }
}

/// Tells the clients of the bots added and removed, brings back the bots dead for
/// `RESPAWN_TICKS`, and hands the input of each living bot to the simulation, as a client's.
/// Runs with the messages of the clients, before the simulation.
pub fn bots_system(
    server: Option<ResMut<RenetServer>>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    mut inputs: MessageWriter<PlayerInputsEvent>,
) {
    let world_map = world_map.as_mut();
    if world_map.bots.is_empty()
        && world_map.bots.added.is_empty()
        && world_map.bots.removed.is_empty()
    {
        return;
    }
    shared::perf_scope!("server.bots");
    let added = std::mem::take(&mut world_map.bots.added);
    let removed = std::mem::take(&mut world_map.bots.removed);
    if let Some(mut server) = server {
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
    for (id, input) in step(world_map, time.0) {
        inputs.write(PlayerInputsEvent {
            client_id: id,
            input,
        });
    }
}

/// One tick of the bots at the server's tick `now`: the dead ones respawn once they waited
/// `RESPAWN_TICKS`, and the inputs of the living ones, by id.
pub fn step(world_map: &mut ServerWorldMap, now: u64) -> Vec<(PlayerId, PlayerFrameInput)> {
    let time_ms = now * 1000 / TICKS_PER_SECOND;
    let mut nodes_left = path::TICK_NODES;
    let mut inputs = Vec::new();
    for id in world_map.bots.ids() {
        let Some(player) = world_map.players.get(&id) else {
            continue;
        };
        if player.is_dead() {
            let bot = world_map.bots.bots.get_mut(&id).expect("listed");
            bot.dead_ticks += 1;
            if bot.dead_ticks >= RESPAWN_TICKS {
                bot.dead_ticks = 0;
                bot.path.clear();
                crate::world::home::respawn(world_map, id);
            }
            continue;
        }
        let bot = world_map.bots.bots.get_mut(&id).expect("listed");
        bot.dead_ticks = 0;
        let target = bot.orders.attack.and_then(|id| world_map.players.get(&id));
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
    }
    inputs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::simulation::{handle_player_inputs_system, tick_damage_timers_system};
    use shared::players::game_mode::{GameMode, MAX_HEALTH};
    use shared::world::{BlockId, WorldSeed};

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
        ticks(&mut app, 10);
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
        ticks(&mut app, 200);
        assert!(map(&mut app).chunks.get_block(cell).is_none());
    }

    #[test]
    fn a_dead_bot_comes_back_where_it_respawns() {
        let mut app = app();
        let bot = spawn(&mut map(&mut app), "Ann", Vec3::new(0.5, 1.0, 0.5)).unwrap();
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
}
