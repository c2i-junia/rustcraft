//! The Pit's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`). The divers stand on the lid of a shaft 192 blocks deep; at the go it
//! opens and they dive, with the Anvil Heels, the Gust Bellows and the Gust Anklet lent: a slam
//! shatters the glass of the strata under them (`common::shatter_cells`), crushes the targets on
//! the ledges, and each hit in a row grows the combo and its multiplier, which standing on the
//! ground ends; a hit gives the gusts and the air jump back. Magma burns, and an ember ceiling
//! comes down the shaft behind them (`common::ceiling`). Alone, a run for a medal; two or more,
//! a race to the bottom or a round for points (the option `goal`).
//!
//! The strata of a round are laid by the game from a seed (`common::layout`), chunk layer by
//! chunk layer as the chunks of the shaft are loaded: a mod writes only loaded cells, and the
//! chunks of an ephemeral world are generated again once forgotten. The engine tells a mod no
//! slam: each tick the game reads the air moves of each diver (`players::air_moves`), a slam
//! landed when their count of slams changed.

mod bots;

use common::{Diver, Goal, Hit, Layout, Medal, Mode, Pace, Row, Tile, BOTTOM_Y, HALF, RIM_Y};
use rustcraft_minigame_kit::hud::MAX_ENTRIES;
use rustcraft_minigame_kit::{
    rule, Ctx, Game, GameOption, MiniGame, ResultLine, Settings, Standing, TICKS_PER_SECOND,
};
use rustcraft_modapi::client::{HudEntry, RoundHud, Verdict};
use rustcraft_modapi::players::{AirState, Effect};
use rustcraft_modapi::prelude::*;

/// Where the sounds of the start are played from: over the lid, heard in the gallery too.
const LID: Vec3 = Vec3 {
    x: 0.5,
    y: (RIM_Y + 2) as f32,
    z: 0.5,
};
/// The lowest and the highest chunk layer of the inside of the shaft the game lays.
const LOW_CHUNK: i32 = (BOTTOM_Y + 1).div_euclid(16);
const HIGH_CHUNK: i32 = RIM_Y.div_euclid(16);
/// How long the effect that keeps the magma from burning lasts: longer than a round.
const FIRE_RESISTANCE_TICKS: u32 = 20 * 60 * 10;
/// The chunk layers of the shaft laid in a tick at most (`Pit::lay_loaded`).
const LAYERS_A_TICK: usize = 2;
/// The ticks between the end of the dive and the end of the round: the title of the end shows
/// a while, and is taken away before the results, as the flames of the magma go out
/// (`BURNING_TICKS` of the engine, 4 s, with the 3 s the camera turns about the winners).
const CLOSING_TICKS: u64 = 2 * TICKS_PER_SECOND;
/// The ceiling is this near over a diver's head: the clock of its bar turns red.
const URGENT_BLOCKS: f32 = 16.0;

/// What the game is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// The divers stand on the lid; it opens at the tick given.
    Ready(u64),
    /// The dive, since the tick given.
    Running(u64),
    /// The dive of the tick `go` ended at the tick `ended`, nobody diving any more: the round
    /// waits until `until`, the title of its end shown, then takes it away.
    Closing { go: u64, ended: u64, until: u64 },
    /// The round of the kit is over.
    Over,
}

/// A player of the game.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Plunger {
    player: PlayerId,
    /// Its place on the lid.
    index: usize,
    diver: Diver,
    /// Its count of slams landed (`AirState::slams`) when the game last looked.
    slams: u8,
    /// Its feet at the last tick, to see it go through a ring.
    last_feet: Option<[f32; 3]>,
    /// The rings it went through, by index of the layout's.
    rings: Vec<usize>,
    /// The tick of the round before which the magma does not burn it again, alone.
    burn_until: u64,
    /// The ticks it has stood on glass: it cracks under it at `common::CRACK_TICKS`.
    on_glass: u64,
}

/// A target of the layout and its mob.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Target {
    mob: Option<(u64, u64)>,
    crushed: bool,
}

/// The blocks the game lays.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Blocks {
    glass: [BlockId; 3],
    ember: BlockId,
    ledge: BlockId,
    magma: BlockId,
    gold: BlockId,
    lid: BlockId,
    ceiling: BlockId,
}

impl Blocks {
    fn of(&self, tile: Tile) -> BlockId {
        match tile {
            Tile::Air => AIR,
            Tile::Glass(colour) => self.glass[colour as usize % self.glass.len()],
            Tile::Ember => self.ember,
            Tile::Ledge => self.ledge,
            Tile::Magma => self.magma,
            Tile::Gold => self.gold,
        }
    }

