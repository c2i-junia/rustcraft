//! Skyblock's gameplay, as the pack's `gameplay.wasm`: a round of the kit of the mini-games
//! (`docs/MINIGAMES.md`) on the saved map of the pack, laid with the kit's `Arena` when the mod
//! starts and put back before each round. Every player, or every pair, holds a home island over
//! the void, the same for all: a tree, a stone generator, a merchant. The round is a race to
//! grow the richest island: what a team places in its zone is worth points (`common::points`),
//! a hundred of them a level, and the highest level wins when the clock runs out.
//!
//! The generator is the engine's: a lava flow meeting water hardens into cobblestone in its cell.
//! The mod watches the cell each tick, and when cobblestone forms there, the island's forge (an
//! upgrade, tiers I to IV) may turn it into an ore at once (`common::FORGE`). The basin's water,
//! lava and stone are kept out of the build zone and put back each tick if they changed anyway
//! (a bucket fires no hook). The merchant (a pinned farmer, a right click) buys the island's
//! goods for sky coins, sells saplings, seeds, blocks and animals, the upgrades (Forge,
//! Expansion of the zone, Fertile winds) and the showcase's blocks. A fall under the islands
//! brings the player back to its island with what it carries.
//!
//! The life of the round is in `life`: the challenges of each island (the first tab of the
//! shop), the sky's orders posted to every island, and the events of the timeline (the Starfall,
//! the travelling merchant, the Fertile winds for everyone). The bots, which fill the islands
//! nobody holds, are in `bots`.
//!
//! The waiting room sets the players of an island (`common::TEAM_SIZE`: one, by default, or two)
//! and the length of the round (`common::LENGTH`). A round is always a single one: no Match.

mod bots;
mod life;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use common::challenges::{self, Done};
use common::shop::{Deal, Tab, Upgrades, Ware, COIN, FORGE_COSTS, WARES};
use common::timeline::{self, Event, Moment, HALF_FORGE, ORDERS_PER_ROUND, ORDER_OFFER, TRAVELLER};
use common::{Draw, Mode, Row, LENGTH, TEAMS, TEAM_SIZE, TICKS_PER_SECOND};
use life::OpenOrder;
use rustcraft_minigame_kit::sidebar::clock;
use rustcraft_minigame_kit::{
    rule, Arena, Ctx, Game, GameOption, Host, MiniGame, ModHost, Phase, ResultLine, Settings,
    Standing,
};
use rustcraft_modapi::client::{HudEntry, RoundHud, Shop, ShopOffer, ShopTab};
use rustcraft_modapi::network::QueueOutcome;
use rustcraft_modapi::players::Effect;
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::{self, Label};

/// The height of a player, its position being the middle of its body.
const PLAYER_HEIGHT: f32 = 1.8;
/// How far from its merchant a player trades.
const SHOP_REACH: f32 = 6.0;
/// The time of day the round stands at: a warm morning (12000 is sunrise, 18000 noon).
const MORNING: u32 = 14_500;
/// How long a player brought back by the winds is slowed, in ticks.
const RESCUE_TICKS: u32 = 2 * TICKS_PER_SECOND as u32;
/// What a player starts with.
const KIT: [(&str, u32); 4] = [
    ("wooden_pickaxe", 1),
    ("rye", 3),
    ("oak_sapling", 1),
    ("compost", 2),
];

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn region((low, high): ([i32; 3], [i32; 3])) -> Region {
    Region {
        min: pos(low),
        max: pos(high),
    }
}

fn mob_id((hi, lo): (u64, u64)) -> MobId {
    MobId { hi, lo }
}

fn kept(mob: MobId) -> (u64, u64) {
    (mob.hi, mob.lo)
}

fn lang(key: &str, args: &[&str]) -> LangText {
    client::lang(key, args)
}

thread_local! {
    /// The items and the blocks looked up by name, each once in the instance: a lookup is a call
    /// of the host, and the bots, the side panel and the shops name dozens of them a tick.
    static ITEMS: RefCell<BTreeMap<String, ItemId>> = const { RefCell::new(BTreeMap::new()) };
    static BLOCKS: RefCell<BTreeMap<String, BlockId>> = const { RefCell::new(BTreeMap::new()) };
}

/// The item named `name` (`content::item`, looked up once).
fn item(name: &str) -> ItemId {
    if let Some(id) = ITEMS.with(|items| items.borrow().get(name).copied()) {
        return id;
    }
    let id = rustcraft_modapi::content::item(name);
    ITEMS.with(|items| items.borrow_mut().insert(name.to_string(), id));
    id
}

/// The block named `name` (`content::block`, looked up once).
fn block(name: &str) -> BlockId {
    if let Some(id) = BLOCKS.with(|blocks| blocks.borrow().get(name).copied()) {
        return id;
    }
    let id = rustcraft_modapi::content::block(name);
    BLOCKS.with(|blocks| blocks.borrow_mut().insert(name.to_string(), id));
    id
}

/// The block named `name`, none when the content has none (`content::block` would trap).
fn find(name: &str) -> Option<BlockId> {
    rustcraft_modapi::bindings::rustcraft::modapi::content::block(name)
}

/// Half a price, rounded up.
fn half(price: u32) -> u32 {
    price.div_ceil(2)
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    /// No round: waiting, or the results.
    Idle,
    Playing {
        start: u64,
        length: u64,
    },
    Over,
}

/// A player of the round.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Islander {
    player: PlayerId,
    team: usize,
    /// The coins the merchant paid it.
    earned: u32,
    /// The ores it mined from a generator.
    ores: u32,
}

