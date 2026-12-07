//! The rock swifts: 8 colonies on the wall, at angles drawn from the site, `COLONY_CLEAR` from
//! every curtain and `APART` from each other, `y` in [10, 60], at the wall's point. A colony
//! keeps `KEEP` swifts within `KEEP_RADIUS` while a player is within `PLAYER_NEAR` of it: they
//! appear `OUT` from the wall, at most `SPAWNS` a call (once a second). By day each swift flies
//! loops in front of its colony: an ellipse along the wall, `LENGTH` long, from `NEAR` to `FAR`
//! out of it, `RISE` up and down, each swift at its own phase, the next point `AHEAD` ticks
//! ahead with a jitter of `JITTER`, the loop drawn in within `REACH` of the colony's point where
//! the wall juts out. At night they go to the colony's point and stand.
//!
//! A swift remembers its colony, the nearest when it was first seen, and its phase, drawn from
//! its id. A colony's swifts past `KEEP` among those `think` sees are removed, the newest
//! first: the populations stay bounded whatever the counts missed.
//!
//! A swift hatched from a spawn egg (`think_hatched`) is of no colony and never removed: by day
//! it flies a small loop round its egg point, `HATCHED_LOOP` from it, `HATCHED_OVER` over it and
//! `HATCHED_RISE` up and down, at its phase and with the same jitter; at night it flies to
//! `HATCHED_PERCH` over the point and stands.

use std::f32::consts::TAU;

use super::{
    at_polar, clock, distance, hash, remember, unit, wall_at, Hatched, Order, Seen, View, P3,
};
use crate::site::draw;
use crate::{rivers, wall_radius, Shape};

/// How many colonies, and the swifts each keeps within `KEEP_RADIUS` of its point.
pub const COLONIES: usize = 8;
pub const KEEP: u32 = 7;
pub const KEEP_RADIUS: f32 = 40.0;
/// How near a colony a player keeps it peopled.
pub const PLAYER_NEAR: f32 = 96.0;
/// How far out of the wall a swift appears.
pub const OUT: f32 = 3.0;
/// The swifts that appear in a call of `spawns`, at most.
pub const SPAWNS: usize = 2;
/// How far, in radians, a colony is from every curtain, and from the other colonies when the
/// wall has room.
const COLONY_CLEAR: f32 = 0.15;
const APART: f32 = 0.3;
/// The heights of the colonies.
const HEIGHTS: (i32, i32) = (10, 60);
/// The loop: its length along the wall (drawn for each colony), how far out of the wall it
/// goes, and how far up and down.
const LENGTH: (f32, f32) = (20.0, 50.0);
const NEAR: f32 = 6.0;
const FAR: f32 = 20.0;
const RISE: f32 = 12.0;
/// How fast a swift goes round its loop, in blocks a second: under its speed of 10, so that it
/// keeps up with the point it flies to.
const LOOP_SPEED: f32 = 8.0;
/// How far ahead on its loop a swift flies to, in ticks, and how far that point is shaken.
const AHEAD: u64 = 5;
const JITTER: f32 = 1.5;
/// How far from its colony's point a swift's loop goes, at most: inside `KEEP_RADIUS`.
const REACH: f32 = KEEP_RADIUS - 1.0;
/// How near its colony's point a swift is there.
const ROOSTED: f32 = 2.0;
/// A hatched swift's loop round its egg point: its radius, its height over the point, how far
/// up and down it goes; and how high over the point it stands at night.
pub const HATCHED_LOOP: f32 = 5.0;
pub const HATCHED_OVER: f32 = 3.0;
pub const HATCHED_RISE: f32 = 1.0;
pub const HATCHED_PERCH: f32 = 0.5;
/// The numbers drawn for the colonies, and the salts of a swift's draws.
const DRAWS: u64 = 120_000;
const ATTEMPTS: u64 = 400;
const PHASE_SALT: u64 = 1;
const JITTER_SALT: u64 = 2;

/// What a swift remembers: its colony, an index of `colonies`, and its phase on the loop, in
/// radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swift {
    pub colony: u16,
    pub phase: f32,
}

/// A colony: its angle and height, its point on the wall, and the length of its loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colony {
    angle: f32,
    y: f32,
    at: P3,
    /// The wall's radius at the colony's point.
    at_r: f32,
    length: f32,
}

