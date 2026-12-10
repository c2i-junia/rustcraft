//! The Pass's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) in points. Braise against Givre, each side in its base across a corridor
//! of void: the players build a bridge of their wool to the other base and drop into its goal, a
//! hole at its back. Each goal puts everyone in the pen over its base while the last seconds of the
//! point play again, each player drawn as itself (`ghosts::play_replay`), then the bridges go,
//! and the next point starts from the bases. The first side to 5 goals wins, or the side with
//! more after 10 minutes.
//!
//! The players build only in the corridor (`players::set_build_zones`), the keystone at its middle
//! left out; a fall into the void, or a death, waits 2 s in the pen; one's own goal scores
//! nothing; both sides scoring in the same tick play the point again. Each point gives the wool,
//! the sword, the bow and the arrows again.

mod bots;

use common::{Check, Row, Scoring, FLOOR_Y};
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, COLOURS, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{CameraShot, CameraSubject, HudEntry, RoundHud};
use rustcraft_modapi::ghosts::{GhostId, PlaybackId};
use rustcraft_modapi::prelude::*;

/// Where the sounds of the whole map are played from: over the keystone, heard in the bases and
/// the gallery (`client::play_sound` reaches 48 blocks).
const MIDDLE: Vec3 = Vec3 {
    x: 0.5,
    y: (FLOOR_Y + 4) as f32,
    z: 0.5,
};
/// The most players a ghost is played to (`ghosts::play`).
const MAX_VIEWERS: usize = 16;
/// The seconds everyone waits in its pen when both sides scored in the same tick, before the
/// point is played again.
const BOTH_SCORED_SECS: u64 = 3;

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// A point is played.
    Running,
    /// A goal was scored: everyone waits in its pen, the replay plays, until the tick given.
    Goal(u64),
    /// The game is decided: the round of the kit is over.
    Over,
}

/// A player of the game.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fighter {
    player: PlayerId,
    side: usize,
    /// Its place among the players of its side, and how many they are.
    index: usize,
    of: usize,
    /// Its goals, and the players of the other side it killed, in the game.
    goals: u32,
    kills: u32,
    /// The tick it leaves its pen at, while it waits there.
    penned: Option<u64>,
    /// The tick its way has been recorded from, for the replay of a goal.
    recorded: u64,
}

