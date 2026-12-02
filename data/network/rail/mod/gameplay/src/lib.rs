//! Rail Rush's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) of three circuits of minecarts. Each rider rides the engine's minecart
//! on the engine's rails (`mobs::ride`), pushes it with the forward key and is sped up by the
//! boosters; at each fork it looks toward the signal to take the shortcut, whose rails the game
//! turns for it (`world::set_rail`), and whose bridge opens and closes on its cycle: a minecart
//! that runs off a closed one falls, and its rider starts again from the station before the fork.
//!
//! Alone, the three circuits are practice against one's own best ghost. Two ride each circuit
//! one after the other, the second against the first's ghost (`ghosts::play`), and the faster
//! wins the circuit: two circuits win the duel. Three to eight race a grand prix, everyone at
//! once on a lane of each circuit, for points by their place at the finish.

use common::{Circuit, Gate, Mark, Mode, Row, Shape, CIRCUITS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::hud::clock_ms;
use rustcraft_minigame_kit::{ghost, rule, Ctx, Game, MiniGame, ResultLine, Settings, Standing};
use rustcraft_modapi::client::{HudEntry, RoundHud};
use rustcraft_modapi::ghosts::{GhostId, PlaybackId};
use rustcraft_modapi::network::LoadedGhost;
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::world::RailShape;

/// The most rails the game lays a tick, of those waiting for their chunk.
const LAY_PER_TICK: usize = 256;
/// The ticks the riders of a heat have to be seated before the countdown starts without them.
const BOARDING_TICKS: u64 = 10 * TICKS_PER_SECOND;
/// The most players a ghost is played to (`ghosts::play`).
const MAX_VIEWERS: usize = 16;

/// The course of each circuit, as the hub keeps its ghosts.
fn course(circuit: usize) -> String {
    format!("rail1-{circuit}")
}

/// The engine's shape of `shape`.
fn rail_shape(shape: Shape) -> RailShape {
    match shape {
        Shape::NorthSouth => RailShape::NorthSouth,
        Shape::EastWest => RailShape::EastWest,
        Shape::AscendingEast => RailShape::AscendingEast,
        Shape::AscendingWest => RailShape::AscendingWest,
        Shape::AscendingNorth => RailShape::AscendingNorth,
        Shape::AscendingSouth => RailShape::AscendingSouth,
        Shape::SouthEast => RailShape::SouthEast,
        Shape::SouthWest => RailShape::SouthWest,
        Shape::NorthWest => RailShape::NorthWest,
        Shape::NorthEast => RailShape::NorthEast,
    }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// A rail to lay once its chunk is loaded.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Lay {
    at: [i32; 3],
    shape: Shape,
    powered: bool,
}

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The riders of the heat are put on their minecarts, until all are seated or `deadline`.
    Boarding { deadline: u64 },
    /// The countdown of the heat, until its start.
    Countdown { go: u64 },
    /// The heat runs since `start`.
    Racing { start: u64 },
    /// The heat is over: the next one, or the next circuit, comes at `until`.
    Pause { until: u64 },
    /// The game is decided: the round of the kit is over.
    Over,
}

/// A rider of the game.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Rider {
    player: PlayerId,
    lane: usize,
    /// Its minecart in the heat, the engine's id in two halves.
    cart: Option<(u64, u64)>,
    /// The last checkpoint of the circuit it passed in the heat.
    progress: usize,
    /// Its way through each fork of the circuit (the shortcut or not), and whether it chose.
    short: Vec<bool>,
    locked: Vec<bool>,
    /// Whether it rides this heat, and whether it is done with it (at the finish or out of time).
    riding: bool,
    done: bool,
    /// Its time of each circuit, at the finish.
    times: [Option<u64>; CIRCUITS],
    /// The circuits won of a duel, or the points of a grand prix.
    score: u32,
    /// The circuits it was first on, the shortcuts it crossed and its falls, in the game.
    firsts: u32,
    shortcuts: u32,
    falls: u32,
    /// Where it last moved, and when: a rider who stays still too long goes back to its station.
    still: ([f32; 3], u64),
    /// Its best run of each circuit, as a ghost the server holds, and its time.
    best: [Option<(GhostId, u64)>; CIRCUITS],
    /// The ghost it races this heat.
    racing: Option<GhostId>,
}

