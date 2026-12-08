//! The Veil Serpent, one in the shaft (docs/design/abyss-creatures.md). While a player is within
//! `NEAR_VEIL` of the Veil and no serpent is in the shaft, one appears on its ring (`Ring`), the
//! widest circle round the shaft's centre that keeps clear of the needles and the wall inside the
//! Veil, up the ring from the player (`entry`), so that it swims past them; the shaft calls for
//! it once a day from dawn to dawn, so that one killed comes back the next dawn. The engine
//! stills a mob far from every player: one asleep so is put back where it comes to a player
//! again (`relocate`), unseen in the fog.
//!
//! It swims its ring, the shaft's way round (`way`), `AHEAD` before itself, its centre rising
//! and sinking slowly within `CRUISE` (`height`): a circle wide enough that its long body,
//! which trails straight behind its head, turns gently. At dawn it breaches (`breach`): over
//! `BREACH_TICKS` it rises to `BREACH_OVER` over the Veil's top, swims along it, and dives
//! back. Off its ring (after a catch, or held by a needle) it swims back to it; one off it for
//! `STRAY_TICKS` is removed, and the shaft calls for another on the ring. Two awake at once:
//! one is removed.
//!
//! A player who feeds it `FEEDS` lantern fruits is trusted (`Trust`, which the gameplay saves
//! per player). The catch: a player it trusts who falls fast into the Veil (`falls_through`) is
//! caught, once a day from dawn to dawn (`may_catch`): held still `HOLD_TICKS` where it entered
//! the Veil, the serpent `UNDER` it (`Catch`), then set down unhurt on the nearest safe ground
//! over the Veil (`set_down`): the top of a needle out of the wyverns' guard, or the lip.

use std::f32::consts::TAU;

use super::deep::{Footing, Probe};
use super::wyverns::{dawn_day, GUARD_ACROSS, GUARD_UP};
use super::PLAYER_HALF_HEIGHT;
use super::{at_polar, clock, hash, polar, remember, wall_at, Order, Seen, View, P3};
use crate::{needles, nests, Shape, LIP_REF, VEIL_BOTTOM, VEIL_TOP};

/// How far from the Veil a player calls for the serpent: from its slab, out to the wall.
pub const NEAR_VEIL: f32 = 200.0;
/// Half the height of its box (the head's): its centre over its feet.
pub const HALF_HEIGHT: f32 = 1.0;
/// Its speed, in blocks a second: the content's `walk_speed`.
pub const SPEED: f32 = 6.0;
/// The ring: the radii tried, from `RING_MIN` out to `WALL_CLEAR` from the wall, every
/// `RING_STEP`; the angles and heights each is checked at.
pub const RING_MIN: f32 = 40.0;
pub const RING_STEP: f32 = 2.0;
pub const WALL_CLEAR: f32 = 14.0;
const RING_ANGLES: usize = 128;
/// How far ahead along its ring it swims to, in blocks.
pub const AHEAD: f32 = 10.0;
/// The heights of its centre as it cruises, from the Veil's top: `CRUISE.0` deep at most,
/// `CRUISE.1` at least, a wave of `CRUISE_TICKS`.
pub const CRUISE: (f32, f32) = (22.0, 10.0);
pub const CRUISE_TICKS: u64 = 2400;
/// The breach at dawn: its length, and how high over the Veil's top its centre rises; it rises
/// over its first `RISE` of it, swims along the top, and dives back over its last `RISE`. The
/// clouds the client draws are not flat at the top: their masses rise to 6 over it and their
/// heads billow higher, so the serpent clears the masses by 6 and most heads.
pub const BREACH_TICKS: u64 = 600;
pub const BREACH_OVER: f32 = 12.0;
const RISE: f32 = 0.35;
/// How far off its ring it may be (across, or up or down from its height), and how long.
pub const STRAY: f32 = 8.0;
pub const STRAY_TICKS: u64 = 1200;
/// The lantern fruits that make it trust a player.
pub const FEEDS: u8 = 5;
/// A fall it catches: a drop of `FAST_DROP` to `MAX_DROP` between two looks (`THINK_TICKS`
/// apart: 15 to 80 blocks a second; more is a teleport), into the Veil by the next look.
pub const FAST_DROP: f32 = 3.0;
pub const MAX_DROP: f32 = 16.0;
/// How long a caught player is held where it was caught, how far under its centre the
/// serpent's centre comes, and how near it must already be to swim there rather than rise
/// there out of the fog.
pub const HOLD_TICKS: u64 = 24;
pub const UNDER: f32 = 2.6;
pub const CATCH_NEAR: f32 = 24.0;
/// Where it sets a caught player down: within `TOP_REACH` of a needle's axis at its top, from
/// `TOP_ROWS.0` over the top to `TOP_ROWS.1` under it; a needle whose top is under `TOP_OVER`
/// over the Veil's top is no ground over the Veil. On the lip, `LIP_REACH` out from the wall,
/// `LIP_ROWS` over and under `LIP_REF`.
pub const TOP_REACH: i32 = 4;
pub const TOP_ROWS: (i32, i32) = (3, 8);
pub const TOP_OVER: i32 = 4;
pub const LIP_REACH: i32 = 24;
pub const LIP_ROWS: i32 = 30;
/// What a player stands on: one cell of ground with two of air over it.
const STAND: Footing = Footing { half: 0, height: 2 };
const WAY_SALT: u64 = 71;

