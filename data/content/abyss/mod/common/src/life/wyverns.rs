//! The wyverns and la Vieille, their matriarch. Each nest (`nests`) keeps `KEEP` of them while
//! a player is within `PLAYER_NEAR` of its floor (le Doigt's: la Vieille and one wyvern),
//! appearing `SPAWN_OVER` over its floor; never more of a kind in the shaft than its nests ask
//! for, and a nest calls for its missing ones once a day, from dawn to dawn: one that died is
//! replaced the next dawn. A wyvern with no memory is given to the nearest nest of its kind
//! that lacks one, or else to the one with the fewest.
//!
//! What a wyvern does, the first that applies:
//!
//! - Wrath: an egg broken by a player (`egg_broken`) sends la Vieille, and the wyverns of every
//!   nest within `WRATH_NEAR` of the egg's, at the breaker until dusk, its death or its leaving.
//! - Defend: its health went down; it attacks the nearest prey within `DEFEND_NEAR` for
//!   `DEFEND_TICKS`, by day or night.
//! - Guard, by day: a prey within `GUARD_ACROSS` horizontally and `GUARD_UP` vertically of its
//!   nest's floor, or on the broken arch's deck within `DECK_GUARD` of it, is attacked for
//!   `GUARD_TICKS`; then the wyvern climbs away, `CLIMB_UP` over the prey and `CLIMB_AWAY` from
//!   it, for `CLIMB_TICKS`; again while the prey stays.
//! - Ring, at dusk: every wyvern circles le Doigt at `RING_RADIUS`, `RING_OVER` over its top,
//!   the same way round, each at its own phase.
//! - Roost, all night, and by day for 40 to 90 s after every 3 to 5 minutes of soaring: it
//!   flies to `ROOST_OVER` over its nest's floor and stands there.
//! - Soar, by day: it circles a thermal over the void `THERMAL_OUT` from its nest toward the
//!   shaft's centre, at a radius and a height that change slowly (`RADII`, `HEIGHTS`; la
//!   Vieille's `OLD_RADII`, `OLD_HEIGHTS`), once in `PERIOD` ticks, its own way round, flying to
//!   the point `AHEAD` radians ahead.
//!
//! A wyvern remembers its nest, its state and the tick it started, its health when last seen,
//! and the player its wrath is after, by the gameplay's key of that player.
//!
//! A wyvern or la Vieille hatched from a spawn egg (`think_hatched`) has its egg point for its
//! nest's floor, anywhere in the world, and no nest of the shaft: it defends itself (Defend),
//! roosts over the point all night, and by day soars over it, on a circle centred on it
//! (`HATCHED_RADII`, `HATCHED_HEIGHTS`; la Vieille's `OLD_HATCHED_RADII`,
//! `OLD_HATCHED_HEIGHTS`). It guards nothing, rings nothing at dusk, and no broken egg sends it
//! after anyone.

use std::f32::consts::{PI, TAU};

use super::{centre, clock, distance, hash, remember, unit, Hatched, Order, Seen, View, P3};
use crate::traces::DECK_HALF;
use crate::{arch, needles, nests, Nest, Shape, DOIGT_TOP, REGION_TOP};

/// The wyverns a nest keeps, and la Vieille's nest's, of each kind.
pub const KEEP: u32 = 2;
/// How near a nest's floor a player keeps it peopled.
pub const PLAYER_NEAR: f32 = 160.0;
/// How high over a nest's floor its wyverns appear (their feet).
pub const SPAWN_OVER: f32 = 2.0;
/// How far from its nest toward the shaft's centre a wyvern's thermal is.
pub const THERMAL_OUT: f32 = 25.0;
/// The radii of a wyvern's thermal, and the heights it soars at, from its nest's floor.
pub const RADII: (f32, f32) = (18.0, 40.0);
pub const HEIGHTS: (f32, f32) = (-10.0, 50.0);
/// La Vieille's radii, and her heights (in the world).
pub const OLD_RADII: (f32, f32) = (40.0, 70.0);
pub const OLD_HEIGHTS: (f32, f32) = (100.0, 140.0);
/// A hatched wyvern's radii round its egg point, and the heights it soars at over it; la
/// Vieille's.
pub const HATCHED_RADII: (f32, f32) = (10.0, 18.0);
pub const HATCHED_HEIGHTS: (f32, f32) = (10.0, 22.0);
pub const OLD_HATCHED_RADII: (f32, f32) = (16.0, 26.0);
pub const OLD_HATCHED_HEIGHTS: (f32, f32) = (18.0, 32.0);
/// The ticks of a round of the thermal, and how far ahead on it a wyvern flies.
pub const PERIOD: u64 = 1800;
pub const AHEAD: f32 = 20.0 * PI / 180.0;
/// The ticks over which a thermal's radius, and its height, go and come back.
const RADIUS_TICKS: u64 = 6000;
const HEIGHT_TICKS: u64 = 4400;
/// The highest a wyvern soars, under the world's top.
const CEILING: f32 = (REGION_TOP - 6) as f32;
/// How long a wyvern soars between two roosts by day, and how long it roosts, in ticks.
pub const SOARING: (u64, u64) = (3600, 6000);
pub const ROOSTING: (u64, u64) = (800, 1800);
/// How high over its nest's floor a wyvern roosts, and how near that point it is there.
pub const ROOST_OVER: f32 = 1.5;
const ROOSTED: f32 = 2.0;
/// The ring at dusk: its radius around le Doigt's top, its height over it, the ticks of a round.
pub const RING_RADIUS: f32 = 50.0;
pub const RING_OVER: f32 = 15.0;
const RING_PERIOD: u64 = 1200;
/// Guard: how near its nest's floor a prey is an intruder, across and up or down; how near a
/// prey on the arch's deck it must be; how long it dives, and how long it climbs away and how
/// far.
pub const GUARD_ACROSS: f32 = 20.0;
pub const GUARD_UP: f32 = 16.0;
pub const DECK_GUARD: f32 = 64.0;
pub const GUARD_TICKS: u64 = 80;
pub const CLIMB_TICKS: u64 = 160;
pub const CLIMB_UP: f32 = 25.0;
pub const CLIMB_AWAY: f32 = 20.0;
/// How high over the deck a player stands on it (the centre of its body).
const DECK_OVER: f32 = 5.0;
/// Defend: how near a prey is attacked, and for how long.
pub const DEFEND_NEAR: f32 = 24.0;
pub const DEFEND_TICKS: u64 = 120;
/// Wrath: how near the egg's nest the nests whose wyverns go after the breaker are, and how
/// near a nest's floor a broken egg is one of that nest.
pub const WRATH_NEAR: f32 = 64.0;
const EGG_NEAR: f32 = 4.0;
/// The salts of a wyvern's draws.
const PHASE_SALT: u64 = 21;
const WAY_SALT: u64 = 22;
const RADIUS_SALT: u64 = 23;
const HEIGHT_SALT: u64 = 24;
const RING_SALT: u64 = 25;
const SOAR_SALT: u64 = 26;
const ROOST_SALT: u64 = 27;
const CLIMB_SALT: u64 = 28;

