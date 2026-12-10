//! The Room Without Up's gameplay (the pack `weightless`), as the pack's `gameplay.wasm`: a match
//! of the kit of the mini-games (`docs/MINIGAMES.md`) in a weightless cube room. Braise starts on
//! the west wall, Givre on the east one, each player held there by its magnetic boots, with a
//! jetpack, a bow, arrows and a dagger lent for the match.
//!
//! A hit freezes the player struck for `FREEZE_SECS`: its jetpack and its boots are taken (the
//! accessories locked empty, `lock_accessories`), its weapons too, and it drifts where the hit
//! threw it, its blows shielded (`set_damage_immune`) and the other hurts ignored; then all is
//! given back where it floats. Every client draws it shut in ice meanwhile
//! (`scenery::set_player_frozen`), its ice shattering as it thaws. Each hit scores for the other side: the first to `HITS_TO_WIN`
//! wins, or the side ahead when the time is up, a tie being a draw. The rounds are the kit's
//! (the option Match).
//!
//! The engine tells a mod no hit: the game reads each player's health each tick, and a fall of
//! it is a hit, credited to the nearest player of the other side not frozen (an arrow's
//! included). A death, which a hit should not cause, counts as a hit too: the player comes back
//! frozen on its wall.

use common::{Row, SIDE_NAMES};
use rustcraft_minigame_kit::{
    rule, Ctx, Game, Host, MiniGame, ResultLine, Settings, Standing, COLOURS, TICKS_PER_SECOND,
};
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;

/// Where the sounds of the whole room are played from: its middle.
const MIDDLE: Vec3 = Vec3 {
    x: common::CENTRE[0],
    y: common::CENTRE[1],
    z: common::CENTRE[2],
};
/// How often the frozen are told their time left, and the arrows are given again, in ticks.
const SHOW_EVERY: u64 = 10;
const ARROWS_EVERY: u64 = 40;
/// The bots: how near a foe is struck with the dagger rather than shot (their bows:
/// `common::SHOT_TICKS`, `bot_aim`).
const MELEE_REACH: f32 = 3.0;

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The match is played.
    Play,
    /// The match is decided, or not begun.
    Over,
}

