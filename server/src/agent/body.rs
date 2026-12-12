//! The bodies Claude plays with: the player, whose hand it takes when they ask it to play for
//! them, and the Claude player, a player of its own that it spawns beside them. Both are driven
//! by the pilot of the bots (`crate::bots`): Claude gives a body an order (go somewhere, break a
//! block, strike a mob...), which runs over the ticks as orders of a bot, made each tick into
//! the input a client would send, under the rules of every player (reach, break time, damage,
//! hunger). The Claude player is a bot: its input is simulated as a client's. The player keeps
//! its own client: while Claude holds its hand, the input of each tick goes to its game
//! (`ClaudeNews::Pilot`), which plays it as its own, and Claude lets go the moment the player
//! takes it back (`ClaudeOrder::TakeBack`), leaves, or Claude gives it back.
//!
//! Each body has one order at a time; a new one replaces it. The tools answer at once, and
//! Claude follows the order with `body_state`, which can wait for it to end.

use bevy::math::{IVec3, Vec3};
use serde::Deserialize;
use serde_json::{json, Value};
use shared::messages::PlayerId;
use shared::players::inventory::{grid_size, InventoryAction};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{recipes_for, BlockHitbox, ChunkMap, MobId};
use shared::{HOTBAR_SLOTS, TICKS_PER_SECOND};

use super::api::{self, error, ok};
use super::http::Reply;
use crate::bots::{self, BotOrders, BotStyle, BLOCK_REACH, STRIKE_REACH};
use crate::world::data::ServerWorldMap;

/// The longest `body_state` waits, in seconds.
pub const LONGEST_WAIT: f32 = 30.0;
/// How long an order may take before it fails, in seconds, by kind.
const GO_SECONDS: u64 = 120;
const BREAK_SECONDS: u64 = 60;
const PLACE_SECONDS: u64 = 30;
const STRIKE_SECONDS: u64 = 60;
const LOOK_SECONDS: u64 = 2;
/// The longest a body holds the button of its item, in seconds.
const MOST_USE_SECONDS: f32 = 10.0;
/// How long a body that wants to move may stay stuck before its order says so, in ticks.
const STUCK_TICKS: u32 = TICKS_PER_SECOND as u32 * 3;
/// How near to the eyes of a body a block must be for it to stop walking and work, in blocks:
/// a little within its reach.
const WORK_REACH: f32 = BLOCK_REACH - 0.5;
/// The most inventory actions an order sends.
const MOST_ACTIONS: usize = 64;
/// How near the camera must turn to what it looks at for a `look` to be done, in radians.
const LOOKED: f32 = 0.1;
/// The skin of the Claude player, among those of the game.
const SKIN: &str = "Scholar";

/// Which body an order is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    /// The player who talks with Claude: only while Claude holds its hand.
    Player,
    /// The Claude player, once spawned.
    Claude,
}

impl Body {
    fn name(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Claude => "claude",
        }
    }
}

/// What `body_control` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    /// Takes the hand of the player: Claude plays it.
    TakeHand,
    /// Gives the hand back to the player.
    GiveBack,
    /// Spawns the Claude player beside the player.
    Spawn,
    /// Takes the Claude player away.
    Dismiss,
    /// Stops the order of the body: it stands still.
    Stop,
}

/// An order of a body, as the tools give it (`api::Request::body_order`).
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// Walks to `to` (the feet), along a way it finds.
    Go {
        to: [f32; 3],
        sprint: bool,
        sneak: bool,
        jump: bool,
        direct: bool,
    },
    /// Turns to look at a point.
    Look { at: [f32; 3] },
    /// Breaks a block, walking in reach first.
    Break { at: [i32; 3], slot: Option<u32> },
    /// Lays the block of a slot in an empty cell, walking in reach first.
    Place { at: [i32; 3], slot: Option<u32> },
    /// Strikes a mob, by its id, or a player, by its name, until it dies.
    Strike {
        mob: Option<String>,
        player: Option<String>,
        slot: Option<u32>,
    },
    /// Holds the button of the item in hand (eat, drink, draw a bow, use), looking at `at`.
    Use {
        at: Option<[f32; 3]>,
        slot: Option<u32>,
        seconds: f32,
    },
    /// Actions of the inventory as a client sends them, the recipe of an item crafted, a slot
    /// of the hotbar taken in hand.
    Inventory {
        actions: Vec<InventoryAction>,
        craft: Option<String>,
        times: u32,
        slot: Option<u32>,
    },
}

/// Where an order is.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Working,
    Done,
    /// It wants to move and cannot: it goes on trying.
    Stuck,
    Failed(String),
}

impl State {
    fn name(&self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Done => "done",
            Self::Stuck => "stuck",
            Self::Failed(_) => "failed",
        }
    }
}