    /// Whether a slam shatters `block`.
    fn fragile(&self, block: BlockId) -> bool {
        block == self.ember || self.glass.contains(&block)
    }
}

/// The state of the game.
#[derive(Serialize, Deserialize)]
struct Pit {
    blocks: Blocks,
    target_kind: MobKind,
    mode: Mode,
    pace: Pace,
    layout: Layout,
    step: Step,
    divers: Vec<Plunger>,
    targets: Vec<Target>,
    /// Whether each chunk layer of the inside, from `LOW_CHUNK`, holds the strata of the round.
    laid: Vec<bool>,
    /// Whether the lid is shut.
    lid: bool,
    /// The lowest layer of the ember ceiling laid, its underside; none before it shows.
    ceiling: Option<i32>,
    /// How many reached the bottom.
    arrivals: usize,
    /// The divers as the bar and the side panel show them, made once a tick (`Pit::make_rows`):
    /// the kit asks for both for every player each tick.
    #[serde(skip)]
    rows: Vec<Row>,
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn mob_id((hi, lo): (u64, u64)) -> MobId {
    MobId { hi, lo }
}

/// The feet of `player`, if it is connected.
fn feet_of(ctx: &Ctx, player: PlayerId) -> Option<[f32; 3]> {
    let at = ctx.host.position(player)?;
    Some([at.x, at.y - common::PLAYER_HEIGHT / 2.0, at.z])
}

impl Pit {
    fn new(seed: u64) -> Self {
        let layout = common::layout(seed);
        let chunks = (HIGH_CHUNK - LOW_CHUNK + 1) as usize;
        Pit {
            blocks: Blocks {
                glass: common::GLASS_BLOCKS.map(block),
                ember: block(common::EMBER_BLOCK),
                ledge: block(common::LEDGE_BLOCK),
                magma: block(common::MAGMA_BLOCK),
                gold: block(common::GOLD_BLOCK),
                lid: block(common::LID_BLOCK),
                ceiling: block(common::CEILING_BLOCK),
            },
            target_kind: mob(common::TARGET_MOB),
            mode: Mode::Solo,
            pace: Pace::Normal,
            targets: vec![Target::default(); layout.targets.len()],
            layout,
            step: Step::Over,
            divers: Vec::new(),
            laid: vec![false; chunks],
            lid: true,
            ceiling: None,
            arrivals: 0,
            rows: Vec::new(),
        }
    }

    /// Takes a new shaft of `seed`: the strata are laid again, the lid shut, the ceiling and
    /// the targets gone.
    fn new_shaft(&mut self, ctx: &mut Ctx, seed: u64) {
        for target in &mut self.targets {
            if let Some(mob) = target.mob.take() {
                ctx.host.remove_mob(mob_id(mob));
            }
        }
        self.layout = common::layout(seed);
        self.targets = vec![Target::default(); self.layout.targets.len()];
        self.laid.fill(false);
        self.lid = true;
        self.ceiling = None;
        self.lay_loaded(ctx);
    }

    /// The ticks since the go, 0 before it.
    fn dive_ticks(&self, ctx: &Ctx) -> u64 {
        match self.step {
            Step::Running(go) => ctx.elapsed_ticks().saturating_sub(go),
            Step::Closing { go, ended, .. } => ended.saturating_sub(go),
            _ => 0,
        }
    }

    /// The height of the ember ceiling now.
    fn ceiling_height(&self, ctx: &Ctx) -> f32 {
        match self.ceiling {
            Some(layer) => layer as f32,
            None => common::ceiling(self.dive_ticks(ctx), self.pace),
        }
    }

    /// Whether every chunk of the inside at chunk layer `layer` is loaded.
    fn loaded(layer: i32) -> bool {
        let y = layer * 16;
        [(-HALF, -HALF), (-HALF, HALF), (HALF, -HALF), (HALF, HALF)]
            .iter()
            .all(|&(x, z)| world::is_loaded(pos([x, y, z])))
    }

    /// The block the round puts at `(x, y, z)` of the inside: the ceiling, the lid, the strata.
    fn block_at(&self, x: i32, y: i32, z: i32) -> BlockId {
        if let Some(under) = self.ceiling {
            if y >= under + common::CEILING_BAND {
                return AIR;
            }
            if y >= under {
                return self.blocks.ceiling;
            }
        }
        if y == RIM_Y {
            return if self.lid { self.blocks.lid } else { AIR };
        }
        self.blocks.of(self.layout.tile(x, y, z))
    }

