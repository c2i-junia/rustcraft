//! The mist snatchers of the Veil. At night, for each player inside the shaft in the Veil or
//! within `NEAR` of it, while fewer than `CAP` snatchers are within `CAP_RADIUS` of it, one
//! appears each call (once a second) in the Veil (`deep::in_veil`), in the air, `RING` from the
//! player horizontally, at least `WALL_CLEAR` from the wall.
//!
//! A snatcher drifts in the fog. It hunts the nearest prey in the Veil within `SIGHT`: one who
//! holds no light in either hand (the gameplay tells which, `lit`) it flies at, to hang `OVER`
//! it; within `GRAB` of there it grabs it (`Mode::Drag`): it hurts it for `HURT`, and drags it
//! down `DRAG` blocks over `DRAG_TICKS`, the prey held still a step each think (`Grab`, which the
//! gameplay carries out by teleports, so that the drag adds nothing to a fall), its tendrils
//! round it. A prey on a ledge is first pulled aside, off it, to a column where its body goes
//! down (`column`). The drag ends early where a block is in the way, when the prey lights a
//! light, is no longer a prey, or day comes; then the snatcher lets go and flees up into the fog
//! for `FLEE_TICKS` (`Mode::Flee`). Two never hold the same prey. A prey holding a light keeps
//! it `KEEP_OFF` away: it circles round it.
//!
//! By day each sinks (`Mode::Sink`), and is removed under `SUNK` below the Veil's bottom or
//! after `DAY_OUT` ticks of day; one farther than `FAR` from every player is removed. A
//! snatcher remembers what it does: it is never saved, the night ends it.

use std::f32::consts::TAU;

use super::deep;
use super::{
    clock, distance, hash, polar, remember, unit, wall_at, Order, Seen, View, P3,
    PLAYER_HALF_HEIGHT, THINK_SECONDS, THINK_TICKS,
};
use crate::{Shape, VEIL_BOTTOM, VEIL_TOP};

/// The snatchers near a player, at most, and how near; and how far over or under the Veil a
/// player calls for them.
pub const CAP: u32 = 2;
pub const CAP_RADIUS: f32 = 64.0;
pub const NEAR: f32 = 30.0;
/// How far from the player, horizontally, a snatcher appears, at least how far from the wall,
/// and how far up or down from the player's height, within the Veil.
pub const RING: (f32, f32) = (20.0, 40.0);
pub const WALL_CLEAR: f32 = 6.0;
pub const HEIGHTS: f32 = 8.0;
/// Half the height of its box: its centre over its feet.
pub const HALF_HEIGHT: f32 = 0.8;
/// How far it sees a prey.
pub const SIGHT: f32 = 32.0;
/// How far over the centre of its prey its centre hangs while it holds it, its tendrils round
/// the prey, and how near that point it grabs it.
pub const OVER: f32 = 2.5;
pub const GRAB: f32 = 2.0;
/// What a grab hurts, and how far down and how long the drag is.
pub const HURT: u32 = 2;
pub const DRAG: f32 = 20.0;
pub const DRAG_TICKS: u64 = 60;
/// How far aside, at most, a prey on a ledge is pulled to a column where its body goes down,
/// and how deep that column must be free.
pub const ASIDE: f32 = 3.0;
pub const FREE_UNDER: f32 = 3.0;
/// How long it flees after a drag, and how fast it rises meanwhile, in blocks a second, to
/// `FLEE_DEPTH` under the Veil's top.
pub const FLEE_TICKS: u64 = 400;
pub const FLEE_RISE: f32 = 4.0;
pub const FLEE_DEPTH: f32 = 6.0;
/// How far from a lit prey it circles, how far over it, and the ticks of a turn round it.
pub const KEEP_OFF: f32 = 8.0;
pub const CIRCLE_OVER: f32 = 1.5;
pub const CIRCLE_TICKS: u64 = 300;
/// How fast it drifts in the fog, in blocks a second, the ticks of a heading, and how far from
/// the Veil's top and bottom it turns back.
pub const DRIFT: f32 = 1.5;
pub const DRIFT_TICKS: u64 = 100;
pub const DRIFT_MARGIN: f32 = 4.0;
/// By day: how fast it sinks, in blocks a second, how deep under the Veil's bottom it is
/// removed, and the ticks of day it stays out at most.
pub const SINK: f32 = 3.0;
pub const SUNK: f32 = 4.0;
pub const DAY_OUT: u64 = 400;
/// How far from every player a snatcher is removed.
pub const FAR: f32 = 96.0;
/// Half the width of a player's box, a little less, for its cells.
const PLAYER_HALF_WIDTH: f32 = 0.39;
const PLAYER_HEIGHT: f32 = 2.0 * PLAYER_HALF_HEIGHT;
/// The points tried for a player in a call.
const ATTEMPTS: u64 = 8;
const SPAWN_SALT: u64 = 61;
const DRIFT_SALT: u64 = 62;
const CIRCLE_SALT: u64 = 63;