/// What an order is about, once checked.
#[derive(Debug, Clone, PartialEq)]
enum Doing {
    Go {
        to: Vec3,
        sprint: bool,
        sneak: bool,
        jump: bool,
        direct: bool,
    },
    Look(Vec3),
    Break(IVec3),
    Place(IVec3),
    StrikeMob(MobId),
    StrikePlayer(PlayerId),
    Use {
        at: Option<Vec3>,
        ticks: u32,
    },
    Inventory,
}

/// An order under way, or how it ended.
#[derive(Debug, Clone)]
struct Task {
    doing: Doing,
    /// What the order is, told back.
    told: String,
    state: State,
    /// The ticks it ran.
    ticks: u32,
    /// The ticks it has been stuck.
    stuck: u32,
    /// The slot of the hotbar it holds.
    slot: Option<u32>,
    /// What it met on the way.
    notes: Vec<String>,
}

impl Task {
    fn new(doing: Doing, told: String, slot: Option<u32>) -> Self {
        Self {
            doing,
            told,
            state: State::Working,
            ticks: 0,
            stuck: 0,
            slot,
            notes: Vec::new(),
        }
    }

    fn end(&mut self, state: State) {
        if self.state == State::Working || self.state == State::Stuck {
            self.state = state;
        }
    }

    fn view(&self) -> Value {
        let mut view = json!({
            "order": self.told,
            "state": self.state.name(),
            "seconds": self.ticks as f32 / TICKS_PER_SECOND as f32,
        });
        if let State::Failed(why) = &self.state {
            view["why"] = json!(why);
        }
        if !self.notes.is_empty() {
            view["notes"] = json!(self.notes);
        }
        view
    }

    fn is_over(&self) -> bool {
        !matches!(self.state, State::Working)
    }
}

/// The bodies of Claude, kept by the bridge.
pub struct Bodies {
    /// The Claude player, once spawned.
    claude: Option<PlayerId>,
    /// Whether Claude holds the hand of the player.
    piloting: bool,
    /// The order of the player's body, and the Claude player's.
    player_task: Option<Task>,
    claude_task: Option<Task>,
    /// The `body_state` that wait for an order to end: the body, and the ticks they still wait.
    waits: Vec<(Reply, Body, u32)>,
    /// How the bodies play: as a good player by default, exactly in the tests.
    pub(crate) style: BotStyle,
    /// Whether the player took the hand back since it was last asked (`take_taken_back`).
    taken_back: bool,
}

impl Default for Bodies {
    fn default() -> Self {
        Self {
            claude: None,
            piloting: false,
            player_task: None,
            claude_task: None,
            waits: Vec::new(),
            style: BotStyle::of_skill(0.9),
            taken_back: false,
        }
    }
}

/// What the bodies tell the player's game, once a request or a tick changed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// Claude takes, or gives back, the hand of the player (`ClaudeNews::Piloting`).
    Piloting(bool),
}

impl Bodies {
    /// Whether Claude holds the hand of the player.
    pub fn piloting(&self) -> bool {
        self.piloting
    }

    /// The Claude player, if spawned.
    pub fn claude(&self) -> Option<PlayerId> {
        self.claude
    }

    fn task_mut(&mut self, body: Body) -> &mut Option<Task> {
        match body {
            Body::Player => &mut self.player_task,
            Body::Claude => &mut self.claude_task,
        }
    }

    fn task(&self, body: Body) -> Option<&Task> {
        match body {
            Body::Player => self.player_task.as_ref(),
            Body::Claude => self.claude_task.as_ref(),
        }
    }

    /// The player of `body`, if Claude may play it now; else why not.
    fn player_of(&self, body: Body, host: PlayerId) -> Result<PlayerId, String> {
        match body {
            Body::Player if self.piloting => Ok(host),
            Body::Player => Err("you do not hold the hand of the player: take it with \
                `body_control` `take_hand`, and only when they asked you to play for them"
                .to_string()),
            Body::Claude => self.claude.ok_or_else(|| {
                "there is no Claude player: spawn it first with `body_control` `spawn`".to_string()
            }),
        }
    }

