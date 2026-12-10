//! The Pit's bots: each steers its fall over a way down through the next stratum under it (a
//! window of air or glass, never magma), and slams the glass it falls on, tapping sneak once it
//! has room to. Stood on a floor of glass, it waits for it to crack; stood on a ledge, it walks
//! off it at the opening nearest. A weak bot misses taps now and then, and slams less.

use common::{Stratum, BOTTOM_Y};
use rustcraft_minigame_kit::bot_ai;
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::bots::standing;
use rustcraft_modapi::prelude::*;

use crate::{Pit, Step};

/// The salt of the draw of a missed slam (`bot_ai::blunders`).
const MISSED: u64 = 0x917A;

/// The middle of the way down through `stratum` nearest `(x, z)`: a window of 2 by 2 cells of
/// air or glass, of air alone when `open`.
fn way_down(stratum: &Stratum, x: f32, z: f32, open: bool) -> Option<(f32, f32)> {
    let fits = |tile: common::Tile| {
        if open {
            tile == common::Tile::Air
        } else {
            tile.passage()
        }
    };
    Stratum::cells()
        .filter(|&(cx, cz)| {
            [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|&(dx, dz)| {
                common::inside(cx + dx, cz + dz) && fits(stratum.tile(cx + dx, cz + dz))
            })
        })
        .map(|(cx, cz)| (cx as f32 + 1.0, cz as f32 + 1.0))
        .min_by(|a, b| {
            let da = (a.0 - x).powi(2) + (a.1 - z).powi(2);
            let db = (b.0 - x).powi(2) + (b.1 - z).powi(2);
            da.total_cmp(&db)
        })
}

impl Pit {
    /// The orders of the bot `bot` for this tick.
    pub(crate) fn drive_bot(&mut self, ctx: &mut Ctx, bot: PlayerId) {
        let diving = self
            .divers
            .iter()
            .any(|p| p.player == bot && p.diver.diving());
        let feet = bot_ai::feet(ctx, bot);
        let air = players::air_moves(bot);
        let (Some(feet), Some(air), true, Step::Running(_)) = (feet, air, diving, self.step) else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        // the next stratum under its feet, the one it stands on included
        let Some(stratum) = self
            .layout
            .strata
            .iter()
            .find(|stratum| (stratum.y as f32) < feet.y - 0.5)
        else {
            ctx.host.order_bot(bot, &standing());
            return;
        };
        let standing_on = air.on_ground && feet.y - (stratum.y + 1) as f32 <= 0.1;
        let now = ctx.elapsed_ticks();
        let skill = ctx.temper(bot).skill.clamp(0.0, 1.0);
        // a tap of sneak: pressed a tick, let go the next; a weak bot misses some
        let tap = now.is_multiple_of(2) && !bot_ai::blunders(ctx, bot, MISSED ^ (now / 10));
        let room = !air.on_ground && feet.y - (stratum.y + 1) as f32 >= 3.2;
        let over_glass = self.glass_below([feet.x, feet.y, feet.z]).is_some();
        let mut orders = if standing_on {
            match way_down(stratum, feet.x, feet.z, true) {
                // off the ledge, straight at the opening nearest
                Some((x, z)) => {
                    let mut orders = bot_ai::go_to(bot_ai::v(x, feet.y, z), true);
                    orders.direct = true;
                    orders
                }
                // a floor of glass: it waits for it to crack (`common::CRACK_TICKS`)
                None => standing(),
            }
        } else {
            // it steers its fall over a way down, glass first as it is good (for the combo)
            let open = skill < 0.5;
            let way = way_down(stratum, feet.x, feet.z, open)
                .or_else(|| way_down(stratum, feet.x, feet.z, !open));
            match way {
                Some((x, z)) => {
                    let mut orders = bot_ai::go_to(bot_ai::v(x, feet.y, z), false);
                    orders.direct = true;
                    orders
                }
                None => standing(),
            }
        };
        if room && over_glass {
            orders.sneak = tap;
        }
        // the bottom: nothing more to do but land
        if feet.y < (BOTTOM_Y + 3) as f32 {
            orders = standing();
        }
        ctx.host.order_bot(bot, &orders);
    }
}