impl Rider {
    fn new(player: PlayerId, lane: usize) -> Rider {
        Rider {
            player,
            lane,
            cart: None,
            progress: 0,
            short: Vec::new(),
            locked: Vec::new(),
            riding: false,
            done: false,
            times: [None; CIRCUITS],
            score: 0,
            firsts: 0,
            shortcuts: 0,
            falls: 0,
            still: ([0.0; 3], 0),
            best: [None; CIRCUITS],
            racing: None,
        }
    }

    fn mob(&self) -> Option<MobId> {
        self.cart.map(|(hi, lo)| MobId { hi, lo })
    }

    /// Its time of the circuits it rode, when it finished each.
    fn total(&self, rode: usize) -> Option<u64> {
        self.times[..rode].iter().copied().sum()
    }
}

/// The blocks the game changes.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    signals: [BlockId; 3],
    gap_bed: BlockId,
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Rush {
    cart: MobKind,
    blocks: Blocks,
    mode: Mode,
    step: Step,
    circuit: usize,
    heat: usize,
    /// The circuits whose results are counted.
    rode: usize,
    riders: Vec<Rider>,
    /// The rails waiting for their chunk to be laid.
    pending: Vec<Lay>,
    /// The gate of each fork of the circuit, as its rails and its signal show it.
    gates: Vec<Gate>,
    /// The ghosts the server holds for the game, and those played now.
    held: Vec<GhostId>,
    playbacks: Vec<PlaybackId>,
    /// The run of the first rider of a duel's circuit, which the second races.
    rival: Option<(GhostId, usize)>,
    /// The ghosts asked of the hub: the request, the rider and the circuit.
    requests: Vec<(u64, usize, usize)>,
}

