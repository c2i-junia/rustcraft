//! Collapse's gameplay (the pack `floor`, once Breaking Ground), as the pack's `gameplay.wasm`: a
//! round of the kit of the mini-games (`docs/MINIGAMES.md`) in three rounds of its own. Each
//! player starts on the top floor of snow with a shovel; the snow it stands on crumbles a moment
//! later; whoever falls below the last floor is out of the round. Each round draws a second
//! hazard (`common::Hazard`: the floor that colours, the sweeping walls, the rain of embers), each
//! once in a game, and a modifier (`common::Modifier`: low gravity, rocket shovels); the top floor
//! falls whole at a third of the round and the second at two thirds. A point a second up, and
//! `common::WIN_BONUS` to the last one up: losing narrowly still earns.
//!
//! The kit does not pass the clicks of an item on, so the mod is the kit wrapped
//! (`Collapse`), which hands those of the rocket shovel to the game.

mod bots;

use common::{Ember, Hazard, Mode, Modifier, Panel, Row, Score, Sweep, Viewer, FLOORS};
use rustcraft_minigame_kit::hud::MAX_ENTRIES;
use rustcraft_minigame_kit::{
    loadouts, rule, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase, ResultLine, Settings,
    Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::network::{Credit, QueueOutcome};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;

/// The tool each player gets: quick on snow, and never worn out within a round; the rocket
/// shovel of a round of `Modifier::Rockets`.
const SHOVEL: &str = "diamond_shovel";
const ROCKET_SHOVEL: &str = "golden_shovel";

/// Where the sounds of the whole game are played from: the middle of the floors, heard in the
/// box too (`client::play_sound` reaches 48 blocks).
const MIDDLE: Vec3 = Vec3 {
    x: 0.5,
    y: FLOORS[1] as f32,
    z: 0.5,
};

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The players stand at their places; the round goes at the tick given.
    Ready(u64),
    /// The round runs.
    Running,
    /// A round is over; the next starts at the tick given.
    Between(u64),
    /// The last round is over: the round of the kit is over.
    Over,
}

/// A player of the game.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Runner {
    player: PlayerId,
    /// Its place on the ring of the start.
    index: usize,
    /// Out of this round, and the ticks it stayed up in it.
    out: bool,
    up_ticks: u64,
    score: Score,
}

/// The blocks the game lays.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    snow: BlockId,
    warn: BlockId,
    patch: [BlockId; 3],
    walls: [BlockId; 2],
    ember: BlockId,
    mark: BlockId,
}