/// What a wyvern is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Soar,
    Roost,
    Ring,
    Guard,
    Climb,
    Defend,
    Wrath,
}

/// What a wyvern remembers: its nest (an index of `nests`), its state and the tick it started,
/// its health when last seen, and the key of the player its wrath is after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wyvern {
    pub nest: u16,
    pub state: State,
    pub since: u64,
    pub health: u32,
    pub prey: Option<u64>,
}

impl Wyvern {
    fn set(&mut self, state: State, now: u64) {
        self.state = state;
        self.since = now;
    }

    /// The ticks since its state started.
    fn spent(&self, now: u64) -> u64 {
        now.saturating_sub(self.since)
    }
}

/// How many of a kind the nest `nest` keeps: la Vieille on le Doigt's only, one wyvern there
/// beside her, `KEEP` on the others.
fn keeps(nest: &Nest, matriarch: bool) -> u32 {
    match (matriarch, nest.matriarch) {
        (true, true) | (false, true) => 1,
        (true, false) => 0,
        (false, false) => KEEP,
    }
}

/// The centre of the floor of `nest`.
fn floor(nest: &Nest) -> P3 {
    [nest.x as f32 + 0.5, nest.y as f32, nest.z as f32 + 0.5]
}

/// The day `now` falls in, counted from dawn to dawn.
fn dawn_day(now: u64) -> u64 {
    now / clock::DAY + u64::from(!clock::is_night(now))
}

/// The thermal of `nest`, in x and z: `THERMAL_OUT` from it toward the shaft's centre.
pub fn thermal(shape: &Shape, nest: &Nest) -> (f32, f32) {
    let (cx, cz) = centre(shape);
    let [x, _, z] = floor(nest);
    let (dx, dz) = (cx - x, cz - z);
    let d = dx.hypot(dz);
    if d < 1e-3 {
        return (x, z);
    }
    (x + THERMAL_OUT * dx / d, z + THERMAL_OUT * dz / d)
}

/// The centre of le Doigt's top, which the wyverns ring at dusk: none in a shape with no le
/// Doigt.
pub fn doigt(shape: &Shape) -> Option<(f32, f32)> {
    needles(shape)
        .iter()
        .find(|n| n.top == DOIGT_TOP)
        .map(|n| (n.x, n.z))
}

/// Whether a player at `at` stands on the broken arch's deck: over its plan, out of its gap,
/// and less than `DECK_OVER` over it.
pub fn on_deck(shape: &Shape, at: P3) -> bool {
    let Some(arch) = arch(shape) else {
        return false;
    };
    let (ax, az) = (arch.to[0] - arch.from[0], arch.to[1] - arch.from[1]);
    let len = ax.hypot(az);
    if len < 1e-3 {
        return false;
    }
    let (px, pz) = (at[0] - arch.from[0], at[2] - arch.from[1]);
    let t = (px * ax + pz * az) / (len * len);
    let lat = (px * az - pz * ax).abs() / len;
    let over = at[1] - arch.deck as f32;
    (0.0..=1.0).contains(&t)
        && !(arch.gap.0..=arch.gap.1).contains(&t)
        && lat <= DECK_HALF
        && over > 0.0
        && over <= DECK_OVER
}

/// What each of `views`, the wyverns awake (la Vieille when `matriarch`), is to do at `now`,
/// with what `wyverns` remember of them and where `players` are, `keys` the gameplay's keys of
/// them in their order; the wyverns no longer among the views are forgotten.
pub fn think(
    shape: &Shape,
    now: u64,
    matriarch: bool,
    wyverns: &mut Vec<(u128, Wyvern)>,
    views: &[View],
    players: &[Seen],
    keys: &[u64],
) -> Vec<(u128, Order)> {
    let nests = nests(shape);
    let sound = |w: &Wyvern| {
        nests
            .get(w.nest as usize)
            .is_some_and(|n| keeps(n, matriarch) > 0)
    };
    // a wyvern not remembered is given a nest below, once the others are counted
    let lost = |view: &View| Wyvern {
        nest: u16::MAX,
        state: State::Soar,
        since: now,
        health: view.health,
        prey: None,
    };
    let slots = remember(wyverns, views, sound, lost);
    if nests.iter().all(|n| keeps(n, matriarch) == 0) {
        return views.iter().map(|view| (view.id, Order::Stand)).collect();
    }
    let mut known = vec![0u32; nests.len()];
    for (_, w) in wyverns.iter().filter(|(_, w)| sound(w)) {
        known[w.nest as usize] += 1;
    }
    for (view, &slot) in views.iter().zip(&slots) {
        if !sound(&wyverns[slot].1) {
            let nest = adopt(nests, matriarch, &known, view.at);
            known[nest] += 1;
            wyverns[slot].1.nest = nest as u16;
        }
    }
    let doigt = doigt(shape);
    views
        .iter()
        .zip(&slots)
        .map(|(view, &slot)| {
            let w = &mut wyverns[slot].1;
            let order = decide(shape, now, matriarch, w, view, players, keys, doigt);
            (view.id, order)
        })
        .collect()
}

/// The nest a wyvern at `at` with no memory is given: the nearest of its kind that has fewer
/// than it keeps of the `known`, or else the one with the fewest.
fn adopt(nests: &[Nest], matriarch: bool, known: &[u32], at: P3) -> usize {
    let near = |i: usize| distance(floor(&nests[i]), at);
    let kind = (0..nests.len()).filter(|&i| keeps(&nests[i], matriarch) > 0);
    let wanting = kind
        .clone()
        .filter(|&i| known[i] < keeps(&nests[i], matriarch))
        .min_by(|&a, &b| near(a).total_cmp(&near(b)));
    wanting
        .or_else(|| kind.min_by(|&a, &b| known[a].cmp(&known[b]).then(near(a).total_cmp(&near(b)))))
        .unwrap_or(0)
}

