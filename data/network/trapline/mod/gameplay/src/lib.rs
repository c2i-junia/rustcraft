//! Trapline's gameplay, as the pack's `gameplay.wasm`: rounds of the kit of the mini-games
//! (`docs/MINIGAMES.md`) where runners cross a trapped corridor and a trapper fires its traps
//! from the gallery above. The trapper presses the stone button of a trap: its lamp lights (the
//! engine's signal), which the game reads each tick, and the trap shows it is coming, strikes,
//! then recharges for its cooldown, its lights telling everyone where it is in its cycle. A
//! runner caught by a trap (burnt by its flames, or fallen through its pit or off its gust)
//! starts again from the last checkpoint it passed; a gate only holds it back.
//!
//! Two players duel: one runs while the other traps, the roles swapping each round, four
//! rounds, and the lower total of the runs wins. Three to eight hunt: one traps and the others
//! run, the first to finish traps the next round; the finishers score by their place, the
//! trapper by its catches.

use common::{Kind, Mode, Phase, Row, TICKS_PER_SECOND, TRAPS};
use rustcraft_minigame_kit::hud::clock_ms;
use rustcraft_minigame_kit::{rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing};
use rustcraft_modapi::client::{CameraKey, CameraSubject, HudEntry, RoundHud};
use rustcraft_modapi::prelude::*;

/// The height of a player, its position being the middle of its body.
const PLAYER_HEIGHT: f32 = 1.8;

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// The box of the cells `cells`, which are a box.
fn bounds(cells: impl Iterator<Item = [i32; 3]>) -> Region {
    let mut min = [i32::MAX; 3];
    let mut max = [i32::MIN; 3];
    for at in cells {
        for i in 0..3 {
            min[i] = min[i].min(at[i]);
            max[i] = max[i].max(at[i]);
        }
    }
    Region {
        min: pos(min),
        max: pos(max),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The runners wait in the pen, the trapper in the gallery, for the go.
    Countdown {
        go: u64,
    },
    /// The runners run since `start`.
    Running {
        start: u64,
    },
    /// Between two rounds.
    Pause {
        until: u64,
    },
    Over,
}

/// A player of the game, and its round.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Racer {
    player: PlayerId,
    /// What each of its runs counted for (a duel), its points (a hunt), its catches as the
    /// trapper and its runs finished without being caught, over the game.
    runs: Vec<u64>,
    points: u32,
    catches: u32,
    clean_runs: u32,
    /// Its best run that finished.
    best_ms: Option<u64>,
    /// Whether it runs this round, and is done (finished, or out of time).
    running: bool,
    done: bool,
    time: Option<u64>,
    /// The farthest x of its run, the last checkpoint it passed and how often it was caught.
    progress: f32,
    checkpoint: usize,
    caught: u32,
    /// The last trap whose zone it was in, and the strike of the gust that threw it.
    zone: Option<usize>,
    gusted: Option<u64>,
}

impl Racer {
    fn new(player: PlayerId) -> Self {
        Racer {
            player,
            runs: Vec::new(),
            points: 0,
            catches: 0,
            clean_runs: 0,
            best_ms: None,
            running: false,
            done: false,
            time: None,
            progress: 0.0,
            checkpoint: 0,
            caught: 0,
            zone: None,
            gusted: None,
        }
    }