    /// Lays the chunk layer `layer` of the inside as the round has it: air, then the strata, the
    /// lid and the ceiling, and the targets on it.
    fn lay_layer(&mut self, ctx: &mut Ctx, layer: i32) {
        let y0 = (layer * 16).max(BOTTOM_Y + 1);
        // over the lid, up to where the ceiling starts
        let y1 = (layer * 16 + 15).min(common::CEILING_TOP);
        for ([x0, a, z0], [x1, b, z1]) in common::inside_boxes(y0, y1) {
            world::fill(
                Region {
                    min: pos([x0, a, z0]),
                    max: pos([x1, b, z1]),
                },
                AIR,
            );
        }
        let ys: Vec<i32> = (y0..=y1)
            .filter(|&y| {
                y == RIM_Y
                    || self.layout.stratum_at(y).is_some()
                    || self.ceiling.is_some_and(|under| y >= under)
            })
            .collect();
        for y in ys {
            for (x, z) in common::Stratum::cells() {
                let block = self.block_at(x, y, z);
                if block != AIR {
                    world::set_block(pos([x, y, z]), block);
                }
            }
        }
        for index in 0..self.targets.len() {
            let at = self.layout.targets[index];
            if (y0..=y1).contains(&at[1]) {
                self.place_target(ctx, index);
            }
        }
    }

    /// Lays the chunk layers loaded that do not hold the round's strata, and forgets those no
    /// longer loaded: the server generates them again from the worldgen.
    /// At most `LAYERS_A_TICK` a tick, from the top down: the shaft is laid whole well before
    /// the divers reach its lower layers, and no tick lays it all at once.
    fn lay_loaded(&mut self, ctx: &mut Ctx) {
        let mut budget = LAYERS_A_TICK;
        for layer in (LOW_CHUNK..=HIGH_CHUNK).rev() {
            let index = (layer - LOW_CHUNK) as usize;
            if !Self::loaded(layer) {
                self.laid[index] = false;
            } else if !self.laid[index] && budget > 0 {
                self.lay_layer(ctx, layer);
                self.laid[index] = true;
                budget -= 1;
            }
        }
    }

    /// Makes the target `index` stand on its ledge, unless it was crushed, it stands there, or
    /// the ceiling has come down to it.
    fn place_target(&mut self, ctx: &mut Ctx, index: usize) {
        let [x, y, z] = self.layout.targets[index];
        let target = &mut self.targets[index];
        let alive = target
            .mob
            .is_some_and(|mob| ctx.host.mob_position(mob_id(mob)).is_some());
        if target.crushed || alive || self.ceiling.is_some_and(|under| y + 2 >= under) {
            return;
        }
        let at = Vec3 {
            x: x as f32 + 0.5,
            y: y as f32,
            z: z as f32 + 0.5,
        };
        if let Some(mob) = ctx.host.spawn_mob(self.target_kind, at) {
            ctx.host.pin_mob(mob, true);
            target.mob = Some((mob.hi, mob.lo));
        }
    }

    /// Opens the lid: the divers fall.
    fn open_lid(&mut self) {
        self.lid = false;
        for (x, z) in common::Stratum::cells() {
            world::set_block(pos([x, RIM_Y, z]), AIR);
        }
    }

    /// Brings the ember ceiling down to where it is now: its band laid lower, air over it, and
    /// the targets it reaches gone.
    fn lower_ceiling(&mut self, ctx: &mut Ctx) {
        let under = common::ceiling(self.dive_ticks(ctx), self.pace).floor() as i32;
        let before = self.ceiling;
        if before.is_some_and(|before| before <= under) {
            return;
        }
        self.ceiling = Some(under);
        let top = before.map_or(under + common::CEILING_BAND, |before| {
            before + common::CEILING_BAND
        });
        for y in under.max(BOTTOM_Y + 1)..top.min(common::CEILING_TOP + 1) {
            let block = if y < under + common::CEILING_BAND {
                self.blocks.ceiling
            } else {
                AIR
            };
            for (x, z) in common::Stratum::cells() {
                world::set_block(pos([x, y, z]), block);
            }
        }
        for (index, target) in self.targets.iter_mut().enumerate() {
            if self.layout.targets[index][1] + 2 >= under {
                if let Some(mob) = target.mob.take() {
                    ctx.host.remove_mob(mob_id(mob));
                }
            }
        }
    }

    /// The layer under the box of feet at `feet` that holds glass a slam shatters before it
    /// lands, within `LOOKAHEAD`; none when something else is first, or nothing.
    fn glass_below(&self, feet: [f32; 3]) -> Option<i32> {
        let columns = common::under_box(feet);
        let top = (feet[1] - 0.05).floor() as i32;
        for y in (top - common::LOOKAHEAD..=top).rev() {
            let blocks: Vec<BlockId> = columns
                .iter()
                .map(|&(x, z)| world::get_block(pos([x, y, z])))
                .filter(|&block| block != AIR)
                .collect();
            if blocks.is_empty() {
                continue;
            }
            return blocks
                .iter()
                .any(|&block| self.blocks.fragile(block))
                .then_some(y);
        }
        None
    }