/// The colonies of the shape, drawn once.
pub(crate) fn plan(shape: &Shape) -> Vec<Colony> {
    let site = &shape.site;
    let curtains: Vec<f32> = rivers(shape).iter().map(|r| r.angle).collect();
    let mut angles: Vec<(f32, u64)> = Vec::new();
    // the angles clear of the curtains, and of each other while the wall has room
    for apart in [APART, COLONY_CLEAR] {
        for n in 0..ATTEMPTS {
            if angles.len() == COLONIES {
                break;
            }
            let angle = unit(draw(site, DRAWS + n)) * TAU;
            if curtains.iter().all(|&c| turn(angle, c) >= COLONY_CLEAR)
                && angles.iter().all(|&(a, _)| turn(angle, a) >= apart)
            {
                angles.push((angle, n));
            }
        }
    }
    angles
        .into_iter()
        .map(|(angle, n)| {
            let hash = draw(site, DRAWS + ATTEMPTS + n);
            let span = (HEIGHTS.1 - HEIGHTS.0 + 1) as u64;
            let y = HEIGHTS.0 + (hash % span) as i32;
            let r = wall_radius(shape, y, angle);
            Colony {
                angle,
                y: y as f32,
                at: at_polar(shape, angle, r, y as f32),
                at_r: r,
                length: LENGTH.0 + unit(hash << 24) * (LENGTH.1 - LENGTH.0),
            }
        })
        .collect()
}