/// The items the game hands out.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Items {
    wool: [ItemId; 2],
    sword: ItemId,
    bow: ItemId,
    arrow: ItemId,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Passes {
    items: Items,
    gold: BlockId,
    step: Step,
    /// The goals of each side, and the tick the game started at.
    goals: [u32; 2],
    start: u64,
    fighters: Vec<Fighter>,
    /// The ghosts of the replay, and their playbacks.
    ghosts: Vec<GhostId>,
    playbacks: Vec<PlaybackId>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn region(([x0, y0, z0], [x1, y1, z1]): common::Zone) -> Region {
    Region {
        min: BlockPos {
            x: x0,
            y: y0,
            z: z0,
        },
        max: BlockPos {
            x: x1,
            y: y1,
            z: z1,
        },
    }
}

impl Passes {
    /// The feet of `player`, if it is connected.
    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.fighters.iter().position(|f| f.player == player)
    }

    /// Whether each side still has a player in the game.
    fn sides_present(&self, ctx: &Ctx) -> [bool; 2] {
        let mut present = [false; 2];
        for fighter in &self.fighters {
            present[fighter.side] |= ctx.is_alive(fighter.player);
        }
        present
    }

    /// The ticks the game ran.
    fn elapsed(&self, now: u64) -> u64 {
        now.saturating_sub(self.start)
    }

    /// Takes the bridges away: the corridor whole goes to air, and its keystone is laid again.
    fn clear_corridor(&self, ctx: &mut Ctx) {
        ctx.host.fill(region(common::corridor()), AIR);
        let [x, y, z] = common::KEYSTONE;
        ctx.host.fill(region(([x, y, z], [x, y, z])), self.gold);
    }

    /// Puts the player `index` at its start, armed for a point: its sword, its bow and arrows, a
    /// stack of its side's wool, in survival, building in the corridor only. Its way is recorded
    /// from now, for the replay of a goal.
    fn release(&mut self, ctx: &mut Ctx, index: usize) {
        let now = ctx.now();
        let fighter = &mut self.fighters[index];
        fighter.penned = None;
        fighter.recorded = now;
        let (player, side) = (fighter.player, fighter.side);
        let (feet, yaw) = common::start(side, fighter.index, fighter.of);
        let items = self.items;
        let host = &mut *ctx.host;
        host.teleport_facing(player, vec3(feet), yaw, 0.0);
        host.set_game_mode(player, GameMode::Survival);
        host.clear_inventory(player);
        host.clear_effects(player);
        host.set_health(player, 20);
        host.set_hunger(player, 20);
        host.set_slot(player, 0, items.sword, 1);
        host.set_slot(player, 1, items.wool[side], common::WOOL_COUNT);
        host.set_slot(player, 2, items.bow, 1);
        host.set_slot(player, 8, items.arrow, common::ARROWS);
        host.select_slot(player, 1);
        let zones: Vec<Region> = common::build_zones().into_iter().map(region).collect();
        host.set_build_zones(player, Some(&zones));
        host.record_start(player);
    }

    /// Puts the player `index` in its side's pen until `until`, with nothing in hand and nothing
    /// to build.
    fn pen(&mut self, ctx: &mut Ctx, index: usize, until: u64) {
        let fighter = &mut self.fighters[index];
        fighter.penned = Some(until);
        let player = fighter.player;
        let (feet, yaw) = common::pen(fighter.side, fighter.index, fighter.of);
        let host = &mut *ctx.host;
        host.teleport_facing(player, vec3(feet), yaw, 20.0);
        host.set_game_mode(player, GameMode::Adventure);
        host.clear_inventory(player);
        host.clear_effects(player);
        host.set_health(player, 20);
        host.set_build_zones(player, Some(&[]));
    }

    /// A point starts: every player of the game leaves its pen for its start.
    fn start_point(&mut self, ctx: &mut Ctx) {
        self.step = Step::Running;
        for index in 0..self.fighters.len() {
            if ctx.is_alive(self.fighters[index].player) {
                self.release(ctx, index);
            }
        }
    }

    /// The player `index` dropped into the other side's goal: a goal for its side. Everyone goes
    /// to its pen, and the last seconds of the point play again from there, each player drawn as
    /// itself with the bridges as they were.
    fn goal(&mut self, ctx: &mut Ctx, index: usize) {
        let now = ctx.now();
        let (scorer, side) = (self.fighters[index].player, self.fighters[index].side);
        self.goals[side] += 1;
        self.fighters[index].goals += 1;
        // the replay: the way of each player, from a little before the goal, at half speed,
        // the scorer's first, the camera turning about them
        let viewers: Vec<PlayerId> = ctx.connected().into_iter().take(MAX_VIEWERS).collect();
        let mut order: Vec<usize> = (0..self.fighters.len()).collect();
        order.sort_by_key(|&i| i != index);
        for fighter in order.iter().map(|&i| &self.fighters[i]) {
            if !ctx.is_alive(fighter.player) {
                continue;
            }
            let Some(ghost) = ctx.host.record_stop(fighter.player) else {
                continue;
            };
            self.ghosts.push(ghost);
            let Some(from) = common::replay_from(now.saturating_sub(fighter.recorded)) else {
                continue;
            };
            let colour = COLOURS[fighter.side];
            let speed = common::REPLAY_SPEED;
            if let Some(playback) = ctx.host.play_replay(&viewers, ghost, from, colour, speed) {
                self.playbacks.push(playback);
            }
        }
        let name = ctx.name(scorer);
        if !self.playbacks.is_empty() {
            let shot = CameraShot {
                subject: CameraSubject::Ghosts(self.playbacks.clone()),
                seconds: common::REPLAY_SECS as f32 / common::REPLAY_SPEED,
                caption: client::lang("pass.replay", &[&name]),
            };
            for &player in &viewers {
                ctx.host.set_camera_shot(player, Some(&shot));
            }
        }
        let until = now + common::GOAL_SECS * TICKS_PER_SECOND;
        for i in 0..self.fighters.len() {
            if ctx.is_alive(self.fighters[i].player) {
                self.pen(ctx, i, until);
            }
        }
        self.step = Step::Goal(until);
        let [braise, givre] = self.goals.map(|g| g.to_string());
        let title = client::lang("pass.goal", &[]);
        let score = client::lang("pass.goal.score", &[&name, &braise, &givre]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &score);
            let sound = match self.index_of(player).map(|i| self.fighters[i].side) {
                Some(s) if s == side => "ui/victory",
                Some(_) => "ui/refused",
                None => "ui/click",
            };
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
        }
        client::play_sound("ui/boss_bar", MIDDLE, 1.0);
        ctx.tell_all_lang(&client::lang(
            "pass.chat.goal",
            &[&name, &braise.to_string(), &givre.to_string()],
        ));
    }

    /// Players of both sides dropped into the other goal in the same tick: no goal, everyone
    /// waits in its pen a moment, and the point is played again from the bases.
    fn both_scored(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        for index in 0..self.fighters.len() {
            let player = self.fighters[index].player;
            if !ctx.is_alive(player) {
                continue;
            }
            if let Some(ghost) = ctx.host.record_stop(player) {
                self.ghosts.push(ghost);
            }
        }
        let until = now + BOTH_SCORED_SECS * TICKS_PER_SECOND;
        for index in 0..self.fighters.len() {
            if ctx.is_alive(self.fighters[index].player) {
                self.pen(ctx, index, until);
            }
        }
        self.step = Step::Goal(until);
        let title = client::lang("pass.both_scored", &[]);
        let again = client::lang("pass.both_scored.again", &[]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &again);
            ctx.host.play_sound_for(player, "ui/click", 1.0, 0.8);
        }
        ctx.tell_all_lang(&again);
    }

    /// The replay is over: its ghosts go, and the players have their eyes back.
    fn end_replay(&mut self, ctx: &mut Ctx) {
        for player in ctx.connected() {
            ctx.host.set_camera_shot(player, None);
        }
        for playback in self.playbacks.drain(..) {
            ctx.host.stop_ghost(playback);
        }
        for ghost in self.ghosts.drain(..) {
            ctx.host.forget_ghost(ghost);
        }
    }

    /// Each player of a point: out of its pen when its time is up, else into it after a fall or
    /// a drop into its own goal; a drop into the other goal scores, unless a player of the other
    /// side scored in the same tick too (`common::scoring`).
    fn watch(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        let mut scorers = Vec::new();
        for index in 0..self.fighters.len() {
            let fighter = &self.fighters[index];
            let (player, side) = (fighter.player, fighter.side);
            if !ctx.is_alive(player) || ctx.member(player).is_some_and(|m| m.dead) {
                continue;
            }
            match fighter.penned {
                Some(until) if now >= until => {
                    self.release(ctx, index);
                    continue;
                }
                Some(_) => continue,
                None => {}
            }
            let Some(feet) = Self::feet(ctx, player) else {
                continue;
            };
            match common::check(side, feet) {
                Check::Playing => {}
                Check::Scored => scorers.push(index),
                Check::OwnGoal | Check::Fell => {
                    let own = common::check(side, feet) == Check::OwnGoal;
                    let key = if own { "pass.own_goal" } else { "pass.fell" };
                    self.pen(ctx, index, now + common::RESPAWN_SECS * TICKS_PER_SECOND);
                    ctx.host.action_bar_lang(player, &client::lang(key, &[]));
                    ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
                }
            }
        }
        match common::scoring(scorers.iter().map(|&i| self.fighters[i].side)) {
            Scoring::Nobody => {}
            Scoring::Side(_) => self.goal(ctx, scorers[0]),
            Scoring::Both => self.both_scored(ctx),
        }
    }
}

