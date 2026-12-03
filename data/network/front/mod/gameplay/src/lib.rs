//! The Front's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) in rounds of its own. Braise against Givre on a square of ground, each
//! side starting with its half: the ember balls of Braise melt the frost into Braise's ground,
//! the frost balls of Givre put out the ember into Givre's, and the side that holds more ground
//! when the time is up wins the round. A player hit by a ball of the other side is knocked back,
//! nothing more: one can lose every fight and still win the map.
//!
//! The balls are the game's own: a right click with one (`reg.on_use_item`, which the kit does
//! not pass on: the mod is a `Front` around the `MiniGame<Fronts>`) throws it from the eyes the
//! way the player looks (`players::look`). The game flies it a tick at a time (`common::Ball`),
//! shows it as a block on its way, and paints the ground where it lands (`common::Ground`).
//!
//! Two players play a duel, the best of three rounds of three minutes; more play two teams in one
//! round. Walking on one's own colour gives speed, on the other's slowness. A side 10 points
//! behind is told its front is in peril, and the ground taken in the last 30 s counts double.

use common::{Ball, Body, Flight, Ground, Mode, Panel, Row, FLOOR_Y, MAX_HALF};
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, Host, MiniGame, ModHost, Phase, ResultLine, Settings, Standing, COLOURS,
    TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::network::{Credit, QueueOutcome};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;

/// Where the sounds of the whole map are played from: over its middle, heard in the gallery too
/// (`client::play_sound` reaches 48 blocks).
const MIDDLE: Vec3 = Vec3 {
    x: 0.0,
    y: (FLOOR_Y + 4) as f32,
    z: 0.0,
};

/// How long an effect of the ground lasts, and how often it is given again while a player stays
/// on the same colour, in ticks.
const EFFECT_TICKS: u32 = 30;
const EFFECT_EVERY: u64 = 20;
/// How often the balls in the players' hands are checked, in ticks: one thrown away comes back.
const AMMO_EVERY: u64 = 20;

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The players stand at their places; the round runs from the tick given.
    Ready(u64),
    /// The round runs.
    Running,
    /// A round is over; the next starts at the tick given.
    Between(u64),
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
    /// The cells its balls took, and the players of the other side they hit, in the game.
    painted: u32,
    hits: u32,
    /// Whether the ground under it gave it speed (its colour) or slowness last, and when.
    effect: Option<bool>,
    effect_at: u64,
}

/// A ball in flight, who threw it, and the cell it is shown in.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Flying {
    ball: Ball,
    owner: PlayerId,
    shown: Option<[i32; 3]>,
}

/// The blocks the game lays.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    ground: [BlockId; 2],
    double: [BlockId; 2],
    ball: [BlockId; 2],
    pillar: BlockId,
    glass: BlockId,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Fronts {
    blocks: Blocks,
    /// The balls of Braise and Givre.
    balls_of: [ItemId; 2],
    mode: Mode,
    step: Step,
    /// The round, 0 for the first, the rounds played, and the tick the round runs from.
    round: u32,
    played: u32,
    round_start: u64,
    /// The rounds won by each side, and the shares of the ground at the end of the last round.
    wins: [u32; 2],
    last: [u32; 2],
    /// The half side of the map of the game, and its ground.
    half: i32,
    ground: Ground,
    fighters: Vec<Fighter>,
    balls: Vec<Flying>,
    /// Whether each side was told its front is in peril, and whether the double was told.
    peril: [bool; 2],
    doubled: bool,
    /// The tick of the last game tick, for the hooks that come without a context.
    now: u64,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { x, y, z }
}

/// The box from `(x0, y0, z0)` to `(x1, y1, z1)`, both included.
fn cuboid(x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32) -> Region {
    Region {
        min: pos(x0, y0, z0),
        max: pos(x1, y1, z1),
    }
}

/// The cell `at`, alone.
fn one(at: [i32; 3]) -> Region {
    let [x, y, z] = at;
    cuboid(x, y, z, x, y, z)
}

