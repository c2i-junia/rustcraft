//! The parasols. At night, for each player inside the shaft above the Veil (in the Rim band, `r
//! < R0`, over `VEIL_TOP`), while fewer than `CAP` parasols are within `CAP_RADIUS` of it, one
//! appears each call (once a second) at `y = VEIL_TOP + 1`, in an air column `RING` from the
//! player horizontally, at least `WALL_CLEAR` from the wall. Each rises at `RISE` toward a
//! height drawn in `HEIGHTS`, drifting sideways by up to `DRIFT` a second, away from the wall
//! when it comes within `WALL_CLEAR`; there it bobs, `BOB` up and down. By day each sinks
//! straight down; one under `VEIL_TOP - 3`, or still out after `DAY_OUT` ticks of day, is
//! removed. A parasol farther than `FAR` from every player is removed.
//!
//! A step of a parasol is what it flies in a think (`THINK_SECONDS`): the engine flies it there
//! at its speed, 1.2, and it stops on the point until the next think, so its speed is the
//! step's.
//!
//! A parasol remembers its height, drawn from its id, and the tick it was first seen by day.
//!
//! A parasol hatched from a spawn egg (`think_hatched`) is never removed, by day or night: it
//! floats over its egg point, at a height drawn in `HATCHED_OVER`, bobbing `BOB`, and drifts
//! round a circle `HATCHED_DRIFT` from the point in `HATCHED_ROUND` ticks, at `RISE` at most.

use std::f32::consts::TAU;

use super::{
    clock, distance, hash, polar, remember, unit, wall_at, Hatched, Order, Seen, View, P3,
    THINK_SECONDS, THINK_TICKS,
};
use crate::{band, outline, Band, Shape, VEIL_TOP};

/// The parasols near a player, at most, and how near.
pub const CAP: u32 = 30;
pub const CAP_RADIUS: f32 = 96.0;
/// How far from the player, horizontally, a parasol appears.
pub const RING: (f32, f32) = (24.0, 80.0);
/// How far from the wall a parasol appears, and keeps.
pub const WALL_CLEAR: f32 = 12.0;
/// The heights a parasol rises to.
pub const HEIGHTS: (f32, f32) = (10.0, 85.0);
/// How fast a parasol rises and sinks, and drifts, in blocks a second.
pub const RISE: f32 = 1.2;
pub const DRIFT: f32 = 0.3;
/// How far up and down a parasol bobs at its height, and the ticks of a bob.
pub const BOB: f32 = 2.0;
const BOB_TICKS: u64 = 240;
/// How deep under the Veil's top a sinking parasol is removed.
pub const SUNK: f32 = 3.0;
/// The ticks of day a parasol stays out, at most.
pub const DAY_OUT: u64 = 1200;
/// How far from every player a parasol is removed.
pub const FAR: f32 = 160.0;
/// The columns tried for a player in a call.
const ATTEMPTS: u64 = 8;
/// The ticks over which a parasol's drift turns round.
const DRIFT_TICKS: u64 = 2400;
/// A hatched parasol: the heights over its egg point it floats at, how far from the point it
/// drifts round, and the ticks of a round.
pub const HATCHED_OVER: (f32, f32) = (3.0, 6.0);
pub const HATCHED_DRIFT: f32 = 4.0;
const HATCHED_ROUND: u64 = 2400;
const HEIGHT_SALT: u64 = 11;
const BOB_SALT: u64 = 12;
const DRIFT_SALT: u64 = 13;
const SPAWN_SALT: u64 = 14;

/// What a parasol remembers: the height it rises to, and the tick it was first seen by day,
/// since the last night.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parasol {
    pub height: f32,
    pub day: Option<u64>,
}