/// An island in play: its points, its upgrades, and what its generator's cell held last tick.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Side {
    points: u32,
    upgrades: Upgrades,
    last: BlockId,
    /// The cobblestone its generator formed, and how much of it the forge turned into ore.
    formed: u32,
    forged: u32,
    /// The challenges it did.
    done: Done,
    /// The blocks of the challenges' milestones its team placed (`common::challenges::Goal::Place`).
    placed_goals: Vec<String>,
    /// The orders of the sky it delivered, first or second.
    orders: u32,
    /// The animals on it, counted each second.
    animals: u32,
}

/// The numbers of the blocks the rules read, found once.
#[derive(Clone, Serialize, Deserialize)]
struct Blocks {
    cobblestone: BlockId,
    lava: BlockId,
    water: BlockId,
    obsidian: BlockId,
    /// `common::ORES`, by their index.
    ores: Vec<BlockId>,
    /// The crops and bushes, and the stage each grows into.
    growing: Vec<(BlockId, BlockId)>,
    /// The saplings, and the log and leaves of their tree.
    saplings: Vec<(BlockId, BlockId, BlockId)>,
    /// The blocks not worth `common::DEFAULT_POINTS`, and their points.
    points: BTreeMap<BlockId, u32>,
    /// The blocks of the generators' basins, by name.
    basin: BTreeMap<String, BlockId>,
    /// The blocks the milestones wait for, and their names.
    goals: Vec<(BlockId, String)>,
    /// The pickaxes, and the level of the blocks each harvests.
    pickaxes: Vec<(ItemId, u32)>,
}

impl Blocks {
    fn look_up() -> Self {
        let growing = common::GROWING
            .iter()
            .filter_map(|&name| {
                let next = common::next_stage(name)?;
                Some((find(name)?, find(next)?))
            })
            .collect();
        let saplings = common::SAPLINGS
            .iter()
            .filter_map(|&name| {
                let (log, leaves) = common::sapling_tree(name)?;
                Some((find(name)?, find(log)?, find(leaves)?))
            })
            .collect();
        let points = common::valued_blocks()
            .iter()
            .filter_map(|name| Some((find(name)?, common::points(name))))
            .collect();
        Blocks {
            cobblestone: block(common::COBBLESTONE),
            lava: block(common::LAVA),
            water: block(common::WATER),
            obsidian: block(common::OBSIDIAN),
            ores: common::ORES.iter().map(|name| block(name)).collect(),
            growing,
            saplings,
            points,
            basin: common::island_of(0)
                .basin()
                .iter()
                .map(|(_, part)| (part.block().to_string(), block(part.block())))
                .collect(),
            goals: challenges::placed_goals()
                .filter_map(|name| Some((find(name)?, name.to_string())))
                .collect(),
            pickaxes: [
                "wooden_pickaxe",
                "golden_pickaxe",
                "stone_pickaxe",
                "bronze_pickaxe",
                "iron_pickaxe",
                "diamond_pickaxe",
            ]
            .iter()
            .filter_map(|&name| {
                let id = rustcraft_modapi::bindings::rustcraft::modapi::content::item(name)?;
                Some((id, common::pickaxe_level(name)?))
            })
            .collect(),
        }
    }

    fn points(&self, block: BlockId) -> u32 {
        self.points
            .get(&block)
            .copied()
            .unwrap_or(common::DEFAULT_POINTS)
    }
}

#[derive(Serialize, Deserialize)]
struct Skyblock {
    arena: Arena,
    blocks: Blocks,
    mode: Mode,
    step: Step,
    islanders: Vec<Islander>,
    sides: Vec<Side>,
    /// The merchant of each island in play.
    merchants: Vec<Option<(u64, u64)>>,
    /// The cells the players placed a block in: its team, and the points it counted.
    placed: BTreeMap<[i32; 3], (usize, u32)>,
    /// The draw of the forges, seeded at the start of each round.
    draw: Draw,
    /// The rounds played on this instance, which seed the draws.
    rounds: u64,
    /// The timeline of the round (`common::timeline`), the moments of it that came, the orders
    /// drawn for its slots, the order open, and whether the travelling merchant is there.
    timeline: Vec<Moment>,
    fired: usize,
    orders: [u8; ORDERS_PER_ROUND],
    order: Option<OpenOrder>,
    traveller: bool,
    /// The cells the bots tried to lay a block in, in vain: left for the round.
    skipped: BTreeSet<[i32; 3]>,
    /// For each island, the level of Expansion of its widening (`bots::widening`) and the cell
    /// of it its bot found to lay last (its length when none): a bot's tick reads the cells from
    /// there only. Read again from the first once a second, and when a player places or breaks
    /// a block of the top level.
    #[serde(skip)]
    widened: RefCell<Vec<(usize, usize)>>,
}

impl Skyblock {
    fn index_of(&self, player: PlayerId) -> Option<usize> {
        self.islanders.iter().position(|f| f.player == player)
    }

    fn team_of(&self, player: PlayerId) -> Option<usize> {
        self.index_of(player).map(|i| self.islanders[i].team)
    }

    fn feet(host: &dyn Host, player: PlayerId) -> Option<[f32; 3]> {
        let at = host.position(player)?;
        Some([at.x, at.y - PLAYER_HEIGHT / 2.0, at.z])
    }

    fn playing(&self) -> bool {
        matches!(self.step, Step::Playing { .. })
    }

    /// The ticks since the round started, and the ticks left; none out of one.
    fn clock(&self, ctx: &Ctx) -> Option<(u64, u64)> {
        match self.step {
            Step::Playing { start, length } => {
                let elapsed = ctx.now().saturating_sub(start);
                Some((elapsed, length.saturating_sub(elapsed)))
            }
            _ => None,
        }
    }

    fn zones(&self, team: usize) -> Vec<Region> {
        let expansion = self.sides[team].upgrades.expansion as usize;
        common::island_of(team)
            .build_zones(expansion)
            .into_iter()
            .map(region)
            .collect()
    }