/// A patch of floor colouring: its cells, the tick it came at, and its stage shown.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Patch {
    cells: Vec<[i32; 3]>,
    since: u64,
    shown: Option<usize>,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Floor {
    blocks: Blocks,
    shovel: ItemId,
    rocket: ItemId,
    mode: Mode,
    radius: i32,
    rng: common::Rng,
    step: Step,
    /// The round, 0 for the first, the rounds played, and the tick it went at.
    round: u32,
    played: u32,
    round_start: u64,
    hazards: [Hazard; 3],
    modifier: Modifier,
    runners: Vec<Runner>,
    /// The cells of snow a player stood on, with the tick of the round they vanish at.
    crumbling: Vec<([i32; 3], u64)>,
    /// The floors warned of their fall, and those falling, with the next ring to go.
    warned: Vec<usize>,
    falling: Vec<(usize, i32)>,
    /// When the next patch, ember or wave comes, and the walls' next step.
    next_hazard: u64,
    next_step: u64,
    waves: u32,
    patches: Vec<Patch>,
    sweeps: Vec<Sweep>,
    /// The blocks of the walls laid now, with the index of their colour.
    laid: Vec<([i32; 3], usize)>,
    embers: Vec<Ember>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn array(at: Vec3) -> [f32; 3] {
    [at.x, at.y, at.z]
}

impl Floor {
    /// The feet of `player`, if it is connected.
    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - 0.9, at.z])
    }

    /// The runners still up in this round.
    fn standing(&self, ctx: &Ctx) -> Vec<PlayerId> {
        self.runners
            .iter()
            .filter(|r| !r.out && ctx.is_alive(r.player))
            .map(|r| r.player)
            .collect()
    }

    /// The ticks of the round that runs; 0 between two rounds.
    fn live(&self, ctx: &Ctx) -> u64 {
        match self.step {
            Step::Running => ctx.elapsed_ticks().saturating_sub(self.round_start),
            _ => 0,
        }
    }

    /// The seconds left of the round, once it is laid and until it ends.
    fn left_secs(&self, ctx: &Ctx) -> Option<u64> {
        match self.step {
            Step::Ready(_) | Step::Running => Some(
                self.mode
                    .cap_secs()
                    .saturating_sub(self.live(ctx) / TICKS_PER_SECOND),
            ),
            Step::Between(_) | Step::Over => None,
        }
    }

    /// The points of `runner` so far, the seconds of the round that runs counted for one up.
    fn points(&self, ctx: &Ctx, runner: &Runner) -> (u32, bool) {
        let out = runner.out || !ctx.is_alive(runner.player);
        let mut points = runner.score.points;
        if !out && self.step == Step::Running {
            points += (self.live(ctx) / TICKS_PER_SECOND) as u32;
        }
        (points, out)
    }

    fn hazard(&self) -> Hazard {
        self.hazards[(self.round as usize).min(2)]
    }

    /// Lays the three floors of snow at `radius`, or takes them away (`None`), with what the
    /// hazards left over them. The arena of the game is this: laying it again is all a round
    /// needs.
    fn lay_floors(&mut self, radius: Option<i32>) {
        for (at, _) in std::mem::take(&mut self.laid) {
            world::set_block(pos(at), AIR);
        }
        for ember in std::mem::take(&mut self.embers) {
            world::set_block(pos([ember.x, ember.y, ember.z]), AIR);
        }
        self.sweeps.clear();
        self.patches.clear();
        self.crumbling.clear();
        self.warned.clear();
        self.falling.clear();
        let max = common::FLOOR_RADIUS;
        for y in FLOORS {
            for x in -max..=max {
                for z in -max..=max {
                    let snow = radius.is_some_and(|r| common::on_disk_of(x, z, r));
                    world::set_block(pos([x, y, z]), if snow { self.blocks.snow } else { AIR });
                }
            }
        }
    }

    /// Puts every player of the game back on the top floor, at its place, for round `round`.
    fn begin_round(&mut self, ctx: &mut Ctx, round: u32) {
        self.round = round;
        let floors = Some(self.radius);
        self.lay_floors(floors);
        let last = (round > 0).then_some(self.modifier);
        self.modifier = common::modifier(&mut self.rng, last);
        let starts = common::start_positions(self.runners.len(), self.radius);
        let title = client::lang("floor.round", &[&(round + 1).to_string()]);
        let modifier = client::lang(self.modifier.key(), &[]);
        let hazard = client::lang(self.hazard().key(), &[]);
        for runner in &mut self.runners {
            let player = runner.player;
            runner.up_ticks = 0;
            if !ctx.is_alive(player) {
                runner.out = true;
                continue;
            }
            runner.out = false;
            ctx.host.teleport(player, vec3(starts[runner.index]));
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.clear_inventory(player);
            ctx.host.clear_effects(player);
            ctx.host.set_health(player, 20);
            ctx.host.show_title_lang(player, &title, &modifier);
            ctx.host.action_bar_lang(player, &hazard);
        }
        let told = client::lang(
            "floor.chat.round",
            &[
                &(round + 1).to_string(),
                self.hazard().name(),
                self.modifier.name(),
            ],
        );
        ctx.tell_all_lang(&told);
        client::play_sound("ui/enchant", MIDDLE, 1.0);
        let ready = ctx.elapsed_ticks() + common::READY_SECS * TICKS_PER_SECOND;
        self.step = Step::Ready(ready);
        self.round_start = ready;
    }

    /// The round goes: shovels in hand, the modifier on.
    fn go(&mut self, ctx: &mut Ctx) {
        self.step = Step::Running;
        let now = ctx.elapsed_ticks();
        // the hazard comes once the snow starts to crumble
        self.next_hazard = now + common::GRACE_TICKS;
        self.waves = 0;
        let tool = match self.modifier {
            Modifier::Rockets => self.rocket,
            Modifier::LowGravity => self.shovel,
        };
        let hazard = client::lang(self.hazard().key(), &[]);
        let ticks = (self.mode.cap_secs() + 5) * TICKS_PER_SECOND;
        for player in self.standing(ctx) {
            ctx.host.set_game_mode(player, GameMode::Survival);
            ctx.host.give_item(player, tool, 1);
            if self.modifier == Modifier::LowGravity {
                let level = common::LOW_GRAVITY_LEVEL;
                ctx.host
                    .add_effect(player, Effect::JumpBoost, level, ticks as u32);
            }
            ctx.host
                .show_title_lang(player, &client::lang("minigame.go", &[]), &hazard);
        }
    }

    /// `player` is out of the round: it watches the rest from the box. `title` says why.
    fn knock_out(&mut self, ctx: &mut Ctx, player: PlayerId, title: &str) {
        let up = ctx.elapsed_ticks().saturating_sub(self.round_start);
        let Some(runner) = self.runners.iter_mut().find(|r| r.player == player) else {
            return;
        };
        if runner.out {
            return;
        }
        runner.out = true;
        runner.up_ticks = up;
        ctx.host.clear_inventory(player);
        ctx.host.clear_effects(player);
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.teleport(player, vec3(common::SPECTATOR_SPAWN));
        let secs = common::clock(up / TICKS_PER_SECOND);
        ctx.host
            .show_title_lang(player, &client::lang(title, &[]), &client::lang(&secs, &[]));
        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
        let name = ctx.name(player);
        let left = self.standing(ctx).len();
        ctx.tell_all_lang(&client::lang(
            "floor.chat.out",
            &[&name, &secs, &left.to_string()],
        ));
    }

    /// Hurts `player` by an ember at `(x, z)`, and throws it away from it.
    fn burn(&self, ctx: &mut Ctx, player: PlayerId, feet: [f32; 3], x: i32, z: i32) {
        let health = players::health(player).unwrap_or(20);
        ctx.host
            .set_health(player, health.saturating_sub(common::EMBER_DAMAGE));
        let (dx, dz) = (feet[0] - (x as f32 + 0.5), feet[2] - (z as f32 + 0.5));
        let length = (dx * dx + dz * dz).sqrt().max(0.1);
        let away = Vec3 {
            x: dx / length * 6.0,
            y: 6.0,
            z: dz / length * 6.0,
        };
        ctx.host.launch(player, away);
        ctx.host.play_sound_for(player, "combat/critical", 1.0, 0.8);
    }

    /// A standing player drawn from the rng, its feet and the index of its floor.
    fn someone(&mut self, ctx: &Ctx) -> Option<([f32; 3], usize)> {
        let up: Vec<([f32; 3], usize)> = self
            .standing(ctx)
            .into_iter()
            .filter_map(|player| Self::feet(ctx, player))
            .filter_map(|feet| {
                let centre = [feet[0], feet[1] + 0.9, feet[2]];
                common::floor_of(centre).map(|floor| (feet, floor - 1))
            })
            .collect();
        if up.is_empty() {
            return None;
        }
        Some(up[self.rng.below(up.len() as i32) as usize])
    }

    /// A cell of `floor` near `feet`, within `spread`, on the floors.
    fn near(&mut self, feet: [f32; 3], spread: i32) -> (i32, i32) {
        let x = feet[0].floor() as i32 + self.rng.below(2 * spread + 1) - spread;
        let z = feet[2].floor() as i32 + self.rng.below(2 * spread + 1) - spread;
        if common::on_disk_of(x, z, self.radius) {
            (x, z)
        } else {
            (feet[0].floor() as i32, feet[2].floor() as i32)
        }
    }

    /// The floor that colours: a patch near a player turns yellow, orange, red, and falls.
    fn colours(&mut self, ctx: &mut Ctx, now: u64, elapsed: u64) {
        if now >= self.next_hazard {
            self.next_hazard = now + common::patch_every(elapsed);
            if let Some((feet, floor)) = self.someone(ctx) {
                let (cx, cz) = self.near(feet, 2);
                let y = FLOORS[floor];
                let half = common::PATCH_HALF;
                let cells = (cx - half..=cx + half)
                    .flat_map(|x| (cz - half..=cz + half).map(move |z| [x, y, z]))
                    .collect();
                self.patches.push(Patch {
                    cells,
                    since: now,
                    shown: None,
                });
            }
        }
        let blocks = self.blocks;
        self.patches.retain_mut(|patch| {
            let stage = common::patch_stage(now - patch.since);
            if stage != patch.shown || stage.is_none() {
                for &cell in &patch.cells {
                    if world::get_block(pos(cell)) != AIR {
                        let block = stage.map_or(AIR, |s| blocks.patch[s]);
                        world::set_block(pos(cell), block);
                    }
                }
                patch.shown = stage;
            }
            stage.is_some()
        });
    }

    /// Lays the walls as they are now: their new blocks, and air where they were.
    fn lay_walls(&mut self) {
        let mut wanted: Vec<([i32; 3], usize)> = Vec::new();
        for sweep in &self.sweeps {
            let colour = usize::from(sweep.dir < 0);
            wanted.extend(sweep.cells(self.radius).into_iter().map(|at| (at, colour)));
        }
        for (at, _) in &self.laid {
            if !wanted.iter().any(|(other, _)| other == at) {
                world::set_block(pos(*at), AIR);
            }
        }
        for &(at, colour) in &wanted {
            if !self.laid.contains(&(at, colour)) {
                world::set_block(pos(at), self.blocks.walls[colour]);
            }
        }
        self.laid = wanted;
    }

    /// The sweeping walls: a wave crosses each floor a player is on, one way then the other, and
    /// pushes ahead whoever it catches out of its hole.
    fn walls(&mut self, ctx: &mut Ctx, now: u64) {
        if self.sweeps.is_empty() {
            if now < self.next_hazard {
                return;
            }
            let dir = if self.waves.is_multiple_of(2) { 1 } else { -1 };
            self.waves += 1;
            let mut floors: Vec<usize> = Vec::new();
            for player in self.standing(ctx) {
                let floor = ctx
                    .host
                    .position(player)
                    .and_then(|at| common::floor_of(array(at)));
                if let Some(floor) = floor.filter(|f| !floors.contains(&(f - 1))) {
                    floors.push(floor - 1);
                }
            }
            for floor in floors {
                let gap = Sweep::random_gap(&mut self.rng, self.radius);
                self.sweeps.push(Sweep::new(floor, dir, gap, self.radius));
            }
            self.next_step = now + common::WALL_STEP_TICKS;
            let text = client::lang("floor.walls_coming", &[]);
            for player in ctx.connected() {
                ctx.host.action_bar_lang(player, &text);
            }
            client::play_sound("signal/ram", MIDDLE, 1.0);
            return;
        }
        if now < self.next_step {
            return;
        }
        self.next_step = now + common::WALL_STEP_TICKS;
        for sweep in &mut self.sweeps {
            sweep.advance();
        }
        for player in self.standing(ctx) {
            let Some(feet) = Self::feet(ctx, player) else {
                continue;
            };
            if let Some(z) = self.sweeps.iter().find_map(|sweep| sweep.push(feet)) {
                ctx.host.teleport(player, vec3([feet[0], feet[1], z]));
                ctx.host.play_sound_for(player, "combat/sweep", 1.0, 1.0);
            }
        }
        let radius = self.radius;
        self.sweeps.retain(|sweep| !sweep.gone(radius));
        self.lay_walls();
        if self.sweeps.is_empty() {
            self.next_hazard = now + common::WALL_PAUSE_TICKS;
        }
    }

    /// The rain of embers: an ember falls near a player, its landing marked red, hurts whom it
    /// meets and breaks the floor where it lands.
    fn embers(&mut self, ctx: &mut Ctx, now: u64, elapsed: u64) {
        if now >= self.next_hazard {
            self.next_hazard = now + common::ember_every(elapsed);
            if let Some((feet, floor)) = self.someone(ctx) {
                let (x, z) = self.near(feet, 3);
                let mark = pos([x, FLOORS[floor], z]);
                if world::get_block(mark) != AIR {
                    world::set_block(mark, self.blocks.mark);
                }
                self.embers.push(Ember::new(x, z, floor));
            }
        }
        if !elapsed.is_multiple_of(common::EMBER_FALL_TICKS) {
            return;
        }
        let standing: Vec<(PlayerId, [f32; 3])> = self
            .standing(ctx)
            .into_iter()
            .filter_map(|player| Self::feet(ctx, player).map(|feet| (player, feet)))
            .collect();
        let mut embers = std::mem::take(&mut self.embers);
        embers.retain_mut(|ember| {
            world::set_block(pos([ember.x, ember.y, ember.z]), AIR);
            let landed = ember.fall();
            let hit: Vec<&(PlayerId, [f32; 3])> = standing
                .iter()
                .filter(|(_, feet)| ember.hits(*feet) || landed && ember.caught(*feet))
                .collect();
            for &&(player, feet) in &hit {
                self.burn(ctx, player, feet, ember.x, ember.z);
            }
            if landed || !hit.is_empty() {
                if landed {
                    for cell in ember.blast() {
                        world::set_block(pos(cell), AIR);
                    }
                    let at = Vec3 {
                        x: ember.x as f32 + 0.5,
                        y: ember.y as f32,
                        z: ember.z as f32 + 0.5,
                    };
                    client::play_sound("break/stone1", at, 1.0);
                }
                return false;
            }
            world::set_block(pos([ember.x, ember.y, ember.z]), self.blocks.ember);
            true
        });
        self.embers = embers;
    }

    /// The floors that fall whole: red first, then a ring at a time from the edge in.
    fn collapse(&mut self, ctx: &mut Ctx, elapsed: u64) {
        let warn = common::COLLAPSE_WARN_SECS * TICKS_PER_SECOND;
        for (floor, y) in FLOORS.into_iter().enumerate() {
            let Some(at) = common::collapse_ticks(self.mode, floor) else {
                continue;
            };
            if elapsed + warn >= at && !self.warned.contains(&floor) {
                self.warned.push(floor);
                let r = self.radius;
                for x in -r..=r {
                    for z in -r..=r {
                        let cell = pos([x, y, z]);
                        if world::get_block(cell) != AIR {
                            world::set_block(cell, self.blocks.warn);
                        }
                    }
                }
                let text = client::lang("floor.collapse", &[&(floor + 1).to_string()]);
                for player in ctx.connected() {
                    ctx.host.action_bar_lang(player, &text);
                }
                client::play_sound("weather/thunder_far1", MIDDLE, 1.0);
            }
            if elapsed >= at && !self.falling.iter().any(|&(f, _)| f == floor) {
                self.falling.push((floor, self.radius));
            }
        }
        for (floor, ring) in &mut self.falling {
            if *ring < 0 {
                continue;
            }
            let r = *ring;
            for x in -r..=r {
                for z in -r..=r {
                    if common::on_ring(x, z, r) {
                        world::set_block(pos([x, FLOORS[*floor], z]), AIR);
                    }
                }
            }
            *ring -= 1;
        }
    }

    /// The round is over: the one left standing, if one is, takes the bonus; everyone scores its
    /// seconds up, and the next round starts unless it was the last.
    fn end_round(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        let elapsed = now.saturating_sub(self.round_start);
        let left = self.standing(ctx);
        let winner = match left[..] {
            [winner] => Some(winner),
            _ => None,
        };
        self.played += 1;
        let mut earned = Vec::new();
        for runner in &mut self.runners {
            let up = if runner.out || !ctx.is_alive(runner.player) {
                runner.up_ticks
            } else {
                elapsed
            };
            let points = runner.score.add_round(up, Some(runner.player) == winner);
            earned.push((runner.player, points));
        }
        // the floors go, and what the hazards left with them, until the next round
        self.lay_floors(None);
        for (player, points) in earned {
            if !ctx.is_alive(player) {
                continue;
            }
            ctx.host.clear_inventory(player);
            ctx.host.clear_effects(player);
            ctx.host.set_game_mode(player, GameMode::Adventure);
            ctx.host.teleport(player, vec3(common::SPECTATOR_SPAWN));
            let (title, sound) = match winner {
                Some(won) if won == player => ("floor.round_won", "ui/victory"),
                Some(_) => ("floor.round_lost", "ui/refused"),
                None => ("floor.round_draw", "ui/click"),
            };
            let points = client::lang("floor.points", &[&points.to_string()]);
            ctx.host
                .show_title_lang(player, &client::lang(title, &[]), &points);
            ctx.host.play_sound_for(player, sound, 1.0, 1.0);
        }
        let round = self.round + 1;
        match winner {
            Some(winner) => {
                let name = ctx.name(winner);
                ctx.tell_all_lang(&client::lang(
                    "floor.chat.last_up",
                    &[&round.to_string(), &name],
                ));
            }
            None => ctx.tell_all_lang(&client::lang("floor.chat.nobody_up", &[&round.to_string()])),
        }
        self.step = if self.played >= common::ROUNDS {
            Step::Over
        } else {
            Step::Between(now + common::BETWEEN_SECS * TICKS_PER_SECOND)
        };
    }

    /// A click of `player` with the rocket shovel: up, and toward the block it aims at.
    fn launch(&mut self, host: &mut dyn Host, player: PlayerId, target: Option<BlockPos>) {
        let up = self.step == Step::Running
            && self.modifier == Modifier::Rockets
            && self.runners.iter().any(|r| r.player == player && !r.out);
        let Some(at) = host.position(player).filter(|_| up) else {
            return;
        };
        let feet = [at.x, at.y - 0.9, at.z];
        let [x, y, z] = common::rocket(feet, target.map(|t| [t.x, t.y, t.z]));
        host.launch(player, Vec3 { x, y, z });
        host.set_cooldown(player, self.rocket, common::ROCKET_COOLDOWN_TICKS);
        host.play_sound_for(player, "signal/ejector", 1.0, 1.2);
    }
}

