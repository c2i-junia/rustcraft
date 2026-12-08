//! The Cage's bots: while the players choose, each walks to the pedestal of a kit to fight up
//! close with (the blade or the shield), as its style and its caution have it, and now and then
//! first to the other one; in the fight it goes after a player of another side in sight, not
//! always the nearest, the one who put it out last round first if it holds grudges, and holds
//! the zone at the centre while no one is near (some keep to it). It stops a moment before a new
//! foe as a person sizes it up, thinks slower the weaker it is, and backs off toward the middle
//! once it took many hits, the more careful the sooner.

use common::{Kit, FLOOR_Y, HALF};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::{Ctx, TICKS_PER_SECOND};
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{Cages, Step};

/// How far a bot sees a foe to go after it, in blocks; farther, it goes to the zone. A keeper of
/// the zone looks only so far, and one after its grudge farther.
const SIGHT: f32 = 12.0;
const KEEPER_SIGHT: f32 = 6.0;
const GRUDGE_SIGHT: f32 = 16.0;
/// How often a bot chooses its foe again, in ticks: a good one as often as the first, a weak
/// one as the second.
const THINK_TICKS: (u64, u64) = (14, 30);
/// What `BotMind::step` holds: the bot goes after its foe or to the zone, backs off, or sizes
/// up a new foe.
const HUNT: u32 = 0;
const BACK_OFF: u32 = 1;
const SIZE_UP: u32 = 2;
/// The salts of the leanings (`bot_ai::leaning`) and of the draws (`bot_ai::roll`).
const BLADE_LOVER: u64 = 0xA001;
const FICKLE: u64 = 0xA002;
const KEEPER: u64 = 0xA003;
const GRUDGE: u64 = 0xA004;
const SPOT: u64 = 0xA005;
const PICK: u64 = 0xA101;
const PAUSE: u64 = 0xA102;