/// The circle the serpent swims: its radius from the centre column, and the least room it
/// leaves round the serpent's centre to a needle or the wall (negative where none had room).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub radius: f32,
    pub room: f32,
}

/// The heights the serpent's centre takes: from the deepest it cruises to the top of a breach.
fn heights() -> [f32; 4] {
    let top = VEIL_TOP as f32;
    [top - CRUISE.0, top - CRUISE.1, top, top + BREACH_OVER]
}

/// The ring of `shape`: of the radii tried, the one with the most room, the wider one of two
/// as roomy (within a block).
pub fn ring(shape: &Shape) -> Ring {
    let heights = heights();
    let angles: Vec<f32> = (0..RING_ANGLES)
        .map(|k| k as f32 * TAU / RING_ANGLES as f32)
        .collect();
    let walls: Vec<f32> = heights
        .iter()
        .flat_map(|&y| angles.iter().map(move |&a| wall_at(shape, y, a)))
        .collect();
    let least_wall = walls.iter().copied().fold(f32::INFINITY, f32::min);
    let mut best = Ring {
        radius: RING_MIN,
        room: f32::NEG_INFINITY,
    };
    let mut radius = RING_MIN;
    while radius <= least_wall - WALL_CLEAR {
        let mut room = f32::INFINITY;
        for (h, &y) in heights.iter().enumerate() {
            for (k, &a) in angles.iter().enumerate() {
                let [x, _, z] = at_polar(shape, a, radius, y);
                room = room.min(walls[h * RING_ANGLES + k] - radius);
                room = room.min(needle_room(shape, [x, y, z]));
            }
        }
        if room >= best.room - 1.0 {
            best = Ring { radius, room };
        }
        radius += RING_STEP;
    }
    best
}

/// The room round `at` to the needles: the least of each one's distance from its axis at the
/// height, less the most its radius reaches there.
fn needle_room(shape: &Shape, at: P3) -> f32 {
    let y = at[1].floor() as i32;
    shape
        .needles
        .plans
        .iter()
        .filter(|p| y <= p.top())
        .map(|p| {
            let (ax, az) = p.axis(y);
            (at[0] - ax).hypot(at[2] - az) - p.most(y)
        })
        .fold(f32::INFINITY, f32::min)
}

/// How far into its breach `now` is, 0 to 1, at dawn; none out of it.
pub fn breach(now: u64) -> Option<f32> {
    let into = clock::day_time(now).checked_sub(clock::DAWN)?;
    (into < BREACH_TICKS).then(|| into as f32 / BREACH_TICKS as f32)
}

/// The height of the serpent's centre at `now`: its cruise, and at dawn its breach.
pub fn height(now: u64) -> f32 {
    let top = VEIL_TOP as f32;
    let wave = (TAU * (now % CRUISE_TICKS) as f32 / CRUISE_TICKS as f32).sin();
    let (deep, shallow) = (top - CRUISE.0, top - CRUISE.1);
    let cruise = (deep + shallow) / 2.0 + wave * (shallow - deep) / 2.0;
    let Some(into) = breach(now) else {
        return cruise;
    };
    // a smooth rise over the first `RISE`, a smooth dive over the last
    let up = (into.min(1.0 - into) / RISE).min(1.0);
    let up = up * up * (3.0 - 2.0 * up);
    cruise + (top + BREACH_OVER - cruise) * up
}

/// Which way round the ring the serpents of `shape` swim, a new one as the one before: 1 (the
/// world angle growing) or -1.
pub fn way(shape: &Shape) -> f32 {
    let site = (shape.site.x as u32 as u128) << 32 | shape.site.z as u32 as u128;
    if hash(site, WAY_SALT, 0).is_multiple_of(2) {
        1.0
    } else {
        -1.0
    }
}

/// What a serpent remembers: since when it is off its ring.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Serpent {
    pub stray: Option<u64>,
}

/// What each of `views`, the serpents awake, is to do at `now`, on the ring `ring`, with what
/// `serpents` remember of them, where `players` are, and `catches`, the points where the
/// players being caught want it (`Catch::under`): one is kept, the nearest the first catch, or
/// else the nearest a player (the one seen), and the others removed. The kept one swims under
/// the first catch, or else its ring.
pub fn think(
    shape: &Shape,
    ring: &Ring,
    now: u64,
    serpents: &mut Vec<(u128, Serpent)>,
    views: &[View],
    (players, catches): (&[Seen], &[P3]),
) -> Vec<(u128, Order)> {
    let slots = remember(serpents, views, |_| true, |_| Serpent::default());
    let points: Vec<P3> = match catches.first() {
        Some(&under) => vec![under],
        None => players.iter().map(|p| p.at).collect(),
    };
    let near = |view: &View| {
        points
            .iter()
            .map(|&p| super::distance(view.at, p))
            .fold(f32::INFINITY, f32::min)
    };
    let kept = views
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| near(a).total_cmp(&near(b)).then(a.id.cmp(&b.id)))
        .map(|(k, _)| k);
    let mut orders = Vec::new();
    for (k, (view, slot)) in views.iter().zip(slots).enumerate() {
        let order = if Some(k) != kept {
            Order::Remove
        } else if let Some(&under) = catches.first() {
            serpents[slot].1.stray = None;
            Order::FlyTo(under)
        } else {
            swim(shape, ring, now, &mut serpents[slot].1, view)
        };
        orders.push((view.id, order));
    }
    let removed = |id: &u128| {
        orders
            .iter()
            .any(|(o, order)| o == id && *order == Order::Remove)
    };
    serpents.retain(|(id, _)| !removed(id));
    orders
}

