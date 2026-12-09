//! Bed Wars' bots. Each plays as a player of its team would, by priority:
//!
//! - a foe within reach is struck, the sword in hand;
//! - a foe on its base while its bed stands: it comes back and goes after it;
//! - what it lacks it buys, through the game's `/buy` (no shop on screen): wool first, then a
//!   stone sword, bronze armour (one bot in two), and wool to bridge with; short of iron or
//!   gold, it waits on its forge's pad for the drops;
//! - the first wool covers its bed, a ring around it and two blocks over it
//!   (`common::bots::bed_cover`), each laid from a cell outside it;
//! - then it bridges, sneaking along the edge of the last block it laid, from the middle of its
//!   base's front to the middle island, then on to the front of the nearest enemy base standing
//!   (`common::bots::way`), and breaks its bed from before its foot, through any wool over it;
//!   a hole of its way away (the enemy's bridge starts on another line of the middle), it first
//!   walks to the block beside it, round the dais, then bridges from its edge;
//! - the bed broken, it hunts the players of that team.
//!
//! The second bot of a team and those after it stay home: they cover the bed, and go after a
//! foe that comes; a roaming one sets out too after a minute and a half to three minutes, and
//! all of them once their bed is broken. A bot that dies comes back as a player does, its
//! inventory lost: it buys again before it sets out again.
//!
//! Each plays its way, from its style ([`Style`], drawn from its id, and its caution): a rusher
//! sets out at once with less wool and no armour; a steady one buys armour and waits at its bed
//! 20 to 60 s before it sets out; a hunter goes after the players it sees from farther away. A
//! bot keeps after the foe it chose a moment (`bot_ai::keep_target`), and lets it go farther
//! than it spotted it ([`LEASH`]), so that it does not turn back and forth at an edge. As
//! a person, a bot does not always strike the nearest foe, stops a moment at the edge before it
//! bridges, and now and then buys wool it did not need.

use common::bots::{bed_cover, bed_raid, shop_stand, way};
use common::{Ware, FEET_Y, TEAMS};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::{Ctx, TICKS_PER_SECOND};
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{arr, far, pos, BedWars};

/// How near a foe must be for a bot to go after it, wherever it is; a hunter's away from home.
const SIGHT: f32 = 6.0;
const HUNTER_SIGHT: f32 = 10.0;
/// How much farther than that, and past the edges of its base, a bot still goes after the one
/// it is after.
const LEASH: f32 = 2.0;
/// The slots of the sword and of the wool (the wool bought is gathered there).
const SWORD_SLOT: u8 = 0;
const WOOL_SLOT: u8 = 8;
/// An empty slot: the bare hand, which breaks the wool and the bed without wearing the sword.
const HAND_SLOT: u8 = 7;
/// The wool a bot sets out to bridge with: about the two bridges of a way; a rusher's less.
const BRIDGE_WOOL: u32 = 24;
const RUSH_WOOL: u32 = 16;
/// How long a steady bot keeps its bed before it sets out, in seconds of the round.
const STEADY_WAIT_SECS: (u64, u64) = (20, 60);
/// When a roaming defender sets out, in seconds of the round.
const ROAM_SECS: (u64, u64) = (90, 180);
/// The salts of the leanings (`bot_ai::leaning`) and of the draws (`bot_ai::roll`).
const STYLE: u64 = 0xBE01;
const WAIT: u64 = 0xBE02;
const ROAMS: u64 = 0xBE03;
const ROAM_AT: u64 = 0xBE04;
const PICK: u64 = 0xBE11;
const EDGE: u64 = 0xBE12;
const WRONG_BUY: u64 = 0xBE13;
/// The ticks a bot tries a block of the cover of its bed before it passes to the next.
const CELL_TICKS: u64 = 4 * 20;
/// How near the shopkeeper a bot buys (the game's reach is 6 blocks).
const SHOP_NEAR: f32 = 5.5;
/// The ticks between two purchases of a bot.
const BUY_TICKS: u64 = 10;
/// How near the block beside the next hole of its way a bot walks there before it bridges.
const EDGE_NEAR: f32 = 2.0;

