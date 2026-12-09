//! The mobs of the round: the Dream Defenders and the bed bugs the players call, and the dragons
//! of the sudden death (`dragons`). Their kinds are kinds of a pack, which do only what `think`
//! tells them, five times a second: what each does is decided by `common::items` from where it
//! is and where the players of the other teams are (never a player of its own team), and carried
//! out by the engine. Each goes after its time, a defender's label over it counting it down.

use common::items::{self, Flyer, Foe, Order, BUG_KIND, BUG_SECS, DEFENDER_KIND, DRAGON_KIND};
use common::{TEAMS, TICKS_PER_SECOND};
use rustcraft_minigame_kit::{Ctx, Host};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::scenery::{self, Label};

use crate::wares::{Called, Creature};
use crate::{arr, kept, lang, mob_id, pos, vec3, BedWars};

impl BedWars {
    /// What the mobs of `kind` do now, `mobs` the views of those whose ground is loaded; `foes`
    /// the players fighting, their teams and the middle of their bodies.
    pub(crate) fn think(
        &mut self,
        kind: MobKind,
        mobs: &[MobView],
        foes: &[Foe],
    ) -> Vec<(MobId, Intent)> {
        let called = if kind == mob(DEFENDER_KIND) {
            Called::Defender
        } else if kind == mob(BUG_KIND) {
            Called::Bug
        } else if kind == mob(DRAGON_KIND) {
            Called::Dragon
        } else {
            return Vec::new();
        };
        let playing = self.playing();
        mobs.iter()
            .map(|view| {
                let at = arr(view.position);
                let creature = self
                    .extras
                    .creatures
                    .iter_mut()
                    .find(|c| c.called == called && mob_id(c.mob) == view.id);
                let Some(creature) = creature.filter(|_| playing) else {
                    // a mob of no round (a restart, a round ended): it stands
                    return (view.id, Intent::Stand);
                };
                let order = match called {
                    Called::Defender => {
                        items::defender_order(at, creature.home, creature.team, foes)
                    }
                    Called::Bug => items::bug_order(at, creature.team, foes),
                    Called::Dragon => {
                        items::dragon_order(at, creature.team, foes, &mut creature.flyer)
                    }
                };
                (view.id, intent(order))
            })
            .collect()
    }

    /// A bed bug of `team` comes out at `at`, for `BUG_SECS`.
    pub(crate) fn hatch_bug(&mut self, host: &mut dyn Host, team: usize, at: [f32; 3], now: u64) {
        let feet = [at[0], at[1].floor(), at[2]];
        let Some(id) = host.spawn_mob(mob(BUG_KIND), vec3(feet)) else {
            return;
        };
        self.extras.creatures.push(Creature {
            called: Called::Bug,
            mob: kept(id),
            team,
            home: at,
            until: now + BUG_SECS * TICKS_PER_SECOND,
            flyer: Flyer::default(),
            label: None,
        });
        rustcraft_modapi::client::play_sound("mob/gnawer/cry1", vec3(at), 1.0);
    }

    /// A tick of the mobs of the round: the bed bugs flying, the dragons at the sudden death and
    /// the blocks they break, and once a second, the mobs whose time is over or who fell or died
    /// gone, a defender's label following it.
    pub(crate) fn creatures(&mut self, ctx: &mut Ctx, now: u64, elapsed: u64) {
        self.fly_bugs(ctx.host, now);
        self.dragons(ctx, elapsed);
        if !elapsed.is_multiple_of(TICKS_PER_SECOND) {
            return;
        }
        self.extras.milk.retain(|&(_, until)| until > now);
        let mut k = 0;
        while k < self.extras.creatures.len() {
            let c = &self.extras.creatures[k];
            let id = mob_id(c.mob);
            let at = rustcraft_modapi::mobs::position(id).map(arr);
            let over = c.until != 0 && now >= c.until;
            match at {
                Some(at) if !over && !items::fallen(at) => {
                    if let (Some(label), Called::Defender) = (&c.label, c.called) {
                        let left = ((c.until - now) / TICKS_PER_SECOND).to_string();
                        let health = ctx.host.mob_health(id).map_or(0, |h| h.health).to_string();
                        scenery::set_label(
                            label,
                            Some(&Label {
                                pos: vec3([at[0], label_height(at), at[2]]),
                                text: lang("bedwars.label.defender", &[TEAMS[c.team].name]),
                                color: TEAMS[c.team].colour,
                                size: 0.35,
                                max_distance: 32.0,
                                subtitle: Some(lang(
                                    "bedwars.label.defender.left",
                                    &[&left, &health],
                                )),
                            }),
                        );
                    }
                    k += 1;
                }
                _ => {
                    let c = self.extras.creatures.remove(k);
                    Self::dismiss(ctx.host, &c);
                }
            }
        }
    }

    /// A mob of the round goes, and its label.
    pub(crate) fn dismiss(host: &mut dyn Host, c: &Creature) {
        if let Some(at) = rustcraft_modapi::mobs::position(mob_id(c.mob)) {
            if c.called == Called::Defender {
                rustcraft_modapi::client::play_sound("mob/iron_castellan/cry2", at, 0.8);
            }
        }
        host.remove_mob(mob_id(c.mob));
        if let Some(label) = &c.label {
            scenery::set_label(label, None);
        }
    }

    /// Every mob of the round gone, and what flies: the round is over.
    pub(crate) fn clear_creatures(&mut self, host: &mut dyn Host) {
        for c in std::mem::take(&mut self.extras.creatures) {
            Self::dismiss(host, &c);
        }
        self.extras.bugs.clear();
    }
}

/// The height of the label of a defender whose body's centre is `at`: over its head, or over the
/// block there when it stands under a roof (the lintel of a spawn's arch), so that no block cuts
/// it.
fn label_height(at: [f32; 3]) -> f32 {
    let over = at[1] + 2.0;
    let cell = [
        at[0].floor() as i32,
        over.floor() as i32,
        at[2].floor() as i32,
    ];
    if world::get_block(pos(cell)) == AIR {
        over
    } else {
        cell[1] as f32 + 1.5
    }
}

/// The engine's intent of an order.
fn intent(order: Order) -> Intent {
    match order {
        Order::Stand => Intent::Stand,
        Order::Wander => Intent::Wander,
        Order::WalkTo(at) => Intent::WalkTo(vec3(at)),
        Order::FlyTo(at) => Intent::FlyTo(vec3(at)),
        Order::Attack(player) => Intent::Attack(player),
    }
}