impl Cages {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let Some(index) = self.index_of(bot) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let (side, down, hits) = {
            let f = &self.fighters[index];
            (f.side, f.down, f.hits)
        };
        let Some(feet) = bot_ai::feet(ctx, bot) else {
            return;
        };
        let orders = match self.step {
            Step::Choose(until) if !down => {
                let kit = kit_of(ctx, bot, until);
                let base = common::base_of(side);
                bot_ai::go_to(bot_ai::on_top(common::pedestal(base, kit)), false)
            }
            Step::Fight if !down => self.fight_orders(ctx, bot, side, hits, feet),
            _ => standing(),
        };
        ctx.host.order_bot(bot, &orders);
    }

    /// In the fight: a foe in sight, or the zone; backing off once hit too often.
    fn fight_orders(
        &self,
        ctx: &mut Ctx,
        bot: PlayerId,
        side: usize,
        hits: u32,
        feet: Vec3,
    ) -> Orders {
        let now = ctx.elapsed_ticks();
        let temper = ctx.temper(bot);
        let mut mind: BotMind = ctx.mind(bot);
        let foes = self
            .fighters
            .iter()
            .filter(|f| f.side != side && !f.down && ctx.is_alive(f.player))
            .map(|f| f.player)
            .collect::<Vec<_>>();
        let target_gone = mind.target.is_none_or(|target| !foes.contains(&target));
        if target_gone || now >= mind.until {
            let before = mind.target;
            mind.target = self.choose_foe(ctx, bot, feet, &foes);
            let (fast, slow) = THINK_TICKS;
            let think = slow - ((slow - fast) as f32 * temper.skill.clamp(0.0, 1.0)) as u64;
            mind.until = now + think;
            // the knock back grows with each hit (15 % a hit): health as a careful player
            // feels it
            let felt = 20u32.saturating_sub(hits * 2);
            mind.step = if mind.target.is_some() && bot_ai::backs_off(ctx, bot, felt) {
                BACK_OFF
            } else if mind.target.is_some() && mind.target != before {
                match bot_ai::hesitation(ctx, bot, PAUSE) {
                    Some(ticks) => {
                        mind.until = now + ticks;
                        SIZE_UP
                    }
                    None => HUNT,
                }
            } else {
                HUNT
            };
        }
        ctx.set_mind(bot, mind);
        let zone = || {
            // the zone, a little off its middle so that bots do not stand in each other
            let off = (bot_ai::leaning(bot, SPOT) - 0.5) * 1.2;
            bot_ai::v(0.5 + off, (FLOOR_Y + 1) as f32, 0.5 - off)
        };
        match (mind.target, mind.step) {
            (Some(foe), BACK_OFF) => match ctx.host.position(foe) {
                // cornered, it fights back
                Some(at) if bot_ai::distance(feet, at) < 2.5 => bot_ai::hunt(foe),
                Some(at) => bot_ai::go_to(away(feet, at), true),
                None => bot_ai::go_to(zone(), true),
            },
            // it watches the foe come, a step from where it stands
            (Some(foe), SIZE_UP) => Orders {
                look_at: ctx.host.position(foe),
                ..standing()
            },
            (Some(foe), _) => bot_ai::hunt(foe),
            (None, _) => bot_ai::go_to(zone(), true),
        }
    }

    /// The foe the bot `bot` goes after: the one who put it out last round, if it holds grudges
    /// and sees it; else one in sight, mostly the nearest.
    fn choose_foe(
        &self,
        ctx: &Ctx,
        bot: PlayerId,
        feet: Vec3,
        foes: &[PlayerId],
    ) -> Option<PlayerId> {
        let grudge = self
            .grudges
            .iter()
            .find(|(of, _)| *of == bot)
            .map(|&(_, by)| by)
            .filter(|by| foes.contains(by))
            .filter(|_| bot_ai::leaning(bot, GRUDGE) < 0.5 + 0.4 * ctx.temper(bot).tilt);
        if let Some(by) = grudge {
            let near = ctx
                .host
                .position(by)
                .is_some_and(|at| bot_ai::distance(feet, at) <= GRUDGE_SIGHT);
            if near {
                return Some(by);
            }
        }
        let sight = if bot_ai::leaning(bot, KEEPER) < 0.25 {
            KEEPER_SIGHT
        } else {
            SIGHT
        };
        bot_ai::pick_target(ctx, bot, feet, foes.iter().copied(), PICK)
            .filter(|&(_, far)| far <= sight)
            .map(|(foe, _)| foe)
    }
}

/// The kit of the bot `bot`, choosing until the tick `until`: the blade more often for a bold
/// one, the shield for a careful one, as its style leans; a fickle one walks first to the other
/// pedestal, and turns back with time to spare.
fn kit_of(ctx: &Ctx, bot: PlayerId, until: u64) -> Kit {
    let caution = ctx.temper(bot).caution;
    let blade = bot_ai::leaning(bot, BLADE_LOVER) < 0.85 - 0.5 * caution;
    let fickle = bot_ai::leaning(bot, FICKLE) < 0.2;
    let left = until.saturating_sub(ctx.now());
    let first_thought = fickle && left > common::CHOOSE_SECS * TICKS_PER_SECOND * 2 / 3;
    match blade != first_thought {
        true => Kit::Blade,
        false => Kit::Shield,
    }
}

/// Where a bot backs off to from a foe at `foe`: a few blocks away from it, but toward the
/// middle of the floor rather than its edge.
fn away(feet: Vec3, foe: Vec3) -> Vec3 {
    let (dx, dz) = (feet.x - foe.x, feet.z - foe.z);
    let length = (dx * dx + dz * dz).sqrt().max(0.1);
    let (x, z) = (feet.x + dx / length * 3.0, feet.z + dz / length * 3.0);
    // halfway back to the middle, and well inside the rim
    let room = (HALF - 2) as f32;
    let x = ((x + 0.5) / 2.0).clamp(-room, room);
    let z = ((z + 0.5) / 2.0).clamp(-room, room);
    bot_ai::v(x, (FLOOR_Y + 1) as f32, z)
}