    /// Does what `body_control` asks, for the player `host`: the answer, and what to tell its
    /// game.
    pub fn control(
        &mut self,
        world_map: &mut ServerWorldMap,
        host: PlayerId,
        body: Body,
        control: Control,
    ) -> (Value, Option<Told>) {
        match (body, control) {
            (Body::Player, Control::TakeHand) => {
                if self.piloting {
                    return (error("you hold the hand of the player already"), None);
                }
                let Some(player) = world_map.players.get(&host) else {
                    return (error("the player is not in the world"), None);
                };
                let position = player.position;
                if !world_map.bots.pilot(host, position, self.style) {
                    return (error("the player cannot be played"), None);
                }
                self.piloting = true;
                self.taken_back = false;
                self.player_task = None;
                (ok(json!({})), Some(Told::Piloting(true)))
            }
            (Body::Player, Control::GiveBack) => match self.let_go(world_map, host) {
                true => (ok(json!({})), Some(Told::Piloting(false))),
                false => (error("you do not hold the hand of the player"), None),
            },
            (Body::Claude, Control::Spawn) => (self.spawn(world_map, host), None),
            (Body::Claude, Control::Dismiss) => match self.dismiss(world_map) {
                true => (ok(json!({})), None),
                false => (error("there is no Claude player"), None),
            },
            (body, Control::Stop) => match self.player_of(body, host) {
                Ok(id) => {
                    if let Some(task) = self.task_mut(body) {
                        task.end(State::Failed("stopped".to_string()));
                    }
                    world_map.bots.drive(id, rest(self.task(body)));
                    (ok(json!({})), None)
                }
                Err(why) => (error(why), None),
            },
            (Body::Claude, _) => (
                error("the Claude player is spawned and dismissed: its hand is yours"),
                None,
            ),
            (Body::Player, _) => (
                error("the player is neither spawned nor dismissed: take or give back its hand"),
                None,
            ),
        }
    }

    /// Lets go the hand of the player `host`: whether Claude held it.
    fn let_go(&mut self, world_map: &mut ServerWorldMap, host: PlayerId) -> bool {
        if !self.piloting {
            return false;
        }
        self.piloting = false;
        world_map.bots.unpilot(host);
        if let Some(task) = &mut self.player_task {
            task.end(State::Failed("the hand was given back".to_string()));
        }
        true
    }

    /// The player `host` took its hand back (`ClaudeOrder::TakeBack`): whether Claude held it.
    pub fn take_back(&mut self, world_map: &mut ServerWorldMap, host: PlayerId) -> bool {
        let held = self.let_go(world_map, host);
        if let Some(task) = &mut self.player_task {
            task.state = State::Failed("the player took their hand back".to_string());
        }
        self.taken_back |= held;
        held
    }

    /// Whether the player took the hand back since the last call.
    pub fn take_taken_back(&mut self) -> bool {
        std::mem::take(&mut self.taken_back)
    }

    /// Spawns the Claude player beside `host`.
    fn spawn(&mut self, world_map: &mut ServerWorldMap, host: PlayerId) -> Value {
        if self.claude.is_some() {
            return error("the Claude player is in the world already");
        }
        let Some(player) = world_map.players.get(&host) else {
            return error("the player is not in the world");
        };
        let Some(feet) = spot_beside(&world_map.chunks, player) else {
            return error("there is no room beside the player to spawn the Claude player");
        };
        let look = bots::HabitantLook {
            skin: shared::players::skin::BUILT_IN_SKINS
                .iter()
                .position(|skin| *skin == SKIN)
                .unwrap_or(1),
            level: 0,
            title: None,
        };
        match bots::spawn_habitant(world_map, super::claude::NAME, feet, look, false) {
            Ok(id) => {
                world_map.bots.set_style(id, self.style);
                self.claude = Some(id);
                self.claude_task = None;
                ok(json!({ "feet": api::vec3(feet), "mode": world_map.game_mode.name() }))
            }
            Err(refusal) => error(format!(
                "the Claude player could not be spawned: {}",
                refusal.reason()
            )),
        }
    }

    /// Takes the Claude player away: whether there was one.
    pub fn dismiss(&mut self, world_map: &mut ServerWorldMap) -> bool {
        self.claude_task = None;
        match self.claude.take() {
            Some(id) => {
                bots::remove(world_map, id);
                true
            }
            None => false,
        }
    }

    /// Lets go of everything as the bridge closes: the hand of `host`, the Claude player, the
    /// waits.
    pub fn close(&mut self, world_map: &mut ServerWorldMap, host: Option<PlayerId>) {
        if let Some(host) = host {
            self.let_go(world_map, host);
        }
        self.dismiss(world_map);
        for (reply, _, _) in self.waits.drain(..) {
            reply.send(error("the bridge closed"));
        }
        self.player_task = None;
    }

    /// Gives `body` the order `order`, for the player `host`: answered at once, it runs over the
    /// ticks.
    pub fn order(
        &mut self,
        world_map: &mut ServerWorldMap,
        host: PlayerId,
        body: Body,
        order: Order,
    ) -> Value {
        let id = match self.player_of(body, host) {
            Ok(id) => id,
            Err(why) => return error(why),
        };
        let Some(player) = world_map.players.get(&id) else {
            return error(format!("the {} body is not in the world", body.name()));
        };
        if player.is_dead() {
            return error(format!(
                "the {} body is dead: it respawns first",
                body.name()
            ));
        }
        let (task, actions) = match checked(world_map, id, player, order) {
            Ok(checked) => checked,
            Err(why) => return error(why),
        };
        world_map.bots.queue_actions(id, actions);
        let told = task.told.clone();
        *self.task_mut(body) = Some(task);
        // at once, for the next input
        self.drive(world_map, body, id);
        ok(json!({ "order": told, "state": "working" }))
    }