impl Game for Floor {
    fn setup(_: &mut Registry) -> Self {
        // nothing but the snow, the hazards and the fall: no blows, no hunger, no mob, nothing
        // dropped (the snow gives no snowball), no harm from a fall onto the next floor
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the slide; neither a ledge grabbed, a kick, wings nor a hook climbs
            // back to the floor above
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        Floor {
            blocks: Blocks {
                snow: block("snow"),
                warn: block("red_concrete"),
                patch: common::PATCH_BLOCKS.map(block),
                walls: common::WALL_BLOCKS.map(block),
                ember: block(common::EMBER_BLOCK),
                mark: block(common::EMBER_MARK),
            },
            shovel: item(SHOVEL),
            rocket: item(ROCKET_SHOVEL),
            mode: Mode::Duel,
            radius: common::FLOOR_RADIUS,
            rng: common::Rng(0),
            step: Step::Over,
            round: 0,
            played: 0,
            round_start: 0,
            hazards: Hazard::ALL,
            modifier: Modifier::LowGravity,
            runners: Vec::new(),
            crumbling: Vec::new(),
            warned: Vec::new(),
            falling: Vec::new(),
            next_hazard: 0,
            next_step: 0,
            waves: 0,
            patches: Vec::new(),
            sweeps: Vec::new(),
            laid: Vec::new(),
            embers: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("floor.name", 2, 12, vec3(common::WAITING_SPAWN));
        // The roll and the slide, lent and locked (`docs/design/accessories.md`)
        settings.loadout = Some(loadouts::RUNNER.map(item).to_vec());
        settings.stage = MIDDLE;
        settings.stage_radius = (common::FLOOR_RADIUS + 2) as f32;
        settings.spectator_spawn = vec3(common::SPECTATOR_SPAWN);
        settings.display_name = "floor.name".to_string();
        // The replay of the end: the last fall, the floors as they were
        settings.replay_secs = 3;
        settings.intro_goal = "floor.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(SHOVEL, "floor.intro.dig"),
            rule("snow", "floor.intro.crumble"),
            rule(common::EMBER_BLOCK, "floor.intro.hazards"),
        ];
        settings
    }

