//! Collapse's bots: they keep moving over snow still whole, away from what crumbles and from
//! the edge, and dig the snow under a player near them.

use common::FLOORS;
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{pos, Floor, Step};

/// How far a bot looks for its next cell, in blocks across, and how often it chooses one, in
/// ticks: the snow it stands on falls a second after it stepped on it.
const REACH: i32 = 5;
const THINK_TICKS: u64 = 12;
/// How near a player must be for a bot to dig under it, from its eyes to the cell.
const DIG_REACH: f32 = 4.0;

impl Floor {
    /// Whether the cell `cell` of a floor is snow that does not crumble yet.
    fn sound(&self, cell: [i32; 3]) -> bool {
        world::get_block(pos(cell)) == self.blocks.snow
            && !self.crumbling.iter().any(|(other, _)| *other == cell)
            && world::get_block(pos([cell[0], cell[1] + 1, cell[2]])) == AIR
            && world::get_block(pos([cell[0], cell[1] + 2, cell[2]])) == AIR
    }

    /// The next cell of `bot`, whose feet are on the floor `floor` over `here`: sound snow a few
    /// blocks away, with sound snow around it, nearer the middle of the floor than its edge.
    fn next_cell(&self, bot: PlayerId, now: u64, floor: i32, here: [i32; 3]) -> Option<[i32; 3]> {
        let mut best = None;
        let mut best_score = f32::MIN;
        for dx in -REACH..=REACH {
            for dz in -REACH..=REACH {
                let far = ((dx * dx + dz * dz) as f32).sqrt();
                if !(2.0..=REACH as f32 + 0.5).contains(&far) {
                    continue;
                }
                let cell = [here[0] + dx, floor, here[2] + dz];
                if !self.sound(cell) {
                    continue;
                }
                let around = [[1, 0], [-1, 0], [0, 1], [0, -1]]
                    .iter()
                    .filter(|[x, z]| self.sound([cell[0] + x, floor, cell[2] + z]))
                    .count() as f32;
                let edge = ((cell[0] * cell[0] + cell[2] * cell[2]) as f32).sqrt();
                let seed = bot ^ now.rotate_left(17) ^ ((cell[0] as u64) << 32) ^ cell[2] as u64;
                let score = around * 2.0 - edge * 0.35 + bot_ai::chance(seed) * 3.0;
                if score > best_score {
                    best_score = score;
                    best = Some(cell);
                }
            }
        }
        best
    }

    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let up = self.runners.iter().any(|r| r.player == bot && !r.out);
        let feet = bot_ai::feet(ctx, bot);
        // the floor it stands on, none in the air
        let floor = feet.and_then(|feet| {
            FLOORS
                .iter()
                .copied()
                .find(|&y| feet.y >= y as f32 + 0.9 && feet.y <= y as f32 + 1.2)
        });
        let (Some(feet), Some(floor), true, Step::Running) = (feet, floor, up, self.step) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let now = ctx.elapsed_ticks();
        let here = [feet.x.floor() as i32, floor, feet.z.floor() as i32];
        let mut mind: BotMind = ctx.mind(bot);
        let status = ctx.host.bot_status(bot);
        let goal_lost = mind.cell.is_none_or(|cell| !self.sound(cell));
        let think = goal_lost
            || now >= mind.until
            || status.is_some_and(|status| status.arrived || status.stuck);
        if think {
            mind.cell = self.next_cell(bot, now, floor, here);
            mind.until = now + THINK_TICKS;
        }
        // dig under a player near, once in a while
        let eyes = bot_ai::v(feet.x, feet.y + 1.6, feet.z);
        let others = self
            .runners
            .iter()
            .filter(|r| !r.out && r.player != bot)
            .map(|r| r.player)
            .collect::<Vec<_>>();
        let dig = bot_ai::nearest(ctx, eyes, others, bot)
            .filter(|_| (now / 30 + bot).is_multiple_of(2))
            .and_then(|(prey, _)| bot_ai::feet(ctx, prey))
            .filter(|prey| (prey.y - (floor as f32 + 1.0)).abs() < 0.3)
            .map(|prey| [prey.x.floor() as i32, floor, prey.z.floor() as i32])
            .filter(|&cell| {
                world::get_block(pos(cell)) == self.blocks.snow
                    && bot_ai::distance(eyes, bot_ai::on_top(cell)) <= DIG_REACH
            });
        let orders = Orders {
            goal: mind.cell.map(bot_ai::on_top),
            sprint: true,
            mine: dig.map(pos),
            ..standing()
        };
        ctx.host.order_bot(bot, &orders);
        ctx.set_mind(bot, mind);
    }
}