    /// The islander `index` on its island, in survival, its zone set; with its kit at the start.
    fn send_home(&self, host: &mut dyn Host, index: usize, kit: bool) {
        let f = &self.islanders[index];
        let island = common::island_of(f.team);
        host.teleport_facing(f.player, vec3(island.spawn()), island.spawn_yaw(), 0.0);
        host.set_game_mode(f.player, GameMode::Survival);
        host.set_health(f.player, 20);
        host.set_hunger(f.player, 20);
        host.set_build_zones(f.player, Some(&self.zones(f.team)));
        if kit {
            host.clear_inventory(f.player);
            for (name, count) in KIT {
                host.give_item(f.player, item(name), count);
            }
            host.select_slot(f.player, 0);
        }
    }

    /// Takes away the islands nobody holds.
    fn lay_islands(&self, host: &mut dyn Host) {
        for t in self.sides.len()..TEAMS.len() {
            host.fill(region(common::island_of(t).region()), AIR);
        }
    }

    /// The round is over: the winners at home, for the camera's turn about their island.
    fn finish(&mut self, ctx: &mut Ctx) {
        self.step = Step::Over;
        self.order = None;
        self.traveller = false;
        let points: Vec<u32> = self.sides.iter().map(|s| s.points).collect();
        let places = common::placements(&points);
        for f in &self.islanders {
            if places[f.team] == 1 && ctx.is_alive(f.player) {
                let island = common::island_of(f.team);
                ctx.host
                    .teleport_facing(f.player, vec3(island.spawn()), island.spawn_yaw(), 0.0);
            }
        }
        self.clear(ctx.host);
    }

    /// Removes the merchants, the labels and the shops.
    fn clear(&mut self, host: &mut dyn Host) {
        for merchant in self.merchants.drain(..).flatten() {
            host.remove_mob(mob_id(merchant));
        }
        for t in 0..TEAMS.len() {
            scenery::set_label(&format!("island{t}"), None);
        }
        for player in host.connected() {
            host.set_shop(player, None);
        }
    }

    /// The players fallen under the islands: the winds bring them back to theirs, with what they
    /// carry, slowed for a moment.
    fn falls(&mut self, ctx: &mut Ctx) {
        for f in &self.islanders {
            let player = f.player;
            let dead = ctx.member(player).is_none_or(|member| member.dead);
            if !ctx.is_alive(player) || dead {
                continue;
            }
            let Some(feet) = Self::feet(ctx.host, player) else {
                continue;
            };
            if feet[1] >= common::FALL_Y {
                continue;
            }
            let island = common::island_of(f.team);
            ctx.host
                .teleport_facing(player, vec3(island.spawn()), island.spawn_yaw(), 0.0);
            ctx.host
                .add_effect(player, Effect::Slowness, 3, RESCUE_TICKS);
            ctx.host
                .action_bar_lang(player, &lang("skyblock.fell", &[]));
            ctx.host.play_sound_for(player, "player/orb2", 0.7, 0.8);
        }
    }

    /// Each island's generator: its basin put back as it was, its cell watched, and the
    /// cobblestone that formed in it forged.
    fn generators(&mut self) {
        let blocks = &self.blocks;
        for (t, side) in self.sides.iter_mut().enumerate() {
            let island = common::island_of(t);
            for (at, part) in island.basin() {
                let wanted = blocks.basin[part.block()];
                if world::get_block(pos(at)) != wanted {
                    world::set_block(pos(at), wanted);
                }
            }
            let cell = pos(island.generator());
            let mut now = world::get_block(cell);
            // water or lava poured in the cell would harden the lava source: emptied
            if now == blocks.water || now == blocks.obsidian {
                world::set_block(cell, AIR);
                now = AIR;
            }
            // the flow formed cobblestone where lava was: none a player placed
            if now == blocks.cobblestone && side.last == blocks.lava {
                side.formed += 1;
                let ore = common::forged(side.upgrades.forge as usize, self.draw.below(100));
                if ore > 0 {
                    side.forged += 1;
                    now = blocks.ores[ore];
                    world::set_block(cell, now);
                }
            }
            side.last = now;
        }
    }

    /// Once a second: each merchant pinned at his counter, the labels over the islands.
    fn upkeep(&mut self, ctx: &mut Ctx) {
        let farmer = mob("farmer");
        for t in 0..self.merchants.len() {
            let here =
                self.merchants[t].is_some_and(|id| ctx.host.mob_health(mob_id(id)).is_some());
            if !here {
                let at = common::island_of(t).shop_feet();
                self.merchants[t] = ctx.host.spawn_mob(farmer, vec3(at)).map(kept);
            }
            // held at his counter, turning to his buyers; again each second, as a pin is not
            // saved (a reload of the server)
            if let Some(id) = self.merchants[t] {
                ctx.host.pin_mob(mob_id(id), true);
            }
        }
        for (t, side) in self.sides.iter().enumerate() {
            let [x, y, z] = common::island_of(t).top();
            let (level, percent) = common::level(side.points);
            let label = Label {
                pos: vec3([x, y + 9.0, z]),
                text: lang(TEAMS[t].name, &[]),
                color: TEAMS[t].colour,
                size: 0.9,
                max_distance: 128.0,
                subtitle: Some(lang(
                    "skyblock.label.level",
                    &[&level.to_string(), &percent.to_string()],
                )),
            };
            scenery::set_label(&format!("island{t}"), Some(&label));
        }
    }