    fn total(&self) -> u64 {
        self.runs.iter().sum()
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    lit_lamp: BlockId,
    glass: BlockId,
    gate: BlockId,
    warning: BlockId,
    flaming: BlockId,
}

#[derive(Serialize, Deserialize)]
struct Trapline {
    blocks: Blocks,
    mode: Mode,
    step: Step,
    round: usize,
    /// The index of the trapper of the round.
    trapper: usize,
    racers: Vec<Racer>,
    /// The tick each trap was pressed last, where its cycle stands as shown, and whether its
    /// lamp was lit at the last tick.
    fired: Vec<Option<u64>>,
    shown: Vec<Phase>,
    lit: Vec<bool>,
    /// The runners in the order they finished this round, and the trapper's catches of it.
    finish_order: Vec<usize>,
    round_catches: u32,
}

impl Trapline {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.racers.iter().position(|r| r.player == player)
    }

    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - PLAYER_HEIGHT / 2.0, at.z])
    }

    fn present(&self, ctx: &Ctx) -> usize {
        self.racers
            .iter()
            .filter(|r| ctx.is_alive(r.player))
            .count()
    }

    fn trapper_id(&self) -> Option<PlayerId> {
        self.racers.get(self.trapper).map(|r| r.player)
    }

    /// Puts every trap back at rest, ready: its floor, no gate, its lights lime; and closes the
    /// pen's gate.
    fn rest_traps(&mut self) {
        for trap in &TRAPS {
            world::fill(bounds(trap.floor_cells()), block(trap.kind.floor()));
            world::fill(bounds(trap.gate_cells()), AIR);
        }
        self.fired = vec![None; TRAPS.len()];
        self.shown = vec![Phase::Ready; TRAPS.len()];
        self.lit = vec![false; TRAPS.len()];
        for t in 0..TRAPS.len() {
            self.show_lights(t, Phase::Ready);
        }
        world::fill(bounds(common::start_gate()), self.blocks.glass);
    }

    fn show_lights(&self, t: usize, phase: Phase) {
        let light = block(phase.light());
        world::set_block(pos(TRAPS[t].runner_light()), light);
        world::set_block(pos(TRAPS[t].gallery_light()), light);
    }

    /// A round begins: the runners in the pen, the trapper in the gallery, the traps at rest.
    fn begin_round(&mut self, ctx: &mut Ctx) {
        self.rest_traps();
        self.finish_order.clear();
        self.round_catches = 0;
        let trapper = self.trapper;
        let trapper_name = self.trapper_id().map(|p| ctx.name(p)).unwrap_or_default();
        let round = (self.round + 1).to_string();
        for index in 0..self.racers.len() {
            let racer = &mut self.racers[index];
            racer.running = index != trapper && ctx.is_alive(racer.player);
            racer.done = false;
            racer.time = None;
            racer.progress = 0.0;
            racer.checkpoint = 0;
            racer.caught = 0;
            racer.zone = None;
            racer.gusted = None;
            let player = racer.player;
            let (feet, sub) = if index == trapper {
                (common::TRAPPER_SPAWN, "trapline.you_trap")
            } else {
                (common::WAITING_SPAWN, "trapline.you_run")
            };
            ctx.host
                .teleport_facing(player, vec3(feet), common::EAST_YAW, 10.0);
            ctx.host.set_spawn(player, Some(vec3(feet)));
            let title = client::lang("trapline.round", &[&round]);
            ctx.host
                .show_title_lang(player, &title, &client::lang(sub, &[&trapper_name]));
        }
        self.step = Step::Countdown {
            go: ctx.now() + common::COUNTDOWN_SECS * TICKS_PER_SECOND,
        };
    }

    /// The go: the pen opens.
    fn go(&mut self, ctx: &mut Ctx) {
        world::fill(bounds(common::start_gate()), AIR);
        self.step = Step::Running { start: ctx.now() };
        for player in ctx.connected() {
            ctx.host.show_title(player, "minigame.go", "");
        }
        client::play_sound("ui/enchant", vec3(common::WAITING_SPAWN), 1.0);
    }

    /// The lamps lit since the last tick: their traps' buttons were pressed.
    fn read_buttons(&mut self, ctx: &mut Ctx, now: u64) {
        let lit_lamp = self.blocks.lit_lamp;
        for (t, trap) in TRAPS.iter().enumerate() {
            let lit = world::get_block(pos(trap.lamp())) == lit_lamp;
            if lit && !self.lit[t] {
                self.press(ctx, t, now);
            }
            self.lit[t] = lit;
        }
    }

    /// The trapper pressed the button of the trap `t`: it fires, unless it recharges.
    fn press(&mut self, ctx: &mut Ctx, t: usize, now: u64) {
        let kind = TRAPS[t].kind;
        let trapper = self.trapper_id();
        match common::phase(kind, self.fired[t], now) {
            Phase::Ready => {
                self.fired[t] = Some(now);
                client::play_sound("signal/click", vec3(centre(t)), 1.0);
            }
            _ => {
                let fired = self.fired[t].unwrap_or(now);
                let left = (fired + kind.cooldown_ticks()).saturating_sub(now);
                let secs = left.div_ceil(TICKS_PER_SECOND).to_string();
                if let Some(trapper) = trapper {
                    ctx.host
                        .action_bar_lang(trapper, &client::lang("trapline.recharging", &[&secs]));
                    ctx.host.play_sound_for(trapper, "ui/refused", 1.0, 1.0);
                }
            }
        }
    }

    /// The traps move on in their cycles: what each does as it gets to a new phase.
    fn cycle_traps(&mut self, ctx: &mut Ctx, now: u64) {
        for (t, trap) in TRAPS.iter().enumerate() {
            let phase = common::phase(trap.kind, self.fired[t], now);
            if phase == self.shown[t] {
                continue;
            }
            let floor = bounds(trap.floor_cells());
            match phase {
                Phase::Armed => {
                    if matches!(trap.kind, Kind::Pit | Kind::Flames) {
                        world::fill(floor, self.blocks.warning);
                    }
                }
                Phase::Active => match trap.kind {
                    Kind::Pit => {
                        world::fill(floor, AIR);
                        client::play_sound("break/stone", vec3(centre(t)), 1.0);
                    }
                    Kind::Flames => {
                        world::fill(floor, self.blocks.flaming);
                        client::play_sound("combat/critical", vec3(centre(t)), 1.0);
                    }
                    Kind::Gate => {
                        self.close_gate(ctx, t);
                        client::play_sound("signal/ram", vec3(centre(t)), 1.0);
                    }
                    Kind::Gust => client::play_sound("signal/ejector", vec3(centre(t)), 1.0),
                },
                Phase::Cooling { warn: false } => match trap.kind {
                    Kind::Gate => {
                        world::fill(bounds(trap.gate_cells()), AIR);
                    }
                    _ => {
                        world::fill(floor, block(trap.kind.floor()));
                    }
                },
                Phase::Cooling { warn: true } | Phase::Ready => {}
            }
            self.show_lights(t, phase);
            self.shown[t] = phase;
        }
        // what strikes now strikes the runners on it
        for (t, trap) in TRAPS.iter().enumerate() {
            if self.shown[t] != Phase::Active {
                continue;
            }
            let struck = self.fired[t].unwrap_or(now) + common::TELEGRAPH_TICKS;
            for index in self.runners() {
                let player = self.racers[index].player;
                let Some(feet) = Self::feet(ctx, player) else {
                    continue;
                };
                match trap.kind {
                    Kind::Flames if trap.burns(feet) => self.caught(ctx, index, t),
                    Kind::Gust if trap.holds(feet) && self.racers[index].gusted != Some(struck) => {
                        self.racers[index].gusted = Some(struck);
                        self.racers[index].zone = Some(t);
                        ctx.host.launch(player, vec3(common::GUST_LAUNCH));
                    }
                    _ => {}
                }
            }
        }
    }

    /// The gate of the trap `t` closes: whoever stands in it is pushed back before it.
    fn close_gate(&mut self, ctx: &mut Ctx, t: usize) {
        let trap = TRAPS[t];
        for index in self.runners() {
            let player = self.racers[index].player;
            if let Some(feet) = Self::feet(ctx, player).filter(|&feet| trap.holds(feet)) {
                ctx.host.teleport_facing(
                    player,
                    vec3(trap.pushed_back(feet)),
                    common::EAST_YAW,
                    0.0,
                );
            }
        }
        world::fill(bounds(trap.gate_cells()), self.blocks.gate);
    }

    /// The runners of the round still running.
    fn runners(&self) -> Vec<usize> {
        (0..self.racers.len())
            .filter(|&i| self.racers[i].running && !self.racers[i].done)
            .collect()
    }

    /// The trap `t` caught the runner `index`: back to its checkpoint, a catch for the trapper.
    fn caught(&mut self, ctx: &mut Ctx, index: usize, t: usize) {
        let kind = TRAPS[t].kind;
        let racer = &mut self.racers[index];
        racer.caught += 1;
        racer.zone = None;
        let player = racer.player;
        let feet = common::checkpoint_feet(racer.checkpoint);
        ctx.host
            .teleport_facing(player, vec3(feet), common::EAST_YAW, 0.0);
        let key = format!("{}.caught", kind.key());
        ctx.host.action_bar_lang(player, &client::lang(&key, &[]));
        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
        self.round_catches += 1;
        let name = ctx.name(player);
        if let Some(trapper) = self.racers.get_mut(self.trapper) {
            trapper.catches += 1;
            let trapper = trapper.player;
            ctx.host
                .action_bar_lang(trapper, &client::lang("trapline.got", &[&name]));
            ctx.host.play_sound_for(trapper, "ui/achievement", 1.0, 1.0);
        }
    }

    /// A tick of the runner `index` of a round that runs since `start`.
    fn run(&mut self, ctx: &mut Ctx, index: usize, start: u64, now: u64) {
        let player = self.racers[index].player;
        if !ctx.is_alive(player) {
            return;
        }
        let elapsed = now.saturating_sub(start);
        if elapsed > common::RUN_LIMIT_SECS * TICKS_PER_SECOND {
            self.racers[index].done = true;
            ctx.host
                .action_bar_lang(player, &client::lang("trapline.out_of_time", &[]));
            return;
        }
        let Some(feet) = Self::feet(ctx, player) else {
            return;
        };
        if common::fallen(feet) {
            let racer = &self.racers[index];
            // a pit or a gust that struck where it was: the trap's catch
            let by = racer.zone.filter(|&t| {
                let struck = self.fired[t].map(|f| f + common::TELEGRAPH_TICKS);
                struck.is_some_and(|s| common::credits(TRAPS[t].kind, s, now))
            });
            match by {
                Some(t) => self.caught(ctx, index, t),
                None => {
                    let racer = &mut self.racers[index];
                    racer.zone = None;
                    let back = common::checkpoint_feet(racer.checkpoint);
                    ctx.host
                        .teleport_facing(player, vec3(back), common::EAST_YAW, 0.0);
                    ctx.host
                        .action_bar_lang(player, &client::lang("trapline.fell", &[]));
                }
            }
            return;
        }
        let racer = &mut self.racers[index];
        if feet[1] >= common::FLOOR_TOP - 0.5 {
            racer.progress = racer.progress.max(feet[0]);
            racer.checkpoint = racer.checkpoint.max(common::checkpoint_at(feet));
        }
        if let Some(t) = TRAPS.iter().position(|trap| trap.holds(feet)) {
            racer.zone = Some(t);
        }
        if common::finished(feet) {
            let ms = elapsed * 1000 / TICKS_PER_SECOND;
            racer.done = true;
            racer.time = Some(ms);
            racer.best_ms = Some(racer.best_ms.map_or(ms, |best| best.min(ms)));
            if racer.caught == 0 {
                racer.clean_runs += 1;
            }
            let place = self.finish_order.len();
            self.finish_order.push(index);
            let time = clock_ms(ms);
            let sub = if self.racers[index].caught == 0 {
                "trapline.clean"
            } else {
                ""
            };
            ctx.host.show_title_lang(
                player,
                &client::lang("trapline.finish", &[&time]),
                &client::lang(sub, &[]),
            );
            ctx.host.play_sound_for(player, "ui/victory", 1.0, 1.0);
            let name = ctx.name(player);
            let place = (place + 1).to_string();
            ctx.tell_all(&format!("{name} crossed the corridor in {time} ({place})"));
            let finish = [common::FINISH_X as f32 + 3.0, common::FLOOR_TOP, 0.5];
            ctx.host.set_spawn(player, Some(vec3(finish)));
        }
    }

    /// The round is over: its scores, then the next round, or the end.
    fn end_round(&mut self, ctx: &mut Ctx) {
        let finishers = self.finish_order.len();
        match self.mode {
            Mode::Duel => {
                for racer in self.racers.iter_mut().filter(|r| r.running) {
                    racer.runs.push(common::run_ms(racer.time, racer.progress));
                }
            }
            Mode::Hunt => {
                for (place, &index) in self.finish_order.iter().enumerate() {
                    self.racers[index].points += common::finish_points(place);
                }
                if let Some(trapper) = self.racers.get_mut(self.trapper) {
                    trapper.points += common::trapper_points(self.round_catches, finishers);
                }
            }
        }
        let catches = self.round_catches.to_string();
        let title = match self.finish_order.first() {
            Some(&first) => {
                let name = ctx.name(self.racers[first].player);
                client::lang("trapline.round_first", &[&name])
            }
            None => client::lang("trapline.round_swept", &[]),
        };
        let sub = client::lang("trapline.round_catches", &[&catches]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &sub);
        }
        self.round += 1;
        if self.round >= self.mode.rounds() {
            self.step = Step::Over;
            return;
        }
        self.trapper = match self.mode {
            Mode::Duel => common::duel_trapper(self.round),
            Mode::Hunt => {
                let progress: Vec<f32> = self.racers.iter().map(|r| r.progress).collect();
                let present: Vec<bool> =
                    self.racers.iter().map(|r| ctx.is_alive(r.player)).collect();
                common::next_trapper(self.trapper, &self.finish_order, &progress, &present)
            }
        };
        self.step = Step::Pause {
            until: ctx.now() + common::PAUSE_SECS * TICKS_PER_SECOND,
        };
    }
}

