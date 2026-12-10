//! The Wall's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) in rounds of its own. Walls of blocks with holes sweep the platform one
//! wave after another (`common::wave`), faster and faster; a player a wall catches is pushed
//! ahead of it, and one that falls off the platform is out of the round. Alone, one endless round
//! scored by the walls passed; two, three rounds, each won by the one left; more, three rounds
//! scored by the time survived.
//!
//! Each wall is a mover of the engine (`movers`): it glides at a steady speed along a path told
//! ahead, and the engine pushes the players in its way, as each client predicts it. The door of
//! a moving wall slides by changes of its cells told ahead, and the bars of the Portcullis are a
//! mover of their own riding over it, which drops. A player a wall pushes into another, or the
//! bars into the floor, is squeezed: crushed, out of the round. The trench and the step of a
//! lane are laid and taken away block by block.

mod bots;

use common::{Lane, Material, Mode, Row, Score, Wall, Wave, FLOOR_Y, HALF_LENGTH};
use rustcraft_minigame_kit::hud::{survival_line, MAX_ENTRIES};
use rustcraft_minigame_kit::{
    loadouts, rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::movers::{MoverCell, MoverId, MoverKey};
use rustcraft_modapi::prelude::*;

/// Where the sounds of the game are played from: over the platform, heard in the gallery too
/// (`client::play_sound` reaches 48 blocks).
const MIDDLE: Vec3 = Vec3 {
    x: 0.5,
    y: (FLOOR_Y + 3) as f32,
    z: 0.5,
};

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The players stand at their places; the first wall comes at the tick given.
    Ready(u64),
    /// The walls come.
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
    /// Its place across the platform at the start of a round.
    index: usize,
    /// Out of this round: fallen, crushed or gone.
    out: bool,
    score: Score,
}

/// A wall on its way, as a mover: the wall as it set out, the real-time tick it set out at and
/// its speed, in blocks a real-time tick, the tick it is gone from, and its movers (the wall,
/// and the bars of a Portcullis).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Sweep {
    wall: Wall,
    start: u64,
    per_tick: f32,
    end: u64,
    movers: Vec<MoverId>,
}

impl Sweep {
    /// The steps it has gone at the real-time tick `tick`, as its mover glides.
    fn steps_at(&self, tick: u64) -> u32 {
        let gone = (tick.saturating_sub(self.start) as f32 * self.per_tick).floor() as u32;
        gone.min(self.wall.steps_to_go())
    }

    /// The real-time tick it has gone `steps` steps at.
    fn tick_of(&self, steps: u32) -> u64 {
        self.start + (steps as f32 / self.per_tick).ceil() as u64
    }

    /// Where its slice is at the real-time tick `tick`.
    fn z_at(&self, tick: u64) -> f32 {
        let gone = tick.saturating_sub(self.start) as f32 * self.per_tick;
        self.wall.from_z() as f32 + self.wall.dir as f32 * gone.min(self.wall.steps_to_go() as f32)
    }

    /// The wall at the real-time tick `tick`: the slice it is over.
    fn at(&self, tick: u64) -> Wall {
        self.wall.advanced(self.steps_at(tick))
    }
}

/// The blocks the game lays.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    floor: BlockId,
    trim: BlockId,
    step: BlockId,
    trench: BlockId,
    braise: BlockId,
    givre: BlockId,
}

impl Blocks {
    fn wall(&self, material: Material) -> BlockId {
        match material {
            Material::Braise => self.braise,
            Material::Givre => self.givre,
        }
    }