/// What each of `views`, the parasols awake, is to do at `now`, with what `parasols`
/// remember of them and where `players` are; the parasols no longer among the views are
/// forgotten.
pub fn think(
    shape: &Shape,
    now: u64,
    parasols: &mut Vec<(u128, Parasol)>,
    views: &[View],
    players: &[Seen],
) -> Vec<(u128, Order)> {
    let sound = |parasol: &Parasol| (HEIGHTS.0..=HEIGHTS.1).contains(&parasol.height);
    let new = |view: &View| Parasol {
        height: HEIGHTS.0 + unit(hash(view.id, HEIGHT_SALT, 0)) * (HEIGHTS.1 - HEIGHTS.0),
        day: None,
    };
    let slots = remember(parasols, views, sound, new);
    let orders: Vec<(u128, Order)> = views
        .iter()
        .zip(&slots)
        .map(|(view, &slot)| {
            let parasol = &mut parasols[slot].1;
            let order = if players.iter().all(|p| distance(p.at, view.at) > FAR) {
                Order::Remove
            } else if clock::is_night(now) {
                parasol.day = None;
                Order::FlyTo(rise(shape, *parasol, view, now))
            } else {
                // the first tick seen by day; one from a later clock is a clock set back
                let since = parasol.day.filter(|&since| since <= now).unwrap_or(now);
                parasol.day = Some(since);
                if view.at[1] < VEIL_TOP as f32 - SUNK || now - since >= DAY_OUT {
                    Order::Remove
                } else {
                    let [x, y, z] = view.at;
                    Order::FlyTo([x, y - RISE * THINK_SECONDS, z])
                }
            };
            (view.id, order)
        })
        .collect();
    let removed = |id: &u128| {
        orders
            .iter()
            .any(|(other, order)| other == id && *order == Order::Remove)
    };
    parasols.retain(|(id, _)| !removed(id));
    orders
}

/// What each of `hatched`, the parasols hatched from a spawn egg awake, is to do at `now`:
/// float round its egg point, a step of `RISE` at most toward where it bobs on its round.
pub fn think_hatched(now: u64, hatched: &[Hatched]) -> Vec<(u128, Order)> {
    hatched
        .iter()
        .map(|h| {
            let id = h.view.id;
            let [x, y, z] = h.point;
            let over =
                HATCHED_OVER.0 + unit(hash(id, HEIGHT_SALT, 0)) * (HATCHED_OVER.1 - HATCHED_OVER.0);
            let turn = (now + THINK_TICKS) % HATCHED_ROUND;
            let turn =
                unit(hash(id, DRIFT_SALT, 0)) * TAU + TAU * turn as f32 / HATCHED_ROUND as f32;
            let to = [
                x + HATCHED_DRIFT * turn.cos(),
                y + over + BOB * bob(id, now).sin(),
                z + HATCHED_DRIFT * turn.sin(),
            ];
            let [dx, dy, dz] = [0, 1, 2].map(|axis| to[axis] - h.view.at[axis]);
            let (far, step) = (distance(to, h.view.at), RISE * THINK_SECONDS);
            let order = if far <= step || !far.is_finite() {
                Order::FlyTo(to)
            } else {
                let k = step / far;
                let [ax, ay, az] = h.view.at;
                Order::FlyTo([ax + k * dx, ay + k * dy, az + k * dz])
            };
            (id, order)
        })
        .collect()
}

/// The angle of the bob of the parasol `id` a think after `now`.
fn bob(id: u128, now: u64) -> f32 {
    let bob = (now + THINK_TICKS) % BOB_TICKS;
    unit(hash(id, BOB_SALT, 0)) * TAU + TAU * bob as f32 / BOB_TICKS as f32
}

/// Where the parasol `parasol`, seen as `view`, flies in a think at night: up or down toward
/// its height, where it bobs, at `RISE` at most, and aside at `DRIFT`, away from the wall
/// within `WALL_CLEAR` of it.
fn rise(shape: &Shape, parasol: Parasol, view: &View, now: u64) -> P3 {
    let [x, y, z] = view.at;
    let step = RISE * THINK_SECONDS;
    let up = (parasol.height + BOB * bob(view.id, now).sin() - y).clamp(-step, step);
    let (angle, r) = polar(shape, view.at);
    let aside = if r > wall_at(shape, y, angle) - WALL_CLEAR {
        angle + TAU / 2.0
    } else {
        let turn = (now % DRIFT_TICKS) as f32 / DRIFT_TICKS as f32;
        unit(hash(view.id, DRIFT_SALT, 0)) * TAU + 0.5 * (TAU * turn).sin()
    };
    let drift = DRIFT * THINK_SECONDS;
    [x + drift * aside.cos(), y + up, z + drift * aside.sin()]
}

