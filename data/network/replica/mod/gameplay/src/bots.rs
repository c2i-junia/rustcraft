//! Replica's bots: each stands before its pad, looks at the model while it shows, then lays its
//! copy a block at a time, from the bottom up, at the pace of a quick player; now and then it
//! lays a wrong colour, and puts it right at its next block. A bot lays its blocks through the
//! game (`world::set_block`, scored as a player's), not from an inventory: aiming at the face
//! of a block for each cell of a model is more than the orders of a bot say.

use common::{Colour, BUILD_LAYERS, SIDE};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{at, pos, Replica, Step};

/// The ticks between two blocks of a bot, at least, and how many more at most.
const PACE_TICKS: u64 = 10;
const PACE_SPREAD: u64 = 8;
/// The chance of a wrong colour at each block.
const MISTAKE: f32 = 0.06;

impl Replica {
    /// The first cell of the copy of `plot` that differs from the model, from the bottom up,
    /// and what it should hold.
    fn next_fix(&self, origin: [i32; 3]) -> Option<([usize; 3], Option<Colour>)> {
        let model = self.model();
        for y in 0..BUILD_LAYERS {
            for z in 0..SIDE {
                for x in 0..SIDE {
                    let cell = [x, y, z];
                    let wanted = model.at(cell);
                    let there = world::get_block(pos(at(origin, cell)));
                    if self.colour(there) != wanted || (wanted.is_none() && there != AIR) {
                        return Some((cell, wanted));
                    }
                }
            }
        }
        None
    }

    /// The orders of the bot `bot` for this tick, and its block when its time comes.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let Some(builder) = self.builders.iter().find(|b| b.player == bot) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let plot = builder.plot();
        let stand = bot_ai::v_of(plot.stand());
        let model_centre = {
            let [x, y, z] = plot.model_origin();
            let half = (SIDE / 2) as f32;
            bot_ai::v(x as f32 + half + 0.5, y as f32 + 1.0, z as f32 + half + 0.5)
        };
        let building = self.step == Step::Build && builder.finished.is_none();
        if !building {
            let orders = Orders {
                goal: Some(stand),
                look_at: Some(model_centre),
                ..standing()
            };
            ctx.host.order_bot(bot, &orders);
            return;
        }
        let origin = plot.build_origin();
        let fix = self.next_fix(origin);
        let look_at = fix.map(|(cell, _)| {
            let [x, y, z] = at(origin, cell);
            bot_ai::v(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5)
        });
        ctx.host.order_bot(
            bot,
            &Orders {
                goal: Some(stand),
                look_at,
                ..standing()
            },
        );
        let now = ctx.elapsed_ticks();
        let mut mind: BotMind = ctx.mind(bot);
        if now < mind.until {
            return;
        }
        mind.step += 1;
        let seed = bot ^ (u64::from(mind.step) << 20);
        mind.until = now + PACE_TICKS + bot_ai::noise(seed) % PACE_SPREAD;
        ctx.set_mind(bot, mind);
        let Some((cell, wanted)) = fix else {
            return;
        };
        let put = match wanted {
            Some(_) if bot_ai::chance(seed ^ 0x5eed) < MISTAKE => {
                Some(Colour::ALL[(bot_ai::noise(seed ^ 7) % Colour::ALL.len() as u64) as usize])
            }
            other => other,
        };
        let block = put.map_or(AIR, |colour| self.wools[colour as usize].0);
        world::set_block(pos(at(origin, cell)), block);
        self.scored(ctx, bot, wanted, put);
    }
}