    /// Diver `index` shatters the glass of layer `y` about `(x, z)`: a hit of its combo, when
    /// there was glass there.
    fn shatter(&mut self, ctx: &mut Ctx, index: usize, y: i32, x: f32, z: f32) {
        let mut shattered = 0;
        let mut embers = 0;
        for cell in common::shatter_cells(x, z, y) {
            let block = world::get_block(pos(cell));
            if self.blocks.fragile(block) {
                shattered += 1;
                embers += u32::from(block == self.blocks.ember);
                world::set_block(pos(cell), AIR);
            }
        }
        if shattered == 0 {
            return;
        }
        let at = Vec3 {
            x,
            y: y as f32 + 0.5,
            z,
        };
        let sound = ["break/glass1", "break/glass2", "break/glass3"][(y.rem_euclid(3)) as usize];
        client::play_sound(sound, at, 1.0);
        self.score(ctx, index, Hit::Shatter { embers });
    }

    /// Counts `hit` for diver `index`: the combo, its points and its sound, rising with it, and
    /// the gusts and the air jump given back.
    fn score(&mut self, ctx: &mut Ctx, index: usize, hit: Hit) {
        let plunger = &mut self.divers[index];
        let gained = plunger.diver.hit(hit);
        let combo = plunger.diver.combo;
        let player = plunger.player;
        players::recharge_moves(player);
        let key = match hit {
            Hit::Shatter { embers: 0 } => "pit.combo",
            Hit::Shatter { .. } => "pit.combo.ember",
            Hit::Crush => "pit.combo.crush",
            Hit::Ring => "pit.combo.ring",
        };
        ctx.host.action_bar_lang(
            player,
            &client::lang(
                key,
                &[
                    &combo.to_string(),
                    &common::multiplier(combo).to_string(),
                    &gained.to_string(),
                ],
            ),
        );
        let pitch = 0.8 + 0.07 * combo.min(16) as f32;
        ctx.host.play_sound_for(player, "player/orb1", 0.8, pitch);
        if combo > 1 && combo.is_multiple_of(3) && combo <= 9 {
            // a step of the multiplier
            ctx.host
                .play_sound_for(player, "combat/critical", 0.7, pitch);
        }
    }

    /// Diver `index` landed a slam with its feet at `feet`: the glass under it shatters, else
    /// the targets near it are crushed, each throwing it back up.
    fn landed(&mut self, ctx: &mut Ctx, index: usize, feet: [f32; 3]) {
        let y = (feet[1] - 0.05).floor() as i32;
        let glass = common::under_box(feet)
            .iter()
            .any(|&(x, z)| self.blocks.fragile(world::get_block(pos([x, y, z]))));
        if glass {
            self.shatter(ctx, index, y, feet[0], feet[2]);
        }
        let mut crushed = false;
        for target in 0..self.targets.len() {
            let Some(mob) = self.targets[target].mob else {
                continue;
            };
            let Some(at) = ctx.host.mob_position(mob_id(mob)) else {
                continue;
            };
            let [x, y, z] = self.layout.targets[target];
            let stand = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
            if !common::crushes(feet, stand) && !common::crushes(feet, [at.x, at.y, at.z]) {
                continue;
            }
            ctx.host.remove_mob(mob_id(mob));
            self.targets[target] = Target {
                mob: None,
                crushed: true,
            };
            client::play_sound("player/slam_thud", vec3(stand), 1.0);
            self.score(ctx, index, Hit::Crush);
            crushed = true;
        }
        if crushed {
            let player = self.divers[index].player;
            ctx.host.launch(
                player,
                Vec3 {
                    x: 0.0,
                    y: common::CRUSH_BOUNCE,
                    z: 0.0,
                },
            );
        }
    }

    /// Diver `index` is out of the round: the magma, or the ceiling (`by_ceiling`). It watches
    /// from the gallery.
    fn knock_out(&mut self, ctx: &mut Ctx, index: usize, by_ceiling: bool) {
        let plunger = &mut self.divers[index];
        if !plunger.diver.diving() {
            return;
        }
        plunger.diver.out = Some(by_ceiling);
        plunger.diver.combo = 0;
        let player = plunger.player;
        let depth = RIM_Y + 1 - plunger.diver.deepest;
        ctx.host.teleport(player, vec3(common::WAITING_SPAWN));
        let title = if by_ceiling {
            "pit.out.ceiling"
        } else {
            "pit.out.magma"
        };
        ctx.host.show_title(player, title, "");
        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
        let name = ctx.name(player);
        ctx.tell_all_lang(&client::lang("pit.chat.out", &[&name, &depth.to_string()]));
    }