impl Rush {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.riders.iter().position(|r| r.player == player)
    }

    /// The lanes the game uses: one a rider of a grand prix, else the first.
    fn lanes(&self) -> Vec<usize> {
        match self.mode {
            Mode::Prix => (0..self.riders.len()).collect(),
            _ => vec![0],
        }
    }

    fn laid(&self, lane: usize) -> Circuit {
        common::circuit(self.circuit, lane)
    }

    /// The feet of `player`, if it is connected.
    fn feet(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
        let at = ctx.host.position(player)?;
        Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
    }

    /// Lays the rails of the circuit on its lanes, now where their chunks are loaded and later
    /// for the others: the start a brake until the go, each fork on its main line, each gap as
    /// its gate says.
    fn lay_circuit(&mut self) {
        self.pending.clear();
        for lane in self.lanes() {
            let circuit = self.laid(lane);
            for (i, rail) in circuit.rails.iter().enumerate() {
                self.pending.push(Lay {
                    at: rail.at,
                    shape: rail.shape,
                    powered: rail.boost || i == 0,
                });
            }
            for fork in &circuit.forks {
                for rail in &fork.short {
                    self.pending.push(Lay {
                        at: rail.at,
                        shape: rail.shape,
                        powered: false,
                    });
                }
            }
        }
        self.gates = vec![Gate::Open; self.laid(0).forks.len()];
    }

    /// Lays what it can of the rails waiting.
    fn lay_pending(&mut self) {
        let count = self.pending.len().min(LAY_PER_TICK);
        let mut left = Vec::new();
        for lay in self.pending.drain(..count) {
            if !world::set_rail(pos(lay.at), rail_shape(lay.shape), lay.powered) {
                left.push(lay);
            }
        }
        self.pending.extend(left);
    }

    /// Turns the rails of fork `f` of `lane` to the main line or to the shortcut.
    fn switch(&self, lane: usize, f: usize, short: bool) {
        let circuit = self.laid(lane);
        let fork = &circuit.forks[f];
        let way = usize::from(short);
        world::set_rail(
            pos(fork.junction),
            rail_shape(fork.junction_shapes[way]),
            false,
        );
        world::set_rail(pos(fork.merge), rail_shape(fork.merge_shapes[way]), false);
    }

    /// Shows `gate` at fork `f` on every lane: its signal, and its gap's rails and beds there
    /// only while it is open.
    fn show_gate(&mut self, f: usize, gate: Gate) {
        let was = self.gates[f];
        self.gates[f] = gate;
        for lane in self.lanes() {
            let circuit = self.laid(lane);
            let fork = &circuit.forks[f];
            let signal = self.blocks.signals[gate as usize];
            world::set_block(pos(fork.signal), signal);
            world::set_block(
                pos([fork.signal[0], fork.signal[1] + 1, fork.signal[2]]),
                signal,
            );
            if was.is_open() == gate.is_open() {
                continue;
            }
            for rail in &fork.short[fork.gap.clone()] {
                let bed = [rail.at[0], rail.at[1] - 1, rail.at[2]];
                if gate.is_open() {
                    world::set_block(pos(bed), self.blocks.gap_bed);
                    world::set_rail(pos(rail.at), rail_shape(rail.shape), false);
                } else {
                    world::set_block(pos(rail.at), AIR);
                    world::set_block(pos(bed), AIR);
                }
            }
        }
    }

    /// Takes away the minecart of the rider `index`.
    fn drop_cart(&mut self, index: usize) {
        if let Some(cart) = self.riders[index].mob() {
            mobs::remove(cart);
        }
        self.riders[index].cart = None;
    }

    /// Puts the rider `index` on a new minecart at its checkpoint `checkpoint`, facing the way:
    /// whether it is seated.
    fn board(&mut self, ctx: &mut Ctx, index: usize, checkpoint: usize) -> bool {
        self.drop_cart(index);
        let rider = &self.riders[index];
        let player = rider.player;
        let circuit = self.laid(rider.lane);
        let (feet, yaw) = circuit.seat(checkpoint);
        ctx.host.teleport_facing(player, vec3(feet), yaw, 10.0);
        let Some(cart) = mobs::spawn(self.cart, vec3(feet)) else {
            return false;
        };
        let rider = &mut self.riders[index];
        rider.cart = Some((cart.hi, cart.lo));
        rider.progress = checkpoint;
        rider.still = (feet, ctx.now());
        // the forks it has still to pass are on their main line again
        let lane = rider.lane;
        for f in 0..circuit.forks.len() {
            let ahead = circuit.checkpoints[checkpoint..]
                .iter()
                .any(|cp| cp.mark == Mark::Merge(f));
            if !ahead {
                continue;
            }
            self.riders[index].locked[f] = false;
            if std::mem::take(&mut self.riders[index].short[f]) {
                self.switch(lane, f, false);
            }
        }
        mobs::ride(cart, player)
    }

    /// The riders of the heat.
    fn runners(&self) -> Vec<usize> {
        (0..self.riders.len())
            .filter(|&i| self.riders[i].riding)
            .collect()
    }

    /// Sends the rider `index` to the stand of the circuit, to watch.
    fn send_to_stand(&mut self, ctx: &mut Ctx, index: usize) {
        self.drop_cart(index);
        let (feet, yaw) = common::stand_spot(self.circuit, index);
        let player = self.riders[index].player;
        ctx.host.teleport_facing(player, vec3(feet), yaw, 15.0);
        ctx.host.set_spawn(player, Some(vec3(feet)));
    }

    /// A heat begins: its riders board their minecarts at the start, the others go to the
    /// stand, and the forks go back to their main line, open as at a run's start.
    fn begin_heat(&mut self, ctx: &mut Ctx) {
        let heats = common::heats(self.mode, self.circuit, self.riders.len());
        let heat = heats[self.heat].clone();
        let forks = self.laid(0).forks.len();
        for index in 0..self.riders.len() {
            let rider = &mut self.riders[index];
            rider.riding = heat.contains(&index) && ctx.is_alive(rider.player);
            rider.done = false;
            rider.progress = 0;
            rider.short = vec![false; forks];
            rider.locked = vec![false; forks];
            rider.racing = None;
            self.send_to_stand(ctx, index);
        }
        for lane in self.lanes() {
            let circuit = self.laid(lane);
            world::set_rail(pos(circuit.rails[0].at), RailShape::EastWest, true);
            for f in 0..forks {
                self.switch(lane, f, false);
            }
        }
        for f in 0..forks {
            let gate = self.laid(0).forks[f].cycle.gate(0);
            self.show_gate(f, gate);
        }
        self.step = Step::Boarding {
            deadline: ctx.now() + BOARDING_TICKS,
        };
        // who rides, told to everyone
        let names: Vec<String> = heat
            .iter()
            .map(|&i| ctx.name(self.riders[i].player))
            .collect();
        let circuit = client::lang(common::CIRCUIT_KEYS[self.circuit], &[]);
        for player in ctx.connected() {
            let me = self.index_of(player);
            let key = match (self.mode, me.is_some_and(|i| heat.contains(&i))) {
                (Mode::Duel, true) if self.heat == 0 => "rail.turn.first",
                (Mode::Duel, true) => "rail.turn.second",
                (Mode::Duel, false) => "rail.turn.watch",
                _ => "rail.turn.all",
            };
            let names = names.join(", ");
            ctx.host
                .show_title_lang(player, &circuit, &client::lang(key, &[&names]));
        }
    }

    /// The riders of the heat not seated yet board; true once every one is.
    fn seat_all(&mut self, ctx: &mut Ctx) -> bool {
        let mut all = true;
        for index in self.runners() {
            let player = self.riders[index].player;
            let seated = match self.riders[index].mob() {
                Some(cart) => mobs::ride(cart, player),
                None => false,
            };
            if !seated && !self.board(ctx, index, 0) {
                all = false;
            }
        }
        all
    }

    /// The go: the brakes of the start let go, the runs are recorded, and the ghosts start.
    fn go(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        self.step = Step::Racing { start: now };
        for lane in self.lanes() {
            let start = self.laid(lane).rails[0].at;
            world::set_rail(pos(start), RailShape::EastWest, false);
        }
        let viewers: Vec<PlayerId> = ctx.connected().into_iter().take(MAX_VIEWERS).collect();
        for index in self.runners() {
            let player = self.riders[index].player;
            ctx.host.record_start(player);
            ctx.host.show_title(player, "minigame.go", "");
            self.riders[index].still.1 = now;
            // the ghost it races: the duel's rival, else its own best but in a grand prix
            let ghost = match (self.mode, self.rival) {
                (Mode::Duel, Some((ghost, owner))) if owner != index => {
                    let colour = ctx.colour_of(self.riders[owner].player);
                    if let Some(playback) = ctx.host.play_ghost(&viewers, ghost, 0, colour) {
                        self.playbacks.push(playback);
                    }
                    Some(ghost)
                }
                (Mode::Prix, _) => None,
                _ => self.riders[index].best[self.circuit].map(|(ghost, _)| {
                    let colour = ctx.colour_of(player);
                    if let Some(playback) = ctx.host.play_ghost(&[player], ghost, 0, colour) {
                        self.playbacks.push(playback);
                    }
                    ghost
                }),
            };
            self.riders[index].racing = ghost;
        }
        client::play_sound("ui/enchant", vec3(common::WAITING_SPAWN), 1.0);
    }

    /// The rider `index` reached the finish at `ms` into its run.
    fn finish(&mut self, ctx: &mut Ctx, index: usize, ms: u64) {
        let circuit = self.circuit;
        let player = self.riders[index].player;
        let gap = self.riders[index].racing.and_then(|ghost| {
            let at = ctx.host.position(player)?;
            let ghost_ms = ctx.host.ghost_time_near(ghost, at)?;
            Some(ghost::gap(ms, u64::from(ghost_ms)))
        });
        let rider = &mut self.riders[index];
        rider.done = true;
        rider.times[circuit] = Some(ms);
        let ghost = ctx.host.record_stop(player);
        if let Some(ghost) = ghost {
            self.held.push(ghost);
            if self.mode == Mode::Duel && self.heat == 0 {
                self.rival = Some((ghost, index));
            }
            // a run of the first lane is a ghost for the next game, and the hub's
            let better = self.riders[index].best[circuit].is_none_or(|(_, best)| ms < best);
            if self.riders[index].lane == 0 && self.mode != Mode::Prix && better {
                self.riders[index].best[circuit] = Some((ghost, ms));
                if let Some(account) = ctx.host.account(player) {
                    let _ = ctx.host.save_ghost(ghost, &course(circuit), &account, ms);
                }
            }
        }
        let time = clock_ms(ms);
        let title = client::lang("rail.finish", &[&time]);
        let sub = client::lang(gap.as_deref().unwrap_or(""), &[]);
        ctx.host.show_title_lang(player, &title, &sub);
        ctx.host.play_sound_for(player, "ui/victory", 1.0, 1.0);
        ctx.tell_all(&format!(
            "{} finished {} in {time}",
            ctx.name(player),
            common::CIRCUIT_NAMES[circuit]
        ));
        self.send_to_stand(ctx, index);
    }

    /// The rider `index` fell or is stuck: back to the checkpoint it last passed, on a new
    /// minecart.
    fn restart(&mut self, ctx: &mut Ctx, index: usize, key: &str) {
        let player = self.riders[index].player;
        let checkpoint = self.riders[index].progress;
        self.board(ctx, index, checkpoint);
        ctx.host.action_bar_lang(player, &client::lang(key, &[]));
        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
    }

    /// A tick of the rider `index` of a heat that runs since `start`.
    fn ride(&mut self, ctx: &mut Ctx, index: usize, start: u64) {
        let now = ctx.now();
        let rider = self.riders[index].clone();
        let player = rider.player;
        if rider.done || !ctx.is_alive(player) || ctx.member(player).is_some_and(|m| m.dead) {
            return;
        }
        let elapsed = now.saturating_sub(start);
        let ms = elapsed * 1000 / TICKS_PER_SECOND;
        if elapsed > common::RUN_LIMIT_SECS * TICKS_PER_SECOND {
            self.riders[index].done = true;
            if let Some(ghost) = ctx.host.record_stop(player) {
                self.held.push(ghost);
            }
            ctx.host
                .action_bar_lang(player, &client::lang("rail.dnf", &[]));
            self.send_to_stand(ctx, index);
            return;
        }
        // seated again after a sneak, or on a new minecart when it is gone
        let seated = rider.mob().is_some_and(|cart| mobs::ride(cart, player));
        if !seated {
            self.restart(ctx, index, "rail.back");
            return;
        }
        let Some(feet) = Self::feet(ctx, player) else {
            return;
        };
        let circuit = self.laid(rider.lane);
        if circuit.fallen(feet) {
            self.riders[index].falls += 1;
            self.restart(ctx, index, "rail.fell");
            return;
        }
        // still too long: back to the station
        let (was, since) = rider.still;
        let moved = (0..3)
            .map(|i| (feet[i] - was[i]).powi(2))
            .sum::<f32>()
            .sqrt();
        if moved >= common::STUCK_BLOCKS {
            self.riders[index].still = (feet, now);
        } else if now.saturating_sub(since) > common::STUCK_SECS * TICKS_PER_SECOND {
            self.restart(ctx, index, "rail.stuck");
            return;
        }
        // the next checkpoint
        let next = rider.progress + 1;
        if circuit.passes(next, feet) {
            self.riders[index].progress = next;
            match circuit.checkpoints[next].mark {
                Mark::Finish => {
                    self.finish(ctx, index, ms);
                    return;
                }
                Mark::Merge(f) => {
                    if rider.short[f] {
                        self.riders[index].shortcuts += 1;
                    }
                    let at = Vec3 {
                        x: feet[0],
                        y: feet[1] + 0.9,
                        z: feet[2],
                    };
                    let gap = rider
                        .racing
                        .and_then(|ghost| ghost::gap_at(ctx.host, ghost, at, ms));
                    let line = match gap {
                        Some(gap) => format!("{}  {gap}", clock_ms(ms)),
                        None => clock_ms(ms),
                    };
                    ctx.host.action_bar(player, &line);
                    return;
                }
                Mark::Station(_) | Mark::Start => {}
            }
        }
        // at a fork: the way the rider looks turns its rails, until it is on them
        let progress = self.riders[index].progress;
        let Mark::Station(f) = circuit.checkpoints[progress].mark else {
            if now % 10 == 0 {
                ctx.host.action_bar(player, &clock_ms(ms));
            }
            return;
        };
        if rider.locked[f] {
            return;
        }
        let fork = &circuit.forks[f];
        if common::locked(fork.junction, feet) {
            self.riders[index].locked[f] = true;
            return;
        }
        let Some(look) = ctx.host.look(player) else {
            return;
        };
        let short = common::takes_shortcut(fork.side, [look.x, look.y, look.z]);
        if short != rider.short[f] {
            self.riders[index].short[f] = short;
            self.switch(rider.lane, f, short);
            let pitch = if short { 1.4 } else { 0.9 };
            ctx.host.play_sound_for(player, "ui/click", 0.6, pitch);
        }
        if now % 10 == 0 {
            let side = if fork.side == common::left(fork.way) {
                "left"
            } else {
                "right"
            };
            let state = match self.gates[f] {
                Gate::Open => "open",
                Gate::Closing => "closing",
                Gate::Closed => "closed",
            };
            let key = format!("rail.fork.{side}.{state}");
            ctx.host.action_bar_lang(player, &client::lang(&key, &[]));
        }
    }

    /// The heat is over: its results, then the next heat, the next circuit, or the end.
    fn end_heat(&mut self, ctx: &mut Ctx) {
        for index in self.runners() {
            if !self.riders[index].done {
                self.riders[index].done = true;
                if let Some(ghost) = ctx.host.record_stop(self.riders[index].player) {
                    self.held.push(ghost);
                }
            }
            self.send_to_stand(ctx, index);
        }
        for playback in self.playbacks.drain(..) {
            ctx.host.stop_ghost(playback);
        }
        let heats = common::heats(self.mode, self.circuit, self.riders.len());
        if self.heat + 1 < heats.len() {
            self.step = Step::Pause {
                until: ctx.now() + common::PAUSE_SECS * TICKS_PER_SECOND,
            };
            return;
        }
        // the circuit is over: its scores
        let c = self.circuit;
        self.rode = c + 1;
        let times: Vec<Option<u64>> = self.riders.iter().map(|r| r.times[c]).collect();
        let (title, sub) = match self.mode {
            Mode::Duel => {
                let winner = common::duel_winner([times[0], times[1]]);
                if let Some(w) = winner {
                    self.riders[w].score += 1;
                    self.riders[w].firsts += 1;
                }
                let name = winner.map(|w| ctx.name(self.riders[w].player));
                let won = [self.riders[0].score, self.riders[1].score];
                let score = format!("{} - {}", won[0], won[1]);
                match name {
                    Some(name) => (
                        client::lang("rail.circuit_won", &[&name]),
                        client::lang(&score, &[]),
                    ),
                    None => (
                        client::lang("rail.circuit_draw", &[]),
                        client::lang(&score, &[]),
                    ),
                }
            }
            Mode::Prix => {
                let points = common::prix_points(&times);
                for (rider, points) in self.riders.iter_mut().zip(&points) {
                    rider.score += points;
                }
                let first = (0..times.len())
                    .filter(|&i| times[i].is_some())
                    .min_by_key(|&i| (times[i], i));
                if let Some(first) = first {
                    self.riders[first].firsts += 1;
                }
                let name = first.map(|i| ctx.name(self.riders[i].player));
                match name {
                    Some(name) => (
                        client::lang("rail.circuit_won", &[&name]),
                        client::lang("", &[]),
                    ),
                    None => (
                        client::lang("rail.circuit_draw", &[]),
                        client::lang("", &[]),
                    ),
                }
            }
            Mode::Solo => {
                let time = times[0].map_or("-".to_string(), clock_ms);
                (
                    client::lang(common::CIRCUIT_KEYS[c], &[]),
                    client::lang(&time, &[]),
                )
            }
        };
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &sub);
        }
        let decided = match self.mode {
            Mode::Duel => {
                common::duel_decided([self.riders[0].score, self.riders[1].score], self.rode)
            }
            _ => self.rode >= CIRCUITS,
        };
        self.step = if decided {
            Step::Over
        } else {
            Step::Pause {
                until: ctx.now() + common::PAUSE_SECS * TICKS_PER_SECOND,
            }
        };
    }

    /// The pause is over: the next heat, or the first of the next circuit.
    fn next_heat(&mut self, ctx: &mut Ctx) {
        let heats = common::heats(self.mode, self.circuit, self.riders.len());
        if self.heat + 1 < heats.len() {
            self.heat += 1;
        } else {
            self.forget_ghosts(ctx);
            self.heat = 0;
            self.circuit += 1;
            self.lay_circuit();
        }
        self.begin_heat(ctx);
    }

    /// Lets the server drop the ghosts the game no longer needs: all but the riders' bests.
    fn forget_ghosts(&mut self, ctx: &mut Ctx) {
        self.rival = None;
        for playback in self.playbacks.drain(..) {
            ctx.host.stop_ghost(playback);
        }
        let kept: Vec<GhostId> = self
            .riders
            .iter()
            .flat_map(|r| r.best.iter().flatten().map(|(g, _)| *g))
            .collect();
        for ghost in std::mem::take(&mut self.held) {
            if !kept.contains(&ghost) {
                ctx.host.forget_ghost(ghost);
            }
        }
        self.held = kept;
    }

    /// The riders still in the game.
    fn present(&self, ctx: &Ctx) -> usize {
        self.riders
            .iter()
            .filter(|r| ctx.is_alive(r.player))
            .count()
    }
}

