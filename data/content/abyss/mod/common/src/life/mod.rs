//! The life of the precipice: what its creatures do, as pure functions of the shape, of the
//! world's clock (`now`, the server's tick, `clock`), of what each of them remembers, and of
//! what the gameplay sees of them and of the players. Their randomness comes from hashes of the
//! mob's id and of the clock, never from a clock of their own.
//!
//! The gameplay calls `think` every 4 ticks (`THINK_TICKS`) with the views of the awake mobs
//! of a kind, and the `spawns` once a second; it carries out the orders.
//!
//! A mob a player put with a spawn egg (`Hatched`) is no part of that life: `split` keeps it
//! from the `think`s, and each kind's `think_hatched` has it live around its egg point,
//! anywhere in the world, never removed.

pub mod clock;
pub mod deep;
pub mod parasols;
pub mod prowlers;
pub mod serpents;
pub mod snatchers;
pub mod swifts;
pub mod tortoises;
pub mod weavers;
pub mod wyverns;

use crate::site::mix;
use crate::{wall_radius, Shape, FLOOR_Y, REGION_TOP};

/// A point of the world, `[x, y, z]`, in blocks.
pub type P3 = [f32; 3];

/// What a mob is to do: as the mod API's intents, with `Attack` naming a player by its index in
/// the players the call was given, and `Remove`, which takes the mob out of the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Keep,
    Stand,
    /// Wander as an animal does: a walker's.
    Wander,
    /// Walk to the point, where the centre of its body goes, along the way the engine finds.
    WalkTo(P3),
    /// Fly to the point, where the centre of its body goes.
    FlyTo(P3),
    Attack(u32),
    Remove,
}

/// A mob as `think` sees it: its id (the engine's `u128`, the mod API's `hi` and `lo` halves),
/// the centre of its body and its health.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub id: u128,
    pub at: P3,
    pub health: u32,
}

/// A player as the creatures see it: where it is, and whether it can be hurt (in survival or
/// adventure, and alive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub at: P3,
    pub prey: bool,
}

/// A mob hatched from a spawn egg, as the `think_hatched`s see it: its view, and its egg point,
/// where its feet were put, around which it lives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hatched {
    pub view: View,
    pub point: P3,
}

/// `views` parted into the wild ones, for the `think`s, and the hatched ones, for the
/// `think_hatched`s, each in its order: `egg(id)` is the egg point of a hatched mob, none for a
/// wild one.
pub fn split(views: &[View], egg: impl Fn(u128) -> Option<P3>) -> (Vec<View>, Vec<Hatched>) {
    let mut wild = Vec::new();
    let mut hatched = Vec::new();
    for &view in views {
        match egg(view.id) {
            Some(point) => hatched.push(Hatched { view, point }),
            None => wild.push(view),
        }
    }
    (wild, hatched)
}

/// Half the height of a player: its centre (`Seen::at`) over its feet.
pub const PLAYER_HALF_HEIGHT: f32 = 0.9;

/// The ticks between two calls of `think`, and the seconds.
pub const THINK_TICKS: u64 = 4;
pub(crate) const THINK_SECONDS: f32 = THINK_TICKS as f32 / 20.0;

/// A number drawn from the id `id`, the salt `salt` and `n`.
pub(crate) fn hash(id: u128, salt: u64, n: u64) -> u64 {
    mix(id as u64 ^ mix((id >> 64) as u64 ^ mix(salt ^ mix(n))))
}

/// `hash` as a number in [0, 1).
pub(crate) fn unit(hash: u64) -> f32 {
    (hash >> 40) as f32 / (1u64 << 24) as f32
}

/// The centre of the shaft's centre column, in x and z.
pub(crate) fn centre(shape: &Shape) -> (f32, f32) {
    (shape.site.x as f32 + 0.5, shape.site.z as f32 + 0.5)
}