/// A player of the match.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Fighter {
    player: PlayerId,
    side: usize,
    /// Its place among the players of its side.
    index: usize,
    /// The hits it landed, and the times it was frozen.
    hits: u32,
    frozen: u32,
    /// Its health last tick, and the tick it thaws at while it is frozen.
    health: u32,
    until: Option<u64>,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Room {
    step: Step,
    /// The tick the match began at, and the hits each side scored.
    start: u64,
    hits: [u32; 2],
    fighters: Vec<Fighter>,
    /// Whether both sides had players at the start: a match of one side (the bench) goes on to
    /// its time.
    two_sides: bool,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// The accessories lent for the match.
fn loadout() -> Vec<ItemId> {
    common::LOADOUT.map(item).to_vec()
}

impl Room {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.fighters.iter().position(|f| f.player == player)
    }

    fn side_of(&self, player: PlayerId) -> Option<usize> {
        self.index_of(player).map(|i| self.fighters[i].side)
    }

    /// Whether each side still has a player in the match.
    fn sides_present(&self, ctx: &Ctx) -> [bool; 2] {
        let mut present = [false; 2];
        for fighter in &self.fighters {
            present[fighter.side] |= ctx.is_alive(fighter.player);
        }
        present
    }

    fn elapsed(&self, ctx: &Ctx) -> u64 {
        ctx.now().saturating_sub(self.start)
    }

    /// Gives the player `index` its weapons and its arrows.
    fn arm(host: &mut dyn Host, player: PlayerId) {
        host.clear_inventory(player);
        for (slot, name, count) in common::ITEMS {
            host.set_slot(player, slot, item(name), count);
        }
        host.select_slot(player, 0);
    }

    /// The player `index` is frozen: no jetpack, no boots, no weapons, its blows shielded.
    fn hold_frozen(host: &mut dyn Host, player: PlayerId) {
        host.lock_accessories(player, &[]);
        host.clear_inventory(player);
        host.set_damage_immune(player, true);
        host.set_health(player, 20);
    }

    /// The player `index` thaws where it floats: its jetpack, its boots and its weapons back.
    fn thaw(&mut self, host: &mut dyn Host, index: usize) {
        let fighter = &mut self.fighters[index];
        fighter.until = None;
        fighter.health = 20;
        let player = fighter.player;
        scenery::set_player_frozen(player, None);
        host.lock_accessories(player, &loadout());
        Self::arm(host, player);
        host.set_damage_immune(player, false);
        host.set_health(player, 20);
        host.action_bar_lang(player, &client::lang("weightless.thawed", &[]));
        host.play_sound_for(player, "ui/click", 1.0, 1.4);
    }

    /// The nearest player of the other side than `side`, not frozen, to `at`.
    fn nearest_foe(&self, ctx: &Ctx, side: usize, at: Vec3) -> Option<(usize, Vec3)> {
        self.fighters
            .iter()
            .enumerate()
            .filter(|(_, f)| f.side != side && f.until.is_none() && ctx.is_alive(f.player))
            .filter_map(|(i, f)| Some((i, ctx.host.position(f.player)?)))
            .min_by(|a, b| distance(a.1, at).total_cmp(&distance(b.1, at)))
    }

    /// The player `index` was hit, by `by` if the game knows: it is frozen, and the other side
    /// scores.
    fn freeze(&mut self, ctx: &mut Ctx, index: usize, by: Option<PlayerId>) {
        let now = ctx.now();
        let (player, side) = (self.fighters[index].player, self.fighters[index].side);
        let at = ctx.host.position(player);
        let striker = by
            .and_then(|by| self.index_of(by))
            .filter(|&k| self.fighters[k].side != side)
            .or_else(|| at.and_then(|at| self.nearest_foe(ctx, side, at).map(|(k, _)| k)));
        let fighter = &mut self.fighters[index];
        fighter.until = Some(now + common::FREEZE_SECS * TICKS_PER_SECOND);
        fighter.frozen += 1;
        fighter.health = 20;
        self.hits[common::scoring_side(side)] += 1;
        Self::hold_frozen(ctx.host, player);
        scenery::set_player_frozen(player, Some((common::FREEZE_SECS * 1000) as u32));
        let name = ctx.name(player);
        let score = [self.hits[0].to_string(), self.hits[1].to_string()];
        match striker {
            Some(k) => {
                self.fighters[k].hits += 1;
                let by = self.fighters[k].player;
                let from = ctx.host.position(by).map(|p| [p.x, p.y, p.z]);
                if let Some(at) = at {
                    let push = common::push([at.x, at.y, at.z], from);
                    ctx.host.launch(player, vec3(push));
                }
                let by_name = ctx.name(by);
                ctx.tell_all_lang(&client::lang(
                    "weightless.chat.hit",
                    &[&by_name, &name, &score[0], &score[1]],
                ));
                ctx.host.show_title_lang(
                    player,
                    &client::lang("weightless.frozen", &[]),
                    &client::lang("weightless.frozen.by", &[&by_name]),
                );
                ctx.host
                    .action_bar_lang(by, &client::lang("weightless.hit", &[&name]));
                ctx.host.play_sound_for(by, "bow/hit_player", 1.0, 1.0);
            }
            None => {
                ctx.tell_all_lang(&client::lang(
                    "weightless.chat.frozen",
                    &[&name, &score[0], &score[1]],
                ));
                ctx.host.show_title_lang(
                    player,
                    &client::lang("weightless.frozen", &[]),
                    &client::lang("weightless.frozen.sub", &[]),
                );
            }
        }
        ctx.host.play_sound_for(player, "break/glass1", 1.0, 1.0);
    }

    /// The hits of the tick, the thaws, and the arrows given again.
    fn watch(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        for index in 0..self.fighters.len() {
            let (player, before, until) = {
                let f = &self.fighters[index];
                (f.player, f.health, f.until)
            };
            if !ctx.is_alive(player) {
                continue;
            }
            match until {
                Some(until) if now >= until => self.thaw(ctx.host, index),
                Some(until) => {
                    // frozen: nothing more hurts it
                    if players::health(player).is_some_and(|h| h > 0 && h < 20) {
                        ctx.host.set_health(player, 20);
                    }
                    if now.is_multiple_of(SHOW_EVERY) {
                        let left = until.saturating_sub(now).div_ceil(TICKS_PER_SECOND);
                        let text = client::lang("weightless.frozen.left", &[&left.to_string()]);
                        ctx.host.action_bar_lang(player, &text);
                    }
                }
                None => {
                    let Some(health) = players::health(player) else {
                        continue;
                    };
                    self.fighters[index].health = health;
                    if health > 0 && health + common::HIT_DAMAGE <= before {
                        self.freeze(ctx, index, None);
                    } else if now.is_multiple_of(ARROWS_EVERY)
                        && ctx.host.count_item(player, item(common::ARROW_ITEM))
                            < common::ARROWS_LOW
                    {
                        let arrows = common::ITEMS[2];
                        ctx.host
                            .set_slot(player, common::ARROW_SLOT, item(arrows.1), arrows.2);
                    }
                }
            }
        }
    }

    /// The match is decided: everyone thaws, empty-handed, and hears it.
    fn end(&mut self, ctx: &mut Ctx) {
        self.step = Step::Over;
        for index in 0..self.fighters.len() {
            let player = self.fighters[index].player;
            if !ctx.is_alive(player) {
                continue;
            }
            self.fighters[index].until = None;
            scenery::set_player_frozen(player, None);
            ctx.host.lock_accessories(player, &loadout());
            ctx.host.set_damage_immune(player, false);
            ctx.host.clear_inventory(player);
        }
        client::play_sound("ui/boss_bar", MIDDLE, 1.0);
    }

    /// The orders of the bot `bot`: from where its boots hold it, or where it drifts, it shoots
    /// the nearest foe not frozen with its bow, drawing and letting go in turn, aimed where the
    /// foe was as it began to draw and off it by the error of the shot (`common::bot_aim`), and
    /// strikes it with its dagger once it is near.
    fn drive_bot(&self, ctx: &mut Ctx, bot: PlayerId) {
        let mut mind = ctx.mind(bot);
        let seen = mind.goal.take();
        let Some(index) = self.index_of(bot) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let fighter = &self.fighters[index];
        let at = ctx.host.position(bot);
        let foe = at.and_then(|at| self.nearest_foe(ctx, fighter.side, at));
        let orders = match (self.step, fighter.until, at, foe) {
            (Step::Play, None, Some(at), Some((k, p))) => {
                if distance(at, p) <= MELEE_REACH {
                    Orders {
                        attack: Some(self.fighters[k].player),
                        look_at: Some(p),
                        slot: Some(1),
                        ..standing()
                    }
                } else {
                    // each its own beat, so that they do not all shoot at once
                    let cycle = ctx.now() + bot.wrapping_mul(13);
                    let beat = cycle % common::SHOT_TICKS;
                    let shot = (cycle / common::SHOT_TICKS).wrapping_add(bot);
                    // drawing, up to the tick it lets go, it keeps aiming where it saw its foe
                    // as it began
                    let drawing = beat <= common::DRAW_TICKS;
                    let seen = seen
                        .filter(|_| drawing && beat > 0)
                        .unwrap_or([p.x, p.y, p.z]);
                    mind.goal = drawing.then_some(seen);
                    let aim = common::bot_aim([at.x, at.y, at.z], seen, shot);
                    Orders {
                        look_at: Some(vec3(aim)),
                        use_item: beat < common::DRAW_TICKS,
                        slot: Some(0),
                        ..standing()
                    }
                }
            }
            _ => standing(),
        };
        ctx.set_mind(bot, mind);
        ctx.host.order_bot(bot, &orders);
    }
}