/// Where parasols are to appear at `now`, a column for each of `players` inside the shaft over
/// the Veil around which `count_near(point, radius)`, the parasols within `radius` of the point,
/// counts fewer than `CAP` within `CAP_RADIUS`; `is_air` tells the cells of air.
pub fn spawns(
    shape: &Shape,
    now: u64,
    players: &[Seen],
    count_near: impl Fn(P3, f32) -> u32,
    is_air: impl Fn([i32; 3]) -> bool,
) -> Vec<P3> {
    if !clock::is_night(now) {
        return Vec::new();
    }
    let y = VEIL_TOP + 1;
    let mut points = Vec::new();
    for (n, player) in players.iter().enumerate() {
        let [px, py, pz] = player.at;
        let (angle, r) = polar(shape, player.at);
        let cell = [px, py, pz].map(|v| v.floor() as i32);
        let inside = band(&shape.site, cell[0], cell[1], cell[2]) == Some(Band::Rim)
            && r < outline(shape, angle)
            && py > VEIL_TOP as f32;
        if !inside || count_near(player.at, CAP_RADIUS) >= CAP {
            continue;
        }
        let column = (0..ATTEMPTS).find_map(|k| {
            let h = hash(n as u128, SPAWN_SALT + k, now);
            let (far, turn) = (RING.0 + unit(h) * (RING.1 - RING.0), unit(h << 24) * TAU);
            let x = (px + far * turn.cos()).floor() as i32;
            let z = (pz + far * turn.sin()).floor() as i32;
            let at = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
            let (angle, r) = polar(shape, at);
            (r < wall_at(shape, at[1], angle) - WALL_CLEAR && is_air([x, y, z])).then_some(at)
        });
        points.extend(column);
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    const NIGHT: u64 = 7 * clock::DAY;
    const DAY: u64 = NIGHT + clock::DAWN;

    /// A player in the shaft, 60 from the centre, at y -10.
    fn player() -> Seen {
        Seen {
            at: [60.5, -10.0, 0.5],
            prey: true,
        }
    }

    #[test]
    fn parasols_rise_by_night_and_sink_by_day() {
        let shape = tested();
        let players = [player()];
        let start = [30.5, VEIL_TOP as f32 + 1.6, 10.5];
        let mut view = View {
            id: 0xABCD_1234_5678,
            at: start,
            health: 4,
        };
        let mut parasols = Vec::new();
        // by night: up at RISE, sideways at DRIFT at most, to its height, where it bobs
        let mut highest = f32::MIN;
        for k in 0..1000 {
            let now = NIGHT + k * THINK_TICKS;
            let orders = think(shape, now, &mut parasols, &[view], &players);
            let [(id, Order::FlyTo(to))] = orders[..] else {
                panic!("{now}: {orders:?}");
            };
            assert_eq!(id, view.id);
            let (up, aside) = (
                to[1] - view.at[1],
                (to[0] - view.at[0]).hypot(to[2] - view.at[2]),
            );
            assert!(up.abs() <= RISE * THINK_SECONDS + 1e-4, "{now}: up {up}");
            assert!(
                aside <= DRIFT * THINK_SECONDS + 1e-4,
                "{now}: aside {aside}"
            );
            if k < 100 {
                assert!(up > 0.0, "{now}: rises");
            }
            view.at = to;
            highest = highest.max(to[1]);
        }
        let height = parasols[0].1.height;
        assert!((HEIGHTS.0..=HEIGHTS.1).contains(&height), "{height}");
        assert!(highest <= height + BOB + 1e-3 && highest >= height + BOB - 0.5);
        assert!(
            (view.at[1] - height).abs() <= BOB + 1e-3,
            "{:?} at {height}",
            view.at
        );
        // by day: straight down; out after 60 s of day, from the top of the heights
        view.at[1] = HEIGHTS.1;
        let high = view.at;
        for k in 0.. {
            let now = DAY + k * THINK_TICKS;
            let orders = think(shape, now, &mut parasols, &[view], &players);
            if k * THINK_TICKS >= DAY_OUT {
                assert_eq!(orders, [(view.id, Order::Remove)]);
                break;
            }
            let [(_, Order::FlyTo(to))] = orders[..] else {
                panic!("{now}: {orders:?}");
            };
            assert_eq!([to[0], to[2]], [view.at[0], view.at[2]]);
            assert!((view.at[1] - to[1] - RISE * THINK_SECONDS).abs() < 1e-4);
            view.at = to;
        }
        assert!(view.at[1] < high[1] - 50.0);
        // one under the Veil is removed at once, by day; by night it rises again
        let mut parasols = Vec::new();
        let under = View {
            at: [30.5, VEIL_TOP as f32 - SUNK - 0.5, 10.5],
            ..view
        };
        let orders = think(shape, DAY + 40, &mut parasols, &[under], &players);
        assert_eq!(orders, [(under.id, Order::Remove)]);
        let orders = think(shape, NIGHT + 40, &mut parasols, &[under], &players);
        assert!(matches!(orders[..], [(_, Order::FlyTo(to))] if to[1] > under.at[1]));
        // one far from every player is removed, by night as by day
        let far = View {
            at: [30.5, 20.0, 230.5],
            ..view
        };
        for now in [NIGHT, DAY] {
            let orders = think(shape, now, &mut parasols, &[far], &players);
            assert_eq!(orders, [(far.id, Order::Remove)]);
        }
    }

    #[test]
    fn a_hatched_parasol_floats_round_its_egg_point_by_day_and_night() {
        // far out of the shaft, with no player anywhere, under the Veil's height
        for point in [[3000.5, 70.0, 3000.5], [0.5, VEIL_TOP as f32 - 40.0, 0.5]] {
            let mut h = Hatched {
                view: View {
                    id: 0x5EED_0001,
                    at: point,
                    health: 4,
                },
                point,
            };
            // the margin of f32s some thousands of blocks out
            let step = RISE * THINK_SECONDS + 1e-3;
            // a whole day and night, from noon
            let noon = 7 * clock::DAY + 18_000;
            for k in 0..clock::DAY / THINK_TICKS {
                let now = noon + k * THINK_TICKS;
                let orders = think_hatched(now, &[h]);
                let [(id, Order::FlyTo(to))] = orders[..] else {
                    panic!("{now}: {orders:?}");
                };
                assert_eq!(id, h.view.id);
                assert!(distance(to, h.view.at) <= step, "{now}: {to:?}");
                // risen to its height within a minute, then round the point
                if k >= 300 {
                    let across = (to[0] - point[0]).hypot(to[2] - point[2]);
                    let over = to[1] - point[1];
                    assert!(across <= HATCHED_DRIFT + 0.5, "{now}: {across}");
                    let (low, high) = (HATCHED_OVER.0 - BOB, HATCHED_OVER.1 + BOB);
                    assert!((low - 0.5..=high + 0.5).contains(&over), "{now}: {over}");
                }
                h.view.at = to;
            }
        }
    }

    #[test]
    fn parasols_are_capped_around_a_player() {
        let shape = tested();
        let p = player();
        let air = |_: [i32; 3]| true;
        let spawned = spawns(shape, NIGHT + 20, &[p], |_, _| 0, air);
        assert_eq!(spawned.len(), 1);
        // all around the player
        let mut quarters = [0; 4];
        for now in (NIGHT..NIGHT + 2000).step_by(20) {
            for at in spawns(shape, now, &[p], |_, _| CAP - 1, air) {
                let turn = (at[2] - p.at[2]).atan2(at[0] - p.at[0]).rem_euclid(TAU);
                quarters[(turn / TAU * 4.0) as usize % 4] += 1;
                assert_eq!(at[1], VEIL_TOP as f32 + 1.0);
                let aside = (at[0] - p.at[0]).hypot(at[2] - p.at[2]);
                assert!((RING.0 - 1.0..=RING.1 + 1.0).contains(&aside), "{aside}");
                let (angle, r) = polar(shape, at);
                assert!(r < wall_at(shape, at[1], angle) - WALL_CLEAR + 1.0);
            }
        }
        assert!(quarters.iter().all(|&n| n >= 10), "{quarters:?}");
        let counted = |at: P3, radius: f32| {
            assert_eq!((at, radius), (p.at, CAP_RADIUS));
            CAP
        };
        assert!(spawns(shape, NIGHT + 20, &[p], counted, air).is_empty());
        // none by day
        assert!(spawns(shape, DAY + 20, &[p], |_, _| 0, air).is_empty());
        // none for a player out of the shaft, or under the Veil
        for at in [[250.5, 80.0, 0.5], [60.5, VEIL_TOP as f32 - 1.0, 0.5]] {
            let seen = Seen { at, ..p };
            assert!(spawns(shape, NIGHT + 20, &[seen], |_, _| 0, air).is_empty());
        }
        // none in a column that is not air
        assert!(spawns(shape, NIGHT + 20, &[p], |_, _| 0, |_| false).is_empty());
        let only_y = |[_, y, _]: [i32; 3]| y == VEIL_TOP + 1;
        assert_eq!(spawns(shape, NIGHT + 20, &[p], |_, _| 0, only_y).len(), 1);
        // one a call for each player
        let other = Seen {
            at: [-60.5, 20.0, 0.5],
            ..p
        };
        assert_eq!(
            spawns(shape, NIGHT + 20, &[p, other], |_, _| 0, air).len(),
            2
        );
    }
}