    /// The state of `body`, now or once its order ended or `seconds` went by.
    pub fn state(
        &mut self,
        world_map: &ServerWorldMap,
        host: PlayerId,
        body: Body,
        seconds: Option<f32>,
        reply: Reply,
    ) {
        if let Err(why) = self.player_of(body, host) {
            reply.send(error(why));
            return;
        }
        match seconds {
            Some(seconds) if !(0.0..=LONGEST_WAIT).contains(&seconds) => {
                reply.send(error(format!("a wait lasts 0 to {LONGEST_WAIT} seconds")));
            }
            Some(seconds) if self.task(body).is_some_and(|task| !task.is_over()) => {
                let ticks = (seconds * TICKS_PER_SECOND as f32).ceil() as u32;
                self.waits.push((reply, body, ticks));
            }
            _ => reply.send(self.view(world_map, host, body)),
        }
    }

    /// What `body_state` tells of `body`.
    fn view(&self, world_map: &ServerWorldMap, host: PlayerId, body: Body) -> Value {
        let Ok(id) = self.player_of(body, host) else {
            return error(format!("the {} body is not yours to play", body.name()));
        };
        let Some(player) = world_map.players.get(&id) else {
            return error(format!("the {} body is not in the world", body.name()));
        };
        let mut view = api::player_view(&world_map.chunks, player);
        let inventory = api::inventory_view(player);
        let others: Vec<Value> = world_map
            .players
            .iter()
            .filter(|(other, _)| **other != id)
            .map(|(_, other)| api::other_player(other))
            .collect();
        if let Some(map) = view.as_object_mut() {
            map.insert("body".into(), json!(body.name()));
            map.insert("health".into(), json!(player.health));
            map.insert("food".into(), json!(player.food));
            map.insert("dead".into(), json!(player.is_dead()));
            for field in ["selected", "in_hand", "cursor", "open", "slots"] {
                map.insert(field.into(), inventory[field].clone());
            }
            map.insert("players".into(), Value::Array(others));
            map.insert("mobs".into(), api::mobs_near(player, &world_map.mobs));
            map.insert(
                "order".into(),
                self.task(body).map_or(Value::Null, Task::view),
            );
        }
        ok(view)
    }

    /// One world tick of the bodies, for the player `host`: their orders turned into the orders
    /// of their pilots, followed and ended, the waits answered.
    pub fn tick(&mut self, world_map: &mut ServerWorldMap, host: Option<PlayerId>) {
        // the player left: its hand was let go with it
        if self.piloting && host.is_none_or(|host| !world_map.bots.is_piloted(host)) {
            self.piloting = false;
            if let Some(task) = &mut self.player_task {
                task.end(State::Failed("the player left".to_string()));
            }
        }
        if self
            .claude
            .is_some_and(|id| !world_map.players.contains_key(&id))
        {
            self.claude = None;
            self.claude_task = None;
        }
        for body in [Body::Player, Body::Claude] {
            let id = match (body, host) {
                (Body::Player, Some(host)) if self.piloting => host,
                (Body::Claude, _) if self.claude.is_some() => self.claude.expect("checked"),
                _ => continue,
            };
            self.follow(world_map, body, id);
            self.drive(world_map, body, id);
        }
        let waits = std::mem::take(&mut self.waits);
        for (reply, body, ticks) in waits {
            let over = self.task(body).is_none_or(Task::is_over);
            match (over, ticks.checked_sub(1), host) {
                (false, Some(left), Some(_)) => self.waits.push((reply, body, left)),
                (_, _, Some(host)) => reply.send(self.view(world_map, host, body)),
                (_, _, None) => reply.send(error("the player is not in the world")),
            }
        }
    }