/// What a snatcher remembers: what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snatcher {
    pub mode: Mode,
}

/// What a snatcher does, its prey named by the gameplay's key of that player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// In the fog, hunting.
    Drift,
    /// Dragging `prey` down the column `column` (x, z), from its feet at `feet`, since `since`.
    Drag {
        prey: u64,
        column: [f32; 2],
        feet: f32,
        since: u64,
    },
    /// Up into the fog, until `until`.
    Flee { until: u64 },
    /// Down, by day, since `since`.
    Sink { since: u64 },
}

/// What the gameplay does to a player a snatcher holds: `player`, its index in the players;
/// hurt it for `hurt`, and move it, still, its feet at `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grab {
    pub player: u32,
    pub hurt: u32,
    pub to: Option<P3>,
}

/// Whether a player's box, its feet at `feet` in the middle of `column`, is in cells `clear`
/// says its body goes through.
fn fits(column: [f32; 2], feet: f32, clear: &impl Fn([i32; 3]) -> bool) -> bool {
    let span =
        |v: f32| (v - PLAYER_HALF_WIDTH).floor() as i32..=(v + PLAYER_HALF_WIDTH).floor() as i32;
    let rows = feet.floor() as i32..=(feet + PLAYER_HEIGHT - 0.01).floor() as i32;
    span(column[0]).all(|x| span(column[1]).all(|z| rows.clone().all(|y| clear([x, y, z]))))
}

/// The column a prey at `at` is dragged down: its own, if its body goes down `FREE_UNDER` from
/// there; else the nearest within `ASIDE` where its body fits at its height and that far under.
pub fn column(at: P3, clear: &impl Fn([i32; 3]) -> bool) -> Option<[f32; 2]> {
    let feet = at[1] - PLAYER_HALF_HEIGHT;
    let free = |c: [f32; 2]| {
        fits(c, feet, clear) && fits(c, feet - FREE_UNDER, clear) && {
            // nothing between: each cell down
            (1..FREE_UNDER as i32).all(|d| fits(c, feet - d as f32, clear))
        }
    };
    let mut tried = vec![[at[0], at[2]]];
    for far in [1.0, 2.0, ASIDE] {
        for k in 0..8 {
            let a = k as f32 * TAU / 8.0;
            tried.push([at[0] + far * a.cos(), at[2] + far * a.sin()]);
        }
    }
    tried.into_iter().find(|&c| free(c))
}

/// How far down a body's feet go from `from` toward `to` (under it) in `column`, by `clear`:
/// `to`, or the last height it fits at before a cell in the way.
fn down_to(column: [f32; 2], from: f32, to: f32, clear: &impl Fn([i32; 3]) -> bool) -> f32 {
    let mut feet = from;
    while feet > to {
        let next = (feet - 1.0).max(to);
        if !fits(column, next, clear) {
            return feet;
        }
        feet = next;
    }
    feet
}