    /// The Fertile winds: on each island that bought them, a gust every few seconds grows each
    /// crop of its zone a stage, and each sapling into its tree one time in a few. The island `t`
    /// has its gusts `t` ticks after the first's, so that a tick reads one zone, not eight.
    fn winds(&mut self, elapsed: u64) {
        for t in 0..self.sides.len() {
            let Some(elapsed) = elapsed.checked_sub(t as u64) else {
                continue;
            };
            let for_all = self.is_on(Event::Winds, elapsed / TICKS_PER_SECOND);
            let mut level = self.sides[t].upgrades.winds as usize;
            if for_all {
                level = common::shop::WINDS_SECS.len();
            }
            if level == 0 {
                continue;
            }
            let every = common::shop::WINDS_SECS[level - 1] * TICKS_PER_SECOND;
            if elapsed == 0 || !elapsed.is_multiple_of(every) {
                continue;
            }
            let expansion = self.sides[t].upgrades.expansion as usize;
            let (low, high) = common::island_of(t)
                .build_zones(expansion)
                .into_iter()
                .fold(([i32::MAX; 3], [i32::MIN; 3]), |(lo, hi), (l, h)| {
                    (
                        [0, 1, 2].map(|i| lo[i].min(l[i])),
                        [0, 1, 2].map(|i| hi[i].max(h[i])),
                    )
                });
            let zone = region((low, high));
            let crops: Vec<BlockId> = self.blocks.growing.iter().map(|&(b, _)| b).collect();
            for at in world::find_in_box(zone, &crops, 1024) {
                let here = world::get_block(at);
                if let Some(&(_, next)) = self.blocks.growing.iter().find(|&&(b, _)| b == here) {
                    world::set_block(at, next);
                }
            }
            let saplings: Vec<BlockId> = self.blocks.saplings.iter().map(|&(b, ..)| b).collect();
            for at in world::find_in_box(zone, &saplings, 256) {
                if self.draw.below(common::shop::SAPLING_ODDS) != 0 {
                    continue;
                }
                let here = world::get_block(at);
                let Some(&(_, log, leaves)) = self.blocks.saplings.iter().find(|s| s.0 == here)
                else {
                    continue;
                };
                Self::grow_tree([at.x, at.y, at.z], log, leaves);
            }
        }
    }

    /// A tree of `log` and `leaves` grown where a sapling stood at `foot`, into the air only.
    fn grow_tree(foot: [i32; 3], log: BlockId, leaves: BlockId) {
        for (at, part) in common::tree_cells(foot) {
            let here = world::get_block(pos(at));
            if at != foot && here != AIR {
                continue;
            }
            let block = match part {
                common::TreePart::Log => log,
                common::TreePart::Leaves => leaves,
            };
            world::set_block(pos(at), block);
        }
    }

    /// The shop as the islander `index` sees it: the challenges (the order open first), the
    /// wares, and the travelling merchant's while he is there.
    fn shop(&self, index: usize, open: bool) -> Shop {
        let team = self.islanders[index].team;
        let up = self.sides[team].upgrades;
        let offer = |ware: Ware| {
            let offer = ware.offer(&up);
            let (note, arg) = &offer.note;
            ShopOffer {
                id: ware.id(),
                goods: item(offer.goods),
                goods_count: offer.count,
                name: lang(offer.name, &[]),
                cost: item(offer.cost.0),
                cost_count: offer.cost.1,
                note: lang(note, &[arg]),
                enabled: offer.enabled,
                enchanted: false,
            }
        };
        let tab = |tab: Tab, offers: Vec<ShopOffer>| ShopTab {
            name: lang(tab.key(), &[]),
            icon: item(tab.icon()),
            offers,
        };
        let mut tabs = vec![tab(Tab::Challenges, self.challenge_offers(team))];
        tabs.extend(Tab::ALL.iter().map(|&t| {
            tab(
                t,
                WARES
                    .iter()
                    .filter(|w| w.tab() == t)
                    .map(|&w| offer(w))
                    .collect(),
            )
        }));
        if self.traveller {
            tabs.push(tab(Tab::Traveller, self.traveller_offers(&up)));
        }
        Shop {
            title: lang("skyblock.shop", &[TEAMS[team].name]),
            command: "buy".to_string(),
            tabs,
            open,
        }
    }

    /// The first tab of the shop of the team `t`: the order open, then every challenge, done,
    /// to do, or locked in its tier.
    fn challenge_offers(&self, t: usize) -> Vec<ShopOffer> {
        let done = self.sides[t].done;
        let mut offers = Vec::new();
        if let Some(open) = &self.order {
            let order = open.order();
            let points = timeline::order_points(open.slot);
            let taken = open.takers.contains(&t);
            let note = match (taken, open.takers.is_empty()) {
                (true, _) => lang("skyblock.note.order_done", &[]),
                (false, true) => lang("skyblock.note.order", &[&points.to_string()]),
                (false, false) => lang("skyblock.note.order_second", &[&(points / 2).to_string()]),
            };
            offers.push(ShopOffer {
                id: ORDER_OFFER + u32::from(order.id),
                goods: item(order.reward.0),
                goods_count: order.reward.1,
                name: lang(&order.key(), &[]),
                cost: item(order.item),
                cost_count: order.count,
                note,
                enabled: !taken,
                enchanted: true,
            });
        }
        for c in &challenges::CHALLENGES {
            let open = done.is_open(c.tier);
            let points = c.points().to_string();
            let note = if done.has(c) {
                lang("skyblock.note.done", &[])
            } else if !open {
                let before = challenges::Tier::ALL[c.tier.index() - 1];
                lang("skyblock.note.locked", &[before.key()])
            } else if c.goal.is_delivery() {
                lang("skyblock.note.challenge", &[&points])
            } else {
                lang("skyblock.note.milestone", &[&c.goal_key(), &points])
            };
            let (cost, count) = c.goal.icon();
            offers.push(ShopOffer {
                id: c.id,
                goods: item(c.reward.0),
                goods_count: c.reward.1,
                name: lang(&c.key(), &[]),
                cost: item(cost),
                cost_count: count,
                note,
                enabled: open && !done.has(c) && c.goal.is_delivery(),
                enchanted: false,
            });
        }
        offers
    }

