//! Skyblock's bots: a beginner's island, believable at a glance. By priority, a bot
//!
//! - delivers at its merchant a challenge or the sky's order it holds the items for;
//! - sells what it mined beyond what it keeps (ingots, coal, diamonds, the cobblestone past
//!   what it builds with), then buys the next Forge tier, and Expansion once its island fills
//!   its zone;
//! - lays its furnace, plants its saplings;
//! - widens its island with cobblestone, a cell at a time from the middle out, from the edge
//!   of the cell before (`common::bots::widen_cells`);
//! - and else mines its generator with its best pickaxe, standing beside it, picking up what
//!   pops out.
//!
//! Bots have no crafting: every few seconds the gameplay gives a bot what its crafting would
//! (`common::bots`: a stone pickaxe, a furnace, an ore smelted, rye baked), and puts its hotbar
//! in order (the pickaxe, the blocks to lay, the furnace or the sapling). It keeps its first 64
//! cobblestone for the Stonecutter while it is to do. As a person, a bot stops now and then
//! (`bot_ai::hesitation`), and a weak or tired one more: its level grows as a beginner's.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use common::bots::{
    FILLERS, FURNACE, HELD, IRON_PICKAXE, KEEP_COBBLESTONE, PICKAXES, SMELTING, STONE_PICKAXE,
};
use common::challenges::{self, Goal};
use common::shop::{Ware, COIN, EXPANSION_COSTS, FORGE_COSTS};
use common::timeline::ORDER_OFFER;
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::{Ctx, TICKS_PER_SECOND};
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{block, item, pos, Skyblock};

/// The hotbar of a bot: its pickaxe, the blocks it lays, and its furnace or sapling.
const PICK_SLOT: u8 = 0;
const BLOCK_SLOT: u8 = 1;
const PLANT_SLOT: u8 = 2;
/// The seconds between two "crafts" of a bot.
const CRAFT_SECS: u64 = 12;
/// The ticks between the crafts of two bots.
const CRAFT_STAGGER: u64 = 2;
/// The ticks between two purchases of a bot at its merchant.
const BUY_TICKS: u64 = 15;
/// How near its merchant a bot trades (the game's reach is 6 blocks).
const SHOP_NEAR: f32 = 4.0;
/// The ticks a bot tries a cell before it passes to the next.
const CELL_TICKS: u64 = 6 * TICKS_PER_SECOND;
/// The cobblestone a bot gathers before it builds with it, or sells it.
const BATCH: u32 = 16;
/// The salts of its draws.
const PAUSE: u64 = 0x5B01;
const PAUSE_AT: u64 = 0x5B02;

/// The bits of `BotMind::step`: it is building (until its blocks are gone), selling a batch of
/// cobblestone, standing a moment (until `BotMind::until`); from the 8th bit, the batches it
/// began.
const BUILDING: u32 = 1;
const SELLING: u32 = 2;
const PAUSED: u32 = 4;
const BATCH_SHIFT: u32 = 8;
/// The chance, each tick it might hesitate, that a bot stands a moment.
const PAUSE_CHANCE: f32 = 0.01;

/// What a bot does now.
enum Task {
    /// At its merchant, to run the offer `id`.
    Trade(u32),
    /// A block laid in a cell, from over a top block.
    Lay {
        cell: [i32; 3],
        stand: [i32; 3],
        slot: u8,
    },
    /// Its generator mined.
    Mine,
    /// A cell of its widening that did not take its block, left for the round.
    Skip([i32; 3]),
}

/// A block laid in `cell` from over `stand`, the item of `slot` in hand; a cell that would not
/// take it is left after a while, for the round.
fn laying(mind: &mut BotMind, now: u64, cell: [i32; 3], stand: [i32; 3], slot: u8) -> Task {
    if mind.cell != Some(cell) {
        mind.cell = Some(cell);
        mind.until = now + CELL_TICKS;
    }
    if now < mind.until {
        return Task::Lay { cell, stand, slot };
    }
    mind.cell = None;
    Task::Skip(cell)
}

/// The cells of a widening and the top block each is laid from (`Island::widen_cells`).
type Widening = Rc<Vec<([i32; 3], [i32; 3])>>;

