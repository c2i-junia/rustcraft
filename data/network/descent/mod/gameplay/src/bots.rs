//! The Descent's bots: companions of the cordée. Each keeps near the nearest player who is not
//! a bot, on its feet, and strikes the mobs of the level (the guardian first) that come within
//! its sight; at the camp it stands where that player stands, on the rope or on the well, so
//! the choice stays the players'. With every player fallen, it stands on the brazier to bring
//! one back. A bot fallen waits in the cairn like anyone.

use rustcraft_minigame_kit::bot_ai;
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{Descent, Step};

/// How far a bot sees a mob to go and strike it, and how near it keeps to its player.
const SIGHT: f32 = 10.0;
const NEAR: f32 = 2.5;

impl Descent {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let feet = bot_ai::feet(ctx, bot);
        let (Some(feet), false) = (feet, self.is_fallen(bot)) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        // a mob in sight: the guardian, else the nearest of the hall
        let guardian = self.fight.as_ref().map(|fight| fight.mob());
        let mobs = guardian
            .into_iter()
            .chain(self.mobs.iter().map(|&(hi, lo)| MobId { hi, lo }));
        let prey = mobs
            .filter_map(|mob| Some((mob, mobs::position(mob)?)))
            .map(|(mob, at)| (mob, at, bot_ai::distance(feet, at)))
            .filter(|&(_, _, far)| far <= SIGHT)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let (Some((_, at, _)), true) = (prey, self.step != Step::Camp) {
            let aim = bot_ai::v(at.x, at.y + 0.8, at.z);
            let orders = Orders {
                goal: Some(at),
                sprint: true,
                look_at: Some(aim),
                strike: true,
                ..standing()
            };
            ctx.host.order_bot(bot, &orders);
            return;
        }
        // its player: the nearest one on its feet who is not a bot
        let players = self
            .cordee
            .iter()
            .filter(|r| !r.fallen && !ctx.is_bot(r.player))
            .map(|r| r.player)
            .collect::<Vec<_>>();
        let leader = bot_ai::nearest(ctx, feet, players, bot)
            .and_then(|(player, _)| bot_ai::feet(ctx, player));
        // every player down: the brazier beside the cairn brings the first back
        let all_down = !self.cordee.is_empty()
            && self
                .cordee
                .iter()
                .filter(|r| !ctx.is_bot(r.player))
                .all(|r| r.fallen);
        if all_down && self.step != Step::Camp {
            let [x0, z0, x1, z1] = common::BRAZIER;
            let pad = common::world_feet(self.level, [(x0 + x1) / 2, 1, (z0 + z1) / 2]);
            ctx.host
                .order_bot(bot, &bot_ai::go_to(bot_ai::v_of(pad), true));
            return;
        }
        let orders = match leader {
            // at the camp, on the very spot of its choice
            Some(at) if self.step == Step::Camp => bot_ai::go_to(at, false),
            Some(at) if bot_ai::distance(feet, at) > NEAR => bot_ai::go_to(at, true),
            _ => standing(),
        };
        ctx.host.order_bot(bot, &orders);
    }
}