    /// Diver `index` reached the bottom, `ticks` after the go.
    fn arrive(&mut self, ctx: &mut Ctx, index: usize, ticks: u64) {
        let order = self.arrivals;
        self.arrivals += 1;
        let mode = self.mode;
        let plunger = &mut self.divers[index];
        plunger.diver.arrived = Some(ticks);
        plunger.diver.combo = 0;
        let player = plunger.player;
        let name = ctx.name(player);
        let time = common::clock(ticks);
        match mode {
            Mode::Solo => {
                plunger.diver.points += common::time_bonus(ticks);
                let points = plunger.diver.points;
                let medal = common::medal(true, points);
                ctx.host.show_title_lang(
                    player,
                    &client::lang(medal.key(), &[]),
                    &client::lang("pit.arrived.solo", &[&time, &points.to_string()]),
                );
                ctx.tell_all_lang(&client::lang(
                    "pit.chat.medal",
                    &[&name, medal.key(), &time, &points.to_string()],
                ));
            }
            Mode::Multi(goal) => {
                if goal == Goal::Score {
                    plunger.diver.points += common::arrival_bonus(order);
                }
                let place = (order + 1).to_string();
                ctx.host.show_title_lang(
                    player,
                    &client::lang("pit.arrived", &[]),
                    &client::lang("pit.arrived.place", &[&place, &time]),
                );
                ctx.tell_all_lang(&client::lang("pit.chat.arrived", &[&name, &place, &time]));
            }
        }
        let sound = if order == 0 {
            "ui/victory"
        } else {
            "ui/achievement"
        };
        ctx.host.play_sound_for(player, sound, 1.0, 1.0);
    }

    /// One tick of diver `index` in the shaft.
    fn dive(&mut self, ctx: &mut Ctx, index: usize, ticks: u64) {
        let player = self.divers[index].player;
        if !self.divers[index].diver.diving() {
            return;
        }
        if !ctx.is_alive(player) {
            self.divers[index].diver.out = Some(false);
            return;
        }
        let (Some(feet), Some(air)) = (feet_of(ctx, player), players::air_moves(player)) else {
            return;
        };
        let AirState {
            on_ground,
            slamming,
            slams,
            ..
        } = air;
        self.divers[index].diver.reached(feet[1]);
        // a diver who climbed out of the shaft goes back into it
        if feet[1] > (RIM_Y + 2) as f32 && !self.lid {
            ctx.host.teleport(player, vec3([0.5, RIM_Y as f32, 0.5]));
            return;
        }
        // the slam goes through the glass under it without stopping
        if slamming {
            if let Some(y) = self.glass_below(feet) {
                self.shatter(ctx, index, y, feet[0], feet[2]);
            }
        }
        if slams != self.divers[index].slams {
            self.divers[index].slams = slams;
            self.landed(ctx, index, feet);
        }
        // the rings it dived through
        if let Some(last) = self.divers[index].last_feet {
            for ring in 0..self.layout.rings.len() {
                if !self.divers[index].rings.contains(&ring)
                    && common::through_ring(last, feet, self.layout.rings[ring])
                {
                    self.divers[index].rings.push(ring);
                    client::play_sound("player/orb3", vec3(feet), 1.0);
                    self.score(ctx, index, Hit::Ring);
                }
            }
        }
        self.divers[index].last_feet = Some(feet);
        if common::at_bottom(feet) {
            self.arrive(ctx, index, ticks);
            return;
        }
        let ceiling = self.ceiling_height(ctx);
        if common::burnt_by_ceiling(feet[1], ceiling) {
            self.knock_out(ctx, index, true);
            return;
        }
        let under = (feet[1] - 0.05).floor() as i32;
        let on_magma = on_ground
            && common::under_box(feet)
                .iter()
                .any(|&(x, z)| world::get_block(pos([x, under, z])) == self.blocks.magma);
        if on_magma {
            match self.mode {
                Mode::Multi(_) => {
                    self.knock_out(ctx, index, false);
                    return;
                }
                Mode::Solo => {
                    let now = ctx.elapsed_ticks();
                    let plunger = &mut self.divers[index];
                    if now >= plunger.burn_until {
                        plunger.burn_until = now + common::BURN_COOLDOWN_TICKS;
                        plunger.diver.burn();
                        ctx.host.launch(
                            player,
                            Vec3 {
                                x: 0.0,
                                y: 9.0,
                                z: 0.0,
                            },
                        );
                        ctx.host.action_bar_lang(
                            player,
                            &client::lang("pit.burn", &[&common::BURN_POINTS.to_string()]),
                        );
                        ctx.host.play_sound_for(player, "player/hurt", 1.0, 1.0);
                    }
                }
            }
        }
        // the glass a diver stands on cracks under it after a while, for nothing: a floor of
        // glass holds no one for good, though a slam needs room under it
        let on_glass = on_ground
            && common::under_box(feet)
                .iter()
                .any(|&(x, z)| self.blocks.fragile(world::get_block(pos([x, under, z]))));
        let plunger = &mut self.divers[index];
        plunger.on_glass = if on_glass { plunger.on_glass + 1 } else { 0 };
        if plunger.on_glass >= common::CRACK_TICKS {
            plunger.on_glass = 0;
            for cell in common::shatter_cells(feet[0], feet[2], under) {
                if self.blocks.fragile(world::get_block(pos(cell))) {
                    world::set_block(pos(cell), AIR);
                }
            }
            client::play_sound("break/glass2", vec3(feet), 0.6);
        }
        if let Some(combo) = self.divers[index].diver.ground(on_ground) {
            if combo >= 3 {
                ctx.host.action_bar_lang(
                    player,
                    &client::lang("pit.combo.end", &[&combo.to_string()]),
                );
                ctx.host.play_sound_for(player, "ui/enchant", 0.6, 1.0);
            }
        }
    }