impl Game for Room {
    fn setup(_: &mut Registry) -> Self {
        // the players fight each other and nothing else: no hunger, no mob, nothing dropped, no
        // harm from a fall (none in the room), and of the moves only the jetpack and the boots
        for (rule, value) in [
            ("pvp", true),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            ("jetpacking", true),
            ("magnetising", true),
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
        Room {
            step: Step::Over,
            start: 0,
            hits: [0; 2],
            fighters: Vec::new(),
            two_sides: true,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("weightless.name", 2, 8, vec3(common::WAITING_SPAWN));
        // The jetpack and the magnetic boots, lent and locked (`docs/rfcs/accessories.md`)
        settings.loadout = Some(loadout());
        settings.teams = SIDE_NAMES.map(String::from).to_vec();
        settings.stage = MIDDLE;
        // the intro's camera turns inside the room, not about its walls
        settings.stage_radius = 12.0;
        settings.intro_goal = "weightless.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("jetpack", "weightless.intro.jetpack"),
            rule("magnetic_boots", "weightless.intro.boots"),
            rule("bow", "weightless.intro.freeze"),
        ];
        settings
    }

    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        self.start = ctx.now();
        self.hits = [0; 2];
        self.step = Step::Play;
        let players = ctx.alive();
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
                hits: 0,
                frozen: 0,
                health: 20,
                until: None,
            })
            .collect();
        self.two_sides = self.sides_present(ctx).iter().all(|&here| here);
        for fighter in &self.fighters {
            let player = fighter.player;
            let (feet, yaw) = common::spawn(fighter.side, fighter.index);
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.set_spawn(player, Some(vec3(feet)));
            ctx.host.teleport_facing(player, vec3(feet), yaw, 0.0);
            ctx.host.set_damage_immune(player, false);
            ctx.host.set_health(player, 20);
            Self::arm(ctx.host, player);
            let key = format!("weightless.you_{}", SIDE_NAMES[fighter.side].to_lowercase());
            ctx.host.action_bar_lang(player, &client::lang(&key, &[]));
        }
        ctx.tell_all_lang(&client::lang(
            "weightless.chat.welcome",
            &[&common::HITS_TO_WIN.to_string()],
        ));
        client::play_sound("ui/enchant", MIDDLE, 1.0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        if self.step != Step::Play {
            return;
        }
        self.watch(ctx);
        if common::decided(self.hits, common::HITS_TO_WIN, self.elapsed(ctx)) {
            self.end(ctx);
        }
    }

    /// A death counts as a hit by its killer: the player comes back at once on its wall, frozen.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, killer: Option<PlayerId>) {
        if let Some(index) = self.index_of(player) {
            if self.step == Step::Play && self.fighters[index].until.is_none() {
                self.freeze(ctx, index, killer);
            }
        }
        ctx.host.respawn(player);
    }

    fn on_leave(&mut self, _: &mut Ctx, player: PlayerId) {
        scenery::set_player_frozen(player, None);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        self.fighters[index].health = 20;
        match self.fighters[index].until {
            Some(_) if self.step == Step::Play => Self::hold_frozen(ctx.host, player),
            _ => Self::arm(ctx.host, player),
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over
            || (self.two_sides && !self.sides_present(ctx).iter().all(|&here| here))
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a side whose players all left ranks after the other
        let present = self.sides_present(ctx);
        let keys = [0, 1].map(|side| {
            self.hits[side]
                + if present[side] {
                    common::HITS_TO_WIN * 2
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
                score: i64::from(self.hits[fighter.side]),
                time_ms: None,
            })
            .collect()
    }

    /// The match begins again, or the players chose to play again: everyone thaws, and the match
    /// forgets its players; `on_start` sets the rest again.
    fn reset(&mut self, ctx: &mut Ctx) {
        for player in ctx.connected() {
            ctx.host.set_damage_immune(player, false);
        }
        // a match that ended as a side left, its frozen still in ice
        for fighter in &self.fighters {
            scenery::set_player_frozen(fighter.player, None);
        }
        self.hits = [0; 2];
        self.fighters.clear();
        self.step = Step::Over;
    }

    /// The time left, red at its end, and the hits of each side.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let mine = self.side_of(viewer);
        let entries = (0..2)
            .map(|side| HudEntry {
                label: SIDE_NAMES[side].to_string(),
                value: self.hits[side].to_string(),
                color: COLOURS[side],
                you: mine == Some(side),
                out: false,
            })
            .collect();
        let frozen = self
            .index_of(viewer)
            .is_some_and(|i| self.fighters[i].until.is_some());
        let left = common::left_ticks(self.elapsed(ctx));
        Some(RoundHud {
            clock: common::clock(left),
            urgent: left <= common::URGENT_SECS * TICKS_PER_SECOND,
            entries,
            objective: if frozen {
                "weightless.hud.frozen"
            } else {
                "weightless.hud.objective"
            }
            .to_string(),
        })
    }

    /// The player's own hits and the times it was frozen, for the trophies and the challenges of
    /// the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(fighter) = self.fighters.iter().find(|f| f.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("hits".to_string(), i64::from(fighter.hits)),
            ("frozen".to_string(), i64::from(fighter.frozen)),
        ]
    }

    /// The hits of the player's side.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "weightless.results.hits".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .fighters
            .iter()
            .map(|f| Row {
                name: ctx.name(f.player),
                side: f.side,
                hits: f.hits,
                frozen: f.frozen,
            })
            .collect();
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        common::sidebar(
            self.hits,
            common::HITS_TO_WIN,
            self.elapsed(ctx),
            &rows,
            viewer,
        )
    }
}

rustcraft_modapi::gameplay!(MiniGame<Room>);