/// The order of the serpent `s`, seen as `view`, swimming its ring at `now`: the point `AHEAD`
/// along the ring from its angle, at its height (`height`) when it gets there; `Remove` after
/// `STRAY_TICKS` off it.
fn swim(shape: &Shape, ring: &Ring, now: u64, s: &mut Serpent, view: &View) -> Order {
    let (angle, r) = polar(shape, view.at);
    let lead = (AHEAD / SPEED * 20.0) as u64;
    let y = height(now.saturating_add(lead));
    let off = (r - ring.radius).abs() > STRAY || (view.at[1] - height(now)).abs() > STRAY;
    if !off {
        s.stray = None;
    } else {
        let since = *s.stray.get_or_insert(now);
        if now.saturating_sub(since) >= STRAY_TICKS {
            return Order::Remove;
        }
    }
    let ahead = angle + way(shape) * AHEAD / ring.radius.max(1.0);
    Order::FlyTo(at_polar(shape, ahead, ring.radius, y))
}

/// Whether `at` is within `NEAR_VEIL` of the Veil: of its slab, from its bottom to its top, out
/// to the wall.
pub fn near_veil(shape: &Shape, at: P3) -> bool {
    let (angle, r) = polar(shape, at);
    let y = at[1].clamp(VEIL_BOTTOM as f32, VEIL_TOP as f32 + 1.0);
    let across = (r - wall_at(shape, y, angle)).max(0.0);
    let up = (at[1] - y).abs();
    across.hypot(up) <= NEAR_VEIL
}

/// How far from a player along x or z a serpent stays awake: the engine's 8 chunks, a little
/// less (`shared::MOB_SIMULATION_DISTANCE`), and how much farther it must be to be put back.
pub const AWAKE: f32 = 112.0;
pub const ASLEEP: f32 = 8.0;
const ENTRY_ANGLES: usize = 360;

/// How far apart `a` and `b` are along x or z, the farther.
fn apart(a: P3, b: P3) -> f32 {
    (a[0] - b[0]).abs().max((a[2] - b[2]).abs())
}

/// The angle of the ring where a serpent comes to a player at `at`: the point farthest up the
/// ring from it (against `way`) still within `AWAKE` of it, so that it swims past the player;
/// the player's own angle where no point of the ring is within `AWAKE`.
pub fn entry(shape: &Shape, ring: &Ring, at: P3) -> f32 {
    let (angle, _) = polar(shape, at);
    let back = -way(shape);
    (0..=ENTRY_ANGLES / 2)
        .rev()
        .map(|k| angle + back * k as f32 * TAU / ENTRY_ANGLES as f32)
        .find(|&a| apart(at_polar(shape, a, ring.radius, at[1]), at) <= AWAKE)
        .unwrap_or(angle)
}

/// The feet of a serpent at the angle `angle` of the ring at `now`, where `is_air` says its box
/// is clear.
fn on_ring(
    shape: &Shape,
    ring: &Ring,
    now: u64,
    angle: f32,
    is_air: impl Fn([i32; 3]) -> bool,
) -> Option<P3> {
    let [x, y, z] = at_polar(shape, angle, ring.radius, height(now));
    let feet = [x, y - HALF_HEIGHT, z];
    let cells = feet.map(|v| v.floor() as i32);
    let clear = (-1..=1).all(|dx| {
        (-1..=1).all(|dz| (0..2).all(|dy| is_air([cells[0] + dx, cells[1] + dy, cells[2] + dz])))
    });
    clear.then_some(feet)
}

/// Where a serpent at `at` (its centre), asleep, farther than `AWAKE + ASLEEP` along x or z from
/// every one of `players`, is to be put back at `now` (its feet): where it comes to the first of
/// them near the Veil (`entry`), when that is within `AWAKE` of it; none during a breach, which
/// a player might see from over the Veil.
pub fn relocate(
    shape: &Shape,
    ring: &Ring,
    now: u64,
    at: P3,
    players: &[Seen],
    is_air: impl Fn([i32; 3]) -> bool,
) -> Option<P3> {
    if breach(now).is_some() || players.iter().any(|p| apart(p.at, at) <= AWAKE + ASLEEP) {
        return None;
    }
    let player = players.iter().find(|p| near_veil(shape, p.at))?;
    let angle = entry(shape, ring, player.at);
    if apart(at_polar(shape, angle, ring.radius, 0.0), player.at) > AWAKE {
        return None;
    }
    on_ring(shape, ring, now, angle, is_air)
}

