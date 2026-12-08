//! The Descent's bots: companions of the cordée. Each keeps near the nearest player who is not
//! a bot, on its feet, and strikes the mobs of the level (the guardian first) that come within
//! its sight; at the camp it stands where that player stands, on the rope or on the well, so
//! the choice stays the players'. With every player fallen, it stands on the brazier to bring
//! one back. A bot fallen waits in the cairn like anyone.
//!
//! Each has its way: while its player has not chosen at the camp, a bot waits on the pad it
//! would choose, the well for a bold one with little to lose, the rope for a careful one or
//! with much loot carried, and follows its player once it stands on one; a greedy one goes for
//! the relics and embers near its player when no mob is in sight; and a careful one at low
//! health stops striking and keeps by its player.

use common::LEVEL_DEFS;
use rustcraft_minigame_kit::bot_ai;
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{Descent, Step};

/// How far a bot sees a mob to go and strike it, and how near it keeps to its player.
const SIGHT: f32 = 10.0;
const NEAR: f32 = 2.5;
/// How far from its player a greedy bot goes for a relic or an ember.
const PICKUP_REACH: f32 = 8.0;
/// The loot past which a bot grows careful of the well (it may lose it all down there).
const MUCH_LOOT: f32 = 60.0;
/// The salts of the leanings (`bot_ai::leaning`).
const GREEDY: u64 = 0xDE01;
const BOLD: u64 = 0xDE02;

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
        // a careful one hurt keeps by its player
        let hurt = players::health(bot).is_some_and(|health| bot_ai::backs_off(ctx, bot, health));
        if let (Some((_, at, _)), true, false) = (prey, self.step != Step::Camp, hurt) {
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
        // a relic or an ember near its player, for a greedy one
        if let (Some(lead), Step::Explore | Step::Guardian, false) = (leader, self.step, hurt) {
            let stuck = ctx.host.bot_status(bot).is_some_and(|status| status.stuck);
            if bot_ai::leaning(bot, GREEDY) < 0.5 && !stuck {
                if let Some(pickup) = self.pickup_near(lead) {
                    ctx.host.order_bot(bot, &bot_ai::go_to(pickup, true));
                    return;
                }
            }
        }
        let orders = match leader {
            // at the camp, on the very spot of its choice once it chose, else on its own pad
            Some(at) if self.step == Step::Camp => match self.pad_of(at) {
                Some(_) => bot_ai::go_to(at, false),
                None => bot_ai::go_to(self.wished_pad(ctx, bot), false),
            },
            Some(at) if bot_ai::distance(feet, at) > NEAR => bot_ai::go_to(at, true),
            _ => standing(),
        };
        ctx.host.order_bot(bot, &orders);
    }

    /// The pad of the camp the feet `at` stand on, the rope or the well.
    fn pad_of(&self, at: Vec3) -> Option<[i32; 4]> {
        let feet = common::local(self.level, [at.x, at.y, at.z]);
        [common::ROPE, common::WELL]
            .into_iter()
            .filter(|&pad| pad != common::WELL || common::has_well(self.level))
            .find(|&pad| common::on_pad(feet, pad))
    }

    /// The middle of the pad the bot `bot` would choose: the well for a bold one with little
    /// loot at stake, else the rope.
    fn wished_pad(&self, ctx: &Ctx, bot: PlayerId) -> Vec3 {
        let caution = ctx.temper(bot).caution;
        let at_stake = (self.loot as f32 / MUCH_LOOT).min(1.0);
        let bold = bot_ai::leaning(bot, BOLD) > 0.3 + 0.5 * caution + 0.3 * at_stake;
        let pad = match bold && common::has_well(self.level) {
            true => common::WELL,
            false => common::ROPE,
        };
        let [x0, z0, x1, z1] = pad;
        bot_ai::v_of(common::world_feet(
            self.level,
            [(x0 + x1) / 2, 1, (z0 + z1) / 2],
        ))
    }

    /// Where to stand to take the nearest relic or ember of the level not taken, within reach
    /// of a player at `lead`: on the floor beside it, on the side of the player.
    fn pickup_near(&self, lead: Vec3) -> Option<Vec3> {
        let def = &LEVEL_DEFS[self.level];
        def.relics
            .iter()
            .chain(&def.embers)
            .enumerate()
            .filter(|&(i, _)| !self.taken.get(i).copied().unwrap_or(true))
            .map(|(_, &[x, _, z])| bot_ai::v_of(common::world_feet(self.level, [x, 1, z])))
            .map(|at| (at, bot_ai::distance(lead, at)))
            .filter(|&(_, far)| far <= PICKUP_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(at, far)| {
                // a block short of it, toward the player
                let back = 1.0 / far.max(1.0);
                bot_ai::v(
                    at.x + (lead.x - at.x) * back,
                    at.y,
                    at.z + (lead.z - at.z) * back,
                )
            })
    }
}