/// What each of `views`, the snatchers awake, is to do at `now`, with what `snatchers` remember
/// of them, where `players` are, whether each holds a light (`lit`) and their keys (`keys`), in
/// the same order, and `clear`, the cells a player's body goes through; and what is done to the
/// players they hold. The snatchers no longer among the views are forgotten.
pub fn think(
    shape: &Shape,
    now: u64,
    snatchers: &mut Vec<(u128, Snatcher)>,
    views: &[View],
    (players, lit, keys): (&[Seen], &[bool], &[u64]),
    clear: impl Fn([i32; 3]) -> bool,
) -> (Vec<(u128, Order)>, Vec<Grab>) {
    let new = |_: &View| Snatcher { mode: Mode::Drift };
    let slots = remember(snatchers, views, |_| true, new);
    let mut grabs = Vec::new();
    let mut orders = Vec::new();
    for (view, slot) in views.iter().zip(slots) {
        // the prey the others hold
        let held: Vec<u64> = snatchers
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != slot)
            .filter_map(|(_, (_, s))| match s.mode {
                Mode::Drag { prey, .. } => Some(prey),
                _ => None,
            })
            .collect();
        let s = &mut snatchers[slot].1;
        let order = if players.iter().all(|p| distance(p.at, view.at) > FAR) {
            Order::Remove
        } else {
            let world = (shape, players, lit, keys);
            decide(s, view, now, world, &held, &clear, &mut grabs)
        };
        orders.push((view.id, order));
    }
    let removed = |id: &u128| {
        orders
            .iter()
            .any(|(other, order)| other == id && *order == Order::Remove)
    };
    snatchers.retain(|(id, _)| !removed(id));
    (orders, grabs)
}

/// The order of the snatcher `s`, seen as `view`, at `now`, `held` the prey the others hold;
/// what it does to its prey goes to `grabs`.
fn decide(
    s: &mut Snatcher,
    view: &View,
    now: u64,
    (shape, players, lit_all, keys): (&Shape, &[Seen], &[bool], &[u64]),
    held: &[u64],
    clear: &impl Fn([i32; 3]) -> bool,
    grabs: &mut Vec<Grab>,
) -> Order {
    let lit = |i: usize| lit_all.get(i).copied().unwrap_or(false);
    let night = clock::is_night(now);
    if !night && !matches!(s.mode, Mode::Sink { .. }) {
        s.mode = Mode::Sink { since: now };
    }
    match s.mode {
        Mode::Sink { since } => {
            if night {
                s.mode = Mode::Drift;
                return decide(
                    s,
                    view,
                    now,
                    (shape, players, lit_all, keys),
                    held,
                    clear,
                    grabs,
                );
            }
            let since = since.min(now);
            if view.at[1] < VEIL_BOTTOM as f32 - SUNK || now - since >= DAY_OUT {
                return Order::Remove;
            }
            let [x, y, z] = view.at;
            Order::FlyTo([x, y - SINK * THINK_SECONDS, z])
        }
        Mode::Flee { until } => {
            if now >= until {
                s.mode = Mode::Drift;
                return decide(
                    s,
                    view,
                    now,
                    (shape, players, lit_all, keys),
                    held,
                    clear,
                    grabs,
                );
            }
            let [x, y, z] = drift(shape, view, now).target().unwrap_or(view.at);
            let top = VEIL_TOP as f32 - FLEE_DEPTH;
            let up = (y + FLEE_RISE * THINK_SECONDS).min(top.max(view.at[1]));
            Order::FlyTo([x, up, z])
        }
        Mode::Drag {
            prey,
            column,
            feet,
            since,
        } => {
            let index = keys.iter().position(|k| *k == prey);
            let holding = index.filter(|&i| players.get(i).is_some_and(|p| p.prey) && !lit(i));
            let Some(i) = holding else {
                s.mode = Mode::Flee {
                    until: now.saturating_add(FLEE_TICKS),
                };
                return Order::FlyTo(view.at);
            };
            let seen = players[i];
            let done = (now.saturating_sub(since)) as f32 / DRAG_TICKS as f32;
            let target = feet - DRAG * done.min(1.0);
            let current = seen.at[1] - PLAYER_HALF_HEIGHT;
            let on_column =
                (seen.at[0] - column[0]).abs() < 0.05 && (seen.at[2] - column[1]).abs() < 0.05;
            let from = if on_column {
                current
            } else {
                feet.min(current)
            };
            let reached = if on_column && target >= current - 0.05 {
                // falling faster than it drags: let it fall
                current
            } else {
                let reached = down_to(column, from, target, clear);
                grabs.push(Grab {
                    player: i as u32,
                    hurt: 0,
                    to: Some([column[0], reached, column[1]]),
                });
                reached
            };
            if done >= 1.0 || reached > target + 0.01 {
                s.mode = Mode::Flee {
                    until: now.saturating_add(FLEE_TICKS),
                };
            }
            Order::FlyTo([column[0], reached + PLAYER_HALF_HEIGHT + OVER, column[1]])
        }
        Mode::Drift => {
            let near =
                |p: &Seen| p.prey && distance(p.at, view.at) <= SIGHT && deep::in_veil(shape, p.at);
            let prey = (0..players.len())
                .filter(|&i| near(&players[i]) && keys.get(i).is_some_and(|k| !held.contains(k)))
                .min_by(|&a, &b| {
                    distance(players[a].at, view.at).total_cmp(&distance(players[b].at, view.at))
                });
            let Some(i) = prey else {
                return drift(shape, view, now);
            };
            let seen = players[i];
            if lit(i) {
                return circle(seen.at, view, now);
            }
            let [x, y, z] = seen.at;
            let over = [x, y + OVER, z];
            if distance(view.at, over) > GRAB {
                return Order::FlyTo(over);
            }
            // in reach: it grabs, and pulls the prey off its ledge if it stands on one
            let Some(column) = column(seen.at, clear) else {
                grabs.push(Grab {
                    player: i as u32,
                    hurt: HURT,
                    to: None,
                });
                s.mode = Mode::Flee {
                    until: now.saturating_add(FLEE_TICKS),
                };
                return Order::FlyTo(view.at);
            };
            let feet = y - PLAYER_HALF_HEIGHT;
            let moved = (column[0] - x).abs() > 0.05 || (column[1] - z).abs() > 0.05;
            grabs.push(Grab {
                player: i as u32,
                hurt: HURT,
                to: moved.then_some([column[0], feet, column[1]]),
            });
            s.mode = Mode::Drag {
                prey: keys[i],
                column,
                feet,
                since: now,
            };
            Order::FlyTo([column[0], y + OVER, column[1]])
        }
    }
}