    /// The travelling merchant's tab: his rare wares, and the next Forge tier at half price.
    fn traveller_offers(&self, up: &Upgrades) -> Vec<ShopOffer> {
        let mut offers: Vec<ShopOffer> = TRAVELLER
            .iter()
            .map(|&(id, goods, count, price)| ShopOffer {
                id,
                goods: item(goods),
                goods_count: count,
                name: lang(&format!("skyblock.ware.{goods}"), &[]),
                cost: item(COIN),
                cost_count: price,
                note: lang("skyblock.note.traveller", &[]),
                enabled: true,
                enchanted: goods == "diamond_pickaxe",
            })
            .collect();
        let next = FORGE_COSTS.get(up.forge as usize).copied();
        offers.push(ShopOffer {
            id: HALF_FORGE,
            goods: item("furnace"),
            goods_count: 1,
            name: lang(Ware::Forge.key(), &[]),
            cost: item(COIN),
            cost_count: next.map_or(0, half),
            note: match next {
                Some(_) => lang(
                    "skyblock.note.half_forge",
                    &[common::roman(u32::from(up.forge) + 1)],
                ),
                None => lang("skyblock.note.max", &[]),
            },
            enabled: next.is_some(),
            enchanted: false,
        });
        offers
    }

    /// `/buy <offer>`: the islander pays and gets the ware, delivers a challenge or the order,
    /// within reach of its merchant.
    fn buy(&mut self, ctx: &mut Ctx, player: PlayerId, id: Option<u32>) -> Result<String, String> {
        let index = self
            .index_of(player)
            .filter(|_| self.playing() && ctx.is_alive(player))
            .ok_or_else(|| client::lang_line("skyblock.command.not_playing", &[]))?;
        let an_order = |id: u32| {
            (ORDER_OFFER + 1..ORDER_OFFER + 256).contains(&id)
                && timeline::order((id - ORDER_OFFER) as u8).is_some()
        };
        let known = |id: u32| {
            Ware::of(id).is_some()
                || challenges::of(id).is_some()
                || an_order(id)
                || TRAVELLER.iter().any(|t| t.0 == id)
                || id == HALF_FORGE
        };
        let id = id
            .filter(|&id| known(id))
            .ok_or_else(|| client::lang_line("skyblock.command.no_offer", &[]))?;
        let team = self.islanders[index].team;
        let island = common::island_of(team);
        let near = Self::feet(ctx.host, player)
            .is_some_and(|at| far(at, island.shop_feet()) <= SHOP_REACH);
        if !near {
            return Err(client::lang_line("skyblock.command.too_far", &[]));
        }
        let dealt = if let Some(c) = challenges::of(id) {
            self.deliver_challenge(ctx, index, c)
        } else if id > ORDER_OFFER {
            self.deliver_order(ctx, index, (id - ORDER_OFFER) as u8)
        } else if let Some(ware) = Ware::of(id) {
            self.trade(ctx, index, ware)
        } else {
            self.travel(ctx, index, id)
        };
        let sound = if dealt {
            "ui/trade_done"
        } else {
            "ui/trade_refused"
        };
        ctx.host.play_sound_for(player, sound, 1.0, 1.0);
        // the shop as it is now, its tiers risen
        if !ctx.is_bot(player) {
            let shop = self.shop(index, false);
            ctx.host.set_shop(player, Some(&shop));
        }
        Ok(String::new())
    }

    /// A ware of the shop paid and given; false when it cannot be had or paid.
    fn trade(&mut self, ctx: &mut Ctx, index: usize, ware: Ware) -> bool {
        let player = self.islanders[index].player;
        let team = self.islanders[index].team;
        let offer = ware.offer(&self.sides[team].upgrades);
        let (cost, price) = offer.cost;
        let cost = item(cost);
        if !offer.enabled || players::count_item(player, cost) < price {
            return false;
        }
        players::take_item(player, cost, price);
        match offer.deal {
            Deal::Item => {
                ctx.host.give_item(player, item(offer.goods), offer.count);
                if offer.goods == COIN {
                    self.islanders[index].earned += offer.count;
                }
            }
            Deal::Animal(animal) => {
                let [x, y, z] = common::island_of(team).spawn();
                let at = vec3([x + 1.0, y, z + 1.0]);
                ctx.host.spawn_mob(mob(animal.mob()), at);
            }
            Deal::Upgrade => self.upgrade(ctx, team, index, ware),
        }
        true
    }

    /// A ware of the travelling merchant, while he is there.
    fn travel(&mut self, ctx: &mut Ctx, index: usize, id: u32) -> bool {
        if !self.traveller {
            return false;
        }
        let player = self.islanders[index].player;
        let team = self.islanders[index].team;
        let coin = item(COIN);
        let coins = players::count_item(player, coin);
        if id == HALF_FORGE {
            let forge = self.sides[team].upgrades.forge as usize;
            let Some(price) = FORGE_COSTS.get(forge).copied().map(half) else {
                return false;
            };
            if coins < price {
                return false;
            }
            players::take_item(player, coin, price);
            self.upgrade(ctx, team, index, Ware::Forge);
            return true;
        }
        let Some(&(_, goods, count, price)) = TRAVELLER.iter().find(|t| t.0 == id) else {
            return false;
        };
        if coins < price {
            return false;
        }
        players::take_item(player, coin, price);
        ctx.host.give_item(player, item(goods), count);
        true
    }