impl Game for Rush {
    fn setup(_: &mut Registry) -> Self {
        // the minecarts do the moving: no fight, hunger, mob, drop or harm from a fall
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
        Rush {
            cart: mob(common::MINECART),
            blocks: Blocks {
                signals: common::SIGNAL_BLOCKS.map(block),
                gap_bed: block(common::GAP_BED_BLOCK),
            },
            mode: Mode::Solo,
            step: Step::Over,
            circuit: 0,
            heat: 0,
            rode: 0,
            riders: Vec::new(),
            pending: Vec::new(),
            gates: Vec::new(),
            held: Vec::new(),
            playbacks: Vec::new(),
            rival: None,
            requests: Vec::new(),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("rail.name", 1, 8, vec3(common::WAITING_SPAWN));
        settings.intro_goal = "rail.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::POWERED_RAIL_ITEM, "rail.intro.boost"),
            rule(common::RAIL_ITEM, "rail.intro.fork"),
            rule(common::SIGNAL_BLOCKS[2], "rail.intro.gap"),
        ];
        settings
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        // the bests of an earlier game are kept, by player
        let mut old = std::mem::take(&mut self.riders);
        self.riders = players
            .iter()
            .enumerate()
            .map(|(i, &player)| {
                let lane = if self.mode == Mode::Prix { i } else { 0 };
                let mut rider = Rider::new(player, lane);
                if let Some(was) = old.iter_mut().find(|r| r.player == player) {
                    rider.best = was.best;
                }
                rider
            })
            .collect();
        self.circuit = 0;
        self.heat = 0;
        self.rode = 0;
        self.step = Step::Over;
        // a rider with no best yet asks the hub for its own, for the runs to come
        self.requests.clear();
        for (index, rider) in self.riders.iter().enumerate() {
            let Some(account) = ctx.host.account(rider.player) else {
                continue;
            };
            for (c, best) in rider.best.iter().enumerate() {
                if best.is_none() {
                    if let Ok(request) = ctx.host.load_ghost(&course(c), Some(&account)) {
                        self.requests.push((request, index, c));
                    }
                }
            }
        }
        ctx.tell_all(match self.mode {
            Mode::Solo => "Three circuits against your best ghost: hold forward, look toward a signal to take its shortcut",
            Mode::Duel => "One rides, then the other against the first one's ghost: the faster wins the circuit, two circuits win",
            Mode::Prix => "A grand prix of three circuits, everyone at once: points by your place at the finish",
        });
        self.lay_circuit();
        self.begin_heat(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        self.lay_pending();
        match self.step {
            Step::Boarding { deadline } => {
                let seated = self.seat_all(ctx);
                if seated || now >= deadline {
                    self.step = Step::Countdown {
                        go: now + common::COUNTDOWN_SECS * TICKS_PER_SECOND,
                    };
                }
            }
            Step::Countdown { go } => {
                self.seat_all(ctx);
                let left = go.saturating_sub(now);
                if left == 0 {
                    self.go(ctx);
                } else if left % TICKS_PER_SECOND == 0 {
                    let beat = (left / TICKS_PER_SECOND).to_string();
                    for index in self.runners() {
                        let player = self.riders[index].player;
                        ctx.host.show_title(player, &beat, "");
                        ctx.host.play_sound_for(player, "ui/click", 1.0, 1.0);
                    }
                }
            }
            Step::Racing { start } => {
                // the shortcuts open and close on their cycles
                let forks = self.laid(0).forks;
                for (f, fork) in forks.iter().enumerate() {
                    let gate = fork.cycle.gate(now.saturating_sub(start));
                    if gate != self.gates[f] {
                        self.show_gate(f, gate);
                    }
                }
                for index in self.runners() {
                    self.ride(ctx, index, start);
                }
                let runners = self.runners();
                let done = runners
                    .iter()
                    .all(|&i| self.riders[i].done || !ctx.is_alive(self.riders[i].player));
                if done {
                    self.end_heat(ctx);
                }
            }
            Step::Pause { until } if now >= until => self.next_heat(ctx),
            _ => {}
        }
    }

    /// A death is not the end: the rider comes back at once (`on_respawn`).
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        ctx.host.respawn(player);
    }