/// The bits of `BotMind::step`: it is bridging (until its wool is gone), it covered its bed (or
/// gave up), and from the 8th bit, the block of the cover it is at.
const BRIDGING: u32 = 1;
const COVERED: u32 = 2;
const COVER_SHIFT: u32 = 8;

/// How a bot plays its round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    /// Sets out at once, with less wool and no armour.
    Rush,
    /// Buys armour, keeps its bed a while, then sets out.
    Steady,
    /// Goes after the players it sees from farther away.
    Hunter,
}

/// The style of the bot `bot`: its leaning, the careful ones less often rushers.
fn style(ctx: &Ctx, bot: PlayerId) -> Style {
    let leaning = bot_ai::leaning(bot, STYLE);
    let rush = 0.45 - 0.3 * ctx.temper(bot).caution;
    if leaning < rush {
        Style::Rush
    } else if leaning > 0.72 {
        Style::Hunter
    } else {
        Style::Steady
    }
}

/// The tick of the round between `least` and `most` seconds that the leaning `salt` of `bot`
/// gives.
fn tick_between(bot: PlayerId, salt: u64, (least, most): (u64, u64)) -> u64 {
    let secs = least as f32 + bot_ai::leaning(bot, salt) * (most - least) as f32;
    (secs * TICKS_PER_SECOND as f32) as u64
}

/// Where a bot stands to lay the block of the hole `cell`: on the block beside it nearest
/// `feet`, at the height of the hole. None when no block is beside it.
fn edge_of(cell: [i32; 3], feet: Vec3) -> Option<Vec3> {
    [[1, 0], [-1, 0], [0, 1], [0, -1]]
        .into_iter()
        .map(|[dx, dz]| [cell[0] + dx, cell[1], cell[2] + dz])
        .filter(|&beside| world::get_block(pos(beside)) != AIR)
        .map(|[x, y, z]| in_cell([x, y + 1, z]))
        .min_by(|a, b| bot_ai::across(feet, *a).total_cmp(&bot_ai::across(feet, *b)))
}

/// `at` brought `by` blocks toward `[x, z]`, the centre of a base: near the base from there, it
/// is within `by` blocks of being near it.
fn toward([x, z]: [i32; 2], [ax, ay, az]: [f32; 3], by: f32) -> [f32; 3] {
    [
        ax + (x as f32 - ax).clamp(-by, by),
        ay,
        az + (z as f32 - az).clamp(-by, by),
    ]
}

/// The feet of a player standing in the cell `feet`.
fn in_cell([x, y, z]: [i32; 3]) -> Vec3 {
    bot_ai::v(x as f32 + 0.5, y as f32, z as f32 + 0.5)
}