    /// An upgrade bought by the islander `buyer` for its island `t`: told to the team, its zone
    /// widened for all of them.
    fn upgrade(&mut self, ctx: &mut Ctx, t: usize, buyer: usize, ware: Ware) {
        let up = &mut self.sides[t].upgrades;
        let level = match ware {
            Ware::Forge => {
                up.forge += 1;
                up.forge
            }
            Ware::Expansion => {
                up.expansion += 1;
                up.expansion
            }
            _ => {
                up.winds += 1;
                up.winds
            }
        };
        let name = ctx.name(self.islanders[buyer].player);
        let told = lang(
            "skyblock.chat.upgrade",
            &[&name, ware.key(), common::roman(u32::from(level))],
        );
        let zones = self.zones(t);
        for f in self.islanders.iter().filter(|f| f.team == t) {
            ctx.host.tell_lang(f.player, &told);
            if ware == Ware::Expansion && ctx.is_alive(f.player) {
                ctx.host.set_build_zones(f.player, Some(&zones));
            }
        }
    }
}

impl Game for Skyblock {
    fn setup(reg: &mut Registry) -> Self {
        reg.on_blocks();
        reg.command_for_all("buy", "/buy <offer>");
        // a race of islands, not a fight: no harm from the others, nothing to eat, no mob of
        // its own, no fall to fear (the winds bring the fallen back), the morning held
        for (rule, value) in [
            ("pvp", false),
            ("hunger", false),
            ("mob_spawning", false),
            ("natural_regen", true),
            ("fall_damage", false),
            ("item_drops", true),
            ("daylight_cycle", false),
            ("weather", false),
        ] {
            rules::set(rule, value);
        }
        world::set_time_of_day(MORNING);
        // laid at once, so that the players wait on Le Comptoir
        let [x, y, z] = common::MAP_AT;
        let mut arena = Arena::new(common::MAP_NAME, BlockPos { x, y, z }, 0);
        if let Err(err) = arena.lay(&mut ModHost) {
            log::warn(&format!("the map could not be laid: {err}"));
        }
        Skyblock {
            arena,
            blocks: Blocks::look_up(),
            mode: Mode::of(1, 1),
            step: Step::Idle,
            islanders: Vec::new(),
            sides: Vec::new(),
            merchants: Vec::new(),
            placed: BTreeMap::new(),
            draw: Draw::default(),
            rounds: 0,
            timeline: Vec::new(),
            fired: 0,
            orders: [0; ORDERS_PER_ROUND],
            order: None,
            traveller: false,
            skipped: BTreeSet::new(),
            widened: RefCell::new(Vec::new()),
        }
    }

    fn settings(&self) -> Settings {
        let mut settings = Settings::new(
            "skyblock.name",
            1,
            TEAMS.len() as u32,
            vec3(common::WAITING_SPAWN),
        );
        // no accessory of their own: nothing flies from one island to another
        settings.loadout = Some(Vec::new());
        settings.stage = vec3(common::WAITING_SPAWN);
        settings.stage_radius = common::RING + 8.0;
        settings.intro_goal = "skyblock.intro.goal".to_string();
        settings.intro_rules = vec![
            rule(common::COBBLESTONE, "skyblock.intro.generator"),
            rule(COIN, "skyblock.intro.merchant"),
            rule("grass", "skyblock.intro.level"),
        ];
        // the camera turns over the ring while the card shows (the kit's turn about the stage),
        // and about the winners, at home on their island, before the results
        settings.winners_secs = 5;
        settings
    }

    /// The players of an island, one (the default) or two, and the length of the round.
    fn options(&self) -> Vec<GameOption> {
        let sizes = [
            ("solo", "skyblock.option.team_size.solo"),
            ("duo", "skyblock.option.team_size.duo"),
        ];
        let lengths = [
            ("short", "skyblock.option.length.short"),
            ("normal", "skyblock.option.length.normal"),
            ("long", "skyblock.option.length.long"),
        ];
        vec![
            GameOption::new(TEAM_SIZE, "skyblock.option.team_size", &sizes).with_default("solo"),
            GameOption::new(LENGTH, "skyblock.option.length", &lengths).with_default("normal"),
        ]
    }

    /// A round lasts 10 to 20 minutes: never a series.
    fn has_series(&self) -> bool {
        false
    }

    fn on_start(&mut self, ctx: &mut Ctx) {
        let players = ctx.alive();
        let per_team = common::per_team(ctx.option(TEAM_SIZE));
        self.mode = Mode::of(players.len(), per_team);
        // the members of a group of the network share an island
        let teams = ctx.party_teams(&players, &self.mode.usual());
        self.islanders = players
            .iter()
            .enumerate()
            .map(|(i, &player)| Islander {
                player,
                team: teams[i],
                earned: 0,
                ores: 0,
            })
            .collect();
        self.sides = (0..self.mode.teams)
            .map(|t| Side {
                last: world::get_block(pos(common::island_of(t).generator())),
                ..Side::default()
            })
            .collect();
        self.placed.clear();
        self.skipped.clear();
        self.rescan_widening(None);
        self.rounds += 1;
        self.draw = Draw(self.rounds.wrapping_mul(0x5851_F42D_4C95_7F2D) ^ ctx.now());
        let secs = common::length_secs(ctx.option(LENGTH));
        self.timeline = timeline::timeline(secs);
        self.fired = 0;
        self.orders = timeline::draw_orders(&mut self.draw);
        self.order = None;
        self.traveller = false;
        self.lay_islands(ctx.host);
        world::set_time_of_day(MORNING);
        for index in 0..self.islanders.len() {
            let Islander { player, team, .. } = self.islanders[index];
            let island = common::island_of(team);
            // a death comes back on its island
            ctx.host.set_spawn(player, Some(vec3(island.spawn())));
            let tag = &TEAMS[team].name["skyblock.team.".len()..];
            ctx.host.set_team(player, Some(tag));
            self.send_home(ctx.host, index, true);
            ctx.host.show_title_lang(
                player,
                &lang("skyblock.you", &[TEAMS[team].name]),
                &lang("skyblock.you.sub", &[]),
            );
        }
        self.merchants = vec![None; self.mode.teams];
        self.upkeep(ctx);
        let length = common::length_secs(ctx.option(LENGTH)) * TICKS_PER_SECOND;
        self.step = Step::Playing {
            start: ctx.now(),
            length,
        };
        let told = lang("skyblock.chat.start", &[]);
        for player in ctx.connected() {
            ctx.host.tell_lang(player, &told);
        }
    }