/// The nearest of `players` that is a prey and for which `near` holds.
fn nearest(players: &[Seen], from: P3, near: impl Fn(&Seen) -> bool) -> Option<u32> {
    (0..players.len())
        .filter(|&i| players[i].prey && near(&players[i]))
        .min_by(|&a, &b| distance(players[a].at, from).total_cmp(&distance(players[b].at, from)))
        .map(|i| i as u32)
}

/// The order of the wyvern `w`, seen as `view`, at `now`, its state moved on.
#[allow(clippy::too_many_arguments)]
fn decide(
    shape: &Shape,
    now: u64,
    matriarch: bool,
    w: &mut Wyvern,
    view: &View,
    players: &[Seen],
    keys: &[u64],
    doigt: Option<(f32, f32)>,
) -> Order {
    let nest = nests(shape)[w.nest as usize];
    let hurt = view.health < w.health;
    w.health = view.health;
    // a state from a later clock is a clock set back
    if w.since > now {
        w.set(State::Soar, now);
    }
    if w.state == State::Wrath {
        let after = w
            .prey
            .and_then(|key| keys.iter().position(|&k| k == key))
            .filter(|&i| players.get(i).is_some_and(|p| p.prey));
        match after {
            Some(i) if now < wrath_end(w.since) => return Order::Attack(i as u32),
            _ => {
                w.prey = None;
                w.set(State::Soar, now);
            }
        }
    }
    if let Some(attack) = defend(now, w, view, hurt, players) {
        return attack;
    }
    if !clock::is_night(now) {
        let [nx, ny, nz] = floor(&nest);
        let intruder = nearest(players, view.at, |p| {
            let across = (p.at[0] - nx).hypot(p.at[2] - nz);
            let at_nest = across <= GUARD_ACROSS && (p.at[1] - ny).abs() <= GUARD_UP;
            at_nest || (on_deck(shape, p.at) && distance(p.at, view.at) <= DECK_GUARD)
        });
        if let Some(i) = intruder {
            match w.state {
                State::Guard if w.spent(now) < GUARD_TICKS => return Order::Attack(i),
                State::Guard => {
                    w.set(State::Climb, now);
                    return Order::FlyTo(climb(players[i as usize].at, view));
                }
                State::Climb if w.spent(now) < CLIMB_TICKS => {
                    return Order::FlyTo(climb(players[i as usize].at, view));
                }
                _ => {
                    w.set(State::Guard, now);
                    return Order::Attack(i);
                }
            }
        }
    }
    routine(shape, now, matriarch, &nest, w, view, doigt)
}

/// Defend: the attack of the wyvern `w`, seen as `view`, on the nearest prey within
/// `DEFEND_NEAR`, from when it was `hurt` for `DEFEND_TICKS`; none once that is over, or with no
/// prey near, when it soars again.
fn defend(now: u64, w: &mut Wyvern, view: &View, hurt: bool, players: &[Seen]) -> Option<Order> {
    let near = |p: &Seen| distance(p.at, view.at) <= DEFEND_NEAR;
    if hurt && nearest(players, view.at, near).is_some() {
        w.set(State::Defend, now);
    }
    if w.state == State::Defend {
        match nearest(players, view.at, near) {
            Some(i) if w.spent(now) < DEFEND_TICKS => return Some(Order::Attack(i)),
            _ => w.set(State::Soar, now),
        }
    }
    None
}

/// The tick a wrath that started at `since` ends: the next dusk, or, for one started during
/// dusk, the end of that day's dusk rather than the next day's.
fn wrath_end(since: u64) -> u64 {
    let start = since - clock::day_time(since);
    let dusk = start.saturating_add(clock::DUSK);
    if since < dusk {
        dusk
    } else {
        start.saturating_add(clock::DAY)
    }
}

/// Where a wyvern seen as `view` climbs to from a prey at `prey`: `CLIMB_UP` over it and
/// `CLIMB_AWAY` from it, on the wyvern's side.
fn climb(prey: P3, view: &View) -> P3 {
    let (dx, dz) = (view.at[0] - prey[0], view.at[2] - prey[2]);
    let d = dx.hypot(dz);
    let (ux, uz) = if d > 1e-3 && d.is_finite() {
        (dx / d, dz / d)
    } else {
        let turn = unit(hash(view.id, CLIMB_SALT, 0)) * TAU;
        (turn.cos(), turn.sin())
    };
    [
        prey[0] + CLIMB_AWAY * ux,
        (prey[1] + CLIMB_UP).min(CEILING),
        prey[2] + CLIMB_AWAY * uz,
    ]
}

/// What a wyvern does by the hour: it roosts at night, rings le Doigt at dusk, and soars by day
/// with a roost now and then.
fn routine(
    shape: &Shape,
    now: u64,
    matriarch: bool,
    nest: &Nest,
    w: &mut Wyvern,
    view: &View,
    doigt: Option<(f32, f32)>,
) -> Order {
    if clock::is_night(now) {
        if w.state != State::Roost {
            w.set(State::Roost, now);
        }
    } else if let Some(doigt) = doigt.filter(|_| clock::is_dusk(now)) {
        if w.state != State::Ring {
            w.set(State::Ring, now);
        }
        return Order::FlyTo(ring(doigt, view.id, now));
    } else {
        match w.state {
            State::Soar => {
                if w.spent(now) >= drawn(view.id, SOAR_SALT, w.since, SOARING) {
                    w.set(State::Roost, now);
                }
            }
            State::Roost => {
                if w.spent(now) >= drawn(view.id, ROOST_SALT, w.since, ROOSTING) {
                    w.set(State::Soar, now);
                }
            }
            _ => w.set(State::Soar, now),
        }
    }
    if w.state == State::Soar {
        return Order::FlyTo(soar(shape, nest, matriarch, view.id, now));
    }
    roost(floor(nest), view)
}

/// The order of a wyvern seen as `view` that roosts on the floor `floor`: fly to `ROOST_OVER`
/// over it, and stand there.
fn roost([x, y, z]: P3, view: &View) -> Order {
    let roost = [x, y + ROOST_OVER, z];
    if distance(view.at, roost) <= ROOSTED {
        Order::Stand
    } else {
        Order::FlyTo(roost)
    }
}

/// A number of ticks in `range`, drawn from the id, the salt and the tick its state started.
fn drawn(id: u128, salt: u64, since: u64, range: (u64, u64)) -> u64 {
    range.0 + (unit(hash(id, salt, since)) * (range.1 - range.0) as f32) as u64
}

