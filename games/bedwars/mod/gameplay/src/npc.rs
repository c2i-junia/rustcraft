//! The two keepers of each base, as Hypixel's: the shopkeeper (a `smith`, the item shop) in his
//! stall at one side of the spawn, and the keeper of the team upgrades (a `librarian`, its
//! upgrades and its traps) in his across from him. Each is pinned in his stall, brought back if
//! he is gone, named by a label over his roof and marked to be used (`presentation`); a right
//! click on him opens his own shop (`common::presentation::Counter`).

use common::presentation::Counter;
use rustcraft_minigame_kit::Ctx;
use rustcraft_modapi::prelude::*;

use crate::{kept, mob_id, vec3, BedWars};

impl BedWars {
    /// The keeper `counter` of base `t`, when he is there.
    pub(crate) fn keeper(&self, t: usize, counter: Counter) -> Option<(u64, u64)> {
        let keepers = match counter {
            Counter::Items => &self.smiths,
            Counter::Upgrades => &self.keepers,
        };
        keepers.get(t).copied().flatten()
    }

    /// Where the keeper `counter` of base `t` stands.
    pub(crate) fn keeper_feet(&self, t: usize, counter: Counter) -> [f32; 3] {
        match counter {
            Counter::Items => self.base(t).shop_feet(),
            Counter::Upgrades => self.base(t).upgrades_feet(),
        }
    }

    /// Once a second: each keeper of each base in play brought back if he is gone (named and
    /// marked again), and pinned in his stall again (a pin is not saved: a reload of the
    /// server).
    pub(crate) fn keep_keepers(&mut self, ctx: &mut Ctx) {
        let teams = self.sides.len();
        self.smiths.resize(teams, None);
        self.keepers.resize(teams, None);
        for t in 0..teams {
            for counter in Counter::ALL {
                let known = self.keeper(t, counter);
                let here = known.is_some_and(|id| ctx.host.mob_health(mob_id(id)).is_some());
                let id = if here {
                    known
                } else {
                    let at = vec3(self.keeper_feet(t, counter));
                    let spawned = ctx.host.spawn_mob(mob(counter.kind()), at).map(kept);
                    match counter {
                        Counter::Items => self.smiths[t] = spawned,
                        Counter::Upgrades => self.keepers[t] = spawned,
                    }
                    if spawned.is_some() && self.shown_keepers() {
                        self.name_keeper(t, counter);
                    }
                    spawned
                };
                // held at his counter, unpushed, turning to his buyers
                if let Some(id) = id {
                    ctx.host.pin_mob(mob_id(id), true);
                }
            }
        }
    }

    /// Takes the keepers away.
    pub(crate) fn dismiss_keepers(&mut self, host: &mut dyn rustcraft_minigame_kit::Host) {
        for keeper in self
            .smiths
            .drain(..)
            .chain(self.keepers.drain(..))
            .flatten()
        {
            host.remove_mob(mob_id(keeper));
        }
    }

    /// The keeper `counter` near whom a player at `feet` buys, of any base in play.
    pub(crate) fn near_keeper(&self, feet: [f32; 3], counter: Counter) -> bool {
        (0..self.sides.len())
            .any(|t| crate::far(feet, self.keeper_feet(t, counter)) <= crate::SHOP_REACH)
    }

    /// The counter of the keeper of kind `kind`.
    pub(crate) fn counter_of(kind: MobKind) -> Counter {
        if kind == mob(Counter::Upgrades.kind()) {
            Counter::Upgrades
        } else {
            Counter::Items
        }
    }
}
