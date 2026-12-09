//! The Pass's bots: each builds a bridge of its wool straight across the corridor, in the lane
//! of its start, a block after the other from the edge of its base, standing on the last one it
//! laid; the bridge whole (a player's or its own), it runs over it and drops into the other
//! side's goal. A player of the other side within reach is struck first, the sword in hand.
//!
//! Each plays its way, from its id and caution: a defender goes to meet a foe who comes over
//! its half of the corridor, an attacker only strikes one at hand; some bridges turn a block
//! aside once on the way (a step laid to the side), as a person's seldom run straight; and now
//! and then a bot walks to the edge without sneaking and may fall, or stops a moment before it
//! runs for the goal.

use common::{BASE_NEAR, CORRIDOR_HALF_Z, FLOOR_Y, GOAL_FAR, GOAL_NEAR, KEYSTONE};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{Passes, Step};

/// How near a player of the other side must be for a bot to strike it rather than build; how
/// near a defender goes to meet one on its half of the corridor.
const STRIKE_REACH: f32 = 2.8;
const DEFEND_REACH: f32 = 10.0;
/// What `BotMind::step` holds, for the block it lays (`BotMind::cell`): it sneaks to the edge,
/// or walks there carelessly.
const CAREFUL: u32 = 0;
const CARELESS: u32 = 1;
/// The salts of the leanings (`bot_ai::leaning`) and of the draws (`bot_ai::roll`).
const DEFENDER: u64 = 0xBA01;
const CROOKED: u64 = 0xBA02;
const KINK_AT: u64 = 0xBA03;
const KINK_SIDE: u64 = 0xBA04;
const SLIP: u64 = 0xBA11;
const PAUSE: u64 = 0xBA12;

impl Passes {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let Some(index) = self.index_of(bot) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let fighter = &self.fighters[index];
        let (side, penned) = (fighter.side, fighter.penned.is_some());
        let feet = bot_ai::feet(ctx, bot);
        let (Some(feet), Step::Running, false) = (feet, self.step, penned) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let other = 1 - side;
        // a foe at hand: the sword
        let foes = self
            .fighters
            .iter()
            .filter(|f| f.side != side && f.penned.is_none() && ctx.is_alive(f.player))
            .map(|f| f.player)
            .collect::<Vec<_>>();
        // a defender meets a foe come over its half of the corridor
        let defender = bot_ai::leaning(bot, DEFENDER) < 0.25 + 0.3 * ctx.temper(bot).caution;
        let on_my_half = |at: Vec3| common::u_of(side, at.x.floor() as i32) >= 0;
        let reach = |foe: PlayerId, far: f32| {
            far <= STRIKE_REACH
                || (defender
                    && far <= DEFEND_REACH
                    && ctx.host.position(foe).is_some_and(on_my_half))
        };
        if let Some((foe, _)) =
            bot_ai::nearest(ctx, feet, foes, bot).filter(|&(foe, far)| reach(foe, far))
        {
            ctx.host.select_slot(bot, 0);
            ctx.host.order_bot(bot, &bot_ai::hunt(foe));
            return;
        }
        ctx.host.select_slot(bot, 1);
        // its lane: the z of its start
        let (start, _) = common::start(side, fighter.index, fighter.of);
        let lane = (start[2].floor() as i32).clamp(-CORRIDOR_HALF_Z + 1, CORRIDOR_HALF_Z - 1);
        let bridge = bridge(bot, side, lane);
        let end_lane = bridge.last().map_or(lane, |&(_, z)| z);
        let hole = bridge
            .into_iter()
            .find(|&(x, z)| world::get_block(pos(x, z)) == AIR && [x, FLOOR_Y, z] != KEYSTONE);
        let now = ctx.elapsed_ticks();
        let mut mind: BotMind = ctx.mind(bot);
        let orders = match hole {
            // the next block of the bridge, laid from the edge of the one before it: it walks
            // at the hole sneaking, which stops it at the edge, its eyes over the void, from
            // where it sees the face it lays the block against; now and then it forgets to
            Some((x, z)) => {
                let cell = [x, FLOOR_Y, z];
                if mind.cell != Some(cell) {
                    mind.cell = Some(cell);
                    let slips = bot_ai::roll(ctx, bot, SLIP) < 0.03 * slip_chance(ctx, bot);
                    mind.step = if slips { CARELESS } else { CAREFUL };
                    mind.until = 0;
                }
                Orders {
                    goal: Some(bot_ai::on_top(cell)),
                    place: Some(pos(x, z)),
                    sneak: mind.step == CAREFUL,
                    ..standing()
                }
            }
            None => {
                // over the bridge, then straight into the goal at the back of the other base
                let lane = end_lane;
                let far_end = bot_ai::on_top([common::x_of(other, BASE_NEAR), FLOOR_Y, lane]);
                let past = common::u_of(other, feet.x.floor() as i32) >= BASE_NEAR;
                if mind.cell.is_some() {
                    // the bridge whole: a moment, maybe, before the run
                    mind.cell = None;
                    mind.until = now + bot_ai::hesitation(ctx, bot, PAUSE).unwrap_or(0);
                }
                if now < mind.until {
                    Orders {
                        look_at: Some(far_end),
                        ..standing()
                    }
                } else if past || bot_ai::across(feet, far_end) < 0.8 {
                    let u = (GOAL_NEAR + GOAL_FAR) / 2;
                    let goal = bot_ai::on_top([common::x_of(other, u), FLOOR_Y, 0]);
                    Orders {
                        direct: true,
                        ..bot_ai::go_to(goal, true)
                    }
                } else {
                    bot_ai::go_to(far_end, true)
                }
            }
        };
        ctx.set_mind(bot, mind);
        ctx.host.order_bot(bot, &orders);
    }
}

/// How much more than an average player the bot `bot` slips: a weak, tilted or tired one more.
fn slip_chance(ctx: &Ctx, bot: PlayerId) -> f32 {
    let temper = ctx.temper(bot);
    (1.0 - temper.skill) + temper.tilt + 0.5 * temper.fatigue
}

/// The bridge of the bot `bot` of `side` from the lane `lane` (`common::bridge`): straight
/// across, or for a crooked one turning a block aside once, somewhere in its middle half.
fn bridge(bot: PlayerId, side: usize, lane: i32) -> Vec<(i32, i32)> {
    let crooked = bot_ai::leaning(bot, CROOKED) < 0.4;
    let turn = crooked.then(|| {
        let at = bot_ai::leaning(bot, KINK_AT);
        let aside = if bot_ai::leaning(bot, KINK_SIDE) < 0.5 {
            -1
        } else {
            1
        };
        (at, aside)
    });
    common::bridge(side, lane, turn)
}

fn pos(x: i32, z: i32) -> BlockPos {
    bot_ai::cell(x, FLOOR_Y, z)
}