/// The world angle and the distance to the centre column of `at`, in x and z.
pub(crate) fn polar(shape: &Shape, at: P3) -> (f32, f32) {
    let (cx, cz) = centre(shape);
    let (dx, dz) = (at[0] - cx, at[2] - cz);
    (dz.atan2(dx), dx.hypot(dz))
}

/// The point at the world angle `angle`, `r` from the centre column, at `y`.
pub(crate) fn at_polar(shape: &Shape, angle: f32, r: f32, y: f32) -> P3 {
    let (cx, cz) = centre(shape);
    [cx + r * angle.cos(), y, cz + r * angle.sin()]
}

/// `Rw` at the height of `y`, kept within the shape's heights.
pub(crate) fn wall_at(shape: &Shape, y: f32, angle: f32) -> f32 {
    let y = (y.floor() as i32).clamp(FLOOR_Y, REGION_TOP);
    wall_radius(shape, y, angle)
}

pub(crate) fn distance(a: P3, b: P3) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The nearest of `players` that is a prey and for which `near` holds.
pub(crate) fn nearest(players: &[Seen], from: P3, near: impl Fn(&Seen) -> bool) -> Option<u32> {
    (0..players.len())
        .filter(|&i| players[i].prey && near(&players[i]))
        .min_by(|&a, &b| distance(players[a].at, from).total_cmp(&distance(players[b].at, from)))
        .map(|i| i as u32)
}