impl Order {
    /// The point of a flight or a walk.
    fn target(self) -> Option<P3> {
        match self {
            Order::FlyTo(at) | Order::WalkTo(at) => Some(at),
            _ => None,
        }
    }
}

/// Where a snatcher seen as `view` drifts in a think at `now`: on a heading drawn from its id
/// every `DRIFT_TICKS`, at `DRIFT`, back toward the middle of the Veil near its top or bottom,
/// and away from the wall within `WALL_CLEAR` of it.
fn drift(shape: &Shape, view: &View, now: u64) -> Order {
    let [x, y, z] = view.at;
    let offset = hash(view.id, DRIFT_SALT, u64::MAX) % DRIFT_TICKS;
    let turn = now.wrapping_add(offset) / DRIFT_TICKS;
    let h = hash(view.id, DRIFT_SALT, turn);
    let (angle, r) = polar(shape, view.at);
    let heading = if r > wall_at(shape, y, angle) - WALL_CLEAR {
        angle + TAU / 2.0
    } else {
        unit(h) * TAU
    };
    let rise = if y > VEIL_TOP as f32 - DRIFT_MARGIN {
        -1.0
    } else if y < VEIL_BOTTOM as f32 + DRIFT_MARGIN {
        1.0
    } else {
        unit(h << 24) - 0.5
    };
    let step = DRIFT * THINK_SECONDS;
    Order::FlyTo([
        x + step * heading.cos(),
        y + step * rise,
        z + step * heading.sin(),
    ])
}