    /// The medal of `diver`'s dive.
    fn medal(&self, diver: &Diver) -> Medal {
        common::medal(diver.arrived.is_some(), diver.points)
    }

    /// The divers of the round still diving and connected.
    fn diving(&self, ctx: &Ctx) -> usize {
        self.divers
            .iter()
            .filter(|plunger| plunger.diver.diving() && ctx.is_alive(plunger.player))
            .count()
    }

    fn make_rows(&self, ctx: &Ctx) -> Vec<Row> {
        self.divers
            .iter()
            .map(|plunger| {
                let depth = match (plunger.diver.diving(), feet_of(ctx, plunger.player)) {
                    (true, Some(feet)) => common::depth(feet[1]),
                    _ => RIM_Y + 1 - plunger.diver.deepest,
                };
                Row {
                    name: ctx.name(plunger.player),
                    diver: plunger.diver.clone(),
                    depth: depth.clamp(0, common::DEPTH),
                }
            })
            .collect()
    }
}

impl Game for Pit {
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn setup(_: &mut Registry) -> Self {
        // nothing but the shaft: no blows, no hunger, no mob of its own, no harm from a fall
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("item_drops", false),
            ("fall_damage", false),
            ("daylight_cycle", false),
            ("weather", false),
            // the moves of the loadout: the slam, the gust, the air jump
            ("slamming", true),
            ("gusting", true),
            ("air_jumping", true),
            // and none that would climb the walls or float down the shaft
            ("mantling", false),
            ("wall_kicking", false),
            ("gliding", false),
            ("flapping", false),
            ("grappling", false),
            ("ziplining", false),
            ("blinking", false),
            ("climbing", false),
            ("rocketing", false),
            ("slow_falling", false),
            ("charged_jumping", false),
            ("dashing", false),
        ] {
            rules::set(rule, value);
        }
        Pit::new(terrain::seed() ^ world::now())
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new("pit.name", 1, 8, vec3(common::WAITING_SPAWN));
        // the Anvil Heels and the Gust Anklet in the passive slots, the Gust Bellows active
        settings.loadout = Some(
            ["anvil_heels", "gust_anklet", "gust_bellows"]
                .map(item)
                .to_vec(),
        );
        settings.stage = Vec3 {
            x: 0.5,
            y: (RIM_Y - 12) as f32,
            z: 0.5,
        };
        settings.stage_radius = (HALF + common::WALL + 2) as f32;
        settings.intro_goal = "pit.intro.goal".to_string();
        settings.intro_rules = vec![
            rule("anvil_heels", "pit.intro.slam"),
            rule("gust_bellows", "pit.intro.gust"),
            rule(common::MAGMA_BLOCK, "pit.intro.embers"),
        ];
        settings
    }