    /// Follows the order of `body`, played as `id`: whether it is done, stuck or failed.
    fn follow(&mut self, world_map: &ServerWorldMap, body: Body, id: PlayerId) {
        let Some(task) = self.task_mut(body).as_mut() else {
            return;
        };
        if task.is_over() && task.state != State::Stuck {
            return;
        }
        let Some(player) = world_map.players.get(&id) else {
            task.end(State::Failed("the body left the world".to_string()));
            return;
        };
        if player.is_dead() {
            task.end(State::Failed("the body died".to_string()));
            return;
        }
        task.ticks += 1;
        let status = world_map
            .bots
            .driver(id)
            .map(|bot| bot.status)
            .unwrap_or_default();
        let seconds = u64::from(task.ticks) / TICKS_PER_SECOND;
        let late = |most: u64| seconds >= most;
        let eyes = player.standing_eyes();
        match &task.doing {
            Doing::Go { to, .. } => {
                let feet = player.position - Vec3::Y * player.height / 2.0;
                let across = (*to - feet).truncate_y().length();
                if task.ticks > 1 && status.arrived && across < 1.0 && (to.y - feet.y).abs() < 1.5 {
                    task.end(State::Done);
                } else if late(GO_SECONDS) {
                    task.end(State::Failed("it did not get there in time".to_string()));
                }
                if status.no_path && !task.notes.iter().any(|note| note.starts_with("no way")) {
                    task.notes
                        .push("no way found: it walks to the nearest place it can".to_string());
                }
            }
            Doing::Look(at) => {
                let look = player.camera_transform.forward().as_vec3();
                let angle = look.angle_between(*at - eyes);
                // a hand that never settles on it has looked enough after a while
                if (task.ticks > 1 && angle <= LOOKED) || late(LOOK_SECONDS) {
                    task.end(State::Done);
                }
            }
            Doing::Break(cell) => {
                if !is_solid(&world_map.chunks, *cell) {
                    task.end(State::Done);
                } else if late(BREAK_SECONDS) {
                    task.end(State::Failed(
                        "the block did not break: out of reach, or not by that hand".to_string(),
                    ));
                }
            }
            Doing::Place(cell) => {
                if world_map.chunks.get_block(*cell).is_some() {
                    task.end(State::Done);
                } else if late(PLACE_SECONDS) {
                    task.end(State::Failed(
                        "nothing was laid: no block in hand, no face to lay it against, or out \
                         of reach"
                            .to_string(),
                    ));
                }
            }
            Doing::StrikeMob(mob) => {
                if !world_map.mobs.contains_key(mob) {
                    task.end(State::Done);
                } else if late(STRIKE_SECONDS) {
                    task.end(State::Failed("the mob is still alive".to_string()));
                }
            }
            Doing::StrikePlayer(other) => {
                if world_map
                    .players
                    .get(other)
                    .is_none_or(|other| other.is_dead())
                {
                    task.end(State::Done);
                } else if late(STRIKE_SECONDS) {
                    task.end(State::Failed("the player is still alive".to_string()));
                }
            }
            Doing::Use { ticks, .. } => {
                if task.ticks >= *ticks {
                    task.end(State::Done);
                }
            }
            Doing::Inventory => {
                if task.ticks > 1 && !world_map.bots.has_actions(id) {
                    task.end(State::Done);
                }
            }
        }
        // a body that wants to move and does not
        if status.stuck && !status.arrived {
            task.stuck += 1;
        } else {
            task.stuck = 0;
            if task.state == State::Stuck {
                task.state = State::Working;
            }
        }
        if task.stuck >= STUCK_TICKS && task.state == State::Working {
            task.state = State::Stuck;
        }
    }

    /// Gives the pilot of `body`, played as `id`, the orders of its task this tick.
    fn drive(&self, world_map: &mut ServerWorldMap, body: Body, id: PlayerId) {
        let task = self.task(body);
        let orders = match task.filter(|task| !task.is_over() || task.state == State::Stuck) {
            Some(task) => match world_map.players.get(&id) {
                Some(player) => orders_of(task, player, world_map),
                None => return,
            },
            None => rest(task),
        };
        world_map.bots.drive(id, orders);
    }
}

/// The orders of a body that stands still, the slot of its last order in hand.
fn rest(task: Option<&Task>) -> BotOrders {
    BotOrders {
        slot: task.and_then(|task| task.slot),
        ..Default::default()
    }
}

/// The orders of the pilot of `player` for `task`, this tick.
fn orders_of(task: &Task, player: &Player, world_map: &ServerWorldMap) -> BotOrders {
    let mut orders = rest(Some(task));
    let eyes = player.standing_eyes();
    // where to walk for a cell out of reach: next to it
    let near = |cell: IVec3| {
        let at = centre(cell);
        (eyes.distance(at) > WORK_REACH).then(|| at - Vec3::Y * 0.5)
    };
    match &task.doing {
        Doing::Go {
            to,
            sprint,
            sneak,
            jump,
            direct,
        } => {
            orders.goal = Some(*to);
            orders.sprint = *sprint;
            orders.sneak = *sneak;
            orders.jump = *jump;
            orders.direct = *direct;
        }
        Doing::Look(at) => orders.look_at = Some(*at),
        Doing::Break(cell) => {
            orders.mine = Some(*cell);
            orders.goal = near(*cell);
        }
        Doing::Place(cell) => {
            orders.place = Some(*cell);
            orders.goal = near(*cell);
        }
        Doing::StrikeMob(mob) => {
            if let Some(mob) = world_map.mobs.get(mob) {
                orders.look_at = Some(mob.position);
                orders.strike = true;
                let feet = mob.position - Vec3::Y * mob.height / 2.0;
                orders.goal = (eyes.distance(mob.position) > STRIKE_REACH - 0.5).then_some(feet);
            }
        }
        Doing::StrikePlayer(other) => orders.attack = Some(*other),
        Doing::Use { at, .. } => {
            orders.use_item = true;
            orders.look_at = *at;
        }
        Doing::Inventory => {}
    }
    orders
}