thread_local! {
    /// The widening of each island at each level of Expansion, worked out once in the instance:
    /// it never changes, and working it out takes longer than all the rest of a bot's tick.
    static WIDENINGS: RefCell<BTreeMap<(usize, usize), Widening>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// The widening of the island of the team `team` at `expansion`.
fn widening(team: usize, expansion: usize) -> Widening {
    WIDENINGS.with(|all| {
        all.borrow_mut()
            .entry((team, expansion))
            .or_insert_with(|| Rc::new(common::island_of(team).widen_cells(expansion)))
            .clone()
    })
}

/// What a bot holds, each item counted once in its tick: a count is a call of the host, and its
/// task asks for some of them again and again.
struct Holds {
    bot: PlayerId,
    counted: RefCell<Vec<(&'static str, u32)>>,
}

impl Holds {
    fn of(bot: PlayerId) -> Self {
        Holds {
            bot,
            counted: RefCell::new(Vec::new()),
        }
    }

    fn count(&self, name: &'static str) -> u32 {
        if let Some(&(_, n)) = self.counted.borrow().iter().find(|(c, _)| *c == name) {
            return n;
        }
        let n = players::count_item(self.bot, item(name));
        self.counted.borrow_mut().push((name, n));
        n
    }
}

/// The feet of a player standing on the top block `under`.
fn over(under: [i32; 3]) -> Vec3 {
    bot_ai::on_top(under)
}

impl Skyblock {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let orders = match self.index_of(bot) {
            Some(index) if self.playing() => match bot_ai::feet(ctx, bot) {
                Some(feet) => self.bot_orders(ctx, index, feet),
                None => standing(),
            },
            _ => standing(),
        };
        ctx.host.order_bot(bot, &orders);
    }

    fn bot_orders(&mut self, ctx: &mut Ctx, index: usize, feet: Vec3) -> Orders {
        let bot = self.islanders[index].player;
        let now = ctx.elapsed_ticks();
        let mut mind: BotMind = ctx.mind(bot);
        // a pause now and then, a person's: longer for a weak or tired bot
        if mind.step & PAUSED != 0 {
            if now < mind.until {
                return standing();
            }
            mind.step &= !PAUSED;
        }
        if mind.cell.is_none() {
            if let Some(ticks) = bot_ai::hesitation(ctx, bot, PAUSE) {
                if bot_ai::roll(ctx, bot, PAUSE_AT) < PAUSE_CHANCE {
                    mind.step |= PAUSED;
                    mind.until = now + ticks * 4;
                    ctx.set_mind(bot, mind);
                    return standing();
                }
            }
        }
        let before = mind.cell;
        let task = self.bot_task(index, &mut mind, now);
        ctx.set_mind(bot, mind);
        match task {
            Task::Skip(cell) => {
                self.skipped.insert(cell);
                return standing();
            }
            // what it lays in hand before it goes
            Task::Lay { cell, .. } if before != Some(cell) => self.tidy(ctx, index),
            _ => {}
        }
        let island = common::island_of(self.islanders[index].team);
        match task {
            Task::Trade(id) => {
                let stand = island.shop_stand();
                let near = bot_ai::across(feet, over(stand)) <= SHOP_NEAR;
                if near && now.is_multiple_of(BUY_TICKS) {
                    let _ = self.buy(ctx, bot, Some(id));
                    self.tidy(ctx, index);
                }
                Orders {
                    goal: Some(over(stand)),
                    look_at: near.then(|| crate::vec3(island.shop_feet())),
                    ..standing()
                }
            }
            Task::Lay { cell, stand, slot } => Orders {
                goal: Some(over(stand)),
                place: Some(pos(cell)),
                sneak: bot_ai::across(feet, over(stand)) < 1.5,
                slot: Some(slot),
                ..standing()
            },
            Task::Skip(_) => standing(),
            Task::Mine => {
                let gen = island.generator();
                let here = world::get_block(pos(gen));
                // stone or ore in the cell: broken; else it waits for the flow, looking at it
                let solid = here != AIR && here != self.blocks.lava && here != self.blocks.water;
                let [x, y, z] = gen;
                Orders {
                    goal: Some(over(island.mine_stand())),
                    mine: solid.then(|| pos(gen)),
                    look_at: Some(bot_ai::v(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5)),
                    slot: Some(PICK_SLOT),
                    ..standing()
                }
            }
        }
    }

    /// What the bot `index` does now.
    fn bot_task(&self, index: usize, mind: &mut BotMind, now: u64) -> Task {
        let f = &self.islanders[index];
        let bot = f.player;
        let side = &self.sides[f.team];
        let island = common::island_of(f.team);
        let holds = Holds::of(bot);
        let count = |name: &'static str| holds.count(name);

        // a challenge or the order it holds the items for
        for c in side.done.next() {
            if let Goal::Deliver(name, n) = c.goal {
                if count(name) >= n {
                    return Task::Trade(c.id);
                }
            }
        }
        if let Some(open) = self.order.as_ref().filter(|o| !o.takers.contains(&f.team)) {
            let order = open.order();
            if count(order.item) >= order.count {
                return Task::Trade(ORDER_OFFER + u32::from(order.id));
            }
        }

        // the upgrades it can pay
        let coins = count(COIN);
        let forge = side.upgrades.forge as usize;
        let expansion = side.upgrades.expansion as usize;
        let widen = self.widen_cell(f.team, expansion);
        let full = widen.is_none();
        if FORGE_COSTS.get(forge).is_some_and(|&cost| coins >= cost) {
            return Task::Trade(Ware::Forge.id());
        }
        if full
            && EXPANSION_COSTS
                .get(expansion)
                .is_some_and(|&cost| coins >= cost)
        {
            return Task::Trade(Ware::Expansion.id());
        }

        // what it sells: what it does not build with, the cobblestone past its keep
        let stonecutter = challenges::CHALLENGES[0];
        let keep = if side.done.has(&stonecutter) {
            KEEP_COBBLESTONE
        } else {
            64
        };
        for ware in [
            Ware::SellDiamond,
            Ware::SellGold,
            Ware::SellIron,
            Ware::SellTin,
            Ware::SellCopper,
            Ware::SellCoal,
        ] {
            let (name, n, _) = ware.sale().expect("a sale");
            // kept for a challenge of its own tiers to come
            let wanted = side
                .done
                .next()
                .any(|c| matches!(c.goal, Goal::Deliver(i, _) if i == name));
            if !wanted && count(name) >= n {
                return Task::Trade(ware.id());
            }
        }
        // its furnace, then its saplings
        if count("furnace") > 0 {
            let (cell, stand) = island.furnace_spot();
            if world::get_block(pos(cell)) == AIR && !self.skipped.contains(&cell) {
                return laying(mind, now, cell, stand, PLANT_SLOT);
            }
        }
        if let Some((cell, stand)) = self.sapling_spot(index, &holds) {
            return laying(mind, now, cell, stand, PLANT_SLOT);
        }

        // a batch of cobblestone sold, the next laid, in turns while it wants coins; its dirt
        // laid too
        let cobblestone = count("cobblestone");
        let spare = count("dirt") + cobblestone.saturating_sub(keep);
        let wants_coins = FORGE_COSTS.get(forge).is_some() || (full && expansion < 2);
        if mind.step & (BUILDING | SELLING) == 0 && spare >= BATCH {
            let batches = mind.step >> BATCH_SHIFT;
            mind.step |= if wants_coins && batches.is_multiple_of(2) {
                SELLING
            } else {
                BUILDING
            };
            mind.step = (mind.step & ((1 << BATCH_SHIFT) - 1)) | ((batches + 1) << BATCH_SHIFT);
        }
        if mind.step & SELLING != 0 {
            let (_, n, _) = Ware::SellCobblestone.sale().expect("a sale");
            if cobblestone >= keep + n {
                return Task::Trade(Ware::SellCobblestone.id());
            }
            mind.step &= !SELLING;
        }
        if mind.step & BUILDING != 0 && spare > 0 {
            if let Some((cell, stand)) = widen {
                return laying(mind, now, cell, stand, BLOCK_SLOT);
            }
        }
        mind.step &= !BUILDING;
        mind.cell = None;
        Task::Mine
    }

    /// The first cell of its island's widening that is still air, from a top block that stands.
    fn widen_cell(&self, team: usize, expansion: usize) -> Option<([i32; 3], [i32; 3])> {
        let cells = widening(team, expansion);
        let mut laid = self.widened.borrow_mut();
        if laid.len() <= team {
            laid.resize(team + 1, (expansion, 0));
        }
        if laid[team].0 != expansion {
            laid[team] = (expansion, 0);
        }
        // the cells before the one found last time are not read again: none of them could be
        // laid then, and a cell's stand comes before it, so the bot laying the one found does
        // not change that; a block of the top level placed or broken by a player, or anything
        // else within a second, does (`rescan_widening`)
        let from = laid[team].1.min(cells.len());
        let found = cells[from..].iter().position(|&(cell, stand)| {
            !self.skipped.contains(&cell)
                && world::get_block(pos(cell)) == AIR
                && world::get_block(pos(stand)) != AIR
        });
        laid[team].1 = from + found.unwrap_or(cells.len() - from);
        found.map(|i| cells[from + i])
    }

    /// The cells of the widening of the team `t` (of every team with none) read again from the
    /// first: a block of the top level may have come or gone (each second, and when a player
    /// places or breaks one).
    pub(crate) fn rescan_widening(&self, t: Option<usize>) {
        let mut laid = self.widened.borrow_mut();
        match t {
            Some(t) => {
                if let Some(entry) = laid.get_mut(t) {
                    entry.1 = 0;
                }
            }
            None => laid.clear(),
        }
    }

    /// A free spot for a sapling the bot `index` holds, and where it stands to plant it; none
    /// when it holds none.
    fn sapling_spot(&self, index: usize, holds: &Holds) -> Option<([i32; 3], [i32; 3])> {
        let f = &self.islanders[index];
        if !common::SAPLINGS.iter().any(|&s| holds.count(s) > 0) {
            return None;
        }
        let grass = block(common::GRASS);
        let dirt = block(common::DIRT);
        common::island_of(f.team)
            .sapling_spots()
            .into_iter()
            .find(|&(cell, _)| {
                let [x, y, z] = cell;
                let under = world::get_block(pos([x, y - 1, z]));
                !self.skipped.contains(&cell)
                    && world::get_block(pos(cell)) == AIR
                    && (under == grass || under == dirt)
            })
    }

    /// Every few seconds, each bot's "crafting": the first recipe it can make, then its hotbar
    /// put in order. The bots craft a few ticks apart (`CRAFT_STAGGER`), so that the
    /// crafts of the eight islands do not all fall in one tick.
    pub(crate) fn bots_craft(&mut self, ctx: &mut Ctx, elapsed: u64) {
        let every = CRAFT_SECS * TICKS_PER_SECOND;
        for index in 0..self.islanders.len() {
            let due = elapsed
                .checked_sub(index as u64 * CRAFT_STAGGER)
                .is_some_and(|at| at > 0 && at.is_multiple_of(every));
            if !due {
                continue;
            }
            let bot = self.islanders[index].player;
            if !ctx.is_bot(bot) || !ctx.is_alive(bot) {
                continue;
            }
            let team = self.islanders[index].team;
            let count = |name: &str| players::count_item(bot, item(name));
            let best = PICKAXES
                .iter()
                .position(|&p| count(p) > 0)
                .unwrap_or(PICKAXES.len());
            let furnace_laid =
                world::get_block(pos(common::island_of(team).furnace_spot().0)) == block("furnace");
            let forge = self.sides[team].upgrades.forge;
            let mut recipes = Vec::new();
            if best > 2 {
                recipes.push(STONE_PICKAXE);
            }
            if !furnace_laid && count("furnace") == 0 {
                recipes.push(FURNACE);
            }
            if best > 1 && forge >= 2 {
                recipes.push(IRON_PICKAXE);
            }
            if furnace_laid {
                recipes.extend(SMELTING);
            }
            let Some(recipe) = recipes.into_iter().find(|r| count(r.takes) >= r.count) else {
                self.tidy(ctx, index);
                continue;
            };
            players::take_item(bot, item(recipe.takes), recipe.count);
            ctx.host.give_item(bot, item(recipe.gives), recipe.makes);
            self.tidy(ctx, index);
        }
    }

    /// The hotbar of the bot `index` put in order: its best pickaxe first, then its blocks to lay,
    /// then its furnace or a sapling, the rest after them. Its inventory is emptied and filled
    /// again from what it held of `common::bots::HELD`.
    pub(crate) fn tidy(&self, ctx: &mut Ctx, index: usize) {
        let bot = self.islanders[index].player;
        if !ctx.is_bot(bot) {
            return;
        }
        let held: Vec<(&str, u32)> = HELD
            .iter()
            .map(|&name| (name, players::count_item(bot, item(name))))
            .filter(|&(_, n)| n > 0)
            .collect();
        ctx.host.clear_inventory(bot);
        let mut left: Vec<(&str, u32)> = held.clone();
        let mut put = |slot: u8, name: &str, left: &mut Vec<(&str, u32)>| {
            if let Some(entry) = left.iter_mut().find(|(n, c)| *n == name && *c > 0) {
                let n = entry.1.min(64);
                ctx.host.set_slot(bot, slot, item(name), n);
                entry.1 -= n;
            }
        };
        if let Some(&pick) = PICKAXES
            .iter()
            .find(|&&p| held.iter().any(|(n, _)| *n == p))
        {
            put(PICK_SLOT, pick, &mut left);
        }
        if let Some(&filler) = FILLERS.iter().find(|&&b| held.iter().any(|(n, _)| *n == b)) {
            put(BLOCK_SLOT, filler, &mut left);
        }
        let plant = std::iter::once("furnace")
            .chain(common::SAPLINGS)
            .find(|&p| held.iter().any(|(n, _)| *n == p));
        if let Some(plant) = plant {
            put(PLANT_SLOT, plant, &mut left);
        }
        for (name, n) in left {
            if n > 0 {
                ctx.host.give_item(bot, item(name), n);
            }
        }
    }
}
