//! The Maze's bots: each runs the normal line of each section, platform after platform: a run-up
//! from the far side of the one it stands on, then a jump at its edge (`bot_ai::leap`); one that falls is brought back to its checkpoint by the race
//! and goes on from there. A bot finished stands at the finish.

use common::{Line, Platform, FINISH};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::standing;
use rustcraft_modapi::prelude::*;

use crate::Maze;

impl Maze {
    /// The platforms a bot runs, the start first and the finish last: the normal lines.
    fn route(&self) -> Vec<Platform> {
        let mut route = vec![self.course.checkpoint(0)];
        for section in 0..FINISH {
            route.extend(self.course.line(section, Line::Normal).into_iter().skip(1));
        }
        route
    }

    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let Some(feet) = bot_ai::feet(ctx, bot) else {
            return;
        };
        let route = self.route();
        let at = [feet.x, feet.y, feet.z];
        let mut mind: BotMind = ctx.mind(bot);
        // on a platform of the route: the next one is its goal (after a fall, the checkpoint it
        // is back on tells where it is)
        let here = route.iter().rposition(|platform| platform.zone_holds(at));
        if let Some(here) = here {
            if mind.step != here as u32 + 1 {
                // a new platform: a run-up first
                mind.step = here as u32 + 1;
                mind.cell = None;
            }
        }
        let orders = match (here.map(|i| route[i]), route.get(mind.step as usize)) {
            (Some(from), Some(next)) if mind.cell.is_none() => {
                // its run-up: back to the far side of its platform, away from the next one
                let [fx, fy, fz] = from.top();
                let [nx, _, nz] = next.top();
                let (dx, dz) = (nx - fx, nz - fz);
                let length = (dx * dx + dz * dz).sqrt().max(0.01);
                let back = (from.half as f32 - 0.3).max(0.0);
                let start = bot_ai::v(fx - dx / length * back, fy, fz - dz / length * back);
                if bot_ai::across(feet, start) < 0.5 || back == 0.0 {
                    mind.cell = Some([mind.step as i32, 0, 0]);
                }
                bot_ai::go_to(start, false)
            }
            (_, Some(next)) => {
                let from = here.map_or(feet, |i| bot_ai::v_of(route[i].top()));
                bot_ai::leap(feet, landing(next, from))
            }
            (_, None) => standing(),
        };
        ctx.set_mind(bot, mind);
        ctx.host.order_bot(bot, &orders);
    }
}

/// Where a bot coming from `from` lands on `platform`: its nearest point, a little inside its
/// edge, for the shortest jump.
fn landing(platform: &Platform, from: Vec3) -> Vec3 {
    let [cx, y, cz] = platform.top();
    let inset = (platform.half as f32 + 0.5 - 0.6).max(0.0);
    bot_ai::v(
        from.x.clamp(cx - inset, cx + inset),
        y,
        from.z.clamp(cz - inset, cz + inset),
    )
}
