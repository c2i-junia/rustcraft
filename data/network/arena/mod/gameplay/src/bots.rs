//! The Cage's bots: while the players choose, each walks to the pedestal of a kit to fight up
//! close with (the blade or the shield); in the fight it goes after the nearest player of
//! another side and strikes it, and holds the zone at the centre while no one is near.

use common::{Kit, FLOOR_Y};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{Cages, Step};

/// How far a bot sees a foe to go after it, in blocks; farther, it goes to the zone.
const SIGHT: f32 = 12.0;
/// How often a bot chooses its foe again, in ticks.
const THINK_TICKS: u64 = 20;

impl Cages {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let Some(index) = self.index_of(bot) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let (side, down) = (self.fighters[index].side, self.fighters[index].down);
        let Some(feet) = bot_ai::feet(ctx, bot) else {
            return;
        };
        let orders = match self.step {
            Step::Choose(_) if !down => {
                // the blade or the shield, as the bot is
                let kit = if bot_ai::chance(bot) < 0.6 {
                    Kit::Blade
                } else {
                    Kit::Shield
                };
                let base = common::base_of(side);
                bot_ai::go_to(bot_ai::on_top(common::pedestal(base, kit)), false)
            }
            Step::Fight if !down => self.fight_orders(ctx, bot, side, feet),
            _ => standing(),
        };
        ctx.host.order_bot(bot, &orders);
    }

    /// In the fight: the nearest foe in sight, or the zone.
    fn fight_orders(&self, ctx: &mut Ctx, bot: PlayerId, side: usize, feet: Vec3) -> Orders {
        let now = ctx.elapsed_ticks();
        let mut mind: BotMind = ctx.mind(bot);
        let foes = self
            .fighters
            .iter()
            .filter(|f| f.side != side && !f.down && ctx.is_alive(f.player))
            .map(|f| f.player)
            .collect::<Vec<_>>();
        let target_gone = mind.target.is_none_or(|target| !foes.contains(&target));
        if target_gone || now >= mind.until {
            mind.target = bot_ai::nearest(ctx, feet, foes, bot)
                .filter(|&(_, far)| far <= SIGHT)
                .map(|(foe, _)| foe);
            mind.until = now + THINK_TICKS;
        }
        ctx.set_mind(bot, mind);
        match mind.target {
            Some(foe) => bot_ai::hunt(foe),
            // the zone, a little off its middle so that bots do not stand in each other
            None => {
                let off = (bot_ai::chance(bot ^ 0x2001) - 0.5) * 1.2;
                bot_ai::go_to(bot_ai::v(0.5 + off, (FLOOR_Y + 1) as f32, 0.5 - off), true)
            }
        }
    }
}