/// How far apart the angles `a` and `b` are, in radians, from 0 to π.
fn turn(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// The points of the colonies on the wall.
pub fn colonies(shape: &Shape) -> Vec<P3> {
    shape.colonies().iter().map(|c| c.at).collect()
}

/// What each of `views`, the swifts awake, is to do at `now`, with what `swifts` remember of
/// them; the swifts no longer among the views are forgotten.
pub fn think(
    shape: &Shape,
    now: u64,
    swifts: &mut Vec<(u128, Swift)>,
    views: &[View],
) -> Vec<(u128, Order)> {
    let colonies = shape.colonies();
    if colonies.is_empty() {
        return views.iter().map(|view| (view.id, Order::Stand)).collect();
    }
    let sound = |swift: &Swift| (swift.colony as usize) < colonies.len() && swift.phase.is_finite();
    let new = |view: &View| Swift {
        colony: nearest(colonies, view.at) as u16,
        phase: unit(hash(view.id, PHASE_SALT, 0)) * TAU,
    };
    let slots = remember(swifts, views, sound, new);
    // each colony keeps its `KEEP` oldest swifts, the ids growing with time
    let mut kept = vec![Vec::new(); colonies.len()];
    for (view, &slot) in views.iter().zip(&slots) {
        kept[swifts[slot].1.colony as usize].push(view.id);
    }
    for ids in &mut kept {
        ids.sort_unstable();
        ids.truncate(KEEP as usize);
    }
    let orders: Vec<(u128, Order)> = views
        .iter()
        .zip(&slots)
        .map(|(view, &slot)| {
            let swift = swifts[slot].1;
            let colony = &colonies[swift.colony as usize];
            let order = if !kept[swift.colony as usize].contains(&view.id) {
                Order::Remove
            } else if clock::is_night(now) {
                if distance(view.at, colony.at) <= ROOSTED {
                    Order::Stand
                } else {
                    Order::FlyTo(colony.at)
                }
            } else {
                Order::FlyTo(on_loop(shape, colony, swift, view.id, now))
            };
            (view.id, order)
        })
        .collect();
    swifts.retain(|(id, _)| kept.iter().any(|ids| ids.contains(id)));
    orders
}

/// The colony of `colonies` nearest `at`.
fn nearest(colonies: &[Colony], at: P3) -> usize {
    (0..colonies.len())
        .min_by(|&a, &b| distance(colonies[a].at, at).total_cmp(&distance(colonies[b].at, at)))
        .unwrap_or(0)
}

/// Where the swift `swift`, of id `id`, flies to at `now` on the loop of its colony `colony`:
/// `AHEAD` ticks ahead, shaken by `JITTER` along the wall, up and out of it. Its height shaken
/// first, the wall's radius is taken there, so that the point stays out of the wall's beds.
/// Where the wall above or below the colony juts out, the loop comes in nearer the wall, so
/// that the swift stays within `KEEP_RADIUS` of its colony, where `spawns` counts it.
fn on_loop(shape: &Shape, colony: &Colony, swift: Swift, id: u128, now: u64) -> P3 {
    let half = colony.length / 2.0;
    let (middle, width) = ((NEAR + FAR) / 2.0, (FAR - NEAR) / 2.0);
    // about the length of the loop, for its period
    let around = TAU * ((half * half + width * width + RISE * RISE) / 2.0).sqrt();
    let period = ((around / LOOP_SPEED * 20.0) as u64).max(1);
    let t = (now % period + AHEAD) as f32 / period as f32;
    let u = swift.phase + TAU * t;
    let coarse = now / AHEAD;
    let [along, up, out] =
        [0, 1, 2].map(|axis| JITTER * (2.0 * unit(hash(id, JITTER_SALT + axis, coarse)) - 1.0));
    // along the wall's arc, then out of the wall where the loop's point is
    let angle = colony.angle + (half * u.cos() + along) / colony.at_r;
    let y = colony.y + RISE * (u + 1.0).sin() + up;
    let r = wall_at(shape, y, angle) - (middle + width * u.sin() + out);
    // the least radius at `angle` and `y` within `REACH` of the colony's point
    let (turn, rise) = (angle - colony.angle, y - colony.y);
    let across = REACH * REACH - rise * rise - (colony.at_r * turn.sin()).powi(2);
    let r = if across > 0.0 {
        r.max(colony.at_r * turn.cos() - across.sqrt())
    } else {
        r
    };
    at_polar(shape, angle, r, y)
}

/// What each of `hatched`, the swifts hatched from a spawn egg awake, is to do at `now`: loop
/// round its egg point by day, stand over it at night.
pub fn think_hatched(now: u64, hatched: &[Hatched]) -> Vec<(u128, Order)> {
    hatched
        .iter()
        .map(|h| {
            let [x, y, z] = h.point;
            let perch = [x, y + HATCHED_PERCH, z];
            let order = if !clock::is_night(now) {
                Order::FlyTo(round_point(h, now))
            } else if distance(h.view.at, perch) <= ROOSTED {
                Order::Stand
            } else {
                Order::FlyTo(perch)
            };
            (h.view.id, order)
        })
        .collect()
}

/// Where the hatched swift `h` flies to at `now` on its loop round its egg point: `AHEAD` ticks
/// ahead at `LOOP_SPEED`, shaken by `JITTER` on each axis.
fn round_point(h: &Hatched, now: u64) -> P3 {
    let id = h.view.id;
    let period = ((TAU * HATCHED_LOOP / LOOP_SPEED * 20.0) as u64).max(1);
    let t = (now % period + AHEAD) as f32 / period as f32;
    let u = unit(hash(id, PHASE_SALT, 0)) * TAU + TAU * t;
    let coarse = now / AHEAD;
    let [jx, jy, jz] =
        [0, 1, 2].map(|axis| JITTER * (2.0 * unit(hash(id, JITTER_SALT + axis, coarse)) - 1.0));
    let [x, y, z] = h.point;
    [
        x + HATCHED_LOOP * u.cos() + jx,
        y + HATCHED_OVER + HATCHED_RISE * (u + 1.0).sin() + jy,
        z + HATCHED_LOOP * u.sin() + jz,
    ]
}

/// Where swifts are to appear at `now`, at most `SPAWNS`: `OUT` from the wall at each colony
/// within `PLAYER_NEAR` of one of `players` where `count_near(point, radius)`, the swifts
/// within `radius` of the point, counts fewer than `KEEP` within `KEEP_RADIUS`.
pub fn spawns(
    shape: &Shape,
    now: u64,
    players: &[Seen],
    count_near: impl Fn(P3, f32) -> u32,
) -> Vec<P3> {
    let colonies = shape.colonies();
    let mut points = Vec::new();
    // from a colony that changes every second, so that every colony has its turn
    let first = (now / 20 % colonies.len().max(1) as u64) as usize;
    for k in 0..colonies.len() {
        let colony = &colonies[(first + k) % colonies.len()];
        if !players
            .iter()
            .any(|p| distance(p.at, colony.at) <= PLAYER_NEAR)
        {
            continue;
        }
        let missing = KEEP.saturating_sub(count_near(colony.at, KEEP_RADIUS)) as usize;
        let r = wall_at(shape, colony.y, colony.angle) - OUT;
        for n in 0..missing.min(SPAWNS - points.len()) {
            points.push(at_polar(shape, colony.angle, r, colony.y + n as f32));
        }
        if points.len() == SPAWNS {
            break;
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life::{polar, Hatched, THINK_TICKS};
    use crate::*;

    #[test]
    fn eight_colonies_on_the_wall_clear_of_the_curtains() {
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let colonies = shape.colonies();
            assert_eq!(colonies.len(), COLONIES, "{site:?}");
            for (k, c) in colonies.iter().enumerate() {
                assert!((10.0..=60.0).contains(&c.y));
                let (angle, r) = polar(&shape, c.at);
                assert!((r - wall_at(&shape, c.y, angle)).abs() < 0.1);
                for river in rivers(&shape) {
                    assert!(turn(c.angle, river.angle) >= COLONY_CLEAR);
                }
                for other in &colonies[..k] {
                    assert!(turn(c.angle, other.angle) >= APART, "{site:?}");
                }
            }
        }
    }

    /// The point `OUT` from the wall at the colony `c`, where its swifts appear.
    fn spawn_point(shape: &Shape, c: &Colony) -> P3 {
        let r = wall_at(shape, c.y, c.angle) - OUT;
        at_polar(shape, c.angle, r, c.y)
    }

    #[test]
    fn swifts_loop_in_front_of_their_colony_by_day_and_roost_at_night() {
        for site in SITES {
            loop_and_roost(&Shape::new(site, &|_, _| TEST_GROUND));
        }
    }

    /// 7 swifts a colony of `shape` loop by day, 600 thinks, then roost.
    fn loop_and_roost(shape: &Shape) {
        let colonies = shape.colonies();
        let mut views: Vec<View> = colonies
            .iter()
            .enumerate()
            .flat_map(|(n, c)| {
                (0..KEEP as u128).map(move |k| View {
                    id: ((n as u128) << 70) | (k * 7919),
                    at: spawn_point(shape, c),
                    health: 2,
                })
            })
            .collect();
        let colony_of = |id: u128| (id >> 70) as usize;
        let mut swifts = Vec::new();
        // by day, each think moves each swift to where it was told
        let dawn = 3 * clock::DAY + clock::DAWN;
        for k in 0..600 {
            let now = dawn + k * THINK_TICKS;
            let orders = think(shape, now, &mut swifts, &views);
            assert_eq!(orders.len(), views.len());
            for (id, order) in orders {
                let c = &colonies[colony_of(id)];
                let Order::FlyTo(to) = order else {
                    panic!("{now}: {id} told {order:?}");
                };
                assert!(
                    distance(to, c.at) <= KEEP_RADIUS,
                    "{now}: {to:?} from {c:?}"
                );
                let (angle, r) = polar(shape, to);
                assert!(
                    r < wall_at(shape, to[1], angle),
                    "{now}: {to:?} in the wall"
                );
                views.iter_mut().find(|v| v.id == id).unwrap().at = to;
            }
        }
        assert!(swifts
            .iter()
            .all(|(id, swift)| swift.colony as usize == colony_of(*id)));
        // at night, they fly to their colony's point, and stand there
        let night = 4 * clock::DAY;
        for k in 0..3 {
            let orders = think(shape, night + k * THINK_TICKS, &mut swifts, &views);
            assert_eq!(orders.len(), views.len());
            for (id, order) in orders {
                let c = &colonies[colony_of(id)];
                let view = views.iter_mut().find(|v| v.id == id).unwrap();
                if distance(view.at, c.at) <= ROOSTED {
                    assert_eq!(order, Order::Stand);
                } else {
                    assert_eq!(order, Order::FlyTo(c.at));
                    view.at = c.at;
                }
            }
        }
        assert!(views.iter().all(|v| v.at == colonies[colony_of(v.id)].at));
    }

    #[test]
    fn hatched_swifts_loop_round_their_egg_point_and_are_never_removed() {
        // twice a colony's swifts on one point, far out of the shaft
        let point = [-4000.5, 64.0, 2500.5];
        let mut hatched: Vec<Hatched> = (0..2 * KEEP as u128)
            .map(|k| Hatched {
                view: View {
                    id: k * 7919 + 3,
                    at: point,
                    health: 2,
                },
                point,
            })
            .collect();
        let jitter = JITTER * 3f32.sqrt();
        let dawn = 3 * clock::DAY + clock::DAWN;
        for k in 0..600 {
            let now = dawn + k * THINK_TICKS;
            let orders = think_hatched(now, &hatched);
            assert_eq!(orders.len(), hatched.len());
            for (h, (id, order)) in hatched.iter_mut().zip(orders) {
                assert_eq!(id, h.view.id);
                let Order::FlyTo(to) = order else {
                    panic!("{now}: {id} told {order:?}");
                };
                let across = (to[0] - point[0]).hypot(to[2] - point[2]);
                assert!(across <= HATCHED_LOOP + jitter, "{now}: {to:?}");
                let over = to[1] - point[1];
                let (low, high) = (HATCHED_OVER - HATCHED_RISE, HATCHED_OVER + HATCHED_RISE);
                assert!(
                    (low - jitter..=high + jitter).contains(&over),
                    "{now}: {over}"
                );
                h.view.at = to;
            }
        }
        // at night, over the point, standing once there
        let night = 4 * clock::DAY;
        let perch = [point[0], point[1] + HATCHED_PERCH, point[2]];
        let orders = think_hatched(night, &hatched);
        assert!(
            orders.iter().all(|(_, o)| *o == Order::FlyTo(perch)),
            "{orders:?}"
        );
        hatched.iter_mut().for_each(|h| h.view.at = perch);
        let orders = think_hatched(night + THINK_TICKS, &hatched);
        assert!(orders.iter().all(|(_, o)| *o == Order::Stand), "{orders:?}");
    }

    #[test]
    fn a_colony_s_swifts_past_seven_are_removed_the_newest_first() {
        let shape = tested();
        let at = spawn_point(shape, &shape.colonies()[3]);
        let views: Vec<View> = (0..10)
            .rev()
            .map(|k| View {
                id: k,
                at,
                health: 2,
            })
            .collect();
        let mut swifts = Vec::new();
        let orders = think(shape, 30_000, &mut swifts, &views);
        for (id, order) in orders {
            assert_eq!(
                order == Order::Remove,
                id >= u128::from(KEEP),
                "{id}: {order:?}"
            );
        }
        assert_eq!(swifts.len(), KEEP as usize);
    }

    #[test]
    fn a_colony_keeps_seven_while_a_player_is_near() {
        let shape = tested();
        let colonies = shape.colonies();
        let first = &colonies[0];
        let near = Seen {
            at: spawn_point(shape, first),
            prey: true,
        };
        // the centre column is far from every colony
        let far = Seen {
            at: [0.5, first.y, 0.5],
            prey: true,
        };
        // the swifts counted near the first colony, and enough near the others
        let counted = |n: u32| {
            move |at: P3, radius: f32| {
                assert_eq!(radius, KEEP_RADIUS);
                if at == first.at {
                    n
                } else {
                    KEEP
                }
            }
        };
        assert_eq!(spawns(shape, 0, &[far], counted(0)), Vec::<P3>::new());
        assert_eq!(spawns(shape, 0, &[], |_, _| 0), Vec::<P3>::new());
        let point = spawn_point(shape, first);
        for (n, appear) in [(0, 2), (5, 2), (6, 1), (7, 0), (9, 0)] {
            let spawned = spawns(shape, 20, &[far, near], counted(n));
            assert_eq!(spawned.len(), appear, "{n} near");
            for at in spawned {
                assert!(distance(at, point) <= 2.0, "{at:?}, not by {point:?}");
            }
        }
        // never more than two a call, wherever the players are
        let everywhere: Vec<Seen> = colonies
            .iter()
            .map(|c| Seen {
                at: c.at,
                prey: false,
            })
            .collect();
        for now in (0..400).step_by(20) {
            assert_eq!(spawns(shape, now, &everywhere, |_, _| 0).len(), SPAWNS);
        }
    }
}
