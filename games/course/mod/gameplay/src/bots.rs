//! The Maze's bots: each runs a line of each section, platform after platform: a run-up from
//! the far side of the one it stands on, then a jump at its edge (`bot_ai::leap`); one that falls
//! is brought back to its checkpoint by the race and goes on from there. A bot finished stands at
//! the finish.
//!
//! Each runs as bold as it is: a daring one (its leaning, its confidence and skill, less its
//! caution) takes the expert line of a section, the single purple blocks, letting go of the
//! sprint over its short drops (`common::sprint_overshoots`, on the expert line only), and after two falls in a section
//! keeps to its normal line. As a person, it stops a moment now and then before a jump, and now
//! and then jumps without its run-up.

use common::{sprint_overshoots, Line, Platform, FINISH};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::Maze;

/// The falls in a section after which a bot leaves its expert line.
const EXPERT_FALLS: u32 = 2;
/// How daring a bot must be to take an expert line.
const DARING: f32 = 0.55;
/// The salts of the leanings (`bot_ai::leaning`) and of the draws (`bot_ai::roll`).
const BOLD: u64 = 0xC001;
const BOLD_HERE: u64 = 0xC002;
const PAUSE: u64 = 0xC011;
const NO_RUN_UP: u64 = 0xC012;

/// What `BotMind::cell` holds once the run-up is done: the platform it jumps to, and whether it
/// waits until `BotMind::until` first.
const RUN_UP_DONE: i32 = 0;

impl Maze {
    /// The line the bot `bot` runs in `section`: the expert one if it dares, and has not fallen
    /// from it twice.
    fn line_of(&self, ctx: &Ctx, bot: PlayerId, section: usize) -> Line {
        let falls = self
            .bot_falls
            .iter()
            .find(|&&(of, at, _)| of == bot && at == section)
            .map_or(0, |&(_, _, falls)| falls);
        let temper = ctx.temper(bot);
        let daring = 0.5 * bot_ai::leaning(bot, BOLD)
            + 0.15 * bot_ai::leaning(bot, BOLD_HERE ^ section as u64)
            + 0.3 * temper.confidence
            + 0.4 * temper.skill
            - 0.3 * temper.caution;
        match daring > DARING && falls < EXPERT_FALLS {
            true => Line::Expert,
            false => Line::Normal,
        }
    }

    /// The platforms the bot `bot` runs, the start first and the finish last.
    fn route(&self, ctx: &Ctx, bot: PlayerId) -> Vec<Platform> {
        let mut route = vec![self.course.checkpoint(0)];
        for section in 0..FINISH {
            let line = self.line_of(ctx, bot, section);
            route.extend(self.course.line(section, line).into_iter().skip(1));
        }
        route
    }

    /// A fall of the bot `bot` in `section`.
    fn fell(&mut self, bot: PlayerId, section: usize) {
        match self
            .bot_falls
            .iter_mut()
            .find(|(of, at, _)| *of == bot && *at == section)
        {
            Some((_, _, falls)) => *falls += 1,
            None => self.bot_falls.push((bot, section, 1)),
        }
    }

    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let Some(feet) = bot_ai::feet(ctx, bot) else {
            return;
        };
        let now = ctx.elapsed_ticks();
        let mut route = self.route(ctx, bot);
        let at = [feet.x, feet.y, feet.z];
        let mut mind: BotMind = ctx.mind(bot);
        // on a platform of the route: the next one is its goal (after a fall, the checkpoint it
        // is back on tells where it is)
        let mut here = route.iter().rposition(|platform| platform.zone_holds(at));
        if let Some(i) = here {
            if i + 1 < mind.step as usize && route[i].checkpoint() {
                // back on a checkpoint behind: it fell in the section it was in
                if let Some(from) = route.get(mind.step as usize - 1) {
                    self.fell(bot, from.section);
                }
                route = self.route(ctx, bot);
                here = route.iter().rposition(|platform| platform.zone_holds(at));
                mind.step = 0;
            }
        }
        if let Some(here) = here {
            if mind.step != here as u32 + 1 {
                // a new platform: a run-up first, or now and then none
                mind.step = here as u32 + 1;
                mind.cell = None;
                mind.until = 0;
                if bot_ai::blunders(ctx, bot, NO_RUN_UP) && bot_ai::blunders(ctx, bot, !NO_RUN_UP) {
                    mind.cell = Some([mind.step as i32, RUN_UP_DONE, 0]);
                }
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
                    mind.cell = Some([mind.step as i32, RUN_UP_DONE, 0]);
                    // a moment before the jump, on a platform wide enough to stand on at ease
                    if back > 0.0 {
                        mind.until = now + bot_ai::hesitation(ctx, bot, PAUSE).unwrap_or(0);
                    }
                }
                bot_ai::go_to(start, false)
            }
            (_, Some(next)) if now < mind.until => Orders {
                look_at: Some(bot_ai::v_of(next.top())),
                ..standing()
            },
            (_, Some(next)) => {
                let from = here.map_or(feet, |i| bot_ai::v_of(route[i].top()));
                let leap = bot_ai::leap(feet, landing(next, from));
                // a short drop that a held sprint overshoots: it lets go of the key
                let brake = next.line == Some(Line::Expert)
                    && here.is_some_and(|i| sprint_overshoots(&route[i], next));
                Orders {
                    sprint: leap.sprint && !brake,
                    ..leap
                }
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