    /// Hazards: one of each, in a random order (the game as it was made), or the same one in all
    /// three rounds, for a pair who likes one best.
    fn options(&self) -> Vec<GameOption> {
        vec![GameOption::new(
            "hazards",
            "floor.option.hazards",
            &[
                ("mixed", "floor.option.hazards.mixed"),
                ("colours", "floor.option.hazards.colours"),
                ("walls", "floor.option.hazards.walls"),
                ("embers", "floor.option.hazards.embers"),
            ],
        )]
    }

    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.radius = common::radius_for(players.len());
        self.rng = common::Rng(terrain::seed() ^ ctx.now());
        self.hazards = match ctx.option("hazards") {
            "colours" => [Hazard::Colours; 3],
            "walls" => [Hazard::Walls; 3],
            "embers" => [Hazard::Embers; 3],
            _ => common::hazards(&mut self.rng),
        };
        self.played = 0;
        self.runners = players
            .iter()
            .enumerate()
            .map(|(index, &player)| Runner {
                player,
                index,
                out: false,
                up_ticks: 0,
                score: Score::default(),
            })
            .collect();
        for &player in &players {
            ctx.host
                .set_spawn(player, Some(vec3(common::SPECTATOR_SPAWN)));
        }
        let welcome = match self.mode {
            Mode::Duel => "floor.chat.welcome.duel",
            Mode::Melee => "floor.chat.welcome.melee",
        };
        ctx.tell_all_lang(&client::lang(welcome, &[]));
        self.begin_round(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        // a fall below the last floor: out of the round, or back to its place before the go
        for index in 0..self.runners.len() {
            let runner = &self.runners[index];
            let player = runner.player;
            if runner.out || !ctx.is_alive(player) {
                continue;
            }
            let Some(at) = ctx.host.position(player).map(array) else {
                continue;
            };
            if !common::is_out(at) {
                continue;
            }
            match self.step {
                Step::Running => self.knock_out(ctx, player, "floor.fell"),
                _ => {
                    let starts = common::start_positions(self.runners.len(), self.radius);
                    ctx.host.teleport(player, vec3(starts[runner.index]));
                }
            }
        }
        match self.step {
            Step::Ready(until) => {
                let to_go = until.saturating_sub(now);
                if to_go > 0 && to_go.is_multiple_of(TICKS_PER_SECOND) {
                    client::play_sound("ui/click", MIDDLE, 1.0);
                }
                if now >= until {
                    self.go(ctx);
                }
            }
            Step::Running => self.run(ctx, now),
            Step::Between(until) if now >= until => self.begin_round(ctx, self.round + 1),
            _ => {}
        }
    }

