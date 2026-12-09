//! Replica's bots: each stands before its pad, looks at the model while it shows, then lays its
//! copy a block at a time, layer after layer from the bottom up, at the pace of a quick player;
//! now and then it lays a wrong colour. A bot lays its blocks through the game
//! (`world::set_block`, scored as a player's), not from an inventory: aiming at the face of a
//! block for each cell of a model is more than the orders of a bot say.
//!
//! Each builds its way: its own order within a layer (along a row or a column, from one corner
//! or the other, from its id), its pace and its mistakes as good, tilted and tired as it is. A
//! wrong block is mostly put right at once, but now and then it goes unnoticed: the bot sees it
//! when it looks back at the model, which it does every few blocks, and always once the rest of
//! its copy is done, so that it finishes.

use common::{Colour, BUILD_LAYERS, SIDE};
use rustcraft_minigame_kit::bot_ai::{self, BotMind};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::{standing, Orders};
use rustcraft_modapi::prelude::*;

use crate::{at, pos, Replica, Step};

/// The ticks between two blocks of a bot, at least, how many more for a weak or tired one, and
/// a spread.
const PACE_TICKS: u64 = 8;
const PACE_SLOW: f32 = 8.0;
const PACE_SPREAD: u64 = 8;
/// The chance of a wrong colour at each block, for an average player at ease.
const MISTAKE: f32 = 0.06;
/// The blocks between two looks back at the model, at least and at most (from the bot's
/// leaning), and how long a look lasts, in ticks.
const LOOK_EVERY: (f32, f32) = (6.0, 18.0);
const LOOK_TICKS: (u64, u64) = (20, 50);
/// What `BotMind::cell` holds while the bot looks back at the model, until `BotMind::until`.
const LOOKING: [i32; 3] = [1, 0, 0];
/// The salts of the leanings (`bot_ai::leaning`) and of the draws (`bot_ai::roll`).
const ROWS_FIRST: u64 = 0x5E01;
const FROM_X: u64 = 0x5E02;
const FROM_Z: u64 = 0x5E03;
const LOOKS: u64 = 0x5E04;
const WRONG: u64 = 0x5E11;
const UNNOTICED: u64 = 0x5E12;
const LOOK_LENGTH: u64 = 0x5E13;

/// The order a bot lays the cells of a layer in: along x or along z first, each from either
/// end.
#[derive(Clone, Copy)]
struct Order {
    rows_first: bool,
    from_x: bool,
    from_z: bool,
}

impl Order {
    fn of(bot: PlayerId) -> Self {
        Order {
            rows_first: bot_ai::leaning(bot, ROWS_FIRST) < 0.6,
            from_x: bot_ai::leaning(bot, FROM_X) < 0.7,
            from_z: bot_ai::leaning(bot, FROM_Z) < 0.7,
        }
    }

    /// The cells of the copy in this order, layer after layer from the bottom up.
    fn cells(self) -> impl Iterator<Item = [usize; 3]> {
        let flip = |from: bool, i: usize| if from { i } else { SIDE - 1 - i };
        (0..BUILD_LAYERS).flat_map(move |y| {
            (0..SIDE * SIDE).map(move |i| {
                let (outer, inner) = (i / SIDE, i % SIDE);
                let (x, z) = match self.rows_first {
                    true => (inner, outer),
                    false => (outer, inner),
                };
                [flip(self.from_x, x), y, flip(self.from_z, z)]
            })
        })
    }
}

impl Replica {
    /// The first cell of the copy of `plot` that differs from the model, in the order of the
    /// bot `bot`, but the wrong blocks it overlooked, and what it should hold.
    fn next_fix(&self, bot: PlayerId, origin: [i32; 3]) -> Option<([usize; 3], Option<Colour>)> {
        let model = self.model();
        Order::of(bot).cells().find_map(|cell| {
            let wanted = model.at(cell);
            let there = world::get_block(pos(at(origin, cell)));
            let differs = self.colour(there) != wanted || (wanted.is_none() && there != AIR);
            let overlooked = self.overlooked.contains(&(bot, cell));
            (differs && !overlooked).then_some((cell, wanted))
        })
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
        let at_model = Orders {
            goal: Some(stand),
            look_at: Some(model_centre),
            ..standing()
        };
        if !building {
            ctx.host.order_bot(bot, &at_model);
            return;
        }
        let now = ctx.elapsed_ticks();
        let mut mind: BotMind = ctx.mind(bot);
        if mind.cell == Some(LOOKING) {
            if now < mind.until {
                ctx.host.order_bot(bot, &at_model);
                return;
            }
            // what it looked at: the blocks it got wrong
            mind.cell = None;
            self.overlooked.retain(|&(of, _)| of != bot);
        }
        let origin = plot.build_origin();
        let fix = match self.next_fix(bot, origin) {
            Some(fix) => Some(fix),
            // the rest done: a look back at the model shows what it missed
            None if self.overlooked.iter().any(|&(of, _)| of == bot) => {
                self.look_back(ctx, bot, &mut mind);
                ctx.set_mind(bot, mind);
                ctx.host.order_bot(bot, &at_model);
                return;
            }
            None => None,
        };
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
        if now < mind.until {
            return;
        }
        let temper = ctx.temper(bot);
        mind.step += 1;
        let seed = bot ^ (u64::from(mind.step) << 20);
        let slow = PACE_SLOW * ((1.0 - temper.skill).clamp(0.0, 1.0) + 0.5 * temper.fatigue);
        mind.until = now + PACE_TICKS + slow as u64 + bot_ai::noise(seed) % PACE_SPREAD;
        // every few blocks, a look back at the model
        let (least, most) = LOOK_EVERY;
        let every = (least + (most - least) * bot_ai::leaning(bot, LOOKS)) as u32;
        if mind.step.is_multiple_of(every.max(1)) {
            self.look_back(ctx, bot, &mut mind);
        }
        ctx.set_mind(bot, mind);
        let Some((cell, wanted)) = fix else {
            return;
        };
        let mistake = MISTAKE * (0.5 + (1.0 - temper.skill).clamp(0.0, 1.0) + temper.tilt);
        let put = match wanted {
            Some(_) if bot_ai::roll(ctx, bot, WRONG) < mistake => {
                Some(Colour::ALL[(bot_ai::noise(seed ^ 7) % Colour::ALL.len() as u64) as usize])
            }
            other => other,
        };
        if put != wanted && bot_ai::blunders(ctx, bot, UNNOTICED) {
            self.overlooked.push((bot, cell));
        }
        let block = put.map_or(AIR, |colour| self.wools[colour as usize].0);
        world::set_block(pos(at(origin, cell)), block);
        self.scored(ctx, bot, wanted, put);
    }

    /// The bot `bot` looks back at the model for a moment.
    fn look_back(&self, ctx: &Ctx, bot: PlayerId, mind: &mut BotMind) {
        let (least, most) = LOOK_TICKS;
        let length = bot_ai::roll(ctx, bot, LOOK_LENGTH) * (most - least) as f32;
        mind.cell = Some(LOOKING);
        mind.until = ctx.elapsed_ticks() + least + length as u64;
    }
}