/// The task of `order` for the player `id` (`player`), once checked against the world, and the
/// inventory actions it sends, to queue with its pilot at once.
fn checked(
    world_map: &ServerWorldMap,
    id: PlayerId,
    player: &Player,
    order: Order,
) -> Result<(Task, Vec<InventoryAction>), String> {
    let mut queued = Vec::new();
    let check_slot = |slot: Option<u32>| match slot {
        Some(slot) if slot >= HOTBAR_SLOTS => Err(format!(
            "the hotbar has the slots 0 to {}",
            HOTBAR_SLOTS - 1
        )),
        _ => Ok(slot),
    };
    let point = |at: [f32; 3]| {
        let at = Vec3::from_array(at);
        at.is_finite()
            .then_some(at)
            .ok_or_else(|| "not a point".to_string())
    };
    let task = match order {
        Order::Go {
            to,
            sprint,
            sneak,
            jump,
            direct,
        } => {
            let to = point(to)?;
            let feet = player.position - Vec3::Y * PLAYER_HEIGHT / 2.0;
            if to.distance(feet) > 256.0 {
                return Err("too far to walk at once: 256 blocks at most, go in steps".to_string());
            }
            Task::new(
                Doing::Go {
                    to,
                    sprint,
                    sneak,
                    jump,
                    direct,
                },
                format!("go to {}", api::vec3(to)),
                None,
            )
        }
        Order::Look { at } => {
            let at = point(at)?;
            Task::new(Doing::Look(at), format!("look at {}", api::vec3(at)), None)
        }
        Order::Break { at, slot } => {
            let cell = IVec3::from_array(at);
            if !is_solid(&world_map.chunks, cell) {
                return Err(format!("nothing to break at {at:?}"));
            }
            Task::new(
                Doing::Break(cell),
                format!("break {at:?}"),
                check_slot(slot)?,
            )
        }
        Order::Place { at, slot } => {
            let cell = IVec3::from_array(at);
            if world_map.chunks.get_block(cell).is_some() {
                return Err(format!("the cell {at:?} is not empty"));
            }
            let slot = check_slot(slot)?;
            let held = slot.unwrap_or(player.hotbar_slot);
            if !player.inventory.inner.contains_key(&held) {
                return Err(format!(
                    "the hotbar slot {held} is empty: give `slot` of a block"
                ));
            }
            Task::new(Doing::Place(cell), format!("place in {at:?}"), Some(held))
        }
        Order::Strike { mob, player, slot } => {
            let slot = check_slot(slot)?;
            match (mob, player) {
                (Some(mob), None) => {
                    let found = mob
                        .parse::<MobId>()
                        .ok()
                        .filter(|id| world_map.mobs.contains_key(id));
                    let Some(found) = found else {
                        return Err(format!("no mob {mob}: `body_state` lists those near"));
                    };
                    Task::new(Doing::StrikeMob(found), format!("strike mob {mob}"), slot)
                }
                (None, Some(name)) => {
                    let found = world_map.players.iter().find(|(other, them)| {
                        **other != id && them.name.eq_ignore_ascii_case(&name)
                    });
                    let Some((&other, _)) = found else {
                        return Err(format!("no player {name} in the world"));
                    };
                    Task::new(Doing::StrikePlayer(other), format!("strike {name}"), slot)
                }
                _ => return Err("strike one `mob` or one `player`".to_string()),
            }
        }
        Order::Use { at, slot, seconds } => {
            if !(0.0..=MOST_USE_SECONDS).contains(&seconds) {
                return Err(format!(
                    "the button is held 0 to {MOST_USE_SECONDS} seconds"
                ));
            }
            let at = at.map(point).transpose()?;
            let ticks = ((seconds * TICKS_PER_SECOND as f32).round() as u32).max(1);
            Task::new(
                Doing::Use { at, ticks },
                "use the item in hand".to_string(),
                check_slot(slot)?,
            )
        }
        Order::Inventory {
            mut actions,
            craft,
            times,
            slot,
        } => {
            if let Some(item) = craft {
                let item = crate::network::names::item(&item)?;
                let size = grid_size(&player.inventory, |_, _| true);
                let recipe = recipes_for(item)
                    .find(|recipe| {
                        shared::players::inventory::plan_grid_fill(
                            &player.inventory,
                            recipe.index,
                            1,
                            size,
                        )
                        .is_ok_and(|fill| fill.plan.is_some())
                    })
                    .ok_or_else(|| {
                        format!(
                            "{} cannot be crafted now: its ingredients are missing, or it needs \
                             a crafting table opened (`OpenCraftingTable`)",
                            api::item_name(item)
                        )
                    })?;
                actions.push(InventoryAction::FillCraftingGrid {
                    recipe: recipe.index,
                    times: times.max(1),
                });
                actions.push(InventoryAction::CraftAll);
            }
            if actions.len() > MOST_ACTIONS {
                return Err(format!("{MOST_ACTIONS} inventory actions at most"));
            }
            let slot = check_slot(slot)?;
            if actions.is_empty() && slot.is_none() {
                return Err("give `actions`, `craft` or `slot`".to_string());
            }
            let told = format!("{} inventory actions", actions.len());
            queued = actions;
            Task::new(Doing::Inventory, told, slot.or(Some(player.hotbar_slot)))
        }
    };
    Ok((task, queued))
}