    fn on_tick(&mut self, ctx: &mut Ctx) {
        let Some((elapsed, left)) = self.clock(ctx) else {
            return;
        };
        self.falls(ctx);
        self.generators();
        self.winds(elapsed);
        self.live(ctx, elapsed);
        if elapsed.is_multiple_of(TICKS_PER_SECOND) {
            self.upkeep(ctx);
        }
        // an island's widening read again each second, one island a tick
        self.rescan_widening(Some((elapsed % TICKS_PER_SECOND) as usize));
        self.bots_craft(ctx, elapsed);
        if left == 0 {
            self.finish(ctx);
        }
    }

    /// Nothing kills for good: a player who died comes back on its island.
    fn on_death(&mut self, ctx: &mut Ctx, player: PlayerId, _: Option<PlayerId>) {
        if self.index_of(player).is_none() || !self.playing() {
            ctx.eliminate(player);
            return;
        }
        ctx.host.respawn(player);
    }

    fn on_respawn(&mut self, ctx: &mut Ctx, player: PlayerId) {
        let Some(index) = self.index_of(player).filter(|_| self.playing()) else {
            return;
        };
        self.send_home(ctx.host, index, false);
        ctx.host
            .action_bar_lang(player, &lang("skyblock.respawned", &[]));
    }

    /// A block placed: its points to the island, but in the generator's cell, which only the
    /// flow fills.
    fn on_block_placed(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        if !self.playing() {
            return;
        }
        let Some(team) = self.team_of(event.player) else {
            return;
        };
        let BlockPos { x, y, z } = event.pos;
        let at = [x, y, z];
        if y == common::SURFACE_Y {
            self.rescan_widening(None);
        }
        let generator = (0..self.sides.len()).any(|t| common::island_of(t).generator() == at);
        if generator {
            world::set_block(event.pos, AIR);
            if let Some(given) = rustcraft_modapi::content::item_of(event.block) {
                ctx.host.give_item(event.player, given, 1);
            }
            ctx.host
                .action_bar_lang(event.player, &lang("skyblock.no_place", &[]));
            return;
        }
        // a block a milestone waits for, placed in the team's zone
        let goal = self.blocks.goals.iter().find(|(b, _)| *b == event.block);
        if let Some((_, name)) = goal {
            let zone =
                common::island_of(team).in_zone(at, self.sides[team].upgrades.expansion as usize);
            let side = &mut self.sides[team];
            if zone && !side.placed_goals.contains(name) {
                side.placed_goals.push(name.clone());
            }
        }
        let points = self.blocks.points(event.block);
        if let Some((was, before)) = self.placed.insert(at, (team, points)) {
            self.sides[was].points = self.sides[was].points.saturating_sub(before);
        }
        self.sides[team].points += points;
    }

    /// A block broken: the points of one placed taken back from its island; what a generator
    /// yields given to its miner's hand (what the engine drops there sinks into the water under
    /// the cell, out of reach), an ore counted to it.
    fn on_block_broken(&mut self, ctx: &mut Ctx, event: BlockEvent) {
        if !self.playing() {
            return;
        }
        let BlockPos { x, y, z } = event.pos;
        let at = [x, y, z];
        if let Some((team, points)) = self.placed.remove(&at) {
            self.sides[team].points = self.sides[team].points.saturating_sub(points);
        }
        if y == common::SURFACE_Y {
            self.rescan_widening(None);
        }
        let generator = (0..self.sides.len()).any(|t| common::island_of(t).generator() == at);
        let formed = self.blocks.ores.iter().position(|&b| b == event.block);
        let (Some(i), true, Some(formed)) = (self.index_of(event.player), generator, formed) else {
            return;
        };
        if formed > 0 {
            self.islanders[i].ores += 1;
        }
        let held = players::held(event.player);
        let level = self
            .blocks
            .pickaxes
            .iter()
            .find(|(id, _)| Some(*id) == held)
            .map(|&(_, level)| level);
        let yielded = level.and_then(|level| common::generator_yield(common::ORES[formed], level));
        if let Some((name, count)) = yielded {
            ctx.host.give_item(event.player, item(name), count);
        }
    }

    fn is_over(&self, _: &Ctx) -> bool {
        self.step == Step::Over
    }

    fn results(&self, _: &Ctx) -> Vec<Standing> {
        let points: Vec<u32> = self.sides.iter().map(|s| s.points).collect();
        let places = common::placements(&points);
        let winners = places.iter().filter(|&&p| p == 1).count();
        self.islanders
            .iter()
            .map(|f| Standing {
                player: f.player,
                placement: places[f.team],
                won: places[f.team] == 1 && winners == 1,
                score: i64::from(points[f.team]),
                time_ms: None,
            })
            .collect()
    }

    /// The players chose to play again: the map as it was saved, what the last round left gone.
    fn reset(&mut self, ctx: &mut Ctx) {
        self.clear(ctx.host);
        if let Err(err) = self.arena.lay(ctx.host) {
            ctx.host
                .log(&format!("the map could not be put back: {err}"));
        }
        self.step = Step::Idle;
        self.islanders.clear();
        self.sides.clear();
        self.placed.clear();
        self.skipped.clear();
        self.rescan_widening(None);
        self.timeline.clear();
        self.fired = 0;
        self.order = None;
        self.traveller = false;
    }

