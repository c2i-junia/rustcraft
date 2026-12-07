//! The Wall's bots: each looks at the next wall coming at it and walks to the hole of it nearest
//! across, down into the trench or up on the step when the hole is there; with no wall coming,
//! it keeps to the middle of the platform.

use common::{Lane, Wall, FLOOR_Y, HALF_LENGTH};
use rustcraft_minigame_kit::bot_ai;
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::standing;
use rustcraft_modapi::prelude::*;

use crate::{Step, TheWall};

impl TheWall {
    /// The wall that will pass `feet` next, if one comes.
    fn coming(&self, feet: Vec3) -> Option<&Wall> {
        self.walls
            .iter()
            .map(|wall| (wall, (feet.z - (wall.z as f32 + 0.5)) * wall.dir as f32))
            .filter(|&(_, ahead)| ahead > -0.6)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(wall, _)| wall)
    }

    /// Where a player gets through `wall` across from `x`: the x of the hole nearest, and the
    /// height of its feet there (the floor, the trench, the step).
    fn hole(&self, wall: &Wall, x: f32) -> Option<(f32, i32)> {
        let lane = self.lane.map(|(lane, x0, x1)| (lane, x0..x1));
        let in_lane = |kind: Lane, bx: i32| {
            lane.as_ref()
                .is_some_and(|(lane, range)| *lane == kind && range.contains(&bx))
        };
        wall.columns(self.half)
            .iter()
            .enumerate()
            .filter_map(|(c, rows)| {
                let bx = c as i32 - self.half;
                // the trim is the platform's too, but a step there is near the void
                if bx.abs() >= self.half {
                    return None;
                }
                let feet = if in_lane(Lane::Trench, bx) {
                    rows[0].is_none().then_some(FLOOR_Y)
                } else if in_lane(Lane::Step, bx) {
                    (rows[1].is_none() && rows[2].is_none()).then_some(FLOOR_Y + 2)
                } else {
                    (rows[0].is_none() && rows[1].is_none()).then_some(FLOOR_Y + 1)
                }?;
                Some((bx as f32 + 0.5, feet))
            })
            .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
    }

    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let up = self.runners.iter().any(|r| r.player == bot && !r.out);
        let feet = bot_ai::feet(ctx, bot);
        let (Some(feet), true, Step::Running | Step::Ready(_)) = (feet, up, self.step) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        // it keeps to the middle of the length: room to step aside before a wall
        let z = feet
            .z
            .clamp(-(HALF_LENGTH - 3) as f32, (HALF_LENGTH - 2) as f32);
        let goal = match self.coming(feet).and_then(|wall| self.hole(wall, feet.x)) {
            Some((x, y)) => bot_ai::v(x, y as f32, z),
            None => {
                // the middle, off the lane's trench or step
                let lane = self.lane.map(|(_, x0, x1)| x0..x1);
                let x = (-self.half + 1..self.half)
                    .filter(|bx| !lane.as_ref().is_some_and(|lane| lane.contains(bx)))
                    .min_by_key(|bx| (bx - feet.x.floor() as i32).abs() + bx.abs())
                    .unwrap_or(0);
                bot_ai::v(x as f32 + 0.5, (FLOOR_Y + 1) as f32, 0.5)
            }
        };
        ctx.host.order_bot(bot, &bot_ai::go_to(goal, true));
    }
}