    fn options(&self) -> Vec<GameOption> {
        vec![
            GameOption::new(
                "pace",
                "pit.option.pace",
                &[
                    ("normal", "pit.option.pace.normal"),
                    ("calm", "pit.option.pace.calm"),
                    ("fierce", "pit.option.pace.fierce"),
                ],
            ),
            GameOption::new(
                "goal",
                "pit.option.goal",
                &[
                    ("race", "pit.option.goal.race"),
                    ("score", "pit.option.goal.score"),
                ],
            ),
        ]
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        self.mode = Mode::of(players.len(), Goal::of(ctx.option("goal")));
        self.pace = Pace::of(ctx.option("pace"));
        self.arrivals = 0;
        if self.ceiling.is_some() || !self.lid {
            // the first round, or one with no Play again before it
            self.new_shaft(ctx, terrain::seed() ^ ctx.now());
        }
        self.lay_loaded(ctx);
        let count = players.len();
        self.divers = players
            .into_iter()
            .enumerate()
            .map(|(index, player)| Plunger {
                player,
                index,
                diver: Diver::new(),
                slams: players::air_moves(player).map_or(0, |air| air.slams),
                last_feet: None,
                rings: Vec::new(),
                burn_until: 0,
                on_glass: 0,
            })
            .collect();
        for plunger in &self.divers {
            let player = plunger.player;
            ctx.host
                .teleport(player, vec3(common::start(plunger.index, count)));
            ctx.host.set_game_mode(player, GameMode::Adventure);
            // the magma is the game's: it ends a combo or a run, never a life
            ctx.host
                .add_effect(player, Effect::FireResistance, 1, FIRE_RESISTANCE_TICKS);
        }
        let welcome = match self.mode {
            Mode::Solo => "pit.chat.welcome.solo",
            Mode::Multi(Goal::Race) => "pit.chat.welcome.race",
            Mode::Multi(Goal::Score) => "pit.chat.welcome.score",
        };
        ctx.tell_all_lang(&client::lang(welcome, &[]));
        client::play_sound("ui/enchant", LID, 1.0);
        self.step = Step::Ready(ctx.elapsed_ticks() + common::READY_SECS * TICKS_PER_SECOND);
        self.rows = self.make_rows(ctx);
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        self.lay_loaded(ctx);
        let now = ctx.elapsed_ticks();
        match self.step {
            Step::Ready(until) => {
                // a diver off the lid before the go stands on it again
                for plunger in &self.divers {
                    let below = feet_of(ctx, plunger.player)
                        .is_some_and(|feet| feet[1] < RIM_Y as f32 - 1.0);
                    if below {
                        let at = common::start(plunger.index, self.divers.len());
                        ctx.host.teleport(plunger.player, vec3(at));
                    }
                }
                let to_go = until.saturating_sub(now);
                if to_go > 0 && to_go.is_multiple_of(TICKS_PER_SECOND) {
                    ctx.title_all(&(to_go / TICKS_PER_SECOND).to_string(), "");
                    client::play_sound("ui/click", LID, 1.0);
                }
                if now >= until {
                    self.open_lid();
                    self.step = Step::Running(now);
                    ctx.title_all("minigame.go", "");
                    client::play_sound("player/slam_thud", LID, 1.0);
                }
            }
            Step::Running(go) => {
                let ticks = now.saturating_sub(go);
                self.lower_ceiling(ctx);
                for index in 0..self.divers.len() {
                    self.dive(ctx, index, ticks);
                }
                let left = self.diving(ctx);
                if left == 0 || ticks >= common::ROUND_CAP_SECS * TICKS_PER_SECOND {
                    self.step = Step::Closing {
                        go,
                        ended: now,
                        until: now + CLOSING_TICKS,
                    };
                }
            }
            Step::Closing { until, .. } => {
                if now >= until {
                    // the title of the end and the combo would show over the results
                    for plunger in &self.divers {
                        ctx.host.action_bar(plunger.player, "");
                        ctx.host.show_title(plunger.player, "", "");
                    }
                    self.step = Step::Over;
                }
            }
            Step::Over => {}
        }
        self.rows = self.make_rows(ctx);
    }