/// Where `memory` keeps what it remembers of each of `views`, in their order: a mob it does not
/// remember, or remembers wrong (`sound` refuses it), is given `new(view)`; the mobs no longer
/// among the views are forgotten.
pub(crate) fn remember<T>(
    memory: &mut Vec<(u128, T)>,
    views: &[View],
    sound: impl Fn(&T) -> bool,
    new: impl Fn(&View) -> T,
) -> Vec<usize> {
    memory.retain(|(id, _)| views.iter().any(|view| view.id == *id));
    views
        .iter()
        .map(
            |view| match memory.iter().position(|(id, _)| *id == view.id) {
                Some(at) => {
                    if !sound(&memory[at].1) {
                        memory[at].1 = new(view);
                    }
                    at
                }
                None => {
                    memory.push((view.id, new(view)));
                    memory.len() - 1
                }
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    /// A tiny generator of numbers for the tests: SplitMix64 over a counter.
    pub(crate) struct Draws(pub u64);

    impl Draws {
        pub fn next(&mut self) -> u64 {
            self.0 += 1;
            mix(self.0)
        }
        /// A number in [lo, hi).
        pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
            lo + unit(self.next()) * (hi - lo)
        }
    }

    /// The wild `think`s see only the wild mobs, and remember none of the hatched ones, which
    /// they could otherwise remove or give a nest.
    #[test]
    fn hatched_mobs_are_kept_from_the_wild_life() {
        let shape = tested();
        let point = [9000.5, 70.0, 0.5];
        let views: Vec<View> = (0..12u128)
            .map(|id| View {
                id,
                at: [30.5, 20.0, 10.5],
                health: 2,
            })
            .collect();
        let egg = |id: u128| id.is_multiple_of(3).then_some(point);
        let (wild, hatched) = split(&views, egg);
        assert_eq!(wild.len() + hatched.len(), views.len());
        assert!(wild.iter().all(|v| egg(v.id).is_none()));
        assert!(hatched
            .iter()
            .all(|h| h.point == point && h.view.id % 3 == 0));
        assert_eq!(
            hatched.iter().map(|h| h.view).collect::<Vec<_>>(),
            views
                .iter()
                .filter(|v| v.id % 3 == 0)
                .copied()
                .collect::<Vec<_>>()
        );
        let player = [Seen {
            at: [30.5, 20.0, 10.5],
            prey: true,
        }];
        let (mut swifts, mut parasols, mut wyverns) = (Vec::new(), Vec::new(), Vec::new());
        for now in [1000, 20_000] {
            let orders = swifts::think(shape, now, &mut swifts, &wild)
                .into_iter()
                .chain(parasols::think(shape, now, &mut parasols, &wild, &player))
                .chain(wyverns::think(
                    shape,
                    now,
                    false,
                    &mut wyverns,
                    &wild,
                    &player,
                    &[0],
                ))
                .collect::<Vec<_>>();
            assert!(
                orders.iter().all(|(id, _)| egg(*id).is_none()),
                "{orders:?}"
            );
        }
        let ids = swifts
            .iter()
            .map(|(id, _)| *id)
            .chain(parasols.iter().map(|(id, _)| *id))
            .chain(wyverns.iter().map(|(id, _)| *id));
        assert!(ids.into_iter().all(|id| egg(id).is_none()));
    }

    fn finite(order: &Order) -> bool {
        match order {
            Order::FlyTo(p) | Order::WalkTo(p) => p.iter().all(|v| v.is_finite()),
            _ => true,
        }
    }

    /// The review's focus: whatever the clock, the positions and what the creatures remember,
    /// even a memory that makes no sense, every point ordered or spawned at is finite.
    #[test]
    fn every_order_is_finite() {
        let shape = tested();
        let mut draws = Draws(17);
        for _ in 0..10_000 {
            let now = match draws.next() % 3 {
                0 => draws.next(),
                1 => draws.next() % 48_000,
                _ => u64::MAX - draws.next() % 100,
            };
            let point = |draws: &mut Draws| {
                [
                    draws.range(-1000.0, 1000.0),
                    draws.range(-300.0, 400.0),
                    draws.range(-1000.0, 1000.0),
                ]
            };
            let views: Vec<View> = (0..3)
                .map(|_| View {
                    id: (u128::from(draws.next()) << 64) | u128::from(draws.next()),
                    at: point(&mut draws),
                    health: 2,
                })
                .collect();
            let mut players: Vec<Seen> = (0..2)
                .map(|_| Seen {
                    at: point(&mut draws),
                    prey: true,
                })
                .collect();
            // no player at all, or one on the shaft's axis, where every angle is the same
            match draws.next() % 4 {
                0 => players.clear(),
                1 => {
                    let (cx, cz) = centre(shape);
                    players[0].at = [cx, draws.range(-300.0, 400.0), cz];
                }
                _ => {}
            }
            let mut swifts: Vec<(u128, swifts::Swift)> = views
                .iter()
                .map(|view| {
                    let swift = swifts::Swift {
                        colony: draws.next() as u16,
                        phase: f32::from_bits(draws.next() as u32),
                    };
                    (view.id, swift)
                })
                .collect();
            let mut parasols: Vec<(u128, parasols::Parasol)> = views
                .iter()
                .map(|view| {
                    let parasol = parasols::Parasol {
                        height: f32::from_bits(draws.next() as u32),
                        day: draws.next().is_multiple_of(2).then(|| draws.next()),
                    };
                    (view.id, parasol)
                })
                .collect();
            let states = [
                wyverns::State::Soar,
                wyverns::State::Roost,
                wyverns::State::Ring,
                wyverns::State::Guard,
                wyverns::State::Climb,
                wyverns::State::Defend,
                wyverns::State::Wrath,
            ];
            let keys: Vec<u64> = (0..players.len()).map(|_| draws.next() % 4).collect();
            let mut wyverns: Vec<(u128, wyverns::Wyvern)> = views
                .iter()
                .map(|view| {
                    let wyvern = wyverns::Wyvern {
                        nest: (draws.next() % 12) as u16,
                        state: states[(draws.next() % 7) as usize],
                        since: draws.next(),
                        health: (draws.next() % 4) as u32,
                        prey: Some(draws.next() % 4),
                    };
                    (view.id, wyvern)
                })
                .collect();
            let matriarch = draws.next().is_multiple_of(2);
            let at = point(&mut draws).map(|v| v as i32);
            let breaker = draws.next() % 4;
            wyverns::egg_broken(shape, &mut wyverns.clone(), &mut wyverns, at, breaker, now);
            let mut tortoises: Vec<(u128, tortoises::Tortoise)> = views
                .iter()
                .map(|view| {
                    let mut tortoise = tortoises::Tortoise::new(point(&mut draws));
                    tortoise.home[1] = f32::from_bits(draws.next() as u32);
                    (view.id, tortoise)
                })
                .collect();
            let mut weavers: Vec<(u128, weavers::Weaver)> = views
                .iter()
                .map(|view| {
                    let weaver = weavers::Weaver {
                        home: point(&mut draws),
                        web: None,
                        search: None,
                        health: (draws.next() % 40) as u32,
                        anger: Some((draws.next() % 4, draws.next())),
                    };
                    (view.id, weaver)
                })
                .collect();
            let finite_or_not = |draws: &mut Draws| match draws.next() % 3 {
                0 => f32::from_bits(draws.next() as u32),
                _ => draws.range(-1000.0, 1000.0),
            };
            let mut prowlers: Vec<(u128, prowlers::Prowler)> = views
                .iter()
                .map(|view| {
                    let prey = draws.next() % 4;
                    let to = [0; 3].map(|_| finite_or_not(&mut draws));
                    let mode = match draws.next() % 4 {
                        0 => prowlers::Mode::Prowl,
                        1 => prowlers::Mode::Stalk {
                            prey,
                            since: draws.next(),
                            faced: Some(draws.next()),
                        },
                        2 => prowlers::Mode::Pounce {
                            prey,
                            until: draws.next(),
                        },
                        _ => prowlers::Mode::BackOff {
                            prey,
                            to,
                            until: draws.next(),
                        },
                    };
                    let prowler = prowlers::Prowler {
                        home: point(&mut draws),
                        health: (draws.next() % 30) as u32,
                        mode,
                    };
                    (view.id, prowler)
                })
                .collect();
            let mut snatchers: Vec<(u128, snatchers::Snatcher)> = views
                .iter()
                .map(|view| {
                    let mode = match draws.next() % 4 {
                        0 => snatchers::Mode::Drift,
                        1 => snatchers::Mode::Drag {
                            prey: draws.next() % 4,
                            column: [finite_or_not(&mut draws), finite_or_not(&mut draws)],
                            feet: finite_or_not(&mut draws),
                            since: draws.next(),
                        },
                        2 => snatchers::Mode::Flee {
                            until: draws.next(),
                        },
                        _ => snatchers::Mode::Sink {
                            since: draws.next(),
                        },
                    };
                    (view.id, snatchers::Snatcher { mode })
                })
                .collect();
            let looks: Vec<P3> = (0..players.len())
                .map(|_| [0; 3].map(|_| finite_or_not(&mut draws)))
                .collect();
            let lit: Vec<bool> = (0..players.len()).map(|_| draws.next() % 2 == 0).collect();
            let open = draws.next();
            let clear = |[x, y, z]: [i32; 3]| (x ^ y ^ z) as u64 % 5 != open % 5;
            let ground = deep::Probe {
                ground: |[x, y, z]: [i32; 3]| (x ^ y ^ z) as u64 % 5 == open % 5,
                air: clear,
            };
            let (snatched, grabs) = snatchers::think(
                shape,
                now,
                &mut snatchers,
                &views,
                (&players, &lit, &keys),
                clear,
            );
            let grabbed = grabs.iter().filter_map(|g| g.to);
            assert!(
                grabbed.clone().all(|p| p.iter().all(|v| v.is_finite())),
                "{now}: {grabs:?}"
            );
            let ring = serpents::ring(shape);
            let mut serpents: Vec<(u128, serpents::Serpent)> = views
                .iter()
                .map(|view| {
                    let stray = draws.next().is_multiple_of(2).then(|| draws.next());
                    (view.id, serpents::Serpent { stray })
                })
                .collect();
            let catches: Vec<P3> = (0..draws.next() % 2)
                .map(|_| [0; 3].map(|_| finite_or_not(&mut draws)))
                .filter(|p| p.iter().all(|v| v.is_finite()))
                .collect();
            let orders = swifts::think(shape, now, &mut swifts, &views)
                .into_iter()
                .chain(tortoises::think(now, &mut tortoises, &views))
                .chain(weavers::think(now, &mut weavers, &views, &players, &keys))
                .chain(prowlers::think(
                    now,
                    &mut prowlers,
                    &views,
                    (&players, &looks, &keys),
                    &ground,
                ))
                .chain(snatched)
                .chain(serpents::think(
                    shape,
                    &ring,
                    now,
                    &mut serpents,
                    &views,
                    (&players, &catches),
                ))
                .chain(parasols::think(shape, now, &mut parasols, &views, &players))
                .chain(wyverns::think(
                    shape,
                    now,
                    matriarch,
                    &mut wyverns,
                    &views,
                    &players,
                    &keys,
                ))
                .collect::<Vec<_>>();
            assert!(orders.iter().all(|(_, o)| finite(o)), "{now}: {orders:?}");
            // the same mobs hatched from an egg anywhere
            let hatched: Vec<Hatched> = views
                .iter()
                .map(|&view| Hatched {
                    view,
                    point: point(&mut draws),
                })
                .collect();
            let orders = swifts::think_hatched(now, &hatched)
                .into_iter()
                .chain(parasols::think_hatched(now, &hatched))
                .chain(wyverns::think_hatched(
                    now,
                    matriarch,
                    &mut wyverns,
                    &hatched,
                    &players,
                ))
                .collect::<Vec<_>>();
            assert!(orders.iter().all(|(_, o)| finite(o)), "{now}: {orders:?}");
            assert!(
                orders.iter().all(|(_, o)| *o != Order::Remove),
                "{orders:?}"
            );
            // ground under every cell where a draw says so, air over it
            let solid = draws.next();
            let webs: Vec<weavers::Web> = (0..draws.next() % 3)
                .map(|_| weavers::Web {
                    flat: if draws.next() % 2 == 0 { 0 } else { 2 },
                    hub: point(&mut draws).map(|v| v as i32),
                })
                .collect();
            let probe = deep::Probe {
                ground: |[x, y, z]: [i32; 3]| (x ^ y ^ z) as u64 % 7 == solid % 7,
                air: |[x, y, z]: [i32; 3]| (x ^ y ^ z) as u64 % 7 != solid % 7,
            };
            let spawns = swifts::spawns(shape, now, &players, |_, _| 0)
                .into_iter()
                .chain(parasols::spawns(shape, now, &players, |_, _| 0, |_| true))
                .chain(tortoises::spawns(shape, now, &players, |_, _| 0, &probe))
                .chain(weavers::spawns(
                    shape,
                    now,
                    &players,
                    |_, _| 0,
                    &probe,
                    &webs,
                ))
                .chain(prowlers::spawns(shape, now, &players, |_, _| 0, &probe))
                .chain(snatchers::spawns(shape, now, &players, |_, _| 0, |_| true))
                .chain(serpents::spawn(
                    shape,
                    &ring,
                    now,
                    &players,
                    0,
                    &mut None,
                    |_| true,
                ))
                .chain(
                    wyverns::spawns(
                        shape,
                        now,
                        matriarch,
                        &players,
                        &wyverns,
                        (draws.next() % 4) as u32,
                        &mut vec![Some(draws.next()); (draws.next() % 12) as usize],
                    )
                    .into_iter()
                    .map(|(_, at)| at),
                )
                .collect::<Vec<_>>();
            assert!(
                spawns.iter().flatten().all(|v| v.is_finite()),
                "{now}: {spawns:?}"
            );
        }
    }
}