    /// A rider back from a death boards again where it was, in a heat; else it is on the stand
    /// (its spawn).
    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player) else {
            return;
        };
        let rider = &self.riders[index];
        if rider.riding && !rider.done && matches!(self.step, Step::Racing { .. }) {
            self.restart(ctx, index, "rail.back");
        }
    }

    fn on_leave(&mut self, _: &mut Ctx, player: PlayerId) {
        if let Some(index) = self.index_of(player) {
            self.drop_cart(index);
        }
    }

    fn is_over(&self, ctx: &Ctx) -> bool {
        let needed = match self.mode {
            Mode::Duel => 2,
            _ => 1,
        };
        self.step == Step::Over || self.present(ctx) < needed
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let rode = self.rode.max(1);
        let keys: Vec<(u32, i64)> = self
            .riders
            .iter()
            .map(|r| {
                // one who left ranks last
                let here = u32::from(ctx.is_alive(r.player));
                let total: u64 = r.times[..rode].iter().map(|t| common::counted_ms(*t)).sum();
                (here * 1000 + r.score, -(total as i64))
            })
            .collect();
        let places = common::placements(&keys);
        let winners = places.iter().filter(|&&p| p == 1).count();
        self.riders
            .iter()
            .zip(&places)
            .map(|(rider, &placement)| Standing {
                player: rider.player,
                placement,
                won: self.mode != Mode::Solo && placement == 1 && winners == 1,
                score: match self.mode {
                    Mode::Solo => rider.times.iter().flatten().count() as i64,
                    _ => i64::from(rider.score),
                },
                time_ms: rider.total(rode),
            })
            .collect()
    }

    /// The players chose to play again: the minecarts and the ghosts played go, the forks
    /// close back to their main line, and the game forgets the round; the riders' bests stay.
    fn reset(&mut self, ctx: &mut Ctx) {
        for index in 0..self.riders.len() {
            self.drop_cart(index);
        }
        self.forget_ghosts(ctx);
        self.step = Step::Over;
    }

    /// The time of the run, red in its last 10 s, and each rider's circuits won, points or
    /// times.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let elapsed = match self.step {
            Step::Racing { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let entries = self
            .riders
            .iter()
            .take(6)
            .map(|rider| HudEntry {
                label: ctx.name(rider.player),
                value: match self.mode {
                    Mode::Solo => rider.times[self.circuit.min(CIRCUITS - 1)]
                        .map_or("-".to_string(), clock_ms),
                    _ => rider.score.to_string(),
                },
                color: ctx.colour_of(rider.player),
                you: rider.player == viewer,
                out: !ctx.is_alive(rider.player),
            })
            .collect();
        let limit = common::RUN_LIMIT_SECS * TICKS_PER_SECOND;
        Some(RoundHud {
            clock: clock_ms(elapsed * 1000 / TICKS_PER_SECOND),
            urgent: elapsed + 10 * TICKS_PER_SECOND > limit,
            entries,
            objective: common::CIRCUIT_KEYS[self.circuit.min(CIRCUITS - 1)].to_string(),
        })
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let stat = match self.mode {
            Mode::Solo => "rail.results.finished",
            Mode::Duel => "rail.results.circuits",
            Mode::Prix => "rail.results.points",
        };
        ResultLine {
            score: standing.score.to_string(),
            stat: stat.to_string(),
        }
    }

    /// The circuits a rider was first on, and the shortcuts it crossed.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(rider) = self.riders.iter().find(|r| r.player == standing.player) else {
            return Vec::new();
        };
        vec![
            ("circuits_won".to_string(), i64::from(rider.firsts)),
            ("shortcuts".to_string(), i64::from(rider.shortcuts)),
        ]
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let rows: Vec<Row> = self
            .riders
            .iter()
            .map(|rider| Row {
                name: ctx.name(rider.player),
                times: rider.times,
                score: rider.score,
            })
            .collect();
        let elapsed = match self.step {
            Step::Racing { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        let clock = clock_ms(elapsed * 1000 / TICKS_PER_SECOND);
        common::sidebar(
            self.mode,
            self.circuit.min(CIRCUITS - 1),
            &clock,
            &rows,
            viewer,
        )
    }

    /// A best of the hub: kept when the rider has none better.
    fn on_ghost_loaded(
        &mut self,
        ctx: &mut Ctx,
        request: u64,
        loaded: Result<Option<LoadedGhost>, String>,
    ) {
        let Some(at) = self.requests.iter().position(|r| r.0 == request) else {
            return;
        };
        let (_, index, circuit) = self.requests.remove(at);
        let Ok(Some(loaded)) = loaded else {
            return;
        };
        let better = self
            .riders
            .get(index)
            .is_some_and(|r| r.best[circuit].is_none_or(|(_, best)| loaded.time_ms < best));
        if better {
            self.riders[index].best[circuit] = Some((loaded.ghost, loaded.time_ms));
            self.held.push(loaded.ghost);
        } else {
            ctx.host.forget_ghost(loaded.ghost);
        }
    }
}

rustcraft_modapi::gameplay!(MiniGame<Rush>);