fn centre(cell: IVec3) -> Vec3 {
    cell.as_vec3() + Vec3::splat(0.5)
}

/// Whether `cell` holds a block one stands on, or breaks.
fn is_solid(chunks: &ChunkMap, cell: IVec3) -> bool {
    chunks
        .get_block(cell)
        .is_some_and(|block| !matches!(block.id.get_hitbox(), BlockHitbox::None))
}

/// Where the feet of a player spawned beside `player` go: a cell near it with room for a player
/// and ground under it, beside it first, then around.
fn spot_beside(chunks: &ChunkMap, player: &Player) -> Option<Vec3> {
    let feet = (player.position - Vec3::Y * player.height / 2.0 + Vec3::Y * 0.01)
        .floor()
        .as_ivec3();
    let right = player.camera_transform.right().as_vec3();
    let aside = if right.x.abs() > right.z.abs() {
        IVec3::new(right.x.signum() as i32, 0, 0)
    } else {
        IVec3::new(0, 0, right.z.signum() as i32)
    };
    let room = |cell: IVec3| chunks.get_block(cell).is_none();
    let fits =
        |cell: IVec3| room(cell) && room(cell + IVec3::Y) && is_solid(chunks, cell - IVec3::Y);
    let mut tries = vec![feet + aside * 2, feet - aside * 2];
    for radius in 1..=4i32 {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs().max(dz.abs()) == radius {
                    for dy in [0, 1, -1] {
                        tries.push(feet + IVec3::new(dx, dy, dz));
                    }
                }
            }
        }
    }
    tries
        .into_iter()
        .find(|&cell| fits(cell))
        .map(|cell| Vec3::new(cell.x as f32 + 0.5, cell.y as f32, cell.z as f32 + 0.5))
}

trait Flat {
    fn truncate_y(self) -> bevy::math::Vec2;
}

impl Flat for Vec3 {
    fn truncate_y(self) -> bevy::math::Vec2 {
        bevy::math::Vec2::new(self.x, self.z)
    }
}

/// The `body` argument of the tools.
fn body_property(what: &str) -> Value {
    json!({
        "enum": ["player", "claude"],
        "description": format!("The body {what}: `player`, the player whose hand you took, or \
            `claude`, the Claude player you spawned."),
    })
}

fn cell() -> Value {
    json!({ "type": "array", "items": { "type": "integer" }, "minItems": 3, "maxItems": 3 })
}

fn point() -> Value {
    json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 })
}

fn slot() -> Value {
    json!({
        "type": "integer",
        "description": format!("The hotbar slot (0 to {}) to hold for it; the one in hand by \
            default.", HOTBAR_SLOTS - 1),
    })
}

/// A tool of the bodies: `name`, `description`, and its `properties` beside `body`, those of
/// `required` with it.
fn body_tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    let mut all = json!({ "body": body_property("that does it") });
    if let (Some(all), Value::Object(properties)) = (all.as_object_mut(), properties) {
        all.extend(properties);
    }
    let mut required: Vec<&str> = required.to_vec();
    required.insert(0, "body");
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": all,
            "required": required,
            "additionalProperties": false,
        },
    })
}

