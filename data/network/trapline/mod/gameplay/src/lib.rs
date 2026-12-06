//! Trapline's gameplay, as the pack's `gameplay.wasm`: heats of the kit of the mini-games
//! (`docs/MINIGAMES.md`) where runners cross a trapped corridor while a trapper, on the catwalk
//! above it, fires the traps of its deck at its plates. The trapper aims at a plate and clicks
//! the item of a trap in its hotbar (`reg.on_use_item`): the trap costs embers, which come back
//! with time, and recharges for a while; the plate flashes the trap's colours, then strikes. A
//! runner dashes (a feather) and wards itself (the ember charm, once a section: a trap that
//! strikes it carries it past its plate instead). Caught (burnt, fallen through a pit or thrown
//! off by a gust), it starts again from the last checkpoint it passed; a gate holds it back,
//! frost slows it, and a catch soon after either is a combo, which gives the trapper embers back.
//!
//! Two players duel: one runs while the other traps, the roles swapping each heat, four heats,
//! and the lower total of the runs wins; when the totals end within 1.5 s, a sudden death of a
//! heat each decides. The trapper trailing gets embers more (its grudge), and the second leg's
//! traps come back faster. Three to eight hunt: each traps one heat while the others race; the
//! finishers score by their place, the trapper by its catches and combos. Every run is recorded,
//! and the best one so far runs beside the runners as a ghost.

use common::{Deck, Kind, Mode, Phase, Plate, Row, DECK, PLATES, SHARDS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::hud::clock_ms;
use rustcraft_minigame_kit::{
    ghost, loadouts, rule, Ctx, Game, Host, MiniGame, ModHost, Phase as KitPhase, ResultLine,
    Settings, Standing,
};
use rustcraft_modapi::client::{CameraKey, CameraSubject, HudEntry, RoundHud};
use rustcraft_modapi::network::{Credit, QueueOutcome};
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;

/// The height of a player, its position being the middle of its body, and of its eyes over it.
const PLAYER_HEIGHT: f32 = 1.8;
const EYES: f32 = 0.8;
/// The health the game keeps everyone at: nothing hurts but the traps' catches.
const FULL_HEALTH: u32 = 20;
/// The hotbar of a runner: the dash, then the ward.
const DASH_SLOT: u8 = 0;
const WARD_SLOT: u8 = 1;
/// How long a message to the trapper holds before its aim shows again.
const NOTICE_TICKS: u64 = 30;

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn lang(key: &str, args: &[&str]) -> LangText {
    client::lang(key, args)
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
    /// The runners wait in the pen, the trapper on the catwalk, for the go.
    Countdown {
        go: u64,
    },
    /// The runners run since `start`.
    Running {
        start: u64,
    },
    /// Between two heats.
    Pause {
        until: u64,
    },
    Over,
}

/// A trap fired at a plate: its kind and the tick of the click.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fired {
    kind: Kind,
    at: u64,
}

/// A player of the game, and its heat.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Racer {
    player: PlayerId,
    /// What each of its runs counted for (a duel), its run of the sudden death, its points (a
    /// hunt), its catches and combos as the trapper and its runs finished without being caught,
    /// over the game.
    runs: Vec<u64>,
    sudden: Option<u64>,
    points: u32,
    catches: u32,
    combos: u32,
    clean_runs: u32,
    /// Its best run that finished.
    best_ms: Option<u64>,
    /// Whether it runs this heat, and is done (finished, or out of time).
    running: bool,
    done: bool,
    time: Option<u64>,
    /// The farthest x of its run, the last checkpoint it passed, how often it was caught, the
    /// crystals it took.
    progress: f32,
    checkpoint: usize,
    caught: u32,
    shards: u32,
    /// The pit or gust that struck where it stood last: the plate, the trap and the tick.
    thrown: Option<(usize, Kind, u64)>,
    /// The last tick frost slowed it or a gate held it back, for a combo.
    hit: Option<u64>,
    /// Its ward: whether it holds one, and until when one raised lasts.
    ward_ready: bool,
    ward_until: u64,
}

impl Racer {
    fn new(player: PlayerId) -> Self {
        Racer {
            player,
            runs: Vec::new(),
            sudden: None,
            points: 0,
            catches: 0,
            combos: 0,
            clean_runs: 0,
            best_ms: None,
            running: false,
            done: false,
            time: None,
            progress: 0.0,
            checkpoint: 0,
            caught: 0,
            shards: 0,
            thrown: None,
            hit: None,
            ward_ready: false,
            ward_until: 0,
        }
    }

    fn total(&self) -> u64 {
        self.runs.iter().sum()
    }
}

/// The best run of the game, as a ghost: who ran it and how long it counted for.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Best {
    ghost: u64,
    owner: PlayerId,
    ms: u64,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Items {
    deck: [ItemId; DECK.len()],
    dash: ItemId,
    ward: ItemId,
}