/// Where the wyvern `id` of `nest` flies to at `now` as it soars: on its thermal's circle,
/// `AHEAD` ahead its own way round.
pub fn soar(shape: &Shape, nest: &Nest, matriarch: bool, id: u128, now: u64) -> P3 {
    let (radii, heights) = if matriarch {
        (OLD_RADII, OLD_HEIGHTS)
    } else {
        (RADII, over(nest.y as f32, HEIGHTS))
    };
    circle(thermal(shape, nest), radii, heights, id, now)
}

/// The heights `heights` over `y`, under `CEILING`.
fn over(y: f32, heights: (f32, f32)) -> (f32, f32) {
    let top = (y + heights.1).min(CEILING);
    ((y + heights.0).min(top), top)
}

/// Where the wyvern `id` flies to at `now` as it circles round `(cx, cz)`, at a radius in
/// `radii` and a height in `heights` that change slowly: `AHEAD` ahead its own way round.
fn circle((cx, cz): (f32, f32), radii: (f32, f32), heights: (f32, f32), id: u128, now: u64) -> P3 {
    let slow = |ticks: u64, salt: u64| {
        let turn = TAU * (now % ticks) as f32 / ticks as f32;
        0.5 + 0.5 * (turn + unit(hash(id, salt, 0)) * TAU).sin()
    };
    let r = radii.0 + (radii.1 - radii.0) * slow(RADIUS_TICKS, RADIUS_SALT);
    let y = heights.0 + (heights.1 - heights.0) * slow(HEIGHT_TICKS, HEIGHT_SALT);
    let way = if hash(id, WAY_SALT, 0) & 1 == 0 {
        1.0
    } else {
        -1.0
    };
    let round = TAU * (now % PERIOD) as f32 / PERIOD as f32;
    let angle = unit(hash(id, PHASE_SALT, 0)) * TAU + way * (round + AHEAD);
    [cx + r * angle.cos(), y, cz + r * angle.sin()]
}

/// What each of `hatched`, the wyverns (la Vieille when `matriarch`) hatched from a spawn egg
/// awake, is to do at `now`, with what `wyverns` remember of them and where `players` are; the
/// wyverns no longer among them are forgotten.
pub fn think_hatched(
    now: u64,
    matriarch: bool,
    wyverns: &mut Vec<(u128, Wyvern)>,
    hatched: &[Hatched],
    players: &[Seen],
) -> Vec<(u128, Order)> {
    let views: Vec<View> = hatched.iter().map(|h| h.view).collect();
    // a hatched wyvern has no nest of the shaft
    let new = |view: &View| Wyvern {
        nest: u16::MAX,
        state: State::Soar,
        since: now,
        health: view.health,
        prey: None,
    };
    let slots = remember(wyverns, &views, |_| true, new);
    hatched
        .iter()
        .zip(&slots)
        .map(|(h, &slot)| {
            let w = &mut wyverns[slot].1;
            (h.view.id, decide_hatched(now, matriarch, w, h, players))
        })
        .collect()
}

/// The order of the hatched wyvern `w`, seen as `h`, at `now`, its state moved on: Defend, or
/// else roost over its egg point at night and soar over it by day.
fn decide_hatched(
    now: u64,
    matriarch: bool,
    w: &mut Wyvern,
    h: &Hatched,
    players: &[Seen],
) -> Order {
    let view = &h.view;
    let hurt = view.health < w.health;
    w.health = view.health;
    // a state from a later clock is a clock set back
    if w.since > now {
        w.set(State::Soar, now);
    }
    if let Some(attack) = defend(now, w, view, hurt, players) {
        return attack;
    }
    let state = if clock::is_night(now) {
        State::Roost
    } else {
        State::Soar
    };
    if w.state != state {
        w.set(state, now);
    }
    if state == State::Roost {
        return roost(h.point, view);
    }
    let [x, y, z] = h.point;
    let (radii, heights) = if matriarch {
        (OLD_HATCHED_RADII, OLD_HATCHED_HEIGHTS)
    } else {
        (HATCHED_RADII, HATCHED_HEIGHTS)
    };
    Order::FlyTo(circle((x, z), radii, over(y, heights), view.id, now))
}

/// Where the wyvern `id` flies to at `now` as it rings le Doigt, whose top's centre is `doigt`.
fn ring(doigt: (f32, f32), id: u128, now: u64) -> P3 {
    let round = TAU * (now % RING_PERIOD) as f32 / RING_PERIOD as f32;
    let angle = unit(hash(id, RING_SALT, 0)) * TAU + round + AHEAD;
    [
        doigt.0 + RING_RADIUS * angle.cos(),
        DOIGT_TOP as f32 + RING_OVER,
        doigt.1 + RING_RADIUS * angle.sin(),
    ]
}

/// Where wyverns of a kind (la Vieille when `matriarch`) are to appear at `now`, each with the
/// index of its nest: `SPAWN_OVER` over the floor of each nest within `PLAYER_NEAR` of one of
/// `players` whose `known` (those `think` remembers) are fewer than it keeps, the first time
/// and then once a day from dawn to dawn (`days`, each nest's last such day, kept by the
/// caller, who puts back the day before of a nest whose wyverns could not appear), never more
/// than the nests ask for in all past `in_shaft`, those of the kind in the shaft.
pub fn spawns(
    shape: &Shape,
    now: u64,
    matriarch: bool,
    players: &[Seen],
    known: &[(u128, Wyvern)],
    in_shaft: u32,
    days: &mut Vec<Option<u64>>,
) -> Vec<(usize, P3)> {
    let nests = nests(shape);
    days.resize(nests.len(), None);
    let asked: u32 = nests.iter().map(|n| keeps(n, matriarch)).sum();
    let mut room = asked.saturating_sub(in_shaft);
    let today = dawn_day(now);
    let mut points = Vec::new();
    for (i, nest) in nests.iter().enumerate() {
        let at = floor(nest);
        if room == 0
            || days[i] == Some(today)
            || !players.iter().any(|p| distance(p.at, at) <= PLAYER_NEAR)
        {
            continue;
        }
        let have = known.iter().filter(|(_, w)| w.nest as usize == i).count() as u32;
        let missing = keeps(nest, matriarch).saturating_sub(have).min(room);
        if missing == 0 {
            continue;
        }
        days[i] = Some(today);
        room -= missing;
        for _ in 0..missing {
            points.push((i, [at[0], at[1] + SPAWN_OVER, at[2]]));
        }
    }
    points
}

