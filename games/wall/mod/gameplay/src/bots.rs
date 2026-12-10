//! The Wall's bots: each looks at the next wall coming at it and walks to the hole of it nearest
//! across, down into the trench or up on the step when the hole is there; with no wall coming,
//! it keeps to the middle of the platform.
//!
//! As a person, it reads each wall late, the weaker the later, and does not always choose
//! well: now and then it makes first for a hole farther off, or for the false slot of a decoy
//! too low to get through, and turns to the true hole once the wall is near, in time for most
//! (a good one sees it earlier; a weak one may be caught).

use common::{Lane, Wall, FLOOR_Y, HALF_LENGTH};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::{Ctx, TICKS_PER_SECOND};
use rustcraft_modapi::bots::standing;
use rustcraft_modapi::prelude::*;

use crate::{Step, TheWall};

/// What `BotMind::step` holds, for the wall it read (`BotMind::cell`): its plan, the hole
/// nearest, another hole first, or the false slot first.
const NEAREST: u32 = 0;
const OTHER_FIRST: u32 = 1;
const FALSE_FIRST: u32 = 2;
/// The ticks a bot takes to read a wall: a good one the first, a weak one the second.
const READ_TICKS: (f32, f32) = (2.0, 14.0);
/// A sprint, in blocks a tick, and the ticks a bot keeps to spare when it turns to the true
/// hole: a weak one the first, a good one the second.
const SPRINT_PER_TICK: f32 = 5.6 / 20.0;
const SPARE_TICKS: (f32, f32) = (2.0, 14.0);
/// The salts of the draws (`bot_ai::roll`).
const WRONG: u64 = 0x3A11;
const FOOLED: u64 = 0x3A12;
const PAUSE: u64 = 0x3A13;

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
        self.holes(wall)
            .into_iter()
            .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
    }

    /// Every place a player gets through `wall`, as [`hole`](Self::hole).
    fn holes(&self, wall: &Wall) -> Vec<(f32, i32)> {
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
            .collect()
    }

    /// A slot of `wall` that looks a way through from afar and is not: open at the feet, shut
    /// at the head, off the lane's trench; the one nearest `x`.
    fn false_slot(&self, wall: &Wall, x: f32) -> Option<(f32, i32)> {
        let trench = self
            .lane
            .filter(|(lane, _, _)| *lane == Lane::Trench)
            .map(|(_, x0, x1)| x0..x1);
        wall.columns(self.half)
            .iter()
            .enumerate()
            .filter_map(|(c, rows)| {
                let bx = c as i32 - self.half;
                let dug = trench.as_ref().is_some_and(|range| range.contains(&bx));
                (bx.abs() < self.half && !dug && rows[0].is_none() && rows[1].is_some())
                    .then_some((bx as f32 + 0.5, FLOOR_Y + 1))
            })
            .min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs()))
    }

    /// Where the bot `bot` makes for through `wall`, reading it as a person: late, and now and
    /// then wrong first. None while it has not read it: it keeps on where it went.
    fn read(&self, ctx: &mut Ctx, bot: PlayerId, wall: &Wall, feet: Vec3) -> Option<(f32, i32)> {
        let now = ctx.elapsed_ticks();
        let skill = ctx.temper(bot).skill.clamp(0.0, 1.0);
        let mut mind: BotMind = ctx.mind(bot);
        // a wall is known by where it set out from
        let key = [wall.from_z(), wall.dir, 0];
        if mind.cell != Some(key) {
            mind.cell = Some(key);
            let (fast, slow) = READ_TICKS;
            let read = slow - (slow - fast) * skill;
            let pause = bot_ai::hesitation(ctx, bot, PAUSE).unwrap_or(0).min(8);
            mind.until = now + read as u64 + pause;
            mind.step = if bot_ai::blunders(ctx, bot, FOOLED) {
                FALSE_FIRST
            } else if bot_ai::blunders(ctx, bot, WRONG) {
                OTHER_FIRST
            } else {
                NEAREST
            };
            ctx.set_mind(bot, mind);
        }
        if now < mind.until {
            return None;
        }
        let nearest = self.hole(wall, feet.x)?;
        let first = match mind.step {
            FALSE_FIRST => self.false_slot(wall, feet.x),
            OTHER_FIRST => {
                let mut holes = self.holes(wall);
                holes.sort_by(|a, b| (a.0 - feet.x).abs().total_cmp(&(b.0 - feet.x).abs()));
                holes
                    .into_iter()
                    .find(|hole| (hole.0 - nearest.0).abs() >= 2.0)
            }
            _ => None,
        };
        let Some(first) = first else {
            return Some(nearest);
        };
        // it turns to the true hole while it can still get there, with ticks to spare as it is
        // good
        let ahead = (feet.z - (wall.z as f32 + 0.5)) * wall.dir as f32;
        let wall_ticks = ahead.max(0.0) * TICKS_PER_SECOND as f32 / common::speed(self.level());
        let run_ticks = (nearest.0 - feet.x).abs() / SPRINT_PER_TICK;
        let (least, most) = SPARE_TICKS;
        if wall_ticks <= run_ticks + least + (most - least) * skill {
            let mut mind = ctx.mind(bot);
            mind.step = NEAREST;
            ctx.set_mind(bot, mind);
            return Some(nearest);
        }
        Some(first)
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
        let coming = self.coming(feet).cloned();
        let read = match &coming {
            Some(wall) if self.hole(wall, feet.x).is_some() => {
                match self.read(ctx, bot, wall, feet) {
                    Some(hole) => Some(hole),
                    // not read yet: on where it went
                    None => {
                        let goal = ctx.mind(bot).goal.map(bot_ai::v_of);
                        let orders = match goal {
                            Some(goal) => bot_ai::go_to(goal, true),
                            None => standing(),
                        };
                        ctx.host.order_bot(bot, &orders);
                        return;
                    }
                }
            }
            _ => None,
        };
        let goal = match read {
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
        let mut mind = ctx.mind(bot);
        mind.goal = Some([goal.x, goal.y, goal.z]);
        ctx.set_mind(bot, mind);
        ctx.host.order_bot(bot, &bot_ai::go_to(goal, true));
    }
}