impl BedWars {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let orders = match self.index_of(bot) {
            Some(index) if self.playing() && self.fighting(ctx, index) => {
                match bot_ai::feet(ctx, bot) {
                    Some(feet) => self.bot_orders(ctx, index, feet),
                    None => standing(),
                }
            }
            _ => standing(),
        };
        ctx.host.order_bot(bot, &orders);
    }

    fn bot_orders(&mut self, ctx: &mut Ctx, index: usize, feet: Vec3) -> Orders {
        let bot = self.fighters[index].player;
        let team = self.fighters[index].team;
        let base = self.base(team);
        let now = ctx.elapsed_ticks();
        let mut mind: BotMind = ctx.mind(bot);
        let foes: Vec<(usize, Vec3)> = (0..self.fighters.len())
            .filter(|&i| self.fighters[i].team != team && self.fighting(ctx, i))
            .filter_map(|i| Some((i, bot_ai::feet(ctx, self.fighters[i].player)?)))
            .collect();

        let style = style(ctx, bot);
        let home = base.near(arr(feet));
        // a foe at hand (a hunter's farther away from home), mostly the nearest, or one on its
        // base while its bed stands
        let sight = match style {
            Style::Hunter if !home => HUNTER_SIGHT,
            _ => SIGHT,
        };
        // farther than at hand, not one on its own base while its bed stands: the bed first
        let guarded = |i: usize, at: Vec3| {
            let team = self.fighters[i].team;
            self.sides[team].bed && self.base(team).near(arr(at))
        };
        // the one it is already after, it lets go farther (a hunter at home or away alike)
        let kept = mind.target;
        let is_kept = |i: usize| kept == Some(self.fighters[i].player);
        let leash = LEASH
            + match style {
                Style::Hunter => HUNTER_SIGHT,
                _ => SIGHT,
            };
        let mut after: Vec<PlayerId> = foes
            .iter()
            .filter(|&&(i, at)| {
                let far = bot_ai::distance(feet, at);
                far <= SIGHT || (far <= sight && !guarded(i, at)) || (is_kept(i) && far <= leash)
            })
            .map(|&(i, _)| self.fighters[i].player)
            .collect();
        if after.is_empty() && self.sides[team].bed {
            let on_base = |&&(i, at): &&(usize, Vec3)| {
                let margin = if is_kept(i) { LEASH } else { 0.0 };
                base.near(toward(base.centre, arr(at), margin))
            };
            let intruder = foes
                .iter()
                .filter(on_base)
                .find(|&&(i, _)| is_kept(i))
                .or_else(|| foes.iter().find(on_base));
            after.extend(intruder.map(|&(i, _)| self.fighters[i].player));
        }
        if let Some(foe) = bot_ai::keep_target(ctx, bot, &mut mind, feet, after, PICK) {
            ctx.set_mind(bot, mind);
            ctx.host.select_slot(bot, SWORD_SLOT);
            return bot_ai::hunt(foe);
        }

        let wool_item = item(TEAMS[team].wool);
        let wool = players::count_item(bot, wool_item);
        if wool == 0 {
            mind.step &= !BRIDGING;
        }
        let covering = self.sides[team].bed && mind.step & COVERED == 0;
        // the defenders keep their bed while it stands, but a roaming one in time; a steady
        // bot keeps it a while
        let roams =
            bot_ai::leaning(bot, ROAMS) < 0.5 && now >= tick_between(bot, ROAM_AT, ROAM_SECS);
        let defender = self.stays_home(ctx, index) && self.sides[team].bed && !roams;
        let waits = style == Style::Steady
            && self.sides[team].bed
            && now < tick_between(bot, WAIT, STEADY_WAIT_SECS);

        // what it lacks, bought or waited for at the forge
        if let Some(ware) = self.bot_wish(index, style, wool, covering, defender, mind.step) {
            ctx.set_mind(bot, mind);
            return self.shopping(ctx, index, feet, ware);
        }

        // the cover of its bed
        if covering && wool > 0 {
            if let Some(orders) = self.cover(team, now, &mut mind) {
                ctx.set_mind(bot, mind);
                ctx.host.select_slot(bot, WOOL_SLOT);
                return orders;
            }
        }
        if defender || waits {
            ctx.set_mind(bot, mind);
            return bot_ai::go_to(in_cell(bed_raid(self.map(), team)), false);
        }

        // the way to the nearest enemy base standing, bridged then raided
        let Some(target) = self.bot_target(ctx, team, bot) else {
            ctx.set_mind(bot, mind);
            return standing();
        };
        let hole = way(self.map(), team, target)
            .into_iter()
            .find(|&cell| world::get_block(pos(cell)) == AIR);
        if let Some(cell) = hole {
            let goal = in_cell([cell[0], cell[1] + 1, cell[2]]);
            // a hole away (the enemy's bridge across the middle from the end of its own): first
            // to the block beside it, which a path reaches round the dais, then on its edge
            if let Some(stand) = edge_of(cell, feet) {
                if bot_ai::across(feet, stand) > EDGE_NEAR {
                    ctx.set_mind(bot, mind);
                    return bot_ai::go_to(stand, false);
                }
            }
            if mind.step & BRIDGING == 0 {
                // a look over the void before the first block, as a person does
                mind.step |= BRIDGING;
                mind.cell = None;
                mind.until = now + bot_ai::hesitation(ctx, bot, EDGE).unwrap_or(0);
            }
            ctx.set_mind(bot, mind);
            ctx.host.select_slot(bot, WOOL_SLOT);
            if mind.cell.is_none() && now < mind.until {
                return Orders {
                    look_at: Some(goal),
                    sneak: true,
                    ..standing()
                };
            }
            // at the edge of its last block, sneaking: it stops there, its eyes over the void,
            // and sees the side of the block before against which it lays the next
            return Orders {
                goal: Some(goal),
                place: Some(pos(cell)),
                sneak: bot_ai::across(feet, goal) < 3.0,
                ..standing()
            };
        }
        if self.sides[target].bed {
            ctx.set_mind(bot, mind);
            // the bare hand breaks the wool over the bed and the bed, and wears no sword
            ctx.host.select_slot(bot, HAND_SLOT);
            // before its foot, the bed broken through the wool over it
            let foot = self.base(target).bed()[0];
            return Orders {
                goal: Some(in_cell(bed_raid(self.map(), target))),
                mine: Some(pos(foot)),
                ..standing()
            };
        }
        ctx.host.select_slot(bot, SWORD_SLOT);
        // the bed broken: its players, wherever they are, or before their bed while they come
        // back (not on their spawn: a player back would stand in it)
        // the nearest, the one it was already after counted `LEASH` nearer
        let apart = |&(i, at): &(usize, Vec3)| {
            bot_ai::distance(feet, at) - if is_kept(i) { LEASH } else { 0.0 }
        };
        let prey = foes
            .iter()
            .filter(|&&(i, _)| self.fighters[i].team == target)
            .min_by(|a, b| apart(a).total_cmp(&apart(b)));
        mind.target = prey.map(|&(i, _)| self.fighters[i].player);
        ctx.set_mind(bot, mind);
        match mind.target {
            Some(foe) => bot_ai::hunt(foe),
            None => bot_ai::go_to(in_cell(bed_raid(self.map(), target)), false),
        }
    }

    /// Whether the bot `index` keeps its base: the second bot of its team and the next.
    fn stays_home(&self, ctx: &Ctx, index: usize) -> bool {
        let team = self.fighters[index].team;
        self.fighters
            .iter()
            .take(index)
            .any(|f| f.team == team && ctx.is_bot(f.player))
    }

    /// What the bot `index` should buy now, if anything.
    fn bot_wish(
        &self,
        index: usize,
        style: Style,
        wool: u32,
        covering: bool,
        defender: bool,
        step: u32,
    ) -> Option<Ware> {
        let f = &self.fighters[index];
        let sword = ["stone_sword", "iron_sword", "diamond_sword"]
            .iter()
            .any(|name| players::count_item(f.player, item(name)) > 0);
        let armoured = defender || style == Style::Steady;
        let bridging = step & BRIDGING != 0;
        let bridge_wool = match style {
            Style::Rush => RUSH_WOOL,
            Style::Steady | Style::Hunter => BRIDGE_WOOL,
        };
        let wishes = [
            (covering && wool < 8, Ware::Wool),
            (!sword, Ware::StoneSword),
            (armoured && f.armour == 0, Ware::BronzeArmour),
            (!defender && !bridging && wool < bridge_wool, Ware::Wool),
        ];
        let holding = self.holding(index);
        wishes
            .into_iter()
            .filter(|&(wanted, ware)| wanted && ware.offer(&holding).enabled)
            .map(|(_, ware)| ware)
            .next()
    }

    /// To the shopkeeper to buy `ware` when it has the price, else to the forge for it.
    fn shopping(&mut self, ctx: &mut Ctx, index: usize, feet: Vec3, ware: Ware) -> Orders {
        let bot = self.fighters[index].player;
        let base = self.base(self.fighters[index].team);
        let offer = ware.offer(&self.holding(index));
        let (resource, price) = offer.cost;
        if players::count_item(bot, item(resource.item())) < price {
            let [x, _, z] = base.forge();
            return bot_ai::go_to(bot_ai::v(x, FEET_Y, z), true);
        }
        let near = far(arr(feet), base.shop_feet()) <= SHOP_NEAR;
        if near && ctx.elapsed_ticks().is_multiple_of(BUY_TICKS) {
            // now and then a wrong click: wool it did not need
            let wool = item(TEAMS[self.fighters[index].team].wool);
            let spare = players::count_item(bot, wool) < 2 * BRIDGE_WOOL;
            let ware = match spare && bot_ai::blunders(ctx, bot, WRONG_BUY) {
                true => Ware::Wool,
                false => ware,
            };
            let _ = self.buy(ctx, bot, Some(ware.id()));
            if ware == Ware::Wool {
                // all its wool in one slot, the one it lays from
                let wool = item(TEAMS[self.fighters[index].team].wool);
                let count = players::take_item(bot, wool, u32::MAX);
                ctx.host.set_slot(bot, WOOL_SLOT, wool, count.min(64));
                if count > 64 {
                    ctx.host.give_item(bot, wool, count - 64);
                }
            }
        }
        // it looks at the shopkeeper once there: walking, it looks ahead
        Orders {
            goal: Some(in_cell(shop_stand(self.map(), self.fighters[index].team))),
            look_at: near.then(|| bot_ai::v_of(base.shop_feet())),
            sprint: true,
            ..standing()
        }
    }

    /// The next block of the cover of the bed of `team`, and where to stand for it; none once
    /// it is whole (or each block tried).
    fn cover(&self, team: usize, now: u64, mind: &mut BotMind) -> Option<Orders> {
        let cover = bed_cover(self.map(), team);
        let mut at = (mind.step >> COVER_SHIFT) as usize;
        while at < cover.len() && world::get_block(pos(cover[at].0)) != AIR {
            at += 1;
        }
        if at < cover.len() && mind.cell == Some(cover[at].0) && now >= mind.until {
            // this one does not go: the next
            at += 1;
        }
        mind.step = (mind.step & ((1 << COVER_SHIFT) - 1)) | ((at as u32) << COVER_SHIFT);
        let Some(&(cell, stand)) = cover.get(at) else {
            mind.step |= COVERED;
            mind.cell = None;
            return None;
        };
        if mind.cell != Some(cell) {
            mind.cell = Some(cell);
            mind.until = now + CELL_TICKS;
        }
        Some(Orders {
            goal: Some(in_cell(stand)),
            place: Some(pos(cell)),
            ..standing()
        })
    }

    /// The enemy team a bot of `team` goes for: the nearest base still in the round (its bed
    /// standing or its players), the bots spread among those as near.
    fn bot_target(&self, ctx: &Ctx, team: usize, bot: PlayerId) -> Option<usize> {
        let home = self.base(team).centre;
        let apart = |t: usize| {
            let [x, z] = self.base(t).centre;
            (x - home[0]).pow(2) + (z - home[1]).pow(2)
        };
        let standing: Vec<usize> = (0..self.sides.len())
            .filter(|&t| t != team && (self.sides[t].bed || self.standing(ctx, t) > 0))
            .collect();
        let nearest = standing.iter().map(|&t| apart(t)).min()?;
        let nearest: Vec<usize> = standing
            .into_iter()
            .filter(|&t| apart(t) == nearest)
            .collect();
        Some(nearest[(bot_ai::noise(bot) % nearest.len() as u64) as usize])
    }
}