/// The middle of the trap `t`'s floor.
fn centre(t: usize) -> [f32; 3] {
    [TRAPS[t].centre() as f32 + 0.5, common::FLOOR_TOP, 0.5]
}

impl Game for Trapline {
    fn setup(_: &mut Registry) -> Self {
        // the traps do the harm: no fight, hunger, mob, drop or harm from a fall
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
        Trapline {
            blocks: Blocks {
                lit_lamp: block(common::LIT_LAMP_BLOCK),
                glass: block(common::GLASS_BLOCK),
                gate: block(common::GATE_BLOCK),
                warning: block(common::WARNING_BLOCK),
                flaming: block(common::FLAMING_BLOCK),
            },
            mode: Mode::Duel,
            step: Step::Over,
            round: 0,
            trapper: 0,
            racers: Vec::new(),
            fired: vec![None; TRAPS.len()],
            shown: vec![Phase::Ready; TRAPS.len()],
            lit: vec![false; TRAPS.len()],
            finish_order: Vec::new(),
            round_catches: 0,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("trapline.name", 2, 8, vec3(common::WAITING_SPAWN));
        settings.intro_goal = "trapline.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::BUTTON_BLOCK, "trapline.intro.button"),
            rule(common::READY_LIGHT, "trapline.intro.lights"),
            rule(common::CHECKPOINT_BLOCK, "trapline.intro.caught"),
        ];
        settings
    }