impl Game for Passes {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(_: &mut Registry) -> Self {
        // the players fight and build; no hunger, no mob, nothing dropped (the wool broken would
        // pile up); a fall hurts, as in a fight: one from a tower onto a bridge may kill, and
        // `on_death` pens its player as any death
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", true),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the slide alone, as fair for all; nothing that saves a player knocked
            // off the edge (a ledge grabbed, a wall kicked, wings, a hook) nor that flies over
            // the fight
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("bouncing", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        Passes {
            items: Items {
                wool: common::WOOL_ITEMS.map(item),
                sword: item(common::SWORD_ITEM),
                bow: item(common::BOW_ITEM),
                arrow: item(common::ARROW_ITEM),
            },
            gold: block(common::GOLD_BLOCK),
            step: Step::Over,
            goals: [0; 2],
            start: 0,
            fighters: Vec::new(),
            ghosts: Vec::new(),
            playbacks: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("pass.name", 2, 2, vec3(common::WAITING_SPAWN));
        // The slide, lent and locked (`docs/rfcs/accessories.md`), without the knee pads of the
        // other fights: nothing softens a fall here, so that a tower is as high as it looks
        settings.loadout = Some(vec![item(common::GREAVES_ITEM)]);
        settings.stage = MIDDLE;
        settings.stage_radius = (common::BASE_FAR + 2) as f32;
        settings.teams = common::SIDE_NAMES.map(String::from).to_vec();
        settings.intro_goal = "pass.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::WOOL_ITEMS[0], "pass.intro.build"),
            rule(common::GOLD_BLOCK, "pass.intro.goal_hole"),
            rule(common::SWORD_ITEM, "pass.intro.fight"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.goals = [0; 2];
        self.start = ctx.now();
        let sides: Vec<usize> = players
            .iter()
            .enumerate()
            .map(|(i, &p)| ctx.team_of(p).unwrap_or(i) % 2)
            .collect();
        self.fighters = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Fighter {
                player,
                side: sides[i],
                index: sides[..i].iter().filter(|&&s| s == sides[i]).count(),
                of: sides.iter().filter(|&&s| s == sides[i]).count(),
                goals: 0,
                kills: 0,
                penned: None,
                recorded: 0,
            })
            .collect();
        for fighter in &self.fighters {
            // a death comes back in the pen, where `on_respawn` holds it
            let (feet, _) = common::pen(fighter.side, fighter.index, fighter.of);
            ctx.host.set_spawn(fighter.player, Some(vec3(feet)));
            let side = common::SIDE_NAMES[fighter.side].to_lowercase();
            let you = client::lang(&format!("pass.you_{side}"), &[]);
            ctx.host.action_bar_lang(fighter.player, &you);
        }
        ctx.tell_all_lang(&client::lang("pass.chat.welcome.duel", &[]));
        self.start_point(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        match self.step {
            Step::Running => {
                self.watch(ctx);
                if self.step == Step::Running && common::left_ticks(self.elapsed(now)) == 0 {
                    self.step = Step::Over;
                }
            }
            Step::Goal(until) if now >= until => {
                self.end_replay(ctx);
                if common::decided(self.goals, self.elapsed(now)) {
                    self.step = Step::Over;
                } else {
                    self.clear_corridor(ctx);
                    self.start_point(ctx);
                    for player in ctx.connected() {
                        ctx.host.show_title(player, "minigame.go", "");
                    }
                    client::play_sound("ui/enchant", MIDDLE, 1.0);
                }
            }
            _ => {}
        }
    }

    /// A death is not the end: a kill of the other side counts for the killer, and the player
    /// comes back at once in its pen (`on_respawn`).
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        let side = self.index_of(player).map(|i| self.fighters[i].side);
        if let Some(k) = killer.and_then(|k| self.index_of(k)) {
            if Some(self.fighters[k].side) != side {
                self.fighters[k].kills += 1;
            }
        }
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        let until = match self.step {
            Step::Goal(until) => until,
            _ => ctx.now() + common::RESPAWN_SECS * TICKS_PER_SECOND,
        };
        self.pen(ctx, index, until);
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over || !self.sides_present(ctx).iter().all(|&here| here)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a side whose players all left ranks after the other
        let present = self.sides_present(ctx);
        let keys = [0, 1].map(|side| {
            self.goals[side]
                + if present[side] {
                    common::GOALS_TO_WIN * 2
                } else {
                    0
                }
        });
        let places = common::placements(keys);
        self.fighters
            .iter()
            .map(|fighter| Standing {
                player: fighter.player,
                placement: places[fighter.side],
                won: common::won(places[fighter.side], places),
                score: i64::from(self.goals[fighter.side]),
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again, or a round begins: the bridges go, the replay too, and
    /// the game forgets its players; `on_start` sets the rest again.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.end_replay(ctx);
        self.clear_corridor(ctx);
        self.goals = [0; 2];
        self.fighters.clear();
        self.step = Step::Over;
    }

    /// The time left, red in the last minute, and the goals of each side.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let mine = self.index_of(viewer).map(|i| self.fighters[i].side);
        let entries = (0..2)
            .map(|side| HudEntry {
                label: common::SIDE_NAMES[side].to_string(),
                value: self.goals[side].to_string(),
                color: COLOURS[side],
                you: mine == Some(side),
                out: false,
            })
            .collect();
        let left = common::left_ticks(self.elapsed(ctx.now()));
        Some(RoundHud {
            clock: clock(left),
            urgent: left <= common::URGENT_SECS * TICKS_PER_SECOND,
            entries,
            objective: "pass.hud.objective".to_string(),
        })
    }

    /// The player's own goals and kills, for the trophies and the challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(fighter) = self.fighters.iter().find(|f| f.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("goals".to_string(), i64::from(fighter.goals)),
            ("kills".to_string(), i64::from(fighter.kills)),
        ]
    }

    /// The goals of the player's side.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "pass.results.goals".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .fighters
            .iter()
            .map(|fighter| Row {
                name: ctx.name(fighter.player),
                side: fighter.side,
                goals: fighter.goals,
                kills: fighter.kills,
            })
            .collect();
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        let left = common::left_ticks(self.elapsed(ctx.now()));
        common::sidebar(self.goals, left, &rows, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Passes>);