/// An egg broken by the player of key `breaker` at `at`, at `now`: when it is of a nest, la
/// Vieille, among `matriarchs`, and the wyverns of every nest within `WRATH_NEAR` of that nest,
/// among `wyverns`, go after the breaker.
pub fn egg_broken(
    shape: &Shape,
    wyverns: &mut [(u128, Wyvern)],
    matriarchs: &mut [(u128, Wyvern)],
    at: [i32; 3],
    breaker: u64,
    now: u64,
) {
    let nests = nests(shape);
    let cell = at.map(|v| v as f32 + 0.5);
    let near = |n: &Nest| {
        let [x, y, z] = floor(n);
        distance([x, y + 0.5, z], cell)
    };
    let Some(egg_nest) = nests.iter().find(|n| near(n) <= EGG_NEAR) else {
        return;
    };
    let wrath = |w: &mut Wyvern| {
        w.set(State::Wrath, now);
        w.prey = Some(breaker);
    };
    matriarchs.iter_mut().for_each(|(_, w)| wrath(w));
    for (_, w) in wyverns.iter_mut() {
        let Some(nest) = nests.get(w.nest as usize) else {
            continue;
        };
        if distance(floor(nest), floor(egg_nest)) <= WRATH_NEAR {
            wrath(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life::THINK_TICKS;
    use crate::*;

    /// The first tick of day 5, at dawn.
    const MORNING: u64 = 5 * clock::DAY + clock::DAWN;
    const NIGHT: u64 = 6 * clock::DAY + 1000;

    fn nests_of(shape: &Shape) -> &[Nest] {
        let nests = nests(shape);
        assert!(nests.len() >= 3, "{nests:?}");
        assert!(nests[0].matriarch && nests[1..].iter().all(|n| !n.matriarch));
        nests
    }

    fn remembered(nest: usize, since: u64) -> Wyvern {
        Wyvern {
            nest: nest as u16,
            state: State::Soar,
            since,
            health: 30,
            prey: None,
        }
    }

    fn view(id: u128, at: P3) -> View {
        View { id, at, health: 30 }
    }

    /// The angle of `at` around `(cx, cz)`.
    fn around((cx, cz): (f32, f32), at: P3) -> f32 {
        (at[2] - cz).atan2(at[0] - cx)
    }

    /// `a - b` brought within (-π, π].
    fn turned(a: f32, b: f32) -> f32 {
        let d = (a - b).rem_euclid(TAU);
        if d > PI {
            d - TAU
        } else {
            d
        }
    }

    #[test]
    fn wyverns_soar_over_the_void_beside_their_nest() {
        let shape = tested();
        let nests = nests_of(shape);
        let (cx, cz) = centre(shape);
        for (i, nest) in nests.iter().enumerate() {
            for (matriarch, k) in [(false, 1u128), (false, 2), (true, 3)] {
                if keeps(nest, matriarch) == 0 {
                    continue;
                }
                // the thermal: 25 from the nest toward the centre
                let [x, _, z] = floor(nest);
                let d = (cx - x).hypot(cz - z);
                let middle = (
                    x + THERMAL_OUT * (cx - x) / d,
                    z + THERMAL_OUT * (cz - z) / d,
                );
                let (radii, (low, high)) = if matriarch {
                    (OLD_RADII, OLD_HEIGHTS)
                } else {
                    let y = nest.y as f32;
                    (RADII, (y - 10.0, y + 50.0))
                };
                let id = (k << 90) | (i as u128 * 7919);
                let mut me = view(id, [x, nest.y as f32 + 2.0, z]);
                let mut wyverns = vec![(id, remembered(i, MORNING))];
                let mut way = 0.0f32;
                let mut last: Option<f32> = None;
                for n in 0..800 {
                    let now = MORNING + n * THINK_TICKS;
                    let orders = think(shape, now, matriarch, &mut wyverns, &[me], &[], &[]);
                    let [(_, Order::FlyTo(to))] = orders[..] else {
                        panic!("{now}: {orders:?}");
                    };
                    let across = (to[0] - middle.0).hypot(to[2] - middle.1);
                    assert!(
                        (radii.0 - 0.01..=radii.1 + 0.01).contains(&across),
                        "{now}: {to:?} {across} from {middle:?}"
                    );
                    assert!((low - 0.01..=high + 0.01).contains(&to[1]), "{now}: {to:?}");
                    let angle = around(middle, to);
                    if let Some(last) = last {
                        let step = turned(angle, last);
                        assert!(step.abs() > 1e-3, "{now}: still");
                        if way == 0.0 {
                            way = step.signum();
                        }
                        assert_eq!(step.signum(), way, "{now}: back");
                    }
                    last = Some(angle);
                    me.at = to;
                }
            }
        }
    }

    #[test]
    fn they_roost_at_night_and_ring_le_doigt_at_dusk() {
        let shape = tested();
        let nests = nests_of(shape);
        let nest = &nests[2];
        let [x, y, z] = floor(nest);
        let roost = [x, y + ROOST_OVER, z];
        let mut wyverns = Vec::new();
        let mut me = view(0xFEED, [x + 30.0, y + 20.0, z]);
        // all night, to the nest, and stands there
        for k in 0..3 {
            let orders = think(shape, NIGHT + k * 4, false, &mut wyverns, &[me], &[], &[]);
            if k == 0 {
                assert_eq!(orders, [(me.id, Order::FlyTo(roost))]);
                me.at = roost;
            } else {
                assert_eq!(orders, [(me.id, Order::Stand)]);
            }
        }
        // at dusk, all ring le Doigt the same way round
        let doigt = doigt(shape).expect("le Doigt");
        let other = view(0xBEEF_0000_0000_0000_0001, roost);
        let mut ways = Vec::new();
        let dusk = 6 * clock::DAY + clock::DUSK;
        let mut last: Vec<Option<f32>> = vec![None, None];
        for n in 0..300 {
            let now = dusk + n * THINK_TICKS;
            let orders = think(shape, now, false, &mut wyverns, &[me, other], &[], &[]);
            for (k, (_, order)) in orders.into_iter().enumerate() {
                let Order::FlyTo(to) = order else {
                    panic!("{now}: {order:?}");
                };
                let across = (to[0] - doigt.0).hypot(to[2] - doigt.1);
                assert!((across - RING_RADIUS).abs() < 0.01, "{to:?}");
                assert_eq!(to[1], (DOIGT_TOP + 15) as f32);
                let angle = around(doigt, to);
                if let Some(last) = last[k] {
                    ways.push(turned(angle, last).signum());
                }
                last[k] = Some(angle);
            }
        }
        assert!(ways.iter().all(|&w| w == ways[0]), "{ways:?}");
        // by day, it soars 3 to 5 minutes, roosts 40 to 90 s, and soars again
        let mut wyverns = vec![(me.id, remembered(2, MORNING))];
        let mut roosted: Vec<u64> = Vec::new();
        for n in 0..2400 {
            let now = MORNING + n * THINK_TICKS;
            if clock::is_dusk(now) {
                break;
            }
            let orders = think(shape, now, false, &mut wyverns, &[me], &[], &[]);
            match orders[..] {
                [(_, Order::Stand)] => roosted.push(now),
                [(_, Order::FlyTo(to))] if to == roost => {
                    roosted.push(now);
                    me.at = roost;
                }
                [(_, Order::FlyTo(to))] => me.at = to,
                _ => panic!("{now}: {orders:?}"),
            }
        }
        // one roost, in one go, before dusk (the next is 3 minutes of soaring away)
        let (first, last) = (roosted[0], *roosted.last().unwrap());
        assert!((3600..=6000).contains(&(first - MORNING)), "soared {first}");
        assert!(roosted.windows(2).all(|w| w[1] - w[0] == THINK_TICKS));
        assert!(!clock::is_dusk(last + THINK_TICKS), "soars again");
        let roosting = last - first + THINK_TICKS;
        assert!((800..=1800 + THINK_TICKS).contains(&roosting), "{roosting}");
    }

    /// A player 10 from the floor of `nest`, across, at its height.
    fn intruder(nest: &Nest, prey: bool) -> Seen {
        let [x, y, z] = floor(nest);
        Seen {
            at: [x + 10.0, y + 1.0, z],
            prey,
        }
    }

    #[test]
    fn a_wyvern_dives_at_a_prey_near_its_nest_by_day_only() {
        let shape = tested();
        let nests = nests_of(shape);
        let nest = &nests[1];
        let [x, y, z] = floor(nest);
        let me = view(0xD1CE, [x + 30.0, y + 25.0, z]);
        let bystander = Seen {
            at: [x - 3.0, y + 1.0, z],
            prey: false,
        };
        let prey = intruder(nest, true);
        let fresh = || vec![(me.id, remembered(1, MORNING))];
        let day = MORNING + 400;
        let attacks = |now: u64, players: &[Seen]| {
            let orders = think(shape, now, false, &mut fresh(), &[me], players, &[1, 2]);
            matches!(orders[..], [(_, Order::Attack(_))])
        };
        assert!(attacks(day, &[bystander, prey]));
        assert!(!attacks(NIGHT, &[bystander, prey]));
        assert!(!attacks(day, &[bystander, intruder(nest, false)]));
        let far = Seen {
            at: [x + 60.0, y + 1.0, z],
            prey: true,
        };
        assert!(!attacks(day, &[bystander, far]));
        // 4 s of dive, 8 s of climb, then again
        let mut wyverns = fresh();
        let mut orders = Vec::new();
        for n in 0..70 {
            let now = day + n * THINK_TICKS;
            let o = think(
                shape,
                now,
                false,
                &mut wyverns,
                &[me],
                &[bystander, prey],
                &[1, 2],
            );
            orders.push(o[0].1);
        }
        assert!(
            orders[..20].iter().all(|o| *o == Order::Attack(1)),
            "{orders:?}"
        );
        for o in &orders[20..60] {
            let Order::FlyTo(to) = o else {
                panic!("{orders:?}");
            };
            assert_eq!(to[1], prey.at[1] + CLIMB_UP);
            let away = (to[0] - prey.at[0]).hypot(to[2] - prey.at[2]);
            assert!((away - CLIMB_AWAY).abs() < 0.01, "{to:?}");
        }
        assert!(
            orders[60..].iter().all(|o| *o == Order::Attack(1)),
            "{orders:?}"
        );
    }

    #[test]
    fn a_prey_on_the_arch_deck_is_dived_at() {
        let shape = tested();
        let arch = *arch(shape).expect("the arch");
        let nests = nests_of(shape);
        let on = |t: f32| {
            let x = arch.from[0] + t * (arch.to[0] - arch.from[0]);
            let z = arch.from[1] + t * (arch.to[1] - arch.from[1]);
            [x, arch.deck as f32 + 1.9, z]
        };
        assert!(on_deck(shape, on(0.2)) && on_deck(shape, on(0.8)));
        assert!(!on_deck(shape, on(0.5)), "the gap");
        let mut high = on(0.2);
        high[1] += 10.0;
        assert!(!on_deck(shape, high));
        // the nest farthest from the deck
        let nest = (1..nests.len())
            .max_by(|&a, &b| {
                let d = |i: usize| distance(floor(&nests[i]), on(0.2));
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        let attacks = |t: f32, from: f32| {
            let mut wyverns = vec![(1, remembered(nest, MORNING))];
            let p = on(t);
            let me = view(1, [p[0], p[1] + from, p[2]]);
            let seen = Seen { at: p, prey: true };
            let orders = think(
                shape,
                MORNING + 40,
                false,
                &mut wyverns,
                &[me],
                &[seen],
                &[9],
            );
            orders == [(1, Order::Attack(0))]
        };
        assert!(attacks(0.2, 30.0) && attacks(0.8, 30.0));
        assert!(!attacks(0.5, 30.0));
        assert!(!attacks(0.2, DECK_GUARD + 10.0));
    }

    /// An egg point far out of the shaft, over the plain.
    const EGG: P3 = [5000.5, 70.0, -3000.5];

    fn hatched_at(id: u128, at: P3, health: u32) -> Hatched {
        Hatched {
            view: View { id, at, health },
            point: EGG,
        }
    }

    #[test]
    fn a_hatched_wyvern_soars_over_its_egg_point_and_roosts_on_it() {
        // a prey standing on the point all along, which it never dives at
        let players = [Seen {
            at: EGG,
            prey: true,
        }];
        for (matriarch, radii, heights) in [
            (false, HATCHED_RADII, HATCHED_HEIGHTS),
            (true, OLD_HATCHED_RADII, OLD_HATCHED_HEIGHTS),
        ] {
            let mut memory = Vec::new();
            let mut h = hatched_at(0xBEEF_0042, EGG, 30);
            let mut angles = Vec::new();
            // a whole day, dusk too: on its circle round the point, and nothing else
            for k in 0..(clock::DAY - clock::DAWN) / THINK_TICKS {
                let now = MORNING + k * THINK_TICKS;
                let orders = think_hatched(now, matriarch, &mut memory, &[h], &players);
                let [(id, Order::FlyTo(to))] = orders[..] else {
                    panic!("{now}: {orders:?}");
                };
                assert_eq!(id, h.view.id);
                let across = (to[0] - EGG[0]).hypot(to[2] - EGG[2]);
                let over = to[1] - EGG[1];
                assert!(
                    (radii.0 - 1e-3..=radii.1 + 1e-3).contains(&across),
                    "{across}"
                );
                assert!(
                    (heights.0 - 1e-3..=heights.1 + 1e-3).contains(&over),
                    "{over}"
                );
                angles.push(around((EGG[0], EGG[2]), to));
                h.view.at = to;
            }
            // it goes round
            let turns: f32 = angles.windows(2).map(|w| turned(w[1], w[0])).sum();
            assert!(turns.abs() > 2.0 * TAU, "{turns}");
            // all night over the point, standing once there
            let roost = [EGG[0], EGG[1] + ROOST_OVER, EGG[2]];
            let orders = think_hatched(NIGHT, matriarch, &mut memory, &[h], &players);
            assert_eq!(orders, [(h.view.id, Order::FlyTo(roost))]);
            h.view.at = roost;
            for k in 1..100 {
                let now = NIGHT + k * THINK_TICKS;
                let orders = think_hatched(now, matriarch, &mut memory, &[h], &players);
                assert_eq!(orders, [(h.view.id, Order::Stand)], "{now}");
            }
            assert_eq!(memory.len(), 1);
            assert_eq!(memory[0].1.state, State::Roost);
        }
    }

    #[test]
    fn a_hatched_wyvern_defends_itself_and_nothing_else() {
        let at = [EGG[0], EGG[1] + 15.0, EGG[2]];
        let near = Seen {
            at: [at[0] + 10.0, at[1], at[2]],
            prey: true,
        };
        for start in [MORNING + 400, NIGHT] {
            let mut memory = Vec::new();
            think_hatched(
                start - 4,
                false,
                &mut memory,
                &[hatched_at(9, at, 30)],
                &[near],
            );
            let hurt = hatched_at(9, at, 28);
            let told: Vec<Order> = (0..40)
                .map(|n| {
                    let now = start + n * THINK_TICKS;
                    think_hatched(now, false, &mut memory, &[hurt], &[near])[0].1
                })
                .collect();
            assert!(
                told[..30].iter().all(|o| *o == Order::Attack(0)),
                "{told:?}"
            );
            assert!(told[30..].iter().all(|o| !matches!(o, Order::Attack(_))));
        }
        // a memory in a wrath, or in a guard, makes it attack no one
        for state in [State::Wrath, State::Guard, State::Climb, State::Ring] {
            let w = Wyvern {
                nest: 0,
                state,
                since: MORNING,
                health: 30,
                prey: Some(0),
            };
            let mut memory = vec![(9, w)];
            let orders = think_hatched(
                MORNING + 40,
                false,
                &mut memory,
                &[hatched_at(9, at, 30)],
                &[near],
            );
            assert!(
                matches!(orders[..], [(9, Order::FlyTo(_))]),
                "{state:?}: {orders:?}"
            );
        }
    }

    #[test]
    fn a_hurt_wyvern_defends_itself() {
        let shape = tested();
        let nests = nests_of(shape);
        // far from its nest, over the void
        let nest = &nests[1];
        let (tx, tz) = thermal(shape, nest);
        let at = [tx, nest.y as f32 + 30.0, tz];
        let players = [
            Seen {
                at: [at[0] + 5.0, at[1], at[2]],
                prey: false,
            },
            Seen {
                at: [at[0] + 30.0, at[1], at[2]],
                prey: true,
            },
            Seen {
                at: [at[0], at[1], at[2] + 15.0],
                prey: true,
            },
        ];
        for start in [MORNING + 400, NIGHT] {
            let mut wyverns = vec![(7, remembered(1, start - 400))];
            let hurt = View {
                id: 7,
                at,
                health: 28,
            };
            let mut told = Vec::new();
            for n in 0..40 {
                let now = start + n * THINK_TICKS;
                let orders = think(
                    shape,
                    now,
                    false,
                    &mut wyverns,
                    &[hurt],
                    &players,
                    &[1, 2, 3],
                );
                told.push(orders[0].1);
            }
            assert!(
                told[..30].iter().all(|o| *o == Order::Attack(2)),
                "{told:?}"
            );
            assert!(told[30..].iter().all(|o| !matches!(o, Order::Attack(_))));
            // with no prey near, it goes on
            let mut wyverns = vec![(7, remembered(1, start - 400))];
            let orders = think(
                shape,
                start,
                false,
                &mut wyverns,
                &[hurt],
                &players[..2],
                &[1, 2],
            );
            assert!(!matches!(orders[0].1, Order::Attack(_)), "{orders:?}");
        }
    }

    #[test]
    fn a_wrath_ends_at_dusk_or_with_the_dusk_it_started_in() {
        let day = 6 * clock::DAY;
        let dusk = day + clock::DUSK;
        assert_eq!(wrath_end(day + 500), dusk);
        assert_eq!(wrath_end(dusk - 1), dusk);
        // an egg broken during dusk: the wrath lasts to the end of it, not to the next one
        assert_eq!(wrath_end(dusk), day + clock::DAY);
        assert_eq!(wrath_end(day + clock::DAY - 1), day + clock::DAY);
    }

    #[test]
    fn a_broken_egg_sends_la_vieille_after_the_breaker_until_dusk() {
        let shape = tested();
        let nests = nests_of(shape);
        let doigt = &nests[0];
        let far = (1..nests.len())
            .find(|&i| distance(floor(&nests[i]), floor(doigt)) > WRATH_NEAR + 1.0)
            .expect("a nest away from le Doigt's");
        let egg = [doigt.x + 1, doigt.y, doigt.z];
        let start = 6 * clock::DAY + 500;
        let mut matriarchs = vec![(1, remembered(0, start))];
        // one of le Doigt's nest, one of a nest away from it
        let mut wyverns = vec![(2, remembered(0, start)), (3, remembered(far, start))];
        // an egg away from every nest is no nest's
        let away = [doigt.x + 40, doigt.y, doigt.z];
        egg_broken(shape, &mut wyverns, &mut matriarchs, away, 77, start);
        assert!(matriarchs[0].1.state != State::Wrath);
        egg_broken(shape, &mut wyverns, &mut matriarchs, egg, 77, start);
        let breaker = Seen {
            at: [doigt.x as f32 + 90.0, 60.0, doigt.z as f32],
            prey: true,
        };
        // a player in creative by the nest, whom none goes after, even by day
        let other = Seen {
            at: [doigt.x as f32 + 2.0, doigt.y as f32 + 1.0, doigt.z as f32],
            prey: false,
        };
        let players = [other, breaker];
        let keys = [5, 77];
        let views = |ids: &[u128]| -> Vec<View> {
            ids.iter()
                .map(|&id| view(id, [doigt.x as f32, doigt.y as f32 + 40.0, doigt.z as f32]))
                .collect()
        };
        let w_views = views(&[2, 3]);
        let m_views = views(&[1]);
        // at night as by day, until dusk
        for now in [start + 4, start + 12_000, 6 * clock::DAY + clock::DUSK - 4] {
            let m = think(shape, now, true, &mut matriarchs, &m_views, &players, &keys);
            assert_eq!(m, [(1, Order::Attack(1))], "{now}");
            let w = think(shape, now, false, &mut wyverns, &w_views, &players, &keys);
            assert_eq!(w[0], (2, Order::Attack(1)), "{now}");
            assert!(w[1].1 != Order::Attack(1), "{now}: {w:?}");
        }
        let dusk = 6 * clock::DAY + clock::DUSK;
        let m = think(
            shape,
            dusk,
            true,
            &mut matriarchs,
            &m_views,
            &players,
            &keys,
        );
        assert!(matches!(m[..], [(1, Order::FlyTo(_))]), "{m:?}");
        assert_eq!(matriarchs[0].1.state, State::Ring);
        // its leaving, or its death, ends it
        for (players, keys) in [
            (&players[..1], &keys[..1]),
            (
                &[
                    other,
                    Seen {
                        prey: false,
                        ..breaker
                    },
                ][..],
                &keys[..],
            ),
        ] {
            let mut matriarchs = vec![(1, remembered(0, start))];
            egg_broken(shape, &mut [], &mut matriarchs, egg, 77, start);
            let m = think(
                shape,
                start + 4,
                true,
                &mut matriarchs,
                &m_views,
                players,
                keys,
            );
            assert!(!matches!(m[0].1, Order::Attack(1)), "{m:?}");
            assert!(matriarchs[0].1.state != State::Wrath);
        }
    }

    #[test]
    fn each_nest_keeps_two_and_no_more() {
        let shape = tested();
        let nests = nests_of(shape);
        let near: Vec<Seen> = nests
            .iter()
            .map(|n| Seen {
                at: floor(n),
                prey: false,
            })
            .collect();
        let asked = 2 * (nests.len() as u32 - 1) + 1;
        let day = MORNING + 200;
        // the first fill: every nest at once, 2 over its floor
        let mut days = Vec::new();
        let points = spawns(shape, day, false, &near, &[], 0, &mut days);
        assert_eq!(points.len() as u32, asked);
        for (i, nest) in nests.iter().enumerate() {
            let [x, y, z] = floor(nest);
            let here = points
                .iter()
                .filter(|p| **p == (i, [x, y + 2.0, z]))
                .count();
            assert_eq!(here as u32, keeps(nest, false), "{i}");
        }
        let mut days = Vec::new();
        let points = spawns(shape, day, true, &near, &[], 0, &mut days);
        let [x, y, z] = floor(&nests[0]);
        assert_eq!(points, [(0, [x, y + 2.0, z])]);
        // never more than the nests ask for in the shaft
        assert!(spawns(shape, day, false, &near, &[], asked, &mut Vec::new()).is_empty());
        assert_eq!(
            spawns(shape, day, false, &near, &[], asked - 1, &mut Vec::new()).len(),
            1
        );
        assert!(spawns(shape, day, true, &near, &[], 1, &mut Vec::new()).is_empty());
        // none with no player within 160
        let away: Vec<Seen> = nests
            .iter()
            .map(|n| Seen {
                at: [n.x as f32 + 161.0, n.y as f32, n.z as f32 + 0.5],
                prey: true,
            })
            .filter(|p| nests.iter().all(|n| distance(floor(n), p.at) > PLAYER_NEAR))
            .collect();
        assert!(spawns(shape, day, false, &away, &[], 0, &mut Vec::new()).is_empty());
        // one lost on nest 1 is replaced the next dawn, not the same day
        let mut days = Vec::new();
        spawns(shape, day, false, &near, &[], 0, &mut days);
        let known: Vec<(u128, Wyvern)> = nests
            .iter()
            .enumerate()
            .flat_map(|(i, n)| {
                let kept = keeps(n, false) - u32::from(i == 1);
                (0..kept).map(move |k| ((i * 10 + k as usize) as u128, remembered(i, day)))
            })
            .collect();
        let count = known.len() as u32;
        for now in [day + 100, MORNING + 9000, MORNING + clock::DAY - 100] {
            assert!(spawns(shape, now, false, &near, &known, count, &mut days).is_empty());
        }
        let next = spawns(
            shape,
            MORNING + clock::DAY + 20,
            false,
            &near,
            &known,
            count,
            &mut days,
        );
        let [x, y, z] = floor(&nests[1]);
        assert_eq!(next, [(1, [x, y + 2.0, z])]);
        // a wyvern with no memory is given to the nest that lacks one
        let mut memory = known.clone();
        let mut views: Vec<View> = known
            .iter()
            .map(|&(id, _)| view(id, [0.0, 50.0, 0.0]))
            .collect();
        views.push(view(999, [500.0, 50.0, 500.0]));
        think(shape, day, false, &mut memory, &views, &[], &[]);
        let lost = memory.iter().find(|(id, _)| *id == 999).unwrap().1;
        assert_eq!(lost.nest, 1);
        // la Vieille, always to le Doigt's
        let mut memory = Vec::new();
        think(
            shape,
            day,
            true,
            &mut memory,
            &[view(5, [500.0, 50.0, 500.0])],
            &[],
            &[],
        );
        assert_eq!(memory[0].1.nest, 0);
        let mut bad = vec![(5, remembered(1, day))];
        think(
            shape,
            day,
            true,
            &mut bad,
            &[view(5, [0.0, 0.0, 0.0])],
            &[],
            &[],
        );
        assert_eq!(bad[0].1.nest, 0);
    }
}