/// Where the serpent is to appear at `now`, its feet: on the ring where it comes to the first
/// of `players` near the Veil (`near_veil`, `entry`), at its height, while none is in the shaft
/// (`in_shaft`) and the shaft did not call for one this day (`called`, the day it last did,
/// which this sets). `is_air` tells the cells of air: its box must be clear.
pub fn spawn(
    shape: &Shape,
    ring: &Ring,
    now: u64,
    players: &[Seen],
    in_shaft: u32,
    called: &mut Option<u64>,
    is_air: impl Fn([i32; 3]) -> bool,
) -> Option<P3> {
    let day = dawn_day(now);
    if in_shaft > 0 || *called == Some(day) {
        return None;
    }
    let player = players.iter().find(|p| near_veil(shape, p.at))?;
    let feet = on_ring(shape, ring, now, entry(shape, ring, player.at), is_air)?;
    *called = Some(day);
    Some(feet)
}

/// What the serpent knows of a player: the lantern fruits it was fed, and the day (from dawn to
/// dawn) it last caught it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trust {
    pub fed: u8,
    pub caught: Option<u64>,
}

impl Trust {
    /// Whether it trusts the player.
    pub fn trusted(&self) -> bool {
        self.fed >= FEEDS
    }

    /// A lantern fruit fed: the fruits eaten so far, `FEEDS` at most. One that trusts the
    /// player already eats none: `None`.
    pub fn feed(&mut self) -> Option<u8> {
        if self.trusted() {
            return None;
        }
        self.fed += 1;
        Some(self.fed)
    }

    /// Whether it catches the player at `now`: trusted, and not caught yet this day.
    pub fn may_catch(&self, now: u64) -> bool {
        self.trusted() && self.caught != Some(dawn_day(now))
    }

    /// The player caught at `now`.
    pub fn catch(&mut self, now: u64) {
        self.caught = Some(dawn_day(now));
    }
}

/// Whether a player whose centre went from `before` to `after` in a look (`THINK_TICKS`) falls
/// fast into the Veil: down `FAST_DROP` to `MAX_DROP`, inside the shaft, and in the Veil now or
/// by the next look at that speed (it is caught as it enters it), not yet under its bottom.
pub fn falls_through(shape: &Shape, before: P3, after: P3) -> bool {
    let drop = before[1] - after[1];
    let feet = after[1] - PLAYER_HALF_HEIGHT;
    (FAST_DROP..=MAX_DROP).contains(&drop)
        && feet - drop <= VEIL_TOP as f32 + 1.0
        && feet >= VEIL_BOTTOM as f32
        && super::deep::inside(shape, after)
}

/// A player being caught: held, its centre at `hold`, since `since`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Catch {
    pub hold: P3,
    pub since: u64,
}

impl Catch {
    /// Where the serpent's centre goes: `UNDER` under the player's.
    pub fn under(&self) -> P3 {
        let [x, y, z] = self.hold;
        [x, y - UNDER, z]
    }

    /// Where the player's feet are held at `now`: `None` once `HOLD_TICKS` are over, when it is
    /// set down.
    pub fn held(&self, now: u64) -> Option<P3> {
        let [x, y, z] = self.hold;
        (now.saturating_sub(self.since) < HOLD_TICKS).then_some([x, y - PLAYER_HALF_HEIGHT, z])
    }
}