#[derive(Serialize, Deserialize)]
struct Trapline {
    items: Items,
    mode: Mode,
    step: Step,
    /// The heat, from 0, and the heats before any sudden death.
    heat: usize,
    heats: usize,
    /// The index of the trapper of the heat.
    trapper: usize,
    racers: Vec<Racer>,
    /// What each plate holds, and where its cycle stands as shown.
    plates: Vec<Option<Fired>>,
    shown: Vec<Phase>,
    /// The trapper's embers, the most it holds, the tick the next comes back, and how long one
    /// takes; when each trap of the deck is ready again.
    embers: u32,
    embers_max: u32,
    next_ember: u64,
    regen: u64,
    ready_at: [u64; DECK.len()],
    /// Which crystals were taken this heat.
    taken: Vec<bool>,
    /// The runners in the order they finished this heat, and the trapper's catches and combos.
    finish_order: Vec<usize>,
    heat_catches: u32,
    heat_combos: u32,
    /// The best run of the game, and the ghosts of it playing.
    best: Option<Best>,
    playbacks: Vec<u64>,
    /// The tick of the last tick, for the clicks between two ticks; the plate the trapper aims
    /// at as last shown, and until when a message to it holds.
    now: u64,
    aimed: Option<Option<usize>>,
    notice_until: u64,
}

