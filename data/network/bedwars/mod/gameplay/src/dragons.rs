//! The dragons of the sudden death: when it comes, each team still standing has a dragon, and one
//! more with its Dragon Buff. A dragon flies over the map and goes at the nearest player of
//! another team (`common::items::dragon_order`, through `think`), and breaks the blocks the
//! players placed near it as it flies, never the map's: the bridges and the towers fall, and the
//! last players have to fight. The void rises `common::VOID_DELAY_SECS` later.

use common::items::{self, Flyer, DRAGON_KIND, DRAGON_SPAWN_HEIGHT};
use common::{Event, TICKS_PER_SECOND, TIMELINE};
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::prelude::*;

use crate::wares::{Called, Creature};
use crate::{arr, kept, lang, mob_id, pos, vec3, BedWars};

/// The ticks between two breaks of a dragon (its body crosses about a block meanwhile).
const BREAK_TICKS: u64 = 4;

/// The tick of the round the sudden death comes at.
pub(crate) fn sudden_death() -> u64 {
    TIMELINE
        .iter()
        .find(|&&(_, event)| event == Event::SuddenDeath)
        .map_or(u64::MAX, |&(at, _)| at * TICKS_PER_SECOND)
}

impl BedWars {
    /// The dragons come at the sudden death, and break what the players placed near them.
    pub(crate) fn dragons(&mut self, ctx: &mut Ctx, elapsed: u64) {
        if !self.extras.dragons_came && elapsed >= sudden_death() {
            self.extras.dragons_came = true;
            self.call_dragons(ctx);
        }
        if !elapsed.is_multiple_of(BREAK_TICKS) {
            return;
        }
        for k in 0..self.extras.creatures.len() {
            let c = &self.extras.creatures[k];
            if c.called != Called::Dragon {
                continue;
            }
            let Some(at) = rustcraft_modapi::mobs::position(mob_id(c.mob)).map(arr) else {
                continue;
            };
            let broken = items::dragon_breaks(at, self.placed.iter());
            for cell in &broken {
                world::set_block(pos(*cell), AIR);
                self.placed.remove(cell);
            }
            if let Some(&cell) = broken.first() {
                let at = cell.map(|v| v as f32 + 0.5);
                rustcraft_modapi::client::play_sound("break/stone2", vec3(at), 0.9);
            }
        }
    }

    /// A dragon for each team standing, one more for each with the Dragon Buff, over its base.
    fn call_dragons(&mut self, ctx: &mut Ctx) {
        let standing: Vec<bool> = (0..self.sides.len())
            .map(|t| self.standing(ctx, t) > 0)
            .collect();
        let buffs: Vec<bool> = self
            .sides
            .iter()
            .map(|side| side.upgrades.dragon_buff)
            .collect();
        let kind = mob(DRAGON_KIND);
        for (k, t) in items::dragons(&standing, &buffs).into_iter().enumerate() {
            let spawn = self.base(t).spawn();
            // two of a team a little apart
            let at = [
                spawn[0] + (k % 2) as f32 * 3.0,
                spawn[1] + DRAGON_SPAWN_HEIGHT,
                spawn[2],
            ];
            let Some(id) = ctx.host.spawn_mob(kind, vec3(at)) else {
                continue;
            };
            self.extras.creatures.push(Creature {
                called: Called::Dragon,
                mob: kept(id),
                team: t,
                home: at,
                until: 0,
                flyer: Flyer {
                    waypoint: k as u8,
                    ..Flyer::default()
                },
                label: None,
            });
        }
        for player in ctx.connected() {
            ctx.host
                .play_sound_for(player, "mob/abyss_wyvern/cry1", 1.0, 0.7);
            self.bar_for(ctx, player, &lang("bedwars.dragons", &[]));
        }
    }
}