impl Fronts {
    /// The feet of `player`, if it is connected.
    fn feet(host: &dyn Host, player: PlayerId) -> Option<[f32; 3]> {
        let at = host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    fn fighter(&self, player: PlayerId) -> Option<&Fighter> {
        self.fighters.iter().find(|f| f.player == player)
    }

    /// The players of each side in the game.
    fn counts(&self) -> [usize; 2] {
        let mut counts = [0; 2];
        for fighter in &self.fighters {
            counts[fighter.side] += 1;
        }
        counts
    }

    /// Whether each side still has a player in the game.
    fn sides_present(&self, ctx: &Ctx) -> [bool; 2] {
        let mut present = [false; 2];
        for fighter in &self.fighters {
            present[fighter.side] |= ctx.is_alive(fighter.player);
        }
        present
    }

    /// The ticks the round ran.
    fn elapsed(&self) -> u64 {
        match self.step {
            Step::Running => self.now.saturating_sub(self.round_start),
            _ => 0,
        }
    }

    /// Lays the map of the game: clears the widest, then lays the ground of each side, the
    /// pillars and the walls of `half`, as `common::arena` has them.
    fn lay_map(&self, host: &mut dyn Host, half: i32) {
        let (m, top) = (MAX_HALF, FLOOR_Y + common::WALL_HEIGHT);
        host.fill(cuboid(-m - 1, FLOOR_Y, -m - 1, m, top, m), AIR);
        let b = &self.blocks;
        host.fill(
            cuboid(-half, FLOOR_Y, -half, -1, FLOOR_Y, half - 1),
            b.ground[0],
        );
        host.fill(
            cuboid(0, FLOOR_Y, -half, half - 1, FLOOR_Y, half - 1),
            b.ground[1],
        );
        for x in -half..half {
            for z in -half..half {
                if common::pillar(x, z, half) {
                    let height = FLOOR_Y + common::PILLAR_HEIGHT;
                    host.fill(cuboid(x, FLOOR_Y, z, x, height, z), b.pillar);
                }
            }
        }
        let (lo, hi) = (-half - 1, half);
        for (x0, z0, x1, z1) in [
            (lo, lo, hi, lo),
            (lo, hi, hi, hi),
            (lo, lo, lo, hi),
            (hi, lo, hi, hi),
        ] {
            host.fill(cuboid(x0, FLOOR_Y, z0, x1, top, z1), b.glass);
        }
    }

    /// Takes away the balls in flight, and the blocks that show them.
    fn clear_balls(&mut self, host: &mut dyn Host) {
        for flying in self.balls.drain(..) {
            if let Some(cell) = flying.shown {
                host.fill(one(cell), AIR);
            }
        }
    }

    /// Puts `fighter` at its start, its ball in hand.
    fn place(&self, host: &mut dyn Host, fighter: &Fighter) {
        let (feet, yaw) = common::start(fighter.side, fighter.index, fighter.of, self.half);
        host.teleport_facing(fighter.player, vec3(feet), yaw, 0.0);
        host.set_game_mode(fighter.player, GameMode::Adventure);
        host.clear_inventory(fighter.player);
        host.set_slot(fighter.player, 0, self.balls_of[fighter.side], 1);
        host.select_slot(fighter.player, 0);
        host.clear_effects(fighter.player);
        host.set_health(fighter.player, 20);
        host.set_hunger(fighter.player, 20);
    }

    /// Lays the map whole again and puts every player of the game at its start, for round
    /// `round`; the first runs at once (the kit's intro counted it down), the next after
    /// `common::READY_SECS`.
    fn begin_round(&mut self, ctx: &mut Ctx, round: u32) {
        self.round = round;
        self.clear_balls(ctx.host);
        self.ground = Ground::new(self.half);
        self.lay_map(ctx.host, self.half);
        self.peril = [false; 2];
        self.doubled = false;
        let title = client::lang("front.round", &[&(round + 1).to_string()]);
        for index in 0..self.fighters.len() {
            let fighter = self.fighters[index].clone();
            if !ctx.is_alive(fighter.player) {
                continue;
            }
            self.place(ctx.host, &fighter);
            self.fighters[index].effect = None;
            let side = common::SIDE_NAMES[fighter.side].to_lowercase();
            let subtitle = client::lang(&format!("front.you_{side}"), &[]);
            if round > 0 {
                ctx.host.show_title_lang(fighter.player, &title, &subtitle);
            } else {
                ctx.host.action_bar_lang(fighter.player, &subtitle);
            }
        }
        let now = ctx.now();
        if round == 0 {
            self.step = Step::Running;
            self.round_start = now;
        } else {
            let ready = now + common::READY_SECS * TICKS_PER_SECOND;
            self.step = Step::Ready(ready);
            self.round_start = ready;
            client::play_sound("ui/enchant", MIDDLE, 1.0);
        }
    }

    /// A right click of `player` with its ball, while the round runs: the ball leaves its eyes
    /// the way it looks, and its ball recharges.
    fn throw(&mut self, host: &mut dyn Host, player: PlayerId) {
        if self.step != Step::Running {
            return;
        }
        let Some(fighter) = self.fighter(player) else {
            return;
        };
        let side = fighter.side;
        let (Some(at), Some(look)) = (host.position(player), host.look(player)) else {
            return;
        };
        let eyes = [at.x, at.y + common::EYE_HEIGHT, at.z];
        let ball = Ball::thrown(side, eyes, [look.x, look.y, look.z]);
        self.balls.push(Flying {
            ball,
            owner: player,
            shown: None,
        });
        let counts = self.counts();
        let ticks = common::throw_ticks(counts[side], counts[1 - side]);
        host.set_cooldown(player, self.balls_of[side], ticks);
        client::play_sound("bow/loose", vec3(eyes), 0.6);
    }

    /// The balls fly a tick: each shows on its way as a block, paints where it lands, and
    /// knocks back the player of the other side it hits.
    fn fly(&mut self, ctx: &mut Ctx) {
        if self.balls.is_empty() {
            return;
        }
        let bodies: Vec<(PlayerId, Body)> = self
            .fighters
            .iter()
            .filter(|f| ctx.is_alive(f.player))
            .filter_map(|f| {
                let at = ctx.host.position(f.player)?;
                Some((
                    f.player,
                    Body {
                        side: f.side,
                        centre: [at.x, at.y, at.z],
                    },
                ))
            })
            .collect();
        let only: Vec<Body> = bodies.iter().map(|(_, body)| *body).collect();
        let double = common::double(self.elapsed());
        let mut flying = std::mem::take(&mut self.balls);
        for ball in &mut flying {
            if let Some(cell) = ball.shown.take() {
                ctx.host.fill(one(cell), AIR);
            }
        }
        for mut ball in flying {
            let side = ball.ball.side;
            match ball.ball.step(self.half, &only) {
                Flight::Flying => {
                    let at = ball.ball.at;
                    let cell = common::cell_of(at);
                    let clear = !common::solid(at, self.half)
                        && only.iter().all(|body| {
                            let [x, y, z] = body.centre;
                            (x - at[0]).abs() > 1.5
                                || (y - at[1]).abs() > 2.0
                                || (z - at[2]).abs() > 1.5
                        });
                    if clear && ctx.host.fill(one(cell), self.blocks.ball[side]) > 0 {
                        ball.shown = Some(cell);
                    }
                    self.balls.push(ball);
                }
                Flight::Landed(at) => {
                    self.splash(ctx.host, ball.owner, side, [at[0], at[2]], double);
                    let sound = if side == 0 {
                        "break/sand2"
                    } else {
                        "break/snow2"
                    };
                    client::play_sound(sound, vec3(at), 1.0);
                }
                Flight::Hit(index) => {
                    let (target, body) = bodies[index];
                    let [x, y, z] = ball.ball.knock();
                    ctx.host.launch(target, Vec3 { x, y, z });
                    let feet = [body.centre[0], body.centre[2]];
                    self.splash(ctx.host, ball.owner, side, feet, double);
                    if let Some(owner) = self.fighters.iter_mut().find(|f| f.player == ball.owner) {
                        owner.hits += 1;
                    }
                    let (by, name) = (ctx.name(ball.owner), ctx.name(target));
                    ctx.host.play_sound_for(target, "player/hurt", 1.0, 1.0);
                    ctx.host
                        .action_bar_lang(target, &client::lang("front.hit_by", &[&by]));
                    ctx.host
                        .play_sound_for(ball.owner, "bow/hit_player", 1.0, 1.0);
                    ctx.host
                        .action_bar_lang(ball.owner, &client::lang("front.hit", &[&name]));
                }
                Flight::Lost => {}
            }
        }
    }

    /// A ball of `side`, thrown by `owner`, paints the ground around `at` (x and z).
    fn splash(
        &mut self,
        host: &mut dyn Host,
        owner: PlayerId,
        side: usize,
        at: [f32; 2],
        double: bool,
    ) {
        let changed = self.ground.paint(at, side, double);
        for &(x, z, tile) in &changed {
            let block = if tile.double {
                self.blocks.double[tile.side]
            } else {
                self.blocks.ground[tile.side]
            };
            host.fill(one([x, FLOOR_Y, z]), block);
        }
        if let Some(fighter) = self.fighters.iter_mut().find(|f| f.player == owner) {
            fighter.painted += changed.len() as u32;
        }
    }

    /// The ground under each player: its own colour gives speed, the other's slowness. A player
    /// who fell off is put back at its start.
    fn ground_effects(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        for index in 0..self.fighters.len() {
            let fighter = self.fighters[index].clone();
            if !ctx.is_alive(fighter.player) {
                continue;
            }
            let Some(feet) = Self::feet(ctx.host, fighter.player) else {
                continue;
            };
            if common::fallen(feet) {
                self.place(ctx.host, &fighter);
                self.fighters[index].effect = None;
                ctx.host
                    .action_bar_lang(fighter.player, &client::lang("front.fell", &[]));
                continue;
            }
            let height = feet[1] - (FLOOR_Y + 1) as f32;
            if !(-0.25..0.6).contains(&height) {
                continue;
            }
            let [x, _, z] = common::cell_of(feet);
            let Some(tile) = self.ground.get(x, z) else {
                continue;
            };
            let fast = tile.side == fighter.side;
            let effect = if fast {
                Effect::Swiftness
            } else {
                Effect::Slowness
            };
            if fighter.effect != Some(fast) {
                ctx.host.clear_effects(fighter.player);
            } else if now < fighter.effect_at + EFFECT_EVERY {
                continue;
            }
            ctx.host.add_effect(fighter.player, effect, 1, EFFECT_TICKS);
            self.fighters[index].effect = Some(fast);
            self.fighters[index].effect_at = now;
        }
    }

    /// Gives its ball back to a player who threw it away.
    fn ammo(&mut self, ctx: &mut Ctx) {
        for fighter in &self.fighters {
            let ball = self.balls_of[fighter.side];
            if ctx.is_alive(fighter.player) && players::count_item(fighter.player, ball) == 0 {
                ctx.host.set_slot(fighter.player, 0, ball, 1);
            }
        }
    }

    /// The alerts of the round: a side 10 points behind is told its front is in peril, and the
    /// last 30 s that the ground counts double.
    fn alerts(&mut self, ctx: &mut Ctx) {
        let percents = self.ground.percents();
        match common::in_peril(percents) {
            Some((behind, gap)) if !self.peril[behind] => {
                self.peril[behind] = true;
                let title = client::lang("front.peril", &[]);
                let sub = client::lang("front.peril.behind", &[&gap.to_string()]);
                let ahead = client::lang("front.peril.ahead", &[]);
                for fighter in &self.fighters {
                    if fighter.side == behind {
                        ctx.host.show_title_lang(fighter.player, &title, &sub);
                        ctx.host
                            .play_sound_for(fighter.player, "weather/thunder_far1", 1.0, 1.0);
                    } else {
                        ctx.host.action_bar_lang(fighter.player, &ahead);
                    }
                }
            }
            _ => {}
        }
        if percents[0].abs_diff(percents[1]) < common::PERIL_CLEAR_GAP {
            self.peril = [false; 2];
        }
        if !self.doubled && common::double(self.elapsed()) {
            self.doubled = true;
            let title = client::lang("front.double", &[]);
            let sub = client::lang("front.double.sub", &[]);
            for player in ctx.connected() {
                ctx.host.show_title_lang(player, &title, &sub);
            }
            client::play_sound("ui/boss_bar", MIDDLE, 1.0);
        }
    }

    /// The time is up: the side with more ground takes the round, if one does, and the next
    /// starts, unless the game is decided.
    fn end_round(&mut self, ctx: &mut Ctx) {
        self.clear_balls(ctx.host);
        let percents = self.ground.percents();
        let winner = common::round_winner(percents);
        self.last = percents;
        self.played += 1;
        if let Some(side) = winner {
            self.wins[side] += 1;
        }
        let shares = format!("{}% - {}%", percents[0], percents[1]);
        for player in ctx.connected() {
            let side = self.fighter(player).map(|f| f.side);
            let (title, sound) = match winner {
                None => ("front.round_draw", "ui/click"),
                Some(won) if side == Some(won) => ("front.round_won", "ui/victory"),
                Some(_) if side.is_none() => ("front.round_over", "ui/click"),
                Some(_) => ("front.round_lost", "ui/refused"),
            };
            ctx.host.show_title_lang(
                player,
                &client::lang(title, &[]),
                &client::lang(&shares, &[]),
            );
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
            ctx.host.clear_effects(player);
        }
        let round = self.round + 1;
        ctx.tell_all(&match winner {
            Some(side) => format!(
                "Round {round}: {} holds the front ({shares})",
                common::SIDE_NAMES[side]
            ),
            None => format!("Round {round}: the front holds even ({shares})"),
        });
        self.step = if common::decided(self.mode, self.played, self.wins) {
            Step::Over
        } else {
            Step::Between(ctx.now() + common::BETWEEN_SECS * TICKS_PER_SECOND)
        };
    }
}

impl Game for Fronts {
    fn setup(_: &mut Registry) -> Self {
        // nothing hurts: a ball knocks back, a fall puts back at the start
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        let half = common::half_for(2);
        Fronts {
            blocks: Blocks {
                ground: common::GROUND_BLOCKS.map(block),
                double: common::DOUBLE_BLOCKS.map(block),
                ball: common::BALL_BLOCKS.map(block),
                pillar: block(common::PILLAR_BLOCK),
                glass: block(common::WALL_BLOCK),
            },
            balls_of: common::BALL_ITEMS.map(item),
            mode: Mode::Duel,
            step: Step::Over,
            round: 0,
            played: 0,
            round_start: 0,
            wins: [0; 2],
            last: [50; 2],
            half,
            ground: Ground::new(half),
            fighters: Vec::new(),
            balls: Vec::new(),
            peril: [false; 2],
            doubled: false,
            now: 0,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("front.name", 2, 8, vec3(common::WAITING_SPAWN));
        settings.stage = MIDDLE;
        settings.stage_radius = (MAX_HALF + 2) as f32;
        settings.teams = common::SIDE_NAMES.map(String::from).to_vec();
        settings.intro_goal = "front.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::BALL_ITEMS[0], "front.intro.paint"),
            rule(common::GROUND_BLOCKS[1], "front.intro.ground"),
            rule(common::DOUBLE_BLOCKS[0], "front.intro.double"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.half = common::half_for(players.len());
        self.played = 0;
        self.wins = [0; 2];
        self.last = [50; 2];
        self.now = ctx.now();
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
                painted: 0,
                hits: 0,
                effect: None,
                effect_at: 0,
            })
            .collect();
        for fighter in &self.fighters {
            let (feet, _) = common::start(fighter.side, fighter.index, fighter.of, self.half);
            ctx.host.set_spawn(fighter.player, Some(vec3(feet)));
        }
        ctx.tell_all(match self.mode {
            Mode::Duel => "Braise against Givre: paint the ground with your balls, the most ground wins the round. Best of 3",
            Mode::Teams => "Braise against Givre: paint the ground with your balls, the side with the most ground in 3 minutes wins",
        });
        self.begin_round(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        self.now = now;
        match self.step {
            Step::Ready(until) => {
                self.ground_effects(ctx);
                let to_go = until.saturating_sub(now);
                if to_go > 0 && to_go.is_multiple_of(TICKS_PER_SECOND) {
                    client::play_sound("ui/click", MIDDLE, 1.0);
                }
                if now >= until {
                    self.step = Step::Running;
                    for player in ctx.connected() {
                        ctx.host.show_title(player, "minigame.go", "");
                    }
                    client::play_sound("ui/boss_bar", MIDDLE, 1.0);
                }
            }
            Step::Running => {
                self.fly(ctx);
                self.ground_effects(ctx);
                if now.is_multiple_of(AMMO_EVERY) {
                    self.ammo(ctx);
                }
                self.alerts(ctx);
                if common::left_ticks(self.elapsed()) == 0 {
                    self.end_round(ctx);
                }
            }
            Step::Between(until)
                if now >= until && self.sides_present(ctx).iter().all(|&here| here) =>
            {
                self.begin_round(ctx, self.round + 1);
            }
            _ => {}
        }
    }

    /// Nothing hurts in the game; a death (the void, far under the map) only brings the player
    /// back to its start.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        if let Some(fighter) = self.fighter(player).cloned() {
            self.place(ctx.host, &fighter);
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over || !self.sides_present(ctx).iter().all(|&here| here)
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a side whose players all left ranks after the other
        let present = self.sides_present(ctx);
        let keys = [0, 1].map(|side| {
            self.wins[side]
                + if present[side] {
                    common::DUEL_ROUNDS + 1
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
                score: match self.mode {
                    Mode::Duel => i64::from(self.wins[fighter.side]),
                    Mode::Teams => i64::from(self.last[fighter.side]),
                },
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the map of two is laid again, as the worldgen laid it,
    /// and the game forgets its players; `on_start` sets the rest again.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear_balls(ctx.host);
        self.mode = Mode::Duel;
        self.half = common::half_for(2);
        self.ground = Ground::new(self.half);
        self.lay_map(ctx.host, self.half);
        self.fighters.clear();
        self.step = Step::Over;
    }

    /// The time left of the round, red in its last 30 s, and each side's share of the ground.
    fn hud(&self, _: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let percents = self.ground.percents();
        let mine = self.fighter(viewer).map(|f| f.side);
        let entries = (0..2)
            .map(|side| HudEntry {
                label: common::SIDE_NAMES[side].to_string(),
                value: format!("{}%", percents[side]),
                color: COLOURS[side],
                you: mine == Some(side),
                out: false,
            })
            .collect();
        let elapsed = self.elapsed();
        let double = self.step == Step::Running && common::double(elapsed);
        let objective = if double {
            "front.hud.double"
        } else {
            match self.mode {
                Mode::Duel => "front.hud.duel",
                Mode::Teams => "front.hud.teams",
            }
        };
        Some(RoundHud {
            clock: clock(common::left_ticks(elapsed)),
            urgent: double,
            entries,
            objective: objective.to_string(),
        })
    }

    /// The rounds won by the player's side in a duel, its share of the ground with teams.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        match self.mode {
            Mode::Duel => ResultLine {
                score: standing.score.to_string(),
                stat: "front.results.rounds".to_string(),
            },
            Mode::Teams => ResultLine {
                score: format!("{}%", standing.score),
                stat: "front.results.ground".to_string(),
            },
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let panel = Panel {
            mode: self.mode,
            round: self.round,
            wins: self.wins,
            percents: self.ground.percents(),
            left: common::left_ticks(self.elapsed()),
        };
        let rows: Vec<Row> = self
            .fighters
            .iter()
            .map(|fighter| Row {
                name: ctx.name(fighter.player),
                side: fighter.side,
                painted: fighter.painted,
                hits: fighter.hits,
            })
            .collect();
        let viewer = self
            .fighters
            .iter()
            .position(|f| f.player == viewer)
            .filter(|_| ctx.is_alive(viewer));
        common::sidebar(&panel, &rows, viewer)
    }
}

/// The mod: the kit's round of `Fronts`, with the clicks of the balls handed to it.
struct Front {
    kit: MiniGame<Fronts>,
    balls: [ItemId; 2],
}

impl Gameplay for Front {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Fronts> as Gameplay>::init(reg);
        let balls = common::BALL_ITEMS.map(item);
        for ball in balls {
            reg.on_use_item(ball);
        }
        Front { kit, balls }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let playing = self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        if playing && self.balls.contains(&event.item) {
            self.kit.game_mut().throw(&mut ModHost, event.player);
        }
    }

    fn command(&mut self, name: &str, args: &[String], player: PlayerId) -> Result<String, String> {
        Gameplay::command(&mut self.kit, name, args, player)
    }

    fn tick(&mut self, now: u64) {
        Gameplay::tick(&mut self.kit, now);
    }

    fn player_joined(&mut self, player: PlayerId) {
        Gameplay::player_joined(&mut self.kit, player);
    }

    fn player_left(&mut self, player: PlayerId) {
        Gameplay::player_left(&mut self.kit, player);
    }

    fn player_died(&mut self, player: PlayerId, killer: Option<PlayerId>) {
        Gameplay::player_died(&mut self.kit, player, killer);
    }

    fn player_respawned(&mut self, player: PlayerId) {
        Gameplay::player_respawned(&mut self.kit, player);
    }

    fn queue_result(&mut self, player: PlayerId, outcome: QueueOutcome) {
        Gameplay::queue_result(&mut self.kit, player, outcome);
    }

    fn report_result(&mut self, credited: Result<Vec<Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(Front);