    /// Nothing kills in the shaft; a diver who dies anyway is out of the round.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if let Some(index) = self.divers.iter().position(|p| p.player == player) {
            if matches!(self.step, Step::Running(_)) {
                self.knock_out(ctx, index, false);
            }
        }
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over
    }

    /// A diver at the bottom or out watches the others dive.
    fn in_play(&self, ctx: &Ctx, player: PlayerId) -> bool {
        ctx.is_alive(player)
            && !self
                .divers
                .iter()
                .any(|p| p.player == player && !p.diver.diving())
    }

    fn results(&self, _: &Ctx) -> Vec<Standing> {
        let divers: Vec<Diver> = self.divers.iter().map(|p| p.diver.clone()).collect();
        self.divers
            .iter()
            .zip(common::placements(self.mode, &divers))
            .map(|(plunger, placement)| Standing {
                player: plunger.player,
                placement,
                won: common::won(self.mode, &plunger.diver, placement),
                score: plunger.diver.points,
                time_ms: plunger
                    .diver
                    .arrived
                    .map(|ticks| ticks * 1000 / TICKS_PER_SECOND),
            })
            .collect()
    }

    /// Once the players chose to play again: a new shaft, its lid shut, the ceiling gone, and the
    /// title of the end of the dive and the combo over the hotbar taken away, which would
    /// otherwise stay their few seconds over the waiting room and the next intro (an empty title
    /// takes the one shown away).
    fn reset(&mut self, ctx: &mut Ctx) {
        for plunger in &self.divers {
            ctx.host.action_bar(plunger.player, "");
            ctx.host.show_title(plunger.player, "", "");
        }
        self.new_shaft(ctx, terrain::seed() ^ ctx.now());
        self.divers.clear();
        self.rows.clear();
        self.step = Step::Over;
    }

    /// The time of the dive, and each diver's depth, time at the bottom or points.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let ticks = self.dive_ticks(ctx);
        let ceiling = self.ceiling_height(ctx);
        let urgent = feet_of(ctx, viewer).is_some_and(|feet| {
            self.divers
                .iter()
                .any(|p| p.player == viewer && p.diver.diving())
                && ceiling - feet[1] < URGENT_BLOCKS
        });
        let rows = &self.rows;
        let entries = self
            .divers
            .iter()
            .zip(rows)
            .take(MAX_ENTRIES)
            .map(|(plunger, row)| {
                let diver = &plunger.diver;
                let value = match (self.mode, diver.arrived) {
                    (Mode::Multi(Goal::Race), Some(ticks)) => common::clock(ticks),
                    (Mode::Multi(Goal::Race), None) => format!("{} m", row.depth),
                    _ => diver.points.to_string(),
                };
                HudEntry {
                    label: ctx.name(plunger.player),
                    value,
                    color: ctx.colour_of(plunger.player),
                    you: plunger.player == viewer,
                    out: diver.out.is_some() || !ctx.is_alive(plunger.player),
                }
            })
            .collect();
        let objective = match self.mode {
            Mode::Solo => "pit.hud.solo",
            Mode::Multi(Goal::Race) => "pit.hud.race",
            Mode::Multi(Goal::Score) => "pit.hud.score",
        };
        Some(RoundHud {
            clock: common::clock(ticks),
            urgent,
            entries,
            objective: objective.to_string(),
        })
    }

    /// The glass shattered, the best combo and the targets crushed, for the trophies and the
    /// challenges of the hub.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(plunger) = self.divers.iter().find(|p| p.player == standing.player) else {
            return Vec::new();
        };
        let diver = &plunger.diver;
        vec![
            ("shattered".to_string(), i64::from(diver.shattered)),
            ("best_combo".to_string(), i64::from(diver.best_combo)),
            ("crushed".to_string(), i64::from(diver.crushed)),
        ]
    }

    /// A race: the time at the bottom, or the depth reached; else the points.
    /// Alone, a dive that earned a medal is a victory and one without a defeat, not the kit's
    /// draw of a round nobody won; two or more keep the kit's verdict.
    fn verdict(&self, _: &Ctx, viewer: PlayerId) -> Option<Verdict> {
        if self.mode != Mode::Solo {
            return None;
        }
        let plunger = self.divers.iter().find(|p| p.player == viewer)?;
        Some(if self.medal(&plunger.diver) == Medal::None {
            Verdict::Defeat
        } else {
            Verdict::Victory
        })
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let diver = self.divers.iter().find(|p| p.player == standing.player);
        match (self.mode, diver) {
            // alone, the points and the medal they earned
            (Mode::Solo, Some(plunger)) => ResultLine {
                score: standing.score.to_string(),
                stat: match self.medal(&plunger.diver) {
                    Medal::None => "pit.results.points".to_string(),
                    medal => medal.key().replace("pit.medal.", "pit.results."),
                },
            },
            (Mode::Multi(Goal::Race), Some(plunger)) => match plunger.diver.arrived {
                Some(ticks) => ResultLine {
                    score: common::clock(ticks),
                    stat: "pit.results.time".to_string(),
                },
                None => ResultLine {
                    score: (RIM_Y + 1 - plunger.diver.deepest)
                        .clamp(0, common::DEPTH)
                        .to_string(),
                    stat: "pit.results.depth".to_string(),
                },
            },
            _ => ResultLine {
                score: standing.score.to_string(),
                stat: "pit.results.points".to_string(),
            },
        }
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let viewer = self
            .divers
            .iter()
            .position(|p| p.player == viewer)
            .filter(|&index| ctx.is_alive(viewer) && index < self.rows.len());
        common::sidebar(self.mode, self.ceiling_height(ctx), &self.rows, viewer)
    }
}

rustcraft_modapi::gameplay!(MiniGame<Pit>);