/// Where a snatcher seen as `view` flies at `now` round a lit prey at `at`: on a circle
/// `KEEP_OFF` from it, `CIRCLE_OVER` over it, a turn in `CIRCLE_TICKS`.
fn circle(at: P3, view: &View, now: u64) -> Order {
    let start = unit(hash(view.id, CIRCLE_SALT, 0)) * TAU;
    let turn = (now + THINK_TICKS) % CIRCLE_TICKS;
    let angle = start + TAU * turn as f32 / CIRCLE_TICKS as f32;
    Order::FlyTo([
        at[0] + KEEP_OFF * angle.cos(),
        at[1] + CIRCLE_OVER,
        at[2] + KEEP_OFF * angle.sin(),
    ])
}

/// Where snatchers are to appear at `now`, their feet: a point for each of `players` inside the
/// shaft in the Veil or within `NEAR` of it around which `count_near(point, radius)`, the
/// snatchers within `radius` of the point, counts fewer than `CAP` within `CAP_RADIUS`; `is_air`
/// tells the cells of air. None by day.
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
    let (bottom, top) = (VEIL_BOTTOM as f32, VEIL_TOP as f32);
    let mut points = Vec::new();
    for (n, player) in players.iter().enumerate() {
        let [px, py, pz] = player.at;
        let near = (bottom - NEAR..=top + NEAR).contains(&py) && deep::inside(shape, player.at);
        if !near || count_near(player.at, CAP_RADIUS) >= CAP {
            continue;
        }
        let point = (0..ATTEMPTS).find_map(|k| {
            let h = hash(n as u128, SPAWN_SALT + k, now);
            let (far, turn) = (RING.0 + unit(h) * (RING.1 - RING.0), unit(h << 24) * TAU);
            let up = (unit(h << 48) * 2.0 - 1.0) * HEIGHTS;
            let y = (py + up).clamp(bottom + 2.0, top - 3.0).floor();
            let x = (px + far * turn.cos()).floor();
            let z = (pz + far * turn.sin()).floor();
            let feet = [x + 0.5, y, z + 0.5];
            let (angle, r) = polar(shape, feet);
            let roomy = (0..2).all(|dy| {
                [[0, 0], [1, 0], [-1, 0], [0, 1], [0, -1]]
                    .iter()
                    .all(|[dx, dz]| is_air([x as i32 + dx, y as i32 + dy, z as i32 + dz]))
            });
            let inside = r < wall_at(shape, y, angle) - WALL_CLEAR;
            (inside && deep::in_veil(shape, feet) && roomy).then_some(feet)
        });
        points.extend(point);
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    const NIGHT: u64 = 7 * clock::DAY;
    const DAY: u64 = NIGHT + clock::DAWN;
    /// A player in the Veil, 40 out of the centre, in the air.
    const PREY: P3 = [40.5, -60.0, 0.5];

    fn view(at: P3) -> View {
        View {
            id: 0x5_4A7C_4E00_0061,
            at,
            health: 20,
        }
    }

    fn prey(at: P3) -> Seen {
        Seen { at, prey: true }
    }

    fn open(_: [i32; 3]) -> bool {
        true
    }

    #[test]
    fn snatchers_appear_in_the_veil_at_night_within_their_cap() {
        let shape = tested();
        let mut found = 0;
        for now in (NIGHT..NIGHT + 4000).step_by(20) {
            for player in [PREY, [40.5, -110.0, 0.5], [40.5, -5.0, 0.5]] {
                for feet in spawns(shape, now, &[prey(player)], |_, _| 0, open) {
                    found += 1;
                    let centre = [feet[0], feet[1] + HALF_HEIGHT, feet[2]];
                    assert!(
                        deep::in_veil(shape, feet) && deep::in_veil(shape, centre),
                        "{feet:?}"
                    );
                    let aside = (feet[0] - player[0]).hypot(feet[2] - player[2]);
                    assert!((RING.0 - 1.0..=RING.1 + 1.0).contains(&aside), "{aside}");
                }
            }
        }
        assert!(found > 300, "{found}");
        // by day none; nor for a player far over or under the Veil, or out of the shaft
        assert!(spawns(shape, DAY + 100, &[prey(PREY)], |_, _| 0, open).is_empty());
        for at in [[40.5, 10.0, 0.5], [40.5, -130.0, 0.5], [900.5, -60.0, 0.5]] {
            for now in (NIGHT..NIGHT + 400).step_by(20) {
                assert!(spawns(shape, now, &[prey(at)], |_, _| 0, open).is_empty());
            }
        }
        // the cap, around the player
        let counted = |at: P3, radius: f32| {
            assert_eq!((at, radius), (PREY, CAP_RADIUS));
            CAP
        };
        assert!(spawns(shape, NIGHT + 20, &[prey(PREY)], counted, open).is_empty());
        // in the air only
        assert!(spawns(shape, NIGHT + 20, &[prey(PREY)], |_, _| 0, |_| false).is_empty());
    }

    /// One think of a snatcher at `at` with one prey at `player`, lit or not, in the open air.
    fn once(
        snatchers: &mut Vec<(u128, Snatcher)>,
        now: u64,
        at: P3,
        player: P3,
        lit: bool,
    ) -> (Order, Vec<Grab>) {
        let players = [prey(player)];
        let (orders, grabs) = think(
            tested(),
            now,
            snatchers,
            &[view(at)],
            (&players, &[lit], &[7]),
            open,
        );
        (orders[0].1, grabs)
    }

    #[test]
    fn a_snatcher_flies_at_an_unlit_prey_grabs_it_and_drags_it_down_20_blocks_in_3_s() {
        let mut snatchers = Vec::new();
        // far: it flies at a point over the prey
        let at = [PREY[0] + 15.0, PREY[1] + 6.0, PREY[2]];
        let (order, grabs) = once(&mut snatchers, NIGHT, at, PREY, false);
        assert_eq!(order, Order::FlyTo([PREY[0], PREY[1] + OVER, PREY[2]]));
        assert!(grabs.is_empty());
        // over it: it grabs it, hurts it for 2, and holds it where it is
        let over = [PREY[0], PREY[1] + OVER + 0.5, PREY[2]];
        let (_, grabs) = once(&mut snatchers, NIGHT + 4, over, PREY, false);
        assert_eq!(
            grabs,
            [Grab {
                player: 0,
                hurt: HURT,
                to: None
            }]
        );
        // then down a step each think, to 20 under, never hurt again
        let mut player = PREY;
        let feet = PREY[1] - PLAYER_HALF_HEIGHT;
        let mut last = feet;
        for k in 1..=DRAG_TICKS / THINK_TICKS {
            let now = NIGHT + 4 + k * THINK_TICKS;
            let held = [player[0], player[1] + OVER, player[2]];
            let (order, grabs) = once(&mut snatchers, now, held, player, false);
            let [grab] = grabs[..] else {
                panic!("{grabs:?}");
            };
            assert_eq!(grab.hurt, 0);
            let to = grab.to.expect("a step");
            assert!(
                to[1] < last && last - to[1] <= DRAG / 15.0 + 0.01,
                "{to:?} after {last}"
            );
            last = to[1];
            player = [to[0], to[1] + PLAYER_HALF_HEIGHT, to[2]];
            assert_eq!(order, Order::FlyTo([to[0], player[1] + OVER, to[2]]));
        }
        assert!((last - (feet - DRAG)).abs() < 0.01, "{last}");
        // let go: it flees up into the fog for 20 s, the prey free
        assert!(matches!(snatchers[0].1.mode, Mode::Flee { .. }));
        let below = [player[0], player[1] + OVER, player[2]];
        let released = NIGHT + 4 + DRAG_TICKS;
        for k in 1..FLEE_TICKS / THINK_TICKS {
            let now = released + k * THINK_TICKS;
            let (order, grabs) = once(&mut snatchers, now, below, player, false);
            assert!(grabs.is_empty());
            let Order::FlyTo(to) = order else {
                panic!("{order:?}");
            };
            assert!(to[1] > below[1], "{to:?}");
        }
        // then it hunts again
        let (order, grabs) = once(&mut snatchers, released + FLEE_TICKS, below, player, false);
        assert_eq!(
            order,
            Order::FlyTo([player[0], player[1] + OVER, player[2]])
        );
        assert_eq!(grabs.len(), 1);
    }

    #[test]
    fn a_light_in_hand_keeps_it_8_away_and_makes_it_let_go() {
        let mut snatchers = Vec::new();
        let at = [PREY[0] + 15.0, PREY[1] + 6.0, PREY[2]];
        for k in 0..200 {
            let (order, grabs) = once(&mut snatchers, NIGHT + k * THINK_TICKS, at, PREY, true);
            assert!(grabs.is_empty());
            let Order::FlyTo(to) = order else {
                panic!("{order:?}");
            };
            let aside = (to[0] - PREY[0]).hypot(to[2] - PREY[2]);
            assert!((aside - KEEP_OFF).abs() < 0.01, "{aside}");
        }
        // held, a light lit makes it let go at once
        let over = [PREY[0], PREY[1] + OVER, PREY[2]];
        let mut snatchers = Vec::new();
        let (_, grabs) = once(&mut snatchers, NIGHT, over, PREY, false);
        assert_eq!(grabs.len(), 1);
        let (_, grabs) = once(&mut snatchers, NIGHT + 4, over, PREY, true);
        assert!(grabs.is_empty());
        assert!(matches!(snatchers[0].1.mode, Mode::Flee { .. }));
    }

    #[test]
    fn a_prey_on_a_ledge_is_pulled_off_it_and_a_block_in_the_way_ends_the_drag() {
        // a floor at y -61 under x 38 to 42, and a slab of rock at y -70 under everything
        let ground = |[x, y, _]: [i32; 3]| (y == -61 && (38..=42).contains(&x)) || y == -70;
        let clear = |c: [i32; 3]| !ground(c);
        let standing = [40.5, -60.0 + PLAYER_HALF_HEIGHT, 0.5];
        let aside = super::column(standing, &clear).expect("a column off the ledge");
        assert!(
            (aside[0] - 40.5).abs() >= 1.0 || (aside[1] - 0.5).abs() >= 1.0,
            "{aside:?}"
        );
        assert!(!(38..=42).contains(&(aside[0].floor() as i32)), "{aside:?}");
        // grabbed: pulled aside; dragged: down to the rock at -70, where it lets go
        let players = [prey(standing)];
        let mut snatchers = Vec::new();
        let over = [standing[0], standing[1] + OVER, standing[2]];
        let world = (&players[..], &[false][..], &[7][..]);
        let (_, grabs) = think(tested(), NIGHT, &mut snatchers, &[view(over)], world, clear);
        let to = grabs[0].to.expect("aside");
        assert_eq!((to[0], to[2]), (aside[0], aside[1]));
        let mut player = [to[0], to[1] + PLAYER_HALF_HEIGHT, to[2]];
        let mut last = None;
        for k in 1..=DRAG_TICKS / THINK_TICKS {
            let players = [prey(player)];
            let world = (&players[..], &[false][..], &[7][..]);
            let at = [view([player[0], player[1] + OVER, player[2]])];
            let now = NIGHT + k * THINK_TICKS;
            let (_, grabs) = think(tested(), now, &mut snatchers, &at, world, clear);
            if let Some(to) = grabs.first().and_then(|g| g.to) {
                player = [to[0], to[1] + PLAYER_HALF_HEIGHT, to[2]];
                last = Some(to[1]);
            }
            if matches!(snatchers[0].1.mode, Mode::Flee { .. }) {
                break;
            }
        }
        assert_eq!(last, Some(-69.0), "on the rock");
        assert!(matches!(snatchers[0].1.mode, Mode::Flee { .. }));
        // nowhere to go down within 3: hurt, never moved, and let go
        let walled = |c: [i32; 3]| c[1] >= -60;
        let mut snatchers = Vec::new();
        let (_, grabs) = think(
            tested(),
            NIGHT,
            &mut snatchers,
            &[view(over)],
            world,
            walled,
        );
        assert_eq!(
            grabs,
            [Grab {
                player: 0,
                hurt: HURT,
                to: None
            }]
        );
    }

    #[test]
    fn two_never_hold_one_prey_and_only_a_prey_in_the_veil_is_hunted() {
        let over = [PREY[0], PREY[1] + OVER, PREY[2]];
        let players = [prey(PREY)];
        let mut snatchers = Vec::new();
        let views = [
            view(over),
            View {
                id: 99,
                ..view(over)
            },
        ];
        let world = (&players[..], &[false][..], &[7][..]);
        let (_, grabs) = think(tested(), NIGHT, &mut snatchers, &views, world, open);
        assert_eq!(grabs.len(), 1, "{grabs:?}");
        // a player over the Veil, or in creative, is not hunted: it drifts
        for player in [
            prey([PREY[0], 0.0, PREY[2]]),
            Seen {
                prey: false,
                ..prey(PREY)
            },
        ] {
            let mut snatchers = Vec::new();
            let near = [player.at[0], player.at[1] + OVER, player.at[2]];
            let world = (&[player][..], &[false][..], &[7][..]);
            let (orders, grabs) =
                think(tested(), NIGHT, &mut snatchers, &[view(near)], world, open);
            assert!(grabs.is_empty());
            let Order::FlyTo(to) = orders[0].1 else {
                panic!("{:?}", orders[0]);
            };
            assert!(distance(to, near) <= DRIFT * THINK_SECONDS * 1.5, "{to:?}");
        }
    }

    #[test]
    fn by_day_it_lets_go_sinks_and_is_removed() {
        let mut snatchers = Vec::new();
        let over = [PREY[0], PREY[1] + OVER, PREY[2]];
        once(&mut snatchers, DAY - 8, over, PREY, false);
        assert!(matches!(snatchers[0].1.mode, Mode::Drag { .. }));
        let (order, grabs) = once(&mut snatchers, DAY, over, PREY, false);
        assert!(grabs.is_empty());
        assert_eq!(
            order,
            Order::FlyTo([over[0], over[1] - SINK * THINK_SECONDS, over[2]])
        );
        // gone under the Veil, or after `DAY_OUT`
        let under = [PREY[0], VEIL_BOTTOM as f32 - SUNK - 0.5, PREY[2]];
        assert_eq!(
            once(&mut snatchers, DAY + 4, under, PREY, false).0,
            Order::Remove
        );
        let mut snatchers = Vec::new();
        once(&mut snatchers, DAY, over, PREY, false);
        assert_eq!(
            once(&mut snatchers, DAY + DAY_OUT, over, PREY, false).0,
            Order::Remove
        );
        // far from every player, at night too
        let mut snatchers = Vec::new();
        let far = [PREY[0] + FAR + 1.0, PREY[1], PREY[2]];
        assert_eq!(
            once(&mut snatchers, NIGHT, far, PREY, false).0,
            Order::Remove
        );
        assert!(snatchers.is_empty());
    }

    #[test]
    fn it_drifts_in_the_veil_away_from_its_top_its_bottom_and_the_wall() {
        let shape = tested();
        let mut snatchers = Vec::new();
        let near = [PREY[0], PREY[1], PREY[2] + 60.0];
        for (at, check) in [
            ([0.5, VEIL_TOP as f32 - 1.0, 0.5], 1),
            ([0.5, VEIL_BOTTOM as f32 + 1.0, 0.5], 2),
        ] {
            for k in 0..50 {
                let players = [prey(near)];
                let world = (&players[..], &[false][..], &[7][..]);
                let (orders, _) = think(
                    shape,
                    NIGHT + k * THINK_TICKS,
                    &mut snatchers,
                    &[view(at)],
                    world,
                    open,
                );
                let Order::FlyTo(to) = orders[0].1 else {
                    panic!();
                };
                assert!(
                    if check == 1 {
                        to[1] < at[1]
                    } else {
                        to[1] > at[1]
                    },
                    "{to:?}"
                );
            }
        }
    }
}