    /// Along the corridor, from beside its start to its last traps, looking down the way.
    fn intro_shot(&self, _: &Ctx) -> Option<CameraSubject> {
        let keys = (0..4)
            .map(|step| {
                let x = (step * common::LENGTH / 4) as f32;
                CameraKey {
                    at: vec3([x - 4.0, common::FLOOR_TOP + 7.0, -9.0]),
                    look_at: vec3([x + 14.0, common::FLOOR_TOP, 0.5]),
                }
            })
            .collect();
        Some(CameraSubject::Path(keys))
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.racers = players.into_iter().map(Racer::new).collect();
        self.round = 0;
        self.trapper = match self.mode {
            Mode::Duel => common::duel_trapper(0),
            Mode::Hunt => 0,
        };
        ctx.tell_all(match self.mode {
            Mode::Duel => "One runs, the other fires the traps from the gallery, then the roles swap: the lower total time wins",
            Mode::Hunt => "One fires the traps, the others run: the first to cross traps the next round",
        });
        self.begin_round(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        match self.step {
            Step::Countdown { go } => {
                let left = go.saturating_sub(now);
                if left == 0 {
                    self.go(ctx);
                } else if left % TICKS_PER_SECOND == 0 {
                    let beat = (left / TICKS_PER_SECOND).to_string();
                    for player in ctx.connected() {
                        ctx.host.show_title(player, &beat, "");
                        ctx.host.play_sound_for(player, "ui/click", 1.0, 1.0);
                    }
                }
            }
            Step::Running { start } => {
                self.read_buttons(ctx, now);
                self.cycle_traps(ctx, now);
                for index in self.runners() {
                    self.run(ctx, index, start, now);
                }
                let done = self
                    .racers
                    .iter()
                    .filter(|r| r.running)
                    .all(|r| r.done || !ctx.is_alive(r.player));
                if done {
                    self.end_round(ctx);
                }
            }
            Step::Pause { until } if now >= until => self.begin_round(ctx),
            _ => {}
        }
    }

    /// A death is not the end: the player comes back at once (`on_respawn`).
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        ctx.host.respawn(player);
    }