    /// Nothing but an ember can kill a player here: it is out of the round, and comes back at
    /// once to the box, its spawn.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if self.step == Step::Running {
            self.knock_out(ctx, player, "floor.burnt");
        }
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        ctx.host.clear_inventory(player);
        ctx.host.set_game_mode(player, GameMode::Adventure);
        ctx.host.set_health(player, 20);
        ctx.host.teleport(player, vec3(common::SPECTATOR_SPAWN));
    }

    /// After the third round, or once a single player is left: the others left the game.
    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over || ctx.alive().len() <= 1
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        // a player who left ranks after those still there
        let scores: Vec<Score> = self
            .runners
            .iter()
            .map(|runner| {
                let mut score = runner.score;
                if ctx.is_alive(runner.player) {
                    score.points += 1_000_000;
                }
                score
            })
            .collect();
        let places = common::placements(&scores);
        self.runners
            .iter()
            .zip(&places)
            .map(|(runner, &placement)| Standing {
                player: runner.player,
                placement,
                won: common::won(placement, &places),
                score: i64::from(runner.score.points),
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the floors are laid whole again, as the worldgen laid
    /// them, and the game forgets its players; `on_start` sets the rest again.
    fn reset(&mut self, _: &mut Ctx) {
        self.lay_floors(Some(common::FLOOR_RADIUS));
        self.runners.clear();
        self.step = Step::Over;
    }

    /// The time left of the round, red over its last 10 s, and each player's points so far.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let entries = self
            .runners
            .iter()
            .take(MAX_ENTRIES)
            .map(|runner| {
                let (points, out) = self.points(ctx, runner);
                HudEntry {
                    label: ctx.name(runner.player),
                    value: points.to_string(),
                    color: ctx.colour_of(runner.player),
                    you: runner.player == viewer,
                    out,
                }
            })
            .collect();
        let left = self.left_secs(ctx);
        Some(RoundHud {
            clock: left.map(common::clock).unwrap_or_default(),
            urgent: left.is_some_and(|secs| secs <= 10),
            entries,
            objective: "floor.hud.objective".to_string(),
        })
    }

    /// The rounds the player won, for the trophies and the challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let runner = self.runners.iter().find(|r| r.player == standing.player);
        let wins = runner.map_or(0, |runner| runner.score.wins);
        vec![("rounds_won".to_string(), i64::from(wins))]
    }

    /// The points of the game: a point a second up, and the bonus of the rounds won.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        ResultLine {
            score: standing.score.to_string(),
            stat: "floor.results.points".to_string(),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let panel = Panel {
            round: self.round,
            left_secs: self.left_secs(ctx),
            hazard: self.hazard(),
            modifier: self.modifier,
        };
        let rows: Vec<Row> = self
            .runners
            .iter()
            .map(|runner| {
                let (points, out) = self.points(ctx, runner);
                let score = Score {
                    points,
                    ..runner.score
                };
                Row {
                    name: ctx.name(runner.player),
                    out,
                    score,
                    floor: ctx
                        .host
                        .position(runner.player)
                        .and_then(|at| common::floor_of(array(at))),
                }
            })
            .collect();
        let viewer = match self.runners.iter().find(|r| r.player == viewer) {
            Some(runner) if !runner.out && ctx.is_alive(viewer) => Viewer::On(
                ctx.host
                    .position(viewer)
                    .and_then(|at| common::floor_of(array(at))),
            ),
            _ => Viewer::Spectating,
        };
        common::sidebar(self.mode, panel, &rows, viewer)
    }
}