/// Where a player caught at `hold` (its centre) is set down, its feet: on the nearest safe
/// ground over the Veil by `probe`, a cell of ground with two of air over it. The places tried,
/// nearest first: the tops of the needles over the Veil, out of the guard of the wyverns' nests
/// (within `TOP_REACH` of the axis, nearest it first), and the lip at the angle of `hold`. None
/// where none has a footing (their chunks not loaded).
pub fn set_down(
    shape: &Shape,
    hold: P3,
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Option<P3> {
    let guarded = |x: f32, y: f32, z: f32| {
        nests(shape).iter().any(|n| {
            let across = (x - (n.x as f32 + 0.5)).hypot(z - (n.z as f32 + 0.5));
            across <= GUARD_ACROSS && (y - n.y as f32).abs() <= GUARD_UP
        })
    };
    // each place: the point it is reckoned near from, and how to find a footing on it
    enum Place {
        Top { x: f32, z: f32, top: i32 },
        Lip { angle: f32 },
    }
    let mut places: Vec<(P3, Place)> = needles(shape)
        .iter()
        .filter(|n| n.top >= VEIL_TOP + TOP_OVER)
        .filter(|n| !guarded(n.x, n.top as f32, n.z))
        .map(|n| {
            let place = Place::Top {
                x: n.x,
                z: n.z,
                top: n.top,
            };
            ([n.x, n.top as f32 + 1.0, n.z], place)
        })
        .collect();
    let (angle, _) = polar(shape, hold);
    let edge = wall_at(shape, LIP_REF as f32, angle);
    places.push((
        at_polar(shape, angle, edge, LIP_REF as f32),
        Place::Lip { angle },
    ));
    let near = |p: &P3| super::distance(*p, hold);
    places.sort_by(|a, b| near(&a.0).total_cmp(&near(&b.0)));
    let over = VEIL_TOP + 2;
    let feet = |[x, y, z]: [i32; 3]| [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
    places.into_iter().find_map(|(_, place)| match place {
        Place::Top { x, z, top } => {
            let rows = (top + TOP_ROWS.0, (top - TOP_ROWS.1).max(over));
            let (cx, cz) = (x.floor() as i32, z.floor() as i32);
            spiral(TOP_REACH)
                .into_iter()
                .find_map(|(dx, dz)| probe.footing((cx + dx, cz + dz), rows, STAND))
                .filter(|cell| !guarded(cell[0] as f32, cell[1] as f32, cell[2] as f32))
                .map(feet)
        }
        Place::Lip { angle } => {
            let rows = (LIP_REF + LIP_ROWS, (LIP_REF - LIP_ROWS).max(over));
            (1..=LIP_REACH).find_map(|out| {
                let [x, _, z] = at_polar(shape, angle, edge + out as f32, 0.0);
                probe
                    .footing((x.floor() as i32, z.floor() as i32), rows, STAND)
                    .map(feet)
            })
        }
    })
}

/// The columns within `reach` of a centre, along x and z, nearest it first.
fn spiral(reach: i32) -> Vec<(i32, i32)> {
    let mut cells: Vec<(i32, i32)> = (-reach..=reach)
        .flat_map(|dx| (-reach..=reach).map(move |dz| (dx, dz)))
        .collect();
    cells.sort_by_key(|&(dx, dz)| (dx * dx + dz * dz, dx, dz));
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life::deep::in_veil;
    use crate::life::{distance, THINK_SECONDS, THINK_TICKS};
    use crate::*;

    const DAWN: u64 = 7 * clock::DAY + clock::DAWN;
    /// How far the serpent swims in a think, at its speed.
    const STEP: f32 = SPEED * THINK_SECONDS;
    const NOON: u64 = DAWN + 6_000;

    fn view(id: u128, at: P3) -> View {
        View {
            id,
            at,
            health: 200,
        }
    }

    /// Moves `at` toward `to` by `STEP` at most, as the engine flies a flyer.
    fn fly(at: P3, to: P3) -> P3 {
        let d = distance(at, to);
        if d <= STEP {
            return to;
        }
        [0, 1, 2].map(|i| at[i] + (to[i] - at[i]) * STEP / d)
    }

    /// A serpent of id `id` swum from `at` for `thinks` thinks from `now`: where it went, each
    /// think.
    fn swum(shape: &Shape, ring: &Ring, id: u128, at: P3, now: u64, thinks: u64) -> Vec<P3> {
        let mut serpents = Vec::new();
        let mut at = at;
        let mut path = Vec::new();
        for k in 0..thinks {
            let orders = think(
                shape,
                ring,
                now + k * THINK_TICKS,
                &mut serpents,
                &[view(id, at)],
                (&[], &[]),
            );
            let Order::FlyTo(to) = orders[0].1 else {
                panic!("{orders:?}");
            };
            at = fly(at, to);
            path.push(at);
        }
        path
    }

    #[test]
    fn the_ring_is_wide_and_clear_of_the_needles_and_the_wall_on_every_site() {
        for site in SITES {
            let shape = Shape::for_life(site, &|_, _| TEST_GROUND);
            let ring = ring(&shape);
            assert!(ring.radius >= 100.0, "{site:?}: {ring:?}");
            // room for its body (3 wide) and its sway, everywhere along it
            assert!(ring.room >= 4.0, "{site:?}: {ring:?}");
        }
    }

    #[test]
    fn it_swims_slow_wide_loops_in_the_veil_round_the_shaft() {
        let shape = tested();
        let ring = ring(shape);
        let start = at_polar(shape, 1.0, ring.radius, VEIL_TOP as f32 - 15.0);
        let thinks = 2 * clock::DAY / THINK_TICKS / 8;
        let path = swum(shape, &ring, 0xF3, start, NOON - 3_000, thinks);
        let mut turned = 0.0;
        let mut last = polar(shape, start).0;
        for (k, pair) in path.windows(3).enumerate() {
            let [a, b, c] = [pair[0], pair[1], pair[2]];
            // in the Veil, a little under its top, on its ring
            assert!(in_veil(shape, b), "{k}: {b:?}");
            assert!(b[1] <= VEIL_TOP as f32 - CRUISE.1 + 0.5, "{k}: {b:?}");
            let (angle, r) = polar(shape, b);
            assert!((r - ring.radius).abs() < 1.5, "{k}: {r}");
            assert!(needle_room(shape, b) >= 4.0, "{k}: {b:?}");
            // at its speed, turning gently: under 2 degrees a think
            assert!((distance(a, b) - STEP).abs() < 0.05, "{k}");
            let (h1, h2) = (
                (b[2] - a[2]).atan2(b[0] - a[0]),
                (c[2] - b[2]).atan2(c[0] - b[0]),
            );
            let turn = (h2 - h1 + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
            assert!(turn.abs() < 2f32.to_radians(), "{k}: {turn}");
            turned += (angle - last + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
            last = angle;
        }
        // round the shaft, its own way, at its speed all along
        let along = turned.abs() * ring.radius;
        assert!(along > 0.95 * STEP * path.len() as f32, "{along}");
    }

    #[test]
    fn at_dawn_it_breaches_over_the_veil_and_dives_back() {
        let shape = tested();
        let ring = ring(shape);
        let start = at_polar(shape, 2.0, ring.radius, VEIL_TOP as f32 - 15.0);
        let before = DAWN - 1200;
        let path = swum(shape, &ring, 0xF3, start, before, 2400 / THINK_TICKS);
        let top = VEIL_TOP as f32;
        let at = |now: u64| path[((now - before) / THINK_TICKS) as usize - 1];
        // in the Veil all night, then over its top for some 10 s at dawn, under it again after
        assert!((before..DAWN)
            .step_by(4)
            .skip(1)
            .all(|now| at(now)[1] < top - CRUISE.1 + 0.5));
        let over: Vec<u64> = (DAWN..DAWN + BREACH_TICKS)
            .step_by(4)
            .filter(|&now| at(now)[1] - HALF_HEIGHT > top + 1.0)
            .collect();
        assert!(
            (100..=400).contains(&(over.len() as u64 * THINK_TICKS)),
            "{}",
            over.len()
        );
        let highest = path.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(
            (top + BREACH_OVER - 0.5..=top + BREACH_OVER).contains(&highest),
            "{highest}"
        );
        assert!(at(DAWN + BREACH_TICKS + 200)[1] < top - CRUISE.1 + 0.5);
        // never out of the shaft, nor into a needle
        assert!(path.iter().all(|&p| needle_room(shape, p) >= 4.0));
        assert_eq!(breach(DAWN - 1), None);
        assert_eq!(breach(DAWN + BREACH_TICKS), None);
    }

    #[test]
    fn off_its_ring_it_swims_back_and_is_removed_after_a_minute_astray() {
        let shape = tested();
        let ring = ring(shape);
        // under a catch near the centre: it swims back out to its ring
        let start = at_polar(shape, 0.5, ring.radius - 40.0, VEIL_TOP as f32 - 15.0);
        let path = swum(shape, &ring, 0xF3, start, NOON, 600 / THINK_TICKS);
        let (_, r) = polar(shape, *path.last().unwrap());
        assert!((r - ring.radius).abs() < 1.5, "{r}");
        // held off it (by a needle) for a minute: removed
        let mut serpents = Vec::new();
        let held = view(0xF3, start);
        for k in 0..STRAY_TICKS / THINK_TICKS {
            let orders = think(
                shape,
                &ring,
                NOON + k * 4,
                &mut serpents,
                &[held],
                (&[], &[]),
            );
            assert!(matches!(orders[0].1, Order::FlyTo(_)), "{k}");
        }
        let orders = think(
            shape,
            &ring,
            NOON + STRAY_TICKS,
            &mut serpents,
            &[held],
            (&[], &[]),
        );
        assert_eq!(orders[0].1, Order::Remove);
        assert!(serpents.is_empty());
    }

    #[test]
    fn one_appears_per_shaft_once_a_day_near_a_player_near_the_veil() {
        let shape = tested();
        let ring = ring(shape);
        let open = |_: [i32; 3]| true;
        let near = Seen {
            at: [30.5, 150.0, 40.5],
            prey: false,
        };
        let mut called = None;
        let feet = spawn(shape, &ring, NOON, &[near], 0, &mut called, open).expect("one");
        let centre = [feet[0], feet[1] + HALF_HEIGHT, feet[2]];
        assert!(in_veil(shape, centre), "{centre:?}");
        let (angle, r) = polar(shape, centre);
        assert!((r - ring.radius).abs() < 0.01);
        assert!(apart(centre, near.at) <= AWAKE, "{centre:?}");
        // up the ring from the player: it swims toward it first
        let next = at_polar(shape, angle + way(shape) * 0.1, ring.radius, centre[1]);
        assert!(distance(next, near.at) < distance(centre, near.at));
        assert_eq!(called, Some(dawn_day(NOON)));
        // not again this day, even with none in the shaft (one was killed); the next dawn, yes
        assert_eq!(
            spawn(shape, &ring, NOON + 20, &[near], 0, &mut called, open),
            None
        );
        let next = DAWN + clock::DAY;
        assert_eq!(
            spawn(shape, &ring, next - 20, &[near], 0, &mut called, open),
            None
        );
        assert!(spawn(shape, &ring, next, &[near], 0, &mut called, open).is_some());
        // none while one is in the shaft, nor for a player far from the Veil, nor in a block
        let mut called = None;
        assert_eq!(
            spawn(shape, &ring, NOON, &[near], 1, &mut called, open),
            None
        );
        for far in [
            [30.5, 200.0, 40.5],
            [500.5, -60.0, 40.5],
            [30.5, -300.0, 40.5],
        ] {
            let far = Seen {
                at: far,
                prey: true,
            };
            assert_eq!(
                spawn(shape, &ring, NOON, &[far], 0, &mut called, open),
                None
            );
        }
        assert_eq!(
            spawn(shape, &ring, NOON, &[near], 0, &mut called, |_| false),
            None
        );
        assert_eq!(called, None);
        // two awake: the one nearest a player stays, else the one of the lowest id
        let mut serpents = Vec::new();
        let views = [view(9, centre), view(4, centre)];
        let orders = think(shape, &ring, NOON, &mut serpents, &views, (&[], &[]));
        assert_eq!(orders[0], (9, Order::Remove));
        assert!(matches!(orders[1], (4, Order::FlyTo(_))));
        assert_eq!(serpents.len(), 1);
        let views = [view(9, near.at), view(4, centre)];
        let orders = think(shape, &ring, NOON, &mut serpents, &views, (&[near], &[]));
        assert!(matches!(orders[0], (9, Order::FlyTo(_))));
        assert_eq!(orders[1], (4, Order::Remove));
    }

    #[test]
    fn one_asleep_far_from_every_player_is_put_back_where_it_comes_to_one() {
        let shape = tested();
        let ring = ring(shape);
        let open = |_: [i32; 3]| true;
        let player = Seen {
            at: at_polar(shape, 2.0, ring.radius - 10.0, -20.0),
            prey: true,
        };
        let across = at_polar(shape, 2.0 + TAU / 2.0, ring.radius, -45.0);
        let feet = relocate(shape, &ring, NOON, across, &[player], open).expect("put back");
        let centre = [feet[0], feet[1] + HALF_HEIGHT, feet[2]];
        assert_eq!(
            polar(shape, centre).0,
            polar(
                shape,
                at_polar(shape, entry(shape, &ring, player.at), 1.0, 0.0)
            )
            .0
        );
        assert!(apart(centre, player.at) <= AWAKE && distance(centre, player.at) > 60.0);
        // not while near a player, nor at dawn, nor with no player near the Veil
        let near = at_polar(shape, 2.3, ring.radius, -45.0);
        assert_eq!(relocate(shape, &ring, NOON, near, &[player], open), None);
        assert_eq!(
            relocate(shape, &ring, DAWN + 100, across, &[player], open),
            None
        );
        let far = Seen {
            at: [player.at[0], 400.0, player.at[2]],
            prey: true,
        };
        assert_eq!(relocate(shape, &ring, NOON, across, &[far], open), None);
    }

    #[test]
    fn five_lantern_fruits_make_it_trust_a_player_who_it_then_catches_once_a_day() {
        let mut trust = Trust::default();
        for fed in 1..FEEDS {
            assert_eq!(trust.feed(), Some(fed));
            assert!(!trust.trusted() && !trust.may_catch(NOON));
        }
        assert_eq!(trust.feed(), Some(FEEDS));
        assert!(trust.trusted());
        // it eats no more
        assert_eq!(trust.feed(), None);
        assert_eq!(trust.fed, FEEDS);
        assert!(trust.may_catch(NOON));
        trust.catch(NOON);
        // once a day, from dawn to dawn
        assert!(!trust.may_catch(NOON + 8_000));
        assert!(!trust.may_catch(DAWN + clock::DAY - 1));
        assert!(trust.may_catch(DAWN + clock::DAY));
    }

    #[test]
    fn a_fast_fall_into_the_veil_is_caught_and_no_other_move() {
        let shape = tested();
        let top = VEIL_TOP as f32 + PLAYER_HALF_HEIGHT;
        let at = |y: f32| [60.5, y, 20.5];
        // falling at 40 blocks a second: caught a look before it enters, or in it
        for y in [top + 7.0, top + 1.0, top - 20.0, VEIL_BOTTOM as f32 + 1.0] {
            assert!(falls_through(shape, at(y + 8.0), at(y)), "{y}");
        }
        // too high yet, under the Veil, too slow, rising, or teleported
        assert!(!falls_through(shape, at(top + 18.0), at(top + 10.0)));
        assert!(!falls_through(shape, at(-90.0 + 6.0), at(-92.0)));
        assert!(!falls_through(shape, at(top - 10.0 + 2.0), at(top - 10.0)));
        assert!(!falls_through(shape, at(top - 18.0), at(top - 10.0)));
        assert!(!falls_through(shape, at(top + 60.0), at(top - 10.0)));
        // out of the shaft, in the rock round it
        assert!(!falls_through(
            shape,
            [600.5, top + 8.0, 0.5],
            [600.5, top, 0.5]
        ));
        // a catch holds the player 24 ticks, the serpent under it
        let catch = Catch {
            hold: at(top - 5.0),
            since: NOON,
        };
        assert_eq!(catch.under(), [60.5, top - 5.0 - UNDER, 20.5]);
        assert_eq!(
            catch.held(NOON + 20),
            Some([60.5, top - 5.0 - PLAYER_HALF_HEIGHT, 20.5])
        );
        assert_eq!(catch.held(NOON + HOLD_TICKS), None);
        // the serpent swims under it
        let ring = ring(shape);
        let mut serpents = Vec::new();
        let far = view(3, [0.5, -50.0, 0.5]);
        let near = view(5, [55.5, -40.0, 20.5]);
        let orders = think(
            shape,
            &ring,
            NOON,
            &mut serpents,
            &[far, near],
            (&[], &[catch.under()]),
        );
        assert_eq!(
            orders,
            [(3, Order::Remove), (5, Order::FlyTo(catch.under()))]
        );
    }

    /// The tops of the needles of `shape` as grass, 3 round each axis, and air elsewhere; the
    /// lip's ground at `LIP_REF` out of the wall's radius there when `lip`.
    fn tops(
        shape: &'static Shape,
        lip: bool,
    ) -> Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool> {
        let ground = move |[x, y, z]: [i32; 3]| {
            let at = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
            let on_top = needles(shape)
                .iter()
                .any(|n| y == n.top && (at[0] - n.x).hypot(at[2] - n.z) <= 3.0);
            let (angle, r) = polar(shape, at);
            let on_lip = lip && y == LIP_REF && r > wall_at(shape, LIP_REF as f32, angle) + 3.0;
            on_top || on_lip
        };
        Probe {
            ground,
            air: move |cell| !ground(cell),
        }
    }

    #[test]
    fn a_caught_player_is_set_down_on_the_nearest_safe_top_over_the_veil() {
        let shape = tested();
        let probe = tops(shape, true);
        let mut guarded_seen = false;
        for (k, n) in needles(shape).iter().enumerate() {
            // a player caught over the axis of each needle (under its top, in the Veil)
            let hold = [n.x, VEIL_TOP as f32 - 2.0, n.z];
            let feet = set_down(shape, hold, &probe).expect("a footing");
            let cell = feet.map(|v| v.floor() as i32);
            let ground = [cell[0], cell[1] - 1, cell[2]];
            assert!((probe.ground)(ground), "{k}: {feet:?}");
            assert!((probe.air)(cell) && (probe.air)([cell[0], cell[1] + 1, cell[2]]));
            assert!(feet[1] > VEIL_TOP as f32 + 1.0, "{k}: {feet:?}");
            // the top nearest it out of the guard of a nest, or the lip if nearer
            let guarded = |m: &Needle| {
                nests(shape).iter().any(|nest| {
                    (nest.x as f32 + 0.5 - m.x).hypot(nest.z as f32 + 0.5 - m.z) <= GUARD_ACROSS
                        && (nest.y - m.top).abs() as f32 <= GUARD_UP
                })
            };
            let near = |p: P3| distance(p, hold);
            let nearest = needles(shape)
                .iter()
                .filter(|m| m.top >= VEIL_TOP + TOP_OVER && !guarded(m))
                .min_by(|a, b| {
                    let top = |m: &Needle| [m.x, m.top as f32 + 1.0, m.z];
                    near(top(a)).total_cmp(&near(top(b)))
                })
                .expect("a top");
            let (angle, _) = polar(shape, hold);
            let edge = wall_at(shape, LIP_REF as f32, angle);
            let lip = at_polar(shape, angle, edge, LIP_REF as f32);
            if near(lip) < near([nearest.x, nearest.top as f32 + 1.0, nearest.z]) {
                assert_eq!(feet[1], (LIP_REF + 1) as f32, "{k}: {feet:?}");
            } else {
                assert_eq!(feet[1], (nearest.top + 1) as f32, "{k}: {feet:?}");
                assert!(
                    (feet[0] - nearest.x).hypot(feet[2] - nearest.z) <= 1.0,
                    "{k}"
                );
            }
            guarded_seen |= guarded(n);
            for nest in nests(shape) {
                let across = (feet[0] - nest.x as f32).hypot(feet[2] - nest.z as f32);
                assert!(across > GUARD_ACROSS - 1.0 || (feet[1] - nest.y as f32).abs() > GUARD_UP);
            }
        }
        // le Doigt's nest guards its top, which no one is set down on
        assert!(guarded_seen);
        // no top over the Veil has ground (unloaded): the lip, at the player's angle
        let lip_only = Probe {
            ground: |[_, y, _]: [i32; 3]| y == LIP_REF,
            air: |[_, y, _]: [i32; 3]| y != LIP_REF,
        };
        let empty = |_: [i32; 3]| false;
        let lip = Probe {
            ground: |cell: [i32; 3]| {
                let at = [cell[0] as f32 + 0.5, cell[1] as f32, cell[2] as f32 + 0.5];
                let (angle, r) = polar(shape, at);
                (lip_only.ground)(cell) && r > wall_at(shape, LIP_REF as f32, angle) + 3.0
            },
            air: |cell: [i32; 3]| (lip_only.air)(cell),
        };
        let hold = at_polar(shape, 0.7, 150.0, VEIL_TOP as f32 - 2.0);
        let feet = set_down(shape, hold, &lip).expect("the lip");
        assert_eq!(feet[1], (LIP_REF + 1) as f32);
        assert!((polar(shape, feet).0 - 0.7).abs() < 0.05);
        // nothing loaded: none
        let nothing = Probe {
            ground: empty,
            air: |_: [i32; 3]| true,
        };
        assert_eq!(set_down(shape, hold, &nothing), None);
    }
}
