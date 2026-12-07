//! The Pass's bots: each builds a bridge of its wool straight across the corridor, in the lane
//! of its start, a block after the other from the edge of its base, standing on the last one it
//! laid; the bridge whole (a player's or its own), it runs over it and drops into the other
//! side's goal. A player of the other side within reach is struck first, the sword in hand.

use common::{BASE_NEAR, CORRIDOR_HALF_Z, FLOOR_Y, GOAL_FAR, GOAL_NEAR, KEYSTONE};
use rustcraft_minigame_kit::bot_ai;
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{Passes, Step};

/// How near a player of the other side must be for a bot to strike it rather than build.
const STRIKE_REACH: f32 = 2.8;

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
        if let Some((foe, _)) =
            bot_ai::nearest(ctx, feet, foes, bot).filter(|&(_, far)| far <= STRIKE_REACH)
        {
            ctx.host.select_slot(bot, 0);
            ctx.host.order_bot(bot, &bot_ai::hunt(foe));
            return;
        }
        ctx.host.select_slot(bot, 1);
        // its lane: the z of its start
        let (start, _) = common::start(side, fighter.index, fighter.of);
        let lane = (start[2].floor() as i32).clamp(-CORRIDOR_HALF_Z + 1, CORRIDOR_HALF_Z - 1);
        let step = -common::toward(side);
        let first = common::x_of(side, BASE_NEAR - 1);
        let last = common::x_of(other, BASE_NEAR - 1);
        let hole = (0..=(last - first).abs())
            .map(|i| first + i * step)
            .find(|&x| world::get_block(pos(x, lane)) == AIR && [x, FLOOR_Y, lane] != KEYSTONE);
        let orders = match hole {
            // the next block of the bridge, laid from the edge of the one before it: it walks
            // at the hole sneaking, which stops it at the edge, its eyes over the void, from
            // where it sees the face it lays the block against
            Some(x) => Orders {
                goal: Some(bot_ai::on_top([x, FLOOR_Y, lane])),
                place: Some(pos(x, lane)),
                sneak: true,
                ..standing()
            },
            None => {
                // over the bridge, then straight into the goal at the back of the other base
                let far_end = bot_ai::on_top([common::x_of(other, BASE_NEAR), FLOOR_Y, lane]);
                let past = common::u_of(other, feet.x.floor() as i32) >= BASE_NEAR;
                if past || bot_ai::across(feet, far_end) < 0.8 {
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
        ctx.host.order_bot(bot, &orders);
    }
}

fn pos(x: i32, z: i32) -> BlockPos {
    bot_ai::cell(x, FLOOR_Y, z)
}