impl Floor {
    /// A tick of the round that runs: the snow under the feet, the hazard of the round, the
    /// floors that fall, and its end.
    fn run(&mut self, ctx: &mut Ctx, now: u64) {
        let elapsed = now.saturating_sub(self.round_start);
        if elapsed >= common::GRACE_TICKS {
            for player in self.standing(ctx) {
                let Some(at) = ctx.host.position(player).map(array) else {
                    continue;
                };
                for cell in common::cells_under(at) {
                    if FLOORS.contains(&cell[1])
                        && !self.crumbling.iter().any(|(other, _)| *other == cell)
                        && world::get_block(pos(cell)) != AIR
                    {
                        self.crumbling.push((cell, now + common::CRUMBLE_TICKS));
                    }
                }
            }
        }
        self.crumbling.retain(|&(cell, at)| {
            if at > now {
                return true;
            }
            world::set_block(pos(cell), AIR);
            false
        });
        match self.hazard() {
            Hazard::Colours => self.colours(ctx, now, elapsed),
            Hazard::Walls => self.walls(ctx, now),
            Hazard::Embers => self.embers(ctx, now, elapsed),
        }
        self.collapse(ctx, elapsed);
        let cap = self.mode.cap_secs() * TICKS_PER_SECOND;
        if self.standing(ctx).len() <= 1 || elapsed >= cap {
            self.end_round(ctx);
        }
    }
}

/// The mod: the kit's round of `Floor`, with the clicks of the rocket shovel handed to it.
struct Collapse {
    kit: MiniGame<Floor>,
    rocket: ItemId,
}

impl Gameplay for Collapse {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Floor> as Gameplay>::init(reg);
        let rocket = item(ROCKET_SHOVEL);
        reg.on_use_item(rocket);
        Collapse { kit, rocket }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let playing = self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        if playing && event.item == self.rocket {
            self.kit
                .game_mut()
                .launch(&mut ModHost, event.player, event.target);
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

    fn block_broken(&mut self, event: BlockEvent) {
        Gameplay::block_broken(&mut self.kit, event);
    }

    fn block_placed(&mut self, event: BlockEvent) {
        Gameplay::block_placed(&mut self.kit, event);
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

rustcraft_modapi::gameplay!(Collapse);