    /// The block of the platform of half width `half` at `(x, z)`.
    fn platform(&self, x: i32, z: i32, half: i32) -> BlockId {
        match common::platform(x, z, half) {
            common::Cell::Floor => self.floor,
            common::Cell::Trim => self.trim,
            _ => AIR,
        }
    }
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct TheWall {
    blocks: Blocks,
    mode: Mode,
    /// The half width of the platform of this game.
    half: i32,
    rng: common::Rng,
    step: Step,
    /// The round, 0 for the first, the rounds played, and the tick it started at.
    round: u32,
    played: u32,
    round_start: u64,
    /// The waves sent this round, the walls of the one on its way as movers, and the walls as
    /// they are now, which the bots read.
    waves: u32,
    sweeps: Vec<Sweep>,
    walls: Vec<Wall>,
    /// The walls the wave started with, and its lane.
    wave_walls: u32,
    lane: Option<(Lane, i32, i32)>,
    /// When the next wave comes, once the last is gone.
    next_wave: u64,
    /// The real-time tick the squeezes were read up to.
    squeezes_read: u64,
    runners: Vec<Runner>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

impl TheWall {
    fn level(&self) -> u32 {
        common::level(self.waves.saturating_sub(1), self.round)
    }

    /// The feet of `player`, if it is connected.
    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    /// The runners still on the platform this round.
    fn standing(&self, ctx: &Ctx) -> Vec<PlayerId> {
        self.runners
            .iter()
            .filter(|r| !r.out && ctx.is_alive(r.player))
            .map(|r| r.player)
            .collect()
    }

    /// The cells of a mover from the blocks of a wall in its slice.
    fn mover_cells(&self, cells: &[([i32; 3], Material)]) -> Vec<MoverCell> {
        cells
            .iter()
            .map(|&(at, material)| MoverCell {
                at: pos(at),
                block: self.blocks.wall(material),
            })
            .collect()
    }

    /// Sends `wall` on its way as a mover from the real-time tick `start`, at `speed` blocks a
    /// second: its path to where it is gone, the slides of its door and the bars of its
    /// Portcullis told at once.
    fn send_wall(&self, wall: Wall, start: u64, speed: f32) -> Option<Sweep> {
        let per_tick = speed / 60.0;
        let to_go = wall.steps_to_go();
        let end = start + (to_go as f32 / per_tick).ceil() as u64;
        let mut sweep = Sweep {
            wall,
            start,
            per_tick,
            end,
            movers: Vec::new(),
        };
        let way = sweep.clone();
        // its cells are from the foot of its middle column, over the floor
        let along = |tick: u64, rows: f32| MoverKey {
            tick,
            origin: Vec3 {
                x: 0.0,
                y: (FLOOR_Y + 1) as f32 + rows,
                z: way.z_at(tick),
            },
        };
        let path = vec![along(start, 0.0), along(end, 0.0)];
        // the wall of a Portcullis keeps its door open: its bars are a mover of their own
        let open = sweep.wall.cells_in_slice(self.half, 0);
        let changes = sweep.wall.changes();
        let portcullis = matches!(sweep.wall.pattern, common::Pattern::Portcullis { .. });
        let Some(wall_mover) = movers::spawn(&self.mover_cells(&open), &path) else {
            log::warn("a wall could not be sent: no room for a mover");
            return None;
        };
        sweep.movers.push(wall_mover);
        if portcullis {
            if let Some(&close) = changes.first() {
                let shut = sweep.wall.cells_in_slice(self.half, close);
                let bars: Vec<_> = shut
                    .into_iter()
                    .filter(|cell| !open.contains(cell))
                    .collect();
                let dropped = sweep.tick_of(close);
                // on top of the wall until they drop
                let raised = common::ROWS as f32;
                let bars_path = vec![
                    along(start, raised),
                    along(dropped.saturating_sub(common::BARS_DROP_TICKS), raised),
                    along(dropped, 0.0),
                    along(end, 0.0),
                ];
                if let Some(id) = movers::spawn(&self.mover_cells(&bars), &bars_path) {
                    movers::remove(id, end);
                    sweep.movers.push(id);
                }
            }
        } else {
            for steps in changes {
                let cells = sweep.wall.cells_in_slice(self.half, steps);
                movers::set_cells(wall_mover, sweep.tick_of(steps), &self.mover_cells(&cells));
            }
        }
        movers::remove(wall_mover, end);
        Some(sweep)
    }

    /// Takes the walls of the wave away at once.
    fn remove_walls(&mut self) {
        let now = movers::clock();
        for sweep in self.sweeps.drain(..) {
            for id in sweep.movers {
                movers::remove(id, now);
            }
        }
        self.walls.clear();
    }

    /// Lays the lane of the wave, or takes it away (`laid` false), along the whole platform, and
    /// lifts the players it would bury.
    fn lay_lane(&mut self, ctx: &mut Ctx, laid: bool) {
        let Some((lane, x0, x1)) = self.lane else {
            return;
        };
        for z in -HALF_LENGTH..=HALF_LENGTH {
            for x in x0..x1 {
                match (lane, laid) {
                    (Lane::Trench, true) => {
                        world::set_block(pos([x, FLOOR_Y, z]), AIR);
                        world::set_block(pos([x, FLOOR_Y - 1, z]), self.blocks.trench);
                    }
                    (Lane::Trench, false) => {
                        world::set_block(
                            pos([x, FLOOR_Y, z]),
                            self.blocks.platform(x, z, self.half),
                        );
                        world::set_block(pos([x, FLOOR_Y - 1, z]), AIR);
                    }
                    (Lane::Step, true) => {
                        world::set_block(pos([x, FLOOR_Y + 1, z]), self.blocks.step);
                    }
                    (Lane::Step, false) => {
                        world::set_block(pos([x, FLOOR_Y + 1, z]), AIR);
                    }
                }
            }
        }
        // a player in the cells the lane filled stands on them
        let (top, filled) = match (lane, laid) {
            (Lane::Trench, false) => (FLOOR_Y + 1, FLOOR_Y),
            (Lane::Step, true) => (FLOOR_Y + 2, FLOOR_Y + 1),
            _ => (0, i32::MIN),
        };
        for player in self.standing(ctx) {
            let Some([x, y, z]) = Self::feet(ctx, player) else {
                continue;
            };
            let over = x + common::PLAYER_HALF_WIDTH > x0 as f32
                && x - common::PLAYER_HALF_WIDTH < x1 as f32
                && z.abs() <= HALF_LENGTH as f32 + 0.5;
            if over && y.floor() as i32 == filled {
                ctx.host.teleport(player, vec3([x, top as f32, z]));
            }
        }
        if !laid {
            self.lane = None;
        }
    }

    /// Takes the walls and the lane away.
    fn clear(&mut self, ctx: &mut Ctx) {
        self.remove_walls();
        self.lay_lane(ctx, false);
    }

    /// Lays the platform of the game, `half` wide on each side of the middle.
    fn lay_platform(&self) {
        let max = common::MAX_HALF_WIDTH;
        for x in -max..=max {
            for z in -HALF_LENGTH..=HALF_LENGTH {
                world::set_block(pos([x, FLOOR_Y, z]), self.blocks.platform(x, z, self.half));
            }
        }
    }

    /// Puts every player of the game back on the platform, at its place, for round `round`.
    fn begin_round(&mut self, ctx: &mut Ctx, round: u32) {
        self.clear(ctx);
        self.round = round;
        self.waves = 0;
        let players = self.runners.len();
        for runner in &mut self.runners {
            if !ctx.is_alive(runner.player) {
                runner.out = true;
                continue;
            }
            runner.out = false;
            let at = common::start(runner.index, players, self.half);
            ctx.host.teleport(runner.player, vec3(at));
            ctx.host.set_game_mode(runner.player, GameMode::Adventure);
        }
        match self.mode {
            Mode::Solo => ctx.title_all("wall.endless", ""),
            _ => ctx.title_all("wall.round", &format!("{}/{}", round + 1, common::ROUNDS)),
        }
        client::play_sound("ui/enchant", MIDDLE, 1.0);
        let ready = ctx.elapsed_ticks() + common::READY_SECS * TICKS_PER_SECOND;
        self.step = Step::Ready(ready);
        self.round_start = ready;
        self.next_wave = ready;
    }

    /// Sends the next wave: its lane, its warning, its walls before the platform.
    fn send_wave(&mut self, ctx: &mut Ctx) {
        let Wave {
            trap,
            walls,
            warning,
        } = common::wave(
            self.waves,
            self.round,
            self.runners.len(),
            self.half,
            &mut self.rng,
        );
        self.waves += 1;
        self.wave_walls = walls.len() as u32;
        self.lane = walls[0]
            .pattern
            .lane()
            .map(|(lane, cols)| (lane, cols.start - self.half, cols.end - self.half));
        self.lay_lane(ctx, true);
        // on their way as soon as every client knows of them
        let start = movers::clock() + movers::lead() + 1;
        let speed = common::speed(self.level());
        self.sweeps = walls
            .into_iter()
            .filter_map(|wall| self.send_wall(wall, start, speed))
            .collect();
        self.walls = self.sweeps.iter().map(|sweep| sweep.at(start)).collect();
        for player in ctx.connected() {
            ctx.host.action_bar(player, &warning);
        }
        client::play_sound("signal/ram", MIDDLE, 1.0);
        if let Some(trap) = trap {
            client::play_sound("ui/boss_bar", MIDDLE, 1.0);
            ctx.tell_all_lang(&client::lang("wall.chat.trap", &[trap.name()]));
        }
    }

    /// The walls where they are now: those gone are let go, a player squeezed by them is
    /// crushed, and the wave ends once they all went by.
    fn follow_walls(&mut self, ctx: &mut Ctx) {
        let now = movers::clock();
        self.sweeps.retain(|sweep| now < sweep.end);
        self.walls = self.sweeps.iter().map(|sweep| sweep.at(now)).collect();
        let squeezed = movers::squeezed(self.squeezes_read);
        self.squeezes_read = now + 1;
        for squeeze in squeezed {
            if self.standing(ctx).contains(&squeeze.player) {
                self.knock_out(ctx, squeeze.player, "wall.crushed");
            }
        }
        if self.sweeps.is_empty() {
            let passed = self.wave_walls;
            for player in self.standing(ctx) {
                if let Some(runner) = self.runners.iter_mut().find(|r| r.player == player) {
                    runner.score.walls += passed;
                }
            }
            self.lay_lane(ctx, false);
            client::play_sound("player/orb1", MIDDLE, 1.0);
            self.next_wave = ctx.elapsed_ticks() + common::gap_ticks(self.level());
        }
    }

    /// `player` is out of the round: it watches the rest from the gallery.
    fn knock_out(&mut self, ctx: &mut Ctx, player: PlayerId, title: &str) {
        let survived = ctx.elapsed_ticks().saturating_sub(self.round_start);
        let Some(runner) = self.runners.iter_mut().find(|r| r.player == player) else {
            return;
        };
        if runner.out {
            return;
        }
        runner.out = true;
        runner.score.survived_ticks += survived;
        ctx.host.teleport(player, vec3(common::WAITING_SPAWN));
        let secs = survived / TICKS_PER_SECOND;
        ctx.host.show_title(player, title, &common::clock(secs));
        client::play_sound("player/hurt", MIDDLE, 1.0);
        let name = ctx.name(player);
        ctx.tell_all_lang(&client::lang(
            "wall.chat.out",
            &[
                &name,
                &common::clock(secs),
                &self.waves.saturating_sub(1).to_string(),
            ],
        ));
    }

    /// The round is over: the one left wins it, and the next starts, unless the game is decided.
    fn end_round(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        let left = self.standing(ctx);
        for runner in &mut self.runners {
            if left.contains(&runner.player) {
                runner.score.survived_ticks += now.saturating_sub(self.round_start);
            }
        }
        self.clear(ctx);
        self.played += 1;
        let winner = match (self.mode, &left[..]) {
            (Mode::Solo, _) => None,
            (_, &[winner]) => Some(winner),
            _ => None,
        };
        if let Some(winner) = winner {
            if let Some(runner) = self.runners.iter_mut().find(|r| r.player == winner) {
                runner.score.wins += 1;
            }
        }
        if self.mode != Mode::Solo {
            let round = self.round + 1;
            match winner {
                Some(winner) => {
                    let name = ctx.name(winner);
                    for player in ctx.connected() {
                        let title = if player == winner {
                            "wall.round_won"
                        } else {
                            "wall.round_lost"
                        };
                        ctx.host.show_title(player, title, &name);
                    }
                    ctx.tell_all_lang(&client::lang(
                        "wall.chat.round_won",
                        &[&round.to_string(), &name],
                    ));
                }
                None => {
                    ctx.title_all("wall.round_draw", "");
                    ctx.tell_all_lang(&client::lang("wall.chat.round_draw", &[&round.to_string()]));
                }
            }
            client::play_sound("ui/victory", MIDDLE, 1.0);
        }
        let wins: Vec<u32> = self.runners.iter().map(|r| r.score.wins).collect();
        self.step = if common::decided(self.mode, self.played, &wins) {
            Step::Over
        } else {
            Step::Between(now + common::BETWEEN_SECS * TICKS_PER_SECOND)
        };
    }
}

impl Game for TheWall {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(_: &mut Registry) -> Self {
        // nothing but the walls: no blows, no hunger, no mob, no harm from a fall
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves: the slide; a mantle or a kick would climb over a wall rather than go
            // through its hole, wings and a hook would leave the platform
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
        TheWall {
            blocks: Blocks {
                floor: block(common::FLOOR_BLOCK),
                trim: block(common::TRIM_BLOCK),
                step: block(common::STEP_BLOCK),
                trench: block(common::TRENCH_BLOCK),
                braise: block(Material::Braise.block()),
                givre: block(Material::Givre.block()),
            },
            mode: Mode::Solo,
            half: common::MAX_HALF_WIDTH,
            rng: common::Rng(0),
            step: Step::Over,
            round: 0,
            played: 0,
            round_start: 0,
            waves: 0,
            sweeps: Vec::new(),
            walls: Vec::new(),
            wave_walls: 0,
            lane: None,
            next_wave: 0,
            squeezes_read: 0,
            runners: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("wall.name", 1, 8, vec3(common::WAITING_SPAWN));
        // The roll and the slide, lent and locked (`docs/rfcs/accessories.md`)
        settings.loadout = Some(loadouts::RUNNER.map(item).to_vec());
        settings.stage = MIDDLE;
        settings.stage_radius = (common::MAX_HALF_WIDTH + 4) as f32;
        // The replay of the end: the push off the platform, the walls as they were
        settings.replay_secs = 3;
        settings.intro_goal = "wall.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(Material::Braise.block(), "wall.intro.holes"),
            rule(common::STEP_BLOCK, "wall.intro.lanes"),
            rule("feather", "wall.intro.fall"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.half = common::half_width(players.len());
        self.rng = common::Rng(terrain::seed() ^ ctx.now());
        self.played = 0;
        self.lay_platform();
        self.runners = players
            .into_iter()
            .enumerate()
            .map(|(index, player)| Runner {
                player,
                index,
                out: false,
                score: Score::default(),
            })
            .collect();
        let welcome = match self.mode {
            Mode::Solo => "wall.chat.welcome.solo",
            Mode::Duel => "wall.chat.welcome.duel",
            Mode::Melee => "wall.chat.welcome.melee",
        };
        ctx.tell_all_lang(&client::lang(welcome, &[]));
        self.begin_round(ctx, 0);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.elapsed_ticks();
        // a fall off the platform: out of the round, or back to its place before the walls come
        for index in 0..self.runners.len() {
            let runner = &self.runners[index];
            let player = runner.player;
            if runner.out || !ctx.is_alive(player) {
                continue;
            }
            let Some(feet) = Self::feet(ctx, player) else {
                continue;
            };
            if !common::fallen(feet) {
                continue;
            }
            match self.step {
                Step::Running => self.knock_out(ctx, player, "wall.out"),
                _ => {
                    let at = common::start(runner.index, self.runners.len(), self.half);
                    ctx.host.teleport(player, vec3(at));
                }
            }
        }
        match self.step {
            Step::Ready(until) => {
                let to_go = until.saturating_sub(now);
                if to_go > 0 && to_go.is_multiple_of(TICKS_PER_SECOND) {
                    let secs = to_go / TICKS_PER_SECOND;
                    ctx.title_all(&secs.to_string(), "");
                    client::play_sound("ui/click", MIDDLE, 1.0);
                }
                if now >= until {
                    self.step = Step::Running;
                    ctx.title_all("minigame.go", "");
                }
            }
            Step::Running => {
                if self.sweeps.is_empty() {
                    if now >= self.next_wave {
                        self.send_wave(ctx);
                    }
                } else {
                    self.follow_walls(ctx);
                }
                let left = self.standing(ctx).len();
                let over = match self.mode {
                    Mode::Solo => left == 0,
                    _ => {
                        let cap = common::ROUND_CAP_SECS * TICKS_PER_SECOND;
                        left <= 1 || now.saturating_sub(self.round_start) >= cap
                    }
                };
                if over {
                    self.end_round(ctx);
                }
            }
            Step::Between(until) if now >= until => self.begin_round(ctx, self.round + 1),
            _ => {}
        }
    }

    /// Nobody dies of the walls; a player who dies anyway respawns in the gallery, its spawn, and
    /// is out of the round if the walls were coming.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if self.step == Step::Running {
            self.knock_out(ctx, player, "wall.out");
        }
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over
    }

    /// A runner out of the round watches it from the gallery, its camera following one still
    /// in it.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player) && !self.runners.iter().any(|r| r.player == player && r.out)
    }

    fn results(&self, _: &Ctx) -> Vec<Standing> {
        let scores: Vec<Score> = self.runners.iter().map(|r| r.score).collect();
        self.runners
            .iter()
            .zip(common::placements(self.mode, &scores))
            .map(|(runner, placement)| Standing {
                player: runner.player,
                placement,
                // alone, a game is practice: no win to earn
                won: placement == 1 && self.mode != Mode::Solo,
                score: common::reported(self.mode, &runner.score),
                time_ms: None,
            })
            .collect()
    }

    /// Before each round of the kit, and once the players chose to play again: the walls and the
    /// lane go, and the platform is laid whole again, at its widest, as the worldgen laid it.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear(ctx);
        self.half = common::MAX_HALF_WIDTH;
        self.lay_platform();
        self.runners.clear();
        self.step = Step::Over;
    }