/// The tools that play the bodies, Claude's (`super::mcp::tools`).
pub fn tools() -> Vec<Value> {
    let order = "It answers at once and goes on over the ticks, a new order replacing it: \
        follow it with `body_state` (`wait`).";
    vec![
        body_tool(
            "body_control",
            "Takes control of a body or lets it go. `take_hand` (body `player`): you play the \
             player, in their place, until you `give_back` or they press a key of their own, \
             which takes it back at once (you are told). Only when the player asked you to \
             play or act for them. `spawn` (body `claude`): a player named Claude appears \
             beside the player, a real player of the world under its rules (in survival: its \
             own inventory, empty at first, health, hunger, death and respawn), that you play \
             with the other tools; `dismiss` takes it away. `stop`: the body drops its order \
             and stands still.",
            json!({ "action": { "enum": ["take_hand", "give_back", "spawn", "dismiss", "stop"] } }),
            &["action"],
        ),
        body_tool(
            "body_go",
            &format!(
                "The body walks to `to`, where its feet go (x, y, z: y the top of the \
                block it stands on, plus one), along a way it finds around walls and up steps \
                of one block; `sprint` runs, `sneak` creeps (and never falls off an edge), \
                `jump` jumps all the way, `direct` runs straight at it without a way, jumping \
                gaps. 256 blocks at most. Done once there; `stuck` while it cannot move. \
                {order}"
            ),
            json!({
                "to": point(),
                "sprint": { "type": "boolean" },
                "sneak": { "type": "boolean" },
                "jump": { "type": "boolean" },
                "direct": { "type": "boolean" },
            }),
            &["to"],
        ),
        body_tool(
            "body_look",
            &format!("The body turns to look at the point `at`. {order}"),
            json!({ "at": point() }),
            &["at"],
        ),
        body_tool(
            "body_break",
            &format!(
                "The body breaks the block `at` with the item in hand (a pickaxe for \
                stone, an axe for wood: by hand, hard blocks take long and some drop \
                nothing), walking within reach first. It takes the time the rules give, and \
                the block drops what it drops: walk over it to pick it up. {order}"
            ),
            json!({ "at": cell(), "slot": slot() }),
            &["at"],
        ),
        body_tool(
            "body_place",
            &format!(
                "The body lays the block of its hotbar slot in the empty cell `at`, \
                against a block next to it, walking within reach first. In survival it uses \
                one from its inventory. {order}"
            ),
            json!({ "at": cell(), "slot": slot() }),
            &["at"],
        ),
        body_tool(
            "body_strike",
            &format!(
                "The body strikes a `mob` (its id in `body_state` or `mobs`) or a \
                `player` (by name) with the item in hand, following it, until it dies. \
                {order}"
            ),
            json!({
                "mob": { "type": "string" },
                "player": { "type": "string" },
                "slot": slot(),
            }),
            &[],
        ),
        body_tool(
            "body_use",
            &format!(
                "The body holds the right button with the item in hand for `seconds` \
                (0: a click; 10 at most), looking at `at` if given: eats or drinks (hold 2), \
                draws and shoots a bow, uses an item, opens a door, a chest or a crafting \
                table aimed at. {order}"
            ),
            json!({ "at": point(), "slot": slot(), "seconds": { "type": "number" } }),
            &[],
        ),
        body_tool(
            "body_inventory",
            &format!(
                "Does in the inventory of the body what a player's clicks do, in order: \
                 `slot` takes that hotbar slot in hand; `actions` as the game sends them \
                 (\"Close\", {{\"LeftClickSlot\": 9}}, {{\"QuickMoveSlot\": 9}} to shift-click \
                 (puts armour on), {{\"SwapWithHotbar\": {{\"slot\": 12, \"hotbar\": 0}}}}, \
                 {{\"DropSlot\": {{\"slot\": 3, \"all\": true}}}}, {{\"OpenCraftingTable\": [x, y, \
                 z]}}, {{\"OpenChest\": [x, y, z]}}, \"TakeCraftResult\"...); `craft` crafts an \
                 item by its name, `times` rounds of its recipe (1 by default), from what the \
                 inventory holds: 2 by 2 recipes anywhere, 3 by 3 once a crafting table within \
                 reach is opened. Slots: {}. {order}",
                api::slot_layout()
            ),
            json!({
                "actions": { "type": "array" },
                "craft": { "type": "string" },
                "times": { "type": "integer" },
                "slot": { "type": "integer" },
            }),
            &[],
        ),
        body_tool(
            "body_say",
            "The Claude player writes `text` in the chat, as a player does (body `claude`).",
            json!({ "text": { "type": "string" } }),
            &["text"],
        ),
        body_tool(
            "body_state",
            &format!(
                "What the body is: `feet`, `eyes`, `look`, `target` (the block it aims \
                at), its game mode, health and food (of 20), whether it is dead, the slot \
                `selected`, what is `in_hand`, its inventory `slots`, the `players` and \
                `mobs` near, and its `order`: what it is, `working`, `done`, `stuck` (it \
                cannot move and keeps trying) or `failed` (and `why`). With `wait` (seconds, \
                {LONGEST_WAIT} at most), answers once the order is no longer working, or \
                when the time is up."
            ),
            json!({ "wait": { "type": "number" } }),
            &[],
        ),
    ]
}