    /// The time left, and each island's level, the best first (the viewer's among them); while
    /// an order is open, its seconds left and the order as the objective, as long as the
    /// viewer's island has not delivered it.
    fn hud(&self, ctx: &Ctx, viewer: PlayerId) -> Option<RoundHud> {
        let (elapsed, left) = self.clock(ctx)?;
        let mine = self.team_of(viewer);
        let mut order: Vec<usize> = (0..self.sides.len()).collect();
        order.sort_by(|&a, &b| self.sides[b].points.cmp(&self.sides[a].points));
        let mut shown: Vec<usize> = order.iter().copied().take(6).collect();
        if let Some(t) = mine.filter(|t| !shown.contains(t)) {
            shown[5] = t;
        }
        let entries = shown
            .into_iter()
            .map(|t| HudEntry {
                label: TEAMS[t].name.to_string(),
                value: common::level(self.sides[t].points).0.to_string(),
                color: TEAMS[t].colour,
                you: mine == Some(t),
                out: false,
            })
            .collect();
        let open = self
            .order
            .as_ref()
            .filter(|o| mine.is_none_or(|t| !o.takers.contains(&t)));
        let (left, objective, urgent) = match open {
            Some(o) => (
                (o.closes * TICKS_PER_SECOND).saturating_sub(elapsed),
                format!("skyblock.hud.order.{}", o.order().name),
                true,
            ),
            None => (
                left,
                "skyblock.hud.objective".to_string(),
                left <= 60 * TICKS_PER_SECOND,
            ),
        };
        Some(RoundHud {
            clock: clock(left),
            urgent,
            entries,
            objective,
        })
    }

    fn result_line(&self, _: &Ctx, standing: &Standing) -> ResultLine {
        let points = u32::try_from(standing.score).unwrap_or(0);
        let (level, percent) = common::level(points);
        ResultLine {
            score: format!("{level}.{percent:02}"),
            stat: "skyblock.results.line".to_string(),
        }
    }

    /// The level of the player's island, its challenges and its orders, the ores it mined and
    /// the coins it earned.
    fn stats(&self, _: &Ctx, standing: &Standing) -> Vec<(String, i64)> {
        let Some(f) = self.islanders.iter().find(|f| f.player == standing.player) else {
            return Vec::new();
        };
        let level = common::level(self.sides[f.team].points).0;
        vec![
            ("level".to_string(), i64::from(level)),
            // the hub's trophies read `challenges` (4 in a round), its daily challenge sums them
            (
                "challenges".to_string(),
                i64::from(self.challenges_done(f.team)),
            ),
            ("orders".to_string(), i64::from(self.sides[f.team].orders)),
            ("ores".to_string(), i64::from(f.ores)),
            ("coins".to_string(), i64::from(f.earned)),
        ]
    }

    fn sidebar(&self, ctx: &Ctx, viewer: PlayerId) -> Vec<String> {
        let (elapsed, left) = self.clock(ctx).unwrap_or((0, 0));
        let secs = elapsed / TICKS_PER_SECOND;
        let team = self.team_of(viewer);
        let mut rows: Vec<Row> = self
            .sides
            .iter()
            .enumerate()
            .map(|(t, side)| Row {
                name: TEAMS[t].name,
                tag: TEAMS[t].tag,
                points: side.points,
                mine: team == Some(t),
            })
            .collect();
        let mine = team.map(|t| common::Mine {
            points: self.sides[t].points,
            forge: self.sides[t].upgrades.forge as usize,
            coins: players::count_item(viewer, item(COIN)),
            done: self.sides[t].done,
        });
        let life = common::Life {
            order: self.order_shown(secs),
            next: timeline::next(&self.timeline, secs).map(|(m, s)| (m.event.key(), s)),
        };
        common::sidebar(&clock(left), mine, &life, &mut rows)
    }

    /// Bots fill the islands nobody holds.
    fn has_bots(&self) -> bool {
        true
    }

    fn bot_tick(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        self.drive_bot(ctx, bot);
    }

    fn command(
        &mut self,
        ctx: &mut Ctx,
        name: &str,
        args: &[String],
        player: PlayerId,
    ) -> Result<String, String> {
        match name {
            "buy" => {
                let id = args.first().and_then(|a| a.parse().ok());
                self.buy(ctx, player, id)
            }
            _ => Err(client::lang_line("minigame.command.nothing", &[name])),
        }
    }
}

/// The game, with the right clicks on the merchants, which the kit does not pass on.
struct TheSkyblock {
    kit: MiniGame<Skyblock>,
}

impl Gameplay for TheSkyblock {
    fn init(reg: &mut Registry) -> Self {
        let kit = <MiniGame<Skyblock> as Gameplay>::init(reg);
        reg.on_use_mob(mob("farmer"));
        TheSkyblock { kit }
    }

    /// A right click on a merchant opens the shop of the player's island.
    fn use_mob(&mut self, event: MobUseEvent) {
        let playing = self.kit.phase() == Phase::Playing
            && self
                .kit
                .state()
                .roster
                .get(event.player)
                .is_some_and(|member| member.alive());
        let game = self.kit.game();
        let Some(index) = game.index_of(event.player).filter(|_| playing) else {
            return;
        };
        let shop = game.shop(index, true);
        ModHost.set_shop(event.player, Some(&shop));
        ModHost.play_sound_for(event.player, "ui/trade_open", 1.0, 1.0);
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

    fn report_result(&mut self, credited: Result<Vec<rustcraft_modapi::network::Credit>, String>) {
        Gameplay::report_result(&mut self.kit, credited);
    }

    fn save(&self) -> Vec<u8> {
        Gameplay::save(&self.kit)
    }

    fn load(&mut self, state: &[u8]) {
        Gameplay::load(&mut self.kit, state);
    }
}

rustcraft_modapi::gameplay!(TheSkyblock);