    /// A runner back from a death starts again from its checkpoint; the trapper is in the
    /// gallery (its spawn).
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        let racer = &self.racers[index];
        if racer.running && !racer.done {
            let feet = common::checkpoint_feet(racer.checkpoint);
            ctx.host
                .teleport_facing(player, vec3(feet), common::EAST_YAW, 0.0);
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        self.step == Step::Over || self.present(ctx) < 2
    }

    /// A runner done with its run watches the others, its camera following one of them; the
    /// trapper, in its gallery, plays.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player)
            && self
                .index_of(player)
                .is_none_or(|i| !(self.racers[i].running && self.racers[i].done))
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let keys: Vec<(u32, i64)> = self
            .racers
            .iter()
            .map(|r| {
                // one who left ranks last
                let here = u32::from(ctx.is_alive(r.player));
                match self.mode {
                    Mode::Duel => (here, -(r.total() as i64)),
                    Mode::Hunt => (
                        here * 1000 + r.points,
                        -(r.best_ms.unwrap_or(u64::MAX / 2) as i64),
                    ),
                }
            })
            .collect();
        let places = common::placements(&keys);
        let winners = places.iter().filter(|&&p| p == 1).count();
        self.racers
            .iter()
            .zip(&places)
            .map(|(racer, &placement)| Standing {
                player: racer.player,
                placement,
                won: placement == 1 && winners == 1,
                score: match self.mode {
                    Mode::Duel => i64::from(racer.catches),
                    Mode::Hunt => i64::from(racer.points),
                },
                time_ms: racer.best_ms,
            })
            .collect()
    }

    /// The players chose to play again: the traps rest, the pen closes.
    fn reset(&mut self, _: &mut Ctx) {
        self.rest_traps();
        self.step = Step::Over;
    }

    /// The time of the run, red in its last 10 s, and each player's total or points.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let elapsed = match self.step {
            Step::Running { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let entries = self
            .racers
            .iter()
            .take(6)
            .map(|racer| HudEntry {
                label: ctx.name(racer.player),
                value: match self.mode {
                    Mode::Duel => clock_ms(racer.total()),
                    Mode::Hunt => racer.points.to_string(),
                },
                color: if self.trapper_id() == Some(racer.player) {
                    common::TRAPPER_COLOUR
                } else {
                    common::RUNNER_COLOUR
                },
                you: racer.player == viewer,
                out: !ctx.is_alive(racer.player),
            })
            .collect();
        let limit = common::RUN_LIMIT_SECS * TICKS_PER_SECOND;
        let objective = if self.trapper_id() == Some(viewer) {
            "trapline.hud.trap"
        } else {
            "trapline.hud.run"
        };
        Some(RoundHud {
            clock: clock_ms(elapsed * 1000 / TICKS_PER_SECOND),
            urgent: elapsed + 10 * TICKS_PER_SECOND > limit,
            entries,
            objective: objective.to_string(),
        })
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        match self.mode {
            Mode::Duel => {
                let total = self
                    .racers
                    .iter()
                    .find(|r| r.player == standing.player)
                    .map_or(0, Racer::total);
                ResultLine {
                    score: clock_ms(total),
                    stat: "trapline.results.total".to_string(),
                }
            }
            Mode::Hunt => ResultLine {
                score: standing.score.to_string(),
                stat: "trapline.results.points".to_string(),
            },
        }
    }

    /// The catches a player made as the trapper, and its runs without a catch.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(racer) = self.racers.iter().find(|r| r.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("catches".to_string(), i64::from(racer.catches)),
            ("clean_runs".to_string(), i64::from(racer.clean_runs)),
        ]
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .racers
            .iter()
            .enumerate()
            .map(|(i, racer)| Row {
                name: ctx.name(racer.player),
                total_ms: racer.total(),
                points: racer.points,
                trapper: i == self.trapper,
            })
            .collect();
        let elapsed = match self.step {
            Step::Running { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        let clock = clock_ms(elapsed * 1000 / TICKS_PER_SECOND);
        common::sidebar(
            self.mode,
            self.round.min(self.mode.rounds() - 1),
            &clock,
            &rows,
            viewer,
        )
    }
}

rustcraft_modapi::gameplay!(MiniGame<Trapline>);