    /// The time on the platform this round, and each runner's score in the game's mode: the walls
    /// passed alone, the rounds won in a duel, the time survived in a melee.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let live = match self.step {
            Step::Running => ctx.elapsed_ticks().saturating_sub(self.round_start),
            _ => 0,
        };
        let entries = self
            .runners
            .iter()
            .take(MAX_ENTRIES)
            .map(|runner| {
                let out = runner.out || !ctx.is_alive(runner.player);
                let score = runner.score;
                let value = match self.mode {
                    Mode::Solo => score.walls.to_string(),
                    Mode::Duel => format!("{}/{}", score.wins, common::ROUNDS / 2 + 1),
                    Mode::Melee => {
                        let survived = score.survived_ticks + if out { 0 } else { live };
                        common::clock(survived / TICKS_PER_SECOND)
                    }
                };
                HudEntry {
                    label: ctx.name(runner.player),
                    value,
                    color: ctx.colour_of(runner.player),
                    you: runner.player == viewer,
                    out,
                }
            })
            .collect();
        let objective = match self.mode {
            Mode::Solo => "wall.hud.solo",
            Mode::Duel => "wall.hud.duel",
            Mode::Melee => "wall.hud.melee",
        };
        Some(RoundHud {
            clock: common::clock(live / TICKS_PER_SECOND),
            urgent: false,
            entries,
            objective: objective.to_string(),
        })
    }

    /// The walls that went by while the player stood, for the trophies and the challenges of
    /// the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let runner = self.runners.iter().find(|r| r.player == standing.player);
        let walls = runner.map_or(0, |runner| runner.score.walls);
        vec![("walls".to_string(), i64::from(walls))]
    }

    /// The walls passed alone, the rounds won in a duel, the time survived in a melee.
    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        match self.mode {
            Mode::Solo => ResultLine {
                score: standing.score.to_string(),
                stat: "wall.results.walls".to_string(),
            },
            Mode::Duel => ResultLine {
                score: standing.score.to_string(),
                stat: "wall.results.rounds".to_string(),
            },
            Mode::Melee => survival_line(standing),
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let live = match self.step {
            Step::Running => ctx.elapsed_ticks().saturating_sub(self.round_start),
            _ => 0,
        };
        let rows: Vec<Row> = self
            .runners
            .iter()
            .map(|runner| {
                let out = runner.out || !ctx.is_alive(runner.player);
                let mut score = runner.score;
                if !out {
                    score.survived_ticks += live;
                }
                Row {
                    name: ctx.name(runner.player),
                    out,
                    score,
                }
            })
            .collect();
        let viewer = self
            .runners
            .iter()
            .position(|r| r.player == viewer)
            .filter(|_| ctx.is_alive(viewer));
        common::sidebar(
            self.mode,
            self.round,
            self.waves.saturating_sub(1),
            self.level(),
            &rows,
            viewer,
        )
    }
}

rustcraft_modapi::gameplay!(MiniGame<TheWall>);