impl Trapline {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.racers.iter().position(|r| r.player == player)
    }

    fn feet(host: &dyn Host, player: PlayerId) -> Option<[f32; 3]> {
        let at = host.position(player)?;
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

    /// The runners of the heat still running.
    fn runners(&self) -> Vec<usize> {
        (0..self.racers.len())
            .filter(|&i| self.racers[i].running && !self.racers[i].done)
            .collect()
    }

    fn running_ids(&self) -> Vec<PlayerId> {
        self.runners()
            .into_iter()
            .map(|i| self.racers[i].player)
            .collect()
    }

    /// Puts every plate back at rest, the crystals on their ledges and the pen's gate.
    fn rest_plates(&mut self) {
        for plate in &PLATES {
            world::fill(bounds(plate.cells()), block(common::PLATE_BLOCK));
            world::fill(bounds(plate.fire_cells()), AIR);
            world::fill(bounds(plate.wall_cells()), AIR);
        }
        self.plates = vec![None; PLATES.len()];
        self.shown = vec![Phase::Rest; PLATES.len()];
        for &shard in &SHARDS {
            world::set_block(pos(shard), block(common::SHARD_BLOCK));
        }
        self.taken = vec![false; SHARDS.len()];
        world::fill(bounds(common::start_gate()), block(common::GLASS_BLOCK));
    }

    /// The deck of the trapper: what it shows of the embers and of each trap.
    fn deck(&self) -> Deck {
        let mut recharging = [0; DECK.len()];
        for (i, &ready) in self.ready_at.iter().enumerate() {
            recharging[i] = ready.saturating_sub(self.now);
        }
        Deck {
            embers: self.embers,
            max: self.embers_max,
            recharging,
        }
    }

    /// A heat begins: the runners in the pen with their dash and ward, the trapper on the
    /// catwalk with its deck, the plates at rest, the embers by the leg and the grudge.
    fn begin_heat(&mut self, ctx: &mut Ctx) {
        self.rest_plates();
        self.finish_order.clear();
        self.heat_catches = 0;
        self.heat_combos = 0;
        self.ready_at = [0; DECK.len()];
        let trapper = self.trapper;
        let players = self.racers.len();
        let runners = (0..players)
            .filter(|&i| i != trapper && ctx.is_alive(self.racers[i].player))
            .count();
        let leg = common::leg(self.heat, self.heats);
        // the grudge of a duel: the trapper slower than its runner on average
        let grudge = match self.mode {
            Mode::Duel => {
                let runner = (trapper + 1) % 2;
                common::grudge(
                    common::average(&self.racers[trapper].runs),
                    common::average(&self.racers[runner].runs),
                )
            }
            Mode::Hunt => 0,
        };
        self.embers = common::EMBERS_START + grudge;
        self.embers_max = common::EMBERS_MAX[leg] + grudge;
        self.regen = common::regen_ticks(leg, runners);
        let trapper_name = self.trapper_id().map(|p| ctx.name(p)).unwrap_or_default();
        let heat = (self.heat + 1).to_string();
        let heats = self.heats.to_string();
        let title = if leg == 2 {
            lang("trapline.sudden_death", &[])
        } else {
            lang("trapline.heat", &[&heat, &heats])
        };
        let swiftness =
            ((common::COUNTDOWN_SECS + common::RUN_LIMIT_SECS + 2) * TICKS_PER_SECOND) as u32;
        for index in 0..players {
            let racer = &mut self.racers[index];
            racer.running = index != trapper && ctx.is_alive(racer.player);
            racer.done = false;
            racer.time = None;
            racer.progress = 0.0;
            racer.checkpoint = 0;
            racer.caught = 0;
            racer.shards = 0;
            racer.thrown = None;
            racer.hit = None;
            racer.ward_ready = true;
            racer.ward_until = 0;
            let player = racer.player;
            ctx.host.clear_inventory(player);
            ctx.host.clear_effects(player);
            ctx.host.set_health(player, FULL_HEALTH);
            let sub = if index == trapper {
                ctx.host.teleport_facing(
                    player,
                    vec3(common::TRAPPER_SPAWN),
                    common::TRAPPER_LOOK[0],
                    common::TRAPPER_LOOK[1],
                );
                ctx.host
                    .set_spawn(player, Some(vec3(common::TRAPPER_SPAWN)));
                for (slot, &item) in self.items.deck.iter().enumerate() {
                    ctx.host.set_slot(player, slot as u8, item, 1);
                    ctx.host.set_cooldown(player, item, 0);
                }
                ctx.host.select_slot(player, 0);
                ctx.host.add_effect(player, Effect::Swiftness, 2, swiftness);
                lang("trapline.you_trap", &[])
            } else {
                ctx.host.teleport_facing(
                    player,
                    vec3(common::WAITING_SPAWN),
                    common::EAST_YAW,
                    10.0,
                );
                ctx.host
                    .set_spawn(player, Some(vec3(common::WAITING_SPAWN)));
                ctx.host.set_slot(player, DASH_SLOT, self.items.dash, 1);
                ctx.host.set_slot(player, WARD_SLOT, self.items.ward, 1);
                ctx.host.set_cooldown(player, self.items.dash, 0);
                ctx.host.select_slot(player, DASH_SLOT);
                lang("trapline.you_run", &[&trapper_name])
            };
            ctx.host.show_title_lang(player, &title, &sub);
        }
        // what changes as the game goes on, told to everyone
        let first_of_leg = self.heat == self.heats.div_ceil(2) && leg == 1;
        for player in ctx.connected() {
            if first_of_leg {
                ctx.host
                    .action_bar_lang(player, &lang("trapline.leg_two", &[]));
            } else if grudge > 0 {
                let more = grudge.to_string();
                ctx.host
                    .action_bar_lang(player, &lang("trapline.grudge", &[&trapper_name, &more]));
            }
        }
        self.aimed = None;
        self.notice_until = 0;
        self.step = Step::Countdown {
            go: ctx.now() + common::COUNTDOWN_SECS * TICKS_PER_SECOND,
        };
    }

    /// The go: the pen opens, the runs are recorded, the best run so far runs beside them.
    fn go(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        world::fill(bounds(common::start_gate()), AIR);
        self.step = Step::Running { start: now };
        self.next_ember = now + self.regen;
        for player in ctx.connected() {
            ctx.host.show_title(player, "minigame.go", "");
        }
        client::play_sound("ui/enchant", vec3(common::WAITING_SPAWN), 1.0);
        let runners = self.running_ids();
        for &runner in &runners {
            ctx.host.record_start(runner);
        }
        if let Some(best) = self.best {
            let colour = ctx.colour_of(best.owner);
            if let Some(playback) = ctx.host.play_ghost(&runners, best.ghost, 0, colour) {
                self.playbacks.push(playback);
            }
        }
    }

    /// The trapper's embers come back, one at a time, up to its most.
    fn regen(&mut self, now: u64) {
        if self.embers >= self.embers_max {
            self.next_ember = now + self.regen;
        } else if now >= self.next_ember {
            self.embers += 1;
            self.next_ember = now + self.regen;
        }
    }

    /// Tells the trapper `text` with a sound, holding its aim's line off for a while.
    fn notify(&mut self, host: &mut dyn Host, text: &LangText, sound: &str) {
        if let Some(trapper) = self.trapper_id() {
            host.action_bar_lang(trapper, text);
            if !sound.is_empty() {
                host.play_sound_for(trapper, sound, 1.0, 1.0);
            }
        }
        self.notice_until = self.now + NOTICE_TICKS;
    }

    /// The plate the trapper aims at, if any.
    fn aim(&self, host: &dyn Host) -> Option<usize> {
        let trapper = self.trapper_id()?;
        let at = host.position(trapper)?;
        let look = host.look(trapper)?;
        common::aim([at.x, at.y + EYES, at.z], [look.x, look.y, look.z])
    }

    /// Shows the trapper whether it aims at a plate, when that changed.
    fn show_aim(&mut self, host: &mut dyn Host) {
        if self.now < self.notice_until {
            return;
        }
        let aimed = self.aim(host);
        if self.aimed == Some(aimed) {
            return;
        }
        self.aimed = Some(aimed);
        let Some(trapper) = self.trapper_id() else {
            return;
        };
        let text = match aimed {
            Some(p) if self.plates[p].is_some() => lang("trapline.aim.busy", &[]),
            Some(_) => lang("trapline.aim.on", &[&self.embers.to_string()]),
            None => lang("trapline.aim.off", &[]),
        };
        host.action_bar_lang(trapper, &text);
    }

    /// The trapper clicked the item of `kind`: it fires at the plate aimed at, if it can.
    fn fire(&mut self, host: &mut dyn Host, kind: Kind) {
        let now = self.now;
        let Some(trapper) = self.trapper_id() else {
            return;
        };
        let Some(p) = self.aim(host) else {
            self.notify(host, &lang("trapline.aim.off", &[]), "ui/refused");
            return;
        };
        if self.plates[p].is_some() {
            self.notify(host, &lang("trapline.aim.busy", &[]), "ui/refused");
            return;
        }
        if self.ready_at[kind.index()] > now {
            return;
        }
        if self.embers < kind.cost() {
            let cost = kind.cost().to_string();
            self.notify(host, &lang("trapline.aim.poor", &[&cost]), "ui/refused");
            return;
        }
        if self.embers >= self.embers_max {
            self.next_ember = now + self.regen;
        }
        self.embers -= kind.cost();
        self.ready_at[kind.index()] = now + kind.cooldown_ticks();
        host.set_cooldown(
            trapper,
            self.items.deck[kind.index()],
            kind.cooldown_ticks() as u32,
        );
        self.plates[p] = Some(Fired { kind, at: now });
        let centre = vec3(PLATES[p].centre());
        client::play_sound("signal/click", centre, 1.0);
        client::play_sound(kind.sounds()[0], centre, 1.0);
        let left = self.embers.to_string();
        self.notify(host, &lang("trapline.fired", &[&left]), "");
    }

    /// A runner clicked its feather: it dashes along its look, then recharges.
    fn dash(&mut self, host: &mut dyn Host, index: usize) {
        let player = self.racers[index].player;
        let Some(look) = host.look(player) else {
            return;
        };
        host.launch(player, vec3(common::dash([look.x, look.y, look.z])));
        host.set_cooldown(player, self.items.dash, common::DASH_COOLDOWN_TICKS);
        if let Some(at) = host.position(player) {
            client::play_sound("bow/loose", at, 1.0);
        }
    }

    /// A runner clicked its ember charm: its ward is up for a moment, and the trapper knows.
    fn ward(&mut self, host: &mut dyn Host, index: usize) {
        let racer = &mut self.racers[index];
        if !racer.ward_ready {
            return;
        }
        racer.ward_ready = false;
        racer.ward_until = self.now + common::WARD_TICKS;
        let player = racer.player;
        host.set_slot(player, WARD_SLOT, self.items.ward, 0);
        host.add_effect(player, Effect::FireResistance, 1, common::WARD_TICKS as u32);
        host.action_bar_lang(player, &lang("trapline.ward", &[]));
        if let Some(at) = host.position(player) {
            client::play_sound("armour/diamond_on", at, 1.0);
        }
        let name = host.name(player).unwrap_or_default();
        self.notify(
            host,
            &lang("trapline.ward_up", &[&name]),
            "armour/diamond_on",
        );
    }

    /// A right click with `used` by `player` during the round.
    fn use_item(&mut self, host: &mut dyn Host, player: PlayerId, used: ItemId) {
        if !matches!(self.step, Step::Running { .. }) {
            return;
        }
        let Some(index) = self.index_of(player) else {
            return;
        };
        if index == self.trapper {
            if let Some(i) = self.items.deck.iter().position(|&d| d == used) {
                self.fire(host, DECK[i]);
            }
            return;
        }
        let racer = &self.racers[index];
        if !racer.running || racer.done {
            return;
        }
        if used == self.items.dash {
            self.dash(host, index);
        } else if used == self.items.ward {
            self.ward(host, index);
        }
    }

    /// The plates move on in their cycles: what each does as it gets to a new phase, then what
    /// strikes now strikes the runners on it.
    fn cycle_plates(&mut self, ctx: &mut Ctx, now: u64) {
        for p in 0..PLATES.len() {
            let Some(fired) = self.plates[p] else {
                continue;
            };
            let phase = common::phase(fired.kind, fired.at, now);
            if phase == self.shown[p] {
                continue;
            }
            let plate = PLATES[p];
            match phase {
                Phase::Telegraph { lit } => {
                    for cell in plate.cells() {
                        let name = common::telegraph_block(fired.kind, cell, lit);
                        world::set_block(pos(cell), block(name));
                    }
                }
                Phase::Active => self.strike(ctx, p, fired.kind, now),
                Phase::Rest => {
                    world::fill(bounds(plate.cells()), block(common::PLATE_BLOCK));
                    match fired.kind {
                        Kind::Flames => {
                            world::fill(bounds(plate.fire_cells()), AIR);
                        }
                        Kind::Gate => {
                            world::fill(bounds(plate.wall_cells()), AIR);
                        }
                        _ => {}
                    }
                    self.plates[p] = None;
                }
            }
            self.shown[p] = phase;
        }
        // what burns or freezes goes on doing it while it strikes
        for p in 0..PLATES.len() {
            let Some(fired) = self.plates[p] else {
                continue;
            };
            if self.shown[p] != Phase::Active {
                continue;
            }
            let plate = PLATES[p];
            for index in self.runners() {
                let player = self.racers[index].player;
                let Some(feet) = Self::feet(ctx.host, player) else {
                    continue;
                };
                match fired.kind {
                    Kind::Flames if plate.stands(feet) => {
                        if !self.carried(ctx.host, index, &plate, now) {
                            self.caught(ctx, index, Kind::Flames, now);
                        }
                    }
                    Kind::Frost if plate.stands(feet) => {
                        if !self.carried(ctx.host, index, &plate, now) {
                            ctx.host.add_effect(
                                player,
                                Effect::Slowness,
                                common::FROST_SLOW_LEVEL,
                                common::FROST_SLOW_TICKS,
                            );
                            self.racers[index].hit = Some(now);
                        }
                    }
                    Kind::Pit if plate.holds(feet) => {
                        self.racers[index].thrown = Some((p, Kind::Pit, now));
                    }
                    _ => {}
                }
            }
        }
    }

    /// A ward up carries the runner `index` past `plate`: whether it did.
    fn carried(&mut self, host: &mut dyn Host, index: usize, plate: &Plate, now: u64) -> bool {
        let racer = &mut self.racers[index];
        if racer.ward_until <= now {
            return false;
        }
        let player = racer.player;
        host.teleport_facing(player, vec3(plate.exit()), common::EAST_YAW, 0.0);
        host.action_bar_lang(player, &lang("trapline.carried", &[]));
        client::play_sound("armour/diamond_on", vec3(plate.exit()), 1.0);
        true
    }

    /// The trap fired at the plate `p` strikes: its floor changes, and the runners on it are
    /// opened under, thrown, pushed back or carried past by their ward.
    fn strike(&mut self, ctx: &mut Ctx, p: usize, kind: Kind, now: u64) {
        let plate = PLATES[p];
        let centre = vec3(plate.centre());
        client::play_sound(kind.sounds()[1], centre, 1.0);
        for index in self.runners() {
            let player = self.racers[index].player;
            let Some(feet) = Self::feet(ctx.host, player) else {
                continue;
            };
            if !plate.holds(feet) {
                continue;
            }
            if matches!(kind, Kind::Pit | Kind::Gust | Kind::Gate)
                && self.carried(ctx.host, index, &plate, now)
            {
                continue;
            }
            match kind {
                Kind::Pit => self.racers[index].thrown = Some((p, kind, now)),
                Kind::Gust => {
                    self.racers[index].thrown = Some((p, kind, now));
                    ctx.host.launch(player, vec3(plate.gust()));
                }
                Kind::Gate => {
                    if let Some(back) = plate.pushed_back(feet) {
                        ctx.host
                            .teleport_facing(player, vec3(back), common::EAST_YAW, 0.0);
                        self.racers[index].hit = Some(now);
                        let key = format!("{}.caught", kind.key());
                        ctx.host.action_bar_lang(player, &lang(&key, &[]));
                    }
                }
                Kind::Flames | Kind::Frost => {}
            }
        }
        let floor = bounds(plate.cells());
        match kind.struck_floor() {
            Some(name) => {
                world::fill(floor, block(name));
            }
            None => {
                world::fill(floor, AIR);
            }
        }
        match kind {
            Kind::Flames => {
                world::fill(bounds(plate.fire_cells()), block(common::FIRE_BLOCK));
            }
            Kind::Gate => {
                world::fill(bounds(plate.wall_cells()), block(common::WALL_BLOCK));
            }
            _ => {}
        }
    }

    /// A trap of `kind` caught the runner `index`: back to its checkpoint, a catch for the
    /// trapper, a combo when frost or a gate had it a moment before.
    fn caught(&mut self, ctx: &mut Ctx, index: usize, kind: Kind, now: u64) {
        let combo = common::combo(self.racers[index].hit, now);
        let racer = &mut self.racers[index];
        racer.caught += 1;
        racer.thrown = None;
        racer.hit = None;
        let player = racer.player;
        let feet = common::checkpoint_feet(racer.checkpoint);
        ctx.host
            .teleport_facing(player, vec3(feet), common::EAST_YAW, 0.0);
        ctx.host.set_health(player, FULL_HEALTH);
        if kind == Kind::Flames {
            // the flames' burning would go on hurting it
            ctx.host.add_effect(
                player,
                Effect::FireResistance,
                1,
                4 * TICKS_PER_SECOND as u32,
            );
        }
        let key = format!("{}.caught", kind.key());
        ctx.host.action_bar_lang(player, &lang(&key, &[]));
        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
        self.heat_catches += 1;
        let name = ctx.name(player);
        let Some(trapper) = self.racers.get_mut(self.trapper) else {
            return;
        };
        trapper.catches += 1;
        let trapper_id = trapper.player;
        if combo {
            trapper.combos += 1;
            self.heat_combos += 1;
            self.embers = (self.embers + common::COMBO_EMBERS).min(self.embers_max);
            ctx.host.show_title_lang(
                trapper_id,
                &lang("trapline.combo", &[]),
                &lang("trapline.got", &[&name]),
            );
            self.notify(ctx.host, &lang("trapline.combo_embers", &[]), "ui/victory");
        } else {
            self.notify(ctx.host, &lang("trapline.got", &[&name]), "ui/achievement");
        }
    }

    /// A tick of the runner `index` of a heat that runs since `start`.
    fn run(&mut self, ctx: &mut Ctx, index: usize, start: u64, now: u64) {
        let player = self.racers[index].player;
        if !ctx.is_alive(player) {
            return;
        }
        let elapsed = now.saturating_sub(start);
        if elapsed > common::RUN_LIMIT_SECS * TICKS_PER_SECOND {
            self.racers[index].done = true;
            if let Some(unfinished) = ctx.host.record_stop(player) {
                ctx.host.forget_ghost(unfinished);
            }
            ctx.host
                .action_bar_lang(player, &lang("trapline.out_of_time", &[]));
            return;
        }
        let Some(feet) = Self::feet(ctx.host, player) else {
            return;
        };
        if common::fallen(feet) {
            // a pit or a gust that struck where it was: the trap's catch
            match self.racers[index].thrown {
                Some((_, kind, struck)) if common::credits(kind, struck, now) => {
                    self.caught(ctx, index, kind, now)
                }
                _ => {
                    let racer = &mut self.racers[index];
                    racer.thrown = None;
                    let back = common::checkpoint_feet(racer.checkpoint);
                    ctx.host
                        .teleport_facing(player, vec3(back), common::EAST_YAW, 0.0);
                    ctx.host
                        .action_bar_lang(player, &lang("trapline.fell", &[]));
                }
            }
            return;
        }
        // the open pits still catch whoever walks into them
        for (p, plate) in PLATES.iter().enumerate() {
            if let Some(Fired {
                kind: Kind::Pit, ..
            }) = self.plates[p]
            {
                if self.shown[p] == Phase::Active && plate.holds(feet) {
                    self.racers[index].thrown = Some((p, Kind::Pit, now));
                }
            }
        }
        if feet[1] >= common::FLOOR_TOP - 0.5 {
            self.racers[index].progress = self.racers[index].progress.max(feet[0]);
            let reached = common::checkpoint_at(feet);
            if reached > self.racers[index].checkpoint {
                self.checkpoint(ctx, index, reached, elapsed);
            }
        }
        // the crystals off the way
        for (s, &shard) in SHARDS.iter().enumerate() {
            if !self.taken[s] && common::takes_shard(shard, feet) {
                self.taken[s] = true;
                self.racers[index].shards += 1;
                world::set_block(pos(shard), AIR);
                let off = (common::SHARD_MS / 1000).to_string();
                ctx.host
                    .action_bar_lang(player, &lang("trapline.shard", &[&off]));
                client::play_sound("player/orb", vec3(feet), 1.0);
            }
        }
        if common::finished(feet) {
            self.finish(ctx, index, elapsed);
        }
    }

    /// The runner `index` passed the checkpoint `reached`, `elapsed` ticks into its run: its
    /// ward back, the section's name, and its gap to the best run.
    fn checkpoint(&mut self, ctx: &mut Ctx, index: usize, reached: usize, elapsed: u64) {
        let racer = &mut self.racers[index];
        racer.checkpoint = reached;
        let player = racer.player;
        if !racer.ward_ready {
            racer.ward_ready = true;
            ctx.host.set_slot(player, WARD_SLOT, self.items.ward, 1);
        }
        let section = common::SECTIONS[reached.min(common::SECTIONS.len() - 1)].key;
        ctx.host
            .show_title_lang(player, &lang("", &[]), &lang(section, &[]));
        ctx.host.play_sound_for(player, "ui/item_pick", 1.0, 1.2);
        let ms = elapsed * 1000 / TICKS_PER_SECOND;
        let gap = self.best.and_then(|best| {
            let at = ctx.host.position(player)?;
            ghost::gap_at(ctx.host, best.ghost, at, ms)
        });
        let text = match gap {
            Some(gap) => lang("trapline.split", &[&gap]),
            None => lang("trapline.checkpoint", &[]),
        };
        ctx.host.action_bar_lang(player, &text);
    }

    /// The runner `index` crossed the finish `elapsed` ticks into its run.
    fn finish(&mut self, ctx: &mut Ctx, index: usize, elapsed: u64) {
        let raw = elapsed * 1000 / TICKS_PER_SECOND;
        let racer = &mut self.racers[index];
        let player = racer.player;
        let ms = common::run_ms(Some(raw), common::FINISH_X as f32, racer.shards);
        racer.done = true;
        racer.time = Some(raw);
        racer.best_ms = Some(racer.best_ms.map_or(ms, |best| best.min(ms)));
        let clean = racer.caught == 0;
        if clean {
            racer.clean_runs += 1;
        }
        self.finish_order.push(index);
        // the run as a ghost: the best of the game is kept
        if let Some(ghost) = ctx.host.record_stop(player) {
            if self.best.is_none_or(|best| ms < best.ms) {
                if let Some(old) = self.best.take() {
                    ctx.host.forget_ghost(old.ghost);
                }
                self.best = Some(Best {
                    ghost,
                    owner: player,
                    ms,
                });
            } else {
                ctx.host.forget_ghost(ghost);
            }
        }
        let time = clock_ms(ms);
        let sub = if clean { "trapline.clean" } else { "" };
        ctx.host
            .show_title_lang(player, &lang("trapline.finish", &[&time]), &lang(sub, &[]));
        ctx.host.play_sound_for(player, "ui/victory", 1.0, 1.0);
        let name = ctx.name(player);
        let place = self.finish_order.len().to_string();
        ctx.tell_all(&format!("{name} crossed the corridor in {time} ({place})"));
        let finish = [common::FINISH_X as f32 + 3.0, common::FLOOR_TOP, 0.5];
        ctx.host.set_spawn(player, Some(vec3(finish)));
    }

    /// The heat is over: its scores, then the next heat, a sudden death, or the end.
    fn end_heat(&mut self, ctx: &mut Ctx) {
        for playback in std::mem::take(&mut self.playbacks) {
            ctx.host.stop_ghost(playback);
        }
        let sudden = common::leg(self.heat, self.heats) == 2;
        let finishers = self.finish_order.len();
        match self.mode {
            Mode::Duel => {
                for racer in self.racers.iter_mut().filter(|r| r.running) {
                    let ms = common::run_ms(racer.time, racer.progress, racer.shards);
                    if sudden {
                        racer.sudden = Some(ms);
                    } else {
                        racer.runs.push(ms);
                    }
                }
            }
            Mode::Hunt => {
                for (place, &index) in self.finish_order.iter().enumerate() {
                    let clean = self.racers[index].caught == 0;
                    self.racers[index].points += common::finish_points(place, clean);
                }
                if let Some(trapper) = self.racers.get_mut(self.trapper) {
                    trapper.points +=
                        common::trapper_points(self.heat_catches, self.heat_combos, finishers);
                }
            }
        }
        // the heat told to everyone: the run of a duel, the first of a hunt
        let catches = self.heat_catches.to_string();
        let title = match self.mode {
            Mode::Duel => self
                .racers
                .iter()
                .find(|r| r.running)
                .map(|r| {
                    let ms = common::run_ms(r.time, r.progress, r.shards);
                    lang("trapline.heat_time", &[&ctx.name(r.player), &clock_ms(ms)])
                })
                .unwrap_or_else(|| lang("trapline.round_swept", &[])),
            Mode::Hunt => match self.finish_order.first() {
                Some(&first) => {
                    let name = ctx.name(self.racers[first].player);
                    lang("trapline.round_first", &[&name])
                }
                None => lang("trapline.round_swept", &[]),
            },
        };
        let sub = lang("trapline.round_catches", &[&catches]);
        for player in ctx.connected() {
            ctx.host.show_title_lang(player, &title, &sub);
        }
        for racer in self.racers.iter().filter(|r| r.running && !r.done) {
            if let Some(unfinished) = ctx.host.record_stop(racer.player) {
                ctx.host.forget_ghost(unfinished);
            }
        }
        self.heat += 1;
        let over = match self.mode {
            Mode::Duel if self.heat == self.heats => {
                let totals = [self.racers[0].total(), self.racers[1].total()];
                if common::sudden_death(totals) {
                    for player in ctx.connected() {
                        ctx.host
                            .action_bar_lang(player, &lang("trapline.sudden_death.why", &[]));
                    }
                    false
                } else {
                    true
                }
            }
            Mode::Duel => self.heat >= self.heats + 2,
            Mode::Hunt => self.heat >= self.heats,
        };
        if over {
            self.step = Step::Over;
            return;
        }
        let players = self.racers.len();
        // the next trapper, in turn among those still there
        let mut trapper = common::trapper_of(self.mode, self.heat, players);
        for _ in 0..players {
            if ctx.is_alive(self.racers[trapper].player) {
                break;
            }
            trapper = (trapper + 1) % players;
        }
        self.trapper = trapper;
        self.step = Step::Pause {
            until: ctx.now() + common::PAUSE_SECS * TICKS_PER_SECOND,
        };
    }

    /// The winners' keys of the ranking: who is still there, then the decisive time or points.
    fn keys(&self, ctx: &Ctx) -> Vec<(u32, i64)> {
        let sudden = self.racers.iter().all(|r| r.sudden.is_some());
        self.racers
            .iter()
            .map(|r| {
                // one who left ranks last
                let here = u32::from(ctx.is_alive(r.player));
                match self.mode {
                    Mode::Duel if sudden => (here, -(r.sudden.unwrap_or(u64::MAX / 2) as i64)),
                    Mode::Duel => (here, -(r.total() as i64)),
                    Mode::Hunt => (
                        here * 1000 + r.points,
                        -(r.best_ms.unwrap_or(u64::MAX / 2) as i64),
                    ),
                }
            })
            .collect()
    }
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
            // the moves: the body's (slide, mantle, wall-kick) dodge the traps; wings, a hook
            // or a blink would fly over the corridor
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
        ] {
            rules::set(rule, value);
        }
        Trapline {
            items: items(),
            mode: Mode::Duel,
            step: Step::Over,
            heat: 0,
            heats: common::DUEL_HEATS,
            trapper: 0,
            racers: Vec::new(),
            plates: vec![None; PLATES.len()],
            shown: vec![Phase::Rest; PLATES.len()],
            embers: 0,
            embers_max: common::EMBERS_MAX[0],
            next_ember: 0,
            regen: common::REGEN_TICKS[0],
            ready_at: [0; DECK.len()],
            taken: vec![false; SHARDS.len()],
            finish_order: Vec::new(),
            heat_catches: 0,
            heat_combos: 0,
            best: None,
            playbacks: Vec::new(),
            now: 0,
            aimed: None,
            notice_until: 0,
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("trapline.name", 2, 8, vec3(common::WAITING_SPAWN));
        // The four of the body, lent and locked: the runners' corridor takes every move
        settings.loadout = Some(loadouts::BODY.map(item).to_vec());
        settings.intro_goal = "trapline.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(Kind::Flames.item(), "trapline.intro.button"),
            rule(Kind::Pit.telegraph()[1], "trapline.intro.lights"),
            rule(common::DASH_ITEM, "trapline.intro.runner"),
        ];
        settings
    }

    /// Along the corridor from above its far side, section by section, the catwalk beyond.
    fn intro_shot(&self, _: &Ctx) -> Option<CameraSubject> {
        let keys = (0..5)
            .map(|step| {
                let x = (step * common::LENGTH / 4) as f32;
                CameraKey {
                    at: vec3([x - 6.0, common::FLOOR_TOP + 9.0, -13.0]),
                    look_at: vec3([x + 12.0, common::FLOOR_TOP, 1.5]),
                }
            })
            .collect();
        Some(CameraSubject::Path(keys))
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len());
        self.heats = self.mode.heats(players.len());
        self.racers = players.into_iter().map(Racer::new).collect();
        self.heat = 0;
        self.trapper = common::trapper_of(self.mode, 0, self.racers.len());
        if let Some(old) = self.best.take() {
            ctx.host.forget_ghost(old.ghost);
        }
        ctx.tell_all(match self.mode {
            Mode::Duel => "One runs, the other fires the traps from the catwalk, then the roles swap: the lower total time wins",
            Mode::Hunt => "One fires the traps, the others race: each of you traps one heat",
        });
        self.now = ctx.now();
        self.begin_heat(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let now = ctx.now();
        self.now = now;
        // nothing hurts but the catches
        if now % TICKS_PER_SECOND == 0 {
            for racer in &self.racers {
                ctx.host.set_health(racer.player, FULL_HEALTH);
            }
        }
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
                self.regen(now);
                self.cycle_plates(ctx, now);
                for index in self.runners() {
                    self.run(ctx, index, start, now);
                }
                self.show_aim(ctx.host);
                let done = self
                    .racers
                    .iter()
                    .filter(|r| r.running)
                    .all(|r| r.done || !ctx.is_alive(r.player));
                if done {
                    self.end_heat(ctx);
                }
            }
            Step::Pause { until } if now >= until => self.begin_heat(ctx),
            _ => {}
        }
    }

    /// A death is not the end: the player comes back at once (`on_respawn`).
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        ctx.host.respawn(player);
    }

    /// A runner back from a death starts again from its checkpoint; the trapper is on the
    /// catwalk (its spawn).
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
    /// trapper, on its catwalk, plays.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player)
            && self
                .index_of(player)
                .is_none_or(|i| !(self.racers[i].running && self.racers[i].done))
    }

    fn results(&self, ctx: &Ctx) -> Vec<Standing> {
        let places = common::placements(&self.keys(ctx));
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

    /// The players chose to play again: the plates rest, the pen closes, the ghosts go.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.rest_plates();
        for playback in std::mem::take(&mut self.playbacks) {
            ctx.host.stop_ghost(playback);
        }
        self.step = Step::Over;
    }

    /// The time of the run, red in its last 10 s, each player's total or points, and the
    /// trapper's embers, which both sides read.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let elapsed = match self.step {
            Step::Running { start } => ctx.now().saturating_sub(start),
            _ => 0,
        };
        let trapper = self.trapper_id();
        let mut entries: Vec<HudEntry> = self
            .racers
            .iter()
            .take(5)
            .map(|racer| HudEntry {
                label: ctx.name(racer.player),
                value: match self.mode {
                    Mode::Duel => clock_ms(racer.total()),
                    Mode::Hunt => racer.points.to_string(),
                },
                color: if trapper == Some(racer.player) {
                    common::TRAPPER_COLOUR
                } else {
                    common::RUNNER_COLOUR
                },
                you: racer.player == viewer,
                out: !ctx.is_alive(racer.player),
            })
            .collect();
        entries.push(HudEntry {
            label: "trapline.hud.embers".to_string(),
            value: format!("{}/{}", self.embers, self.embers_max),
            color: common::EMBER_COLOUR,
            you: trapper == Some(viewer),
            out: false,
        });
        let limit = common::RUN_LIMIT_SECS * TICKS_PER_SECOND;
        let objective = if trapper == Some(viewer) {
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
        let racer = self.racers.iter().find(|r| r.player == standing.player);
        match self.mode {
            Mode::Duel => match racer.and_then(|r| r.sudden) {
                Some(sudden) => ResultLine {
                    score: clock_ms(sudden),
                    stat: "trapline.results.sudden".to_string(),
                },
                None => ResultLine {
                    score: clock_ms(racer.map_or(0, Racer::total)),
                    stat: "trapline.results.total".to_string(),
                },
            },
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
        let viewer = self.index_of(viewer).filter(|_| ctx.is_alive(viewer));
        let heat = match self.step {
            Step::Over => self.heat.saturating_sub(1),
            _ => self.heat,
        };
        common::sidebar(self.mode, heat, self.heats, &rows, viewer, &self.deck())
    }
}

/// The items of the deck and of the runners.
fn items() -> Items {
    Items {
        deck: DECK.map(|kind| item(kind.item())),
        dash: item(common::DASH_ITEM),
        ward: item(common::WARD_ITEM),
    }
}

/// The mod: the kit's round of `Trapline`, with the clicks of the deck, the feather and the
/// ember charm handed to it.
struct Mod {
    kit: MiniGame<Trapline>,
}

impl Gameplay for Mod {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Trapline> as Gameplay>::init(reg);
        let items = items();
        for used in items.deck.iter().chain([&items.dash, &items.ward]) {
            reg.on_use_item(*used);
        }
        Mod { kit }
    }

    fn use_item(&mut self, event: ItemUseEvent) {
        let playing = self.kit.phase() == KitPhase::Playing
            && self
                .kit
                .state()
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        if playing {
            self.kit
                .game_mut()
                .use_item(&mut ModHost, event.player, event.item);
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

rustcraft_modapi::gameplay!(Mod);
