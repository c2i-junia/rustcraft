//! The weavers of the Green Deep. For each player under the Veil (`deep::under_veil`) while
//! fewer than `CAP` weavers are within `CAP_RADIUS` of it, one appears each call (once a second)
//! on a root (`FOOTING`, the gameplay's probe telling the roots) `RING` from the player
//! horizontally.
//!
//! A weaver takes where it was first seen as its home, and weaves a web by it: an orb hung upright,
//! across x or z, between the blocks around (`plan`). Its hub is in the air near the home, and
//! `SPOKES` strands leave it at even angles, each held by the first block it meets within `SPAN`
//! (`Spot::Anchor`); the web is kept only when at least `MIN_SPOKES` are held, no two held ones are
//! more than `MAX_GAP` spokes apart (it spans between its anchors), and it has `MIN_CELLS` at
//! least. Rings at the radii of `RINGS` join each two held spokes next to each other, where both
//! reach past them. Of the hubs tried around the home, in the planes of `PLANES` (a plane a turn),
//! the one whose web has the most cells hung free (air on both sides, not laid on a wall) is kept,
//! and remembered. Once in `WEAVE_TICKS` the weaver lays the next cell of its web (`weave`), in the
//! order of `Web::cells`: the strand that rises the most first, from its anchor in, then the hub,
//! the other strands from the hub out, and the rings from the inside out. A cell is laid only
//! beside one of the web already there (or, for the first, beside its anchor): the web is always of
//! a piece and held, and a broken cell is mended. The weaver rests at its web: farther than `LEASH`
//! from its home it walks back; there it rests, or wanders a little, in turns of `REST_TICKS`.
//!
//! The gameplay keeps in mind the webs planned (`weave`'s `webs`, saved): a weaver with no web
//! adopts the one whose hub is within `ADOPT` of its home, while a cell of it is still there
//! (one asleep and forgotten takes its own web back), and a weaver that is to appear within
//! `WEB_NEAR` of a web appears on a root by it instead (`spawns`), and adopts it: webs never pile
//! up.
//!
//! It never attacks unless angered: a player who breaks a web within `ANGER_NEAR` of its home
//! (`web_broken`), or the nearest prey within `HURT_NEAR` when its health went down, angers it
//! for `ANGER_TICKS`; it attacks that player meanwhile, while the player is a prey within
//! `CHASE` of it.
//!
//! A weaver remembers its home, its web's plane and hub, its health when last seen, and whom it
//! is angry at, by the gameplay's key of that player, until when.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use super::deep::{self, Footing, Probe};
use super::{distance, hash, nearest, remember, unit, Order, Seen, View, P3, THINK_TICKS};
use crate::Shape;

/// The weavers near a player, at most, and how near.
pub const CAP: u32 = 1;
pub const CAP_RADIUS: f32 = 80.0;
/// How far from the player, horizontally, a weaver appears.
pub const RING: (f32, f32) = (24.0, 56.0);
/// The root a weaver appears on, with 2 cells of air over it (its box is 1.4 wide, 1 tall).
pub const FOOTING: Footing = Footing { half: 0, height: 2 };
/// The ticks between two cells of web.
pub const WEAVE_TICKS: u64 = 20;
/// A web: its spokes, how many cells a spoke runs at most from the hub to its anchor, the radii
/// of its rings, and how many spokes must be held, at most how many spokes apart.
pub const SPOKES: usize = 8;
pub const SPAN: f32 = 11.0;
pub const RINGS: [f32; 3] = [3.0, 5.5, 8.5];
pub const MIN_SPOKES: usize = 3;
pub const MAX_GAP: usize = 4;
/// The cells of the smallest web worth weaving: less is a strand or two in a nook.
pub const MIN_CELLS: usize = 24;
/// How far from the home, in a plane, the hubs are tried, by steps of `HUB_STEP`; and every
/// how many turns of `WEAVE_TICKS` a weaver with no web starts a search for one again.
const HUB_REACH: i32 = 8;
const HUB_STEP: usize = 2;
const REPLAN_TURNS: u64 = 30;
/// How near the weaver, and a player, no web is laid: none in their way.
const CLEAR_SELF: f32 = 1.5;
const CLEAR: f32 = 2.0;
/// How far from its home a weaver walks back, the ticks of a turn of resting or wandering, and
/// the share of turns it rests.
pub const LEASH: f32 = 6.0;
pub const REST_TICKS: u64 = 300;
pub const RESTING: f32 = 0.7;
/// How far from its home a weaver takes where it is as its home: it fell.
pub const LOST: f32 = 32.0;
/// Anger: how near its home a web broken angers a weaver, how near it a prey is blamed for its
/// wounds, how long it lasts, and how far from the weaver it chases.
pub const ANGER_NEAR: f32 = 16.0;
pub const HURT_NEAR: f32 = 16.0;
pub const ANGER_TICKS: u64 = 600;
pub const CHASE: f32 = 32.0;
/// Webs: how near a web a weaver to appear appears by it instead (an orphaned web is the home
/// of the next weaver, never a second web beside it), how near its home a weaver with no web
/// adopts one, how far from the web's hub the root it appears on is looked for, and how many
/// webs are kept in mind, at most.
pub const WEB_NEAR: f32 = 48.0;
pub const ADOPT: f32 = 12.0;
pub const BY_WEB: (f32, f32) = (3.0, 10.0);
pub const WEBS: usize = 256;
/// The columns tried for a player in a call.
const ATTEMPTS: u64 = 8;
const SPAWN_SALT: u64 = 41;
const TURN_SALT: u64 = 42;
const WEAVE_SALT: u64 = 43;

/// What a weaver remembers: its home (the centre of its body when first seen), its web once
/// planned or the search for it, its health when last seen, and the player it is angry at, by the gameplay's key,
/// with the tick its anger ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weaver {
    pub home: P3,
    pub web: Option<Web>,
    pub search: Option<Search>,
    pub health: u32,
    pub anger: Option<(u64, u64)>,
}

/// What a weaver sees of a cell: air, web, a block a strand holds to, or anything else (water,
/// a plant, an egg), which a strand neither goes through nor holds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Air,
    Web,
    Anchor,
    Other,
}

/// A web: upright in the plane of the cells whose coordinate `flat` (0 for x, 2 for z) is the
/// hub's, around its hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Web {
    pub flat: usize,
    pub hub: [i32; 3],
}

/// The spokes in the order the first strand is chosen: the one that rises the most first.
const RISING: [usize; SPOKES] = [2, 1, 3, 0, 4, 7, 5, 6];

impl Web {
    /// The cell `(u, v)` cells from the hub in its plane: `u` along its horizontal (z for a web
    /// across x, x for one across z), `v` up.
    fn at(self, (u, v): (i32, i32)) -> [i32; 3] {
        let mut cell = self.hub;
        cell[2 - self.flat] += u;
        cell[1] += v;
        cell
    }

    /// The cells of the strand of spoke `k` from the hub out, to its anchor and the cell past
    /// it, by `look`, while it is held: `None` when it meets something else, or nothing within
    /// `SPAN`.
    fn spoke(self, k: usize, look: &impl Fn([i32; 3]) -> Spot) -> Option<Vec<(i32, i32)>> {
        let angle = k as f32 * TAU / SPOKES as f32;
        let mut cells: Vec<(i32, i32)> = Vec::new();
        // by half cells, so that the strand is a line of cells touching by a face or an edge
        for step in 1..=(2.0 * (SPAN + 1.5)) as i32 {
            let t = step as f32 * 0.5;
            let at = (
                (t * angle.cos()).round() as i32,
                (t * angle.sin()).round() as i32,
            );
            if at == (0, 0) || cells.last() == Some(&at) {
                continue;
            }
            match look(self.at(at)) {
                Spot::Anchor => return Some(cells),
                Spot::Air | Spot::Web if t <= SPAN => cells.push(at),
                _ => return None,
            }
        }
        None
    }

    /// The cells of the web, by `look`, in the order they are laid, with what each is now:
    /// `None` when its hub is not free, when its held spokes are too few or too far apart, or
    /// when it has fewer than `MIN_CELLS`. The first cell is beside the first strand's anchor.
    pub fn cells(self, look: &impl Fn([i32; 3]) -> Spot) -> Option<Vec<([i32; 3], Spot)>> {
        let hub = look(self.hub);
        if !matches!(hub, Spot::Air | Spot::Web) {
            return None;
        }
        let spokes: Vec<Option<Vec<(i32, i32)>>> =
            (0..SPOKES).map(|k| self.spoke(k, look)).collect();
        let held: Vec<usize> = (0..SPOKES).filter(|&k| spokes[k].is_some()).collect();
        let gap = |i: usize| (held[(i + 1) % held.len()] + SPOKES - held[i] - 1) % SPOKES + 1;
        if held.len() < MIN_SPOKES || (0..held.len()).any(|i| gap(i) > MAX_GAP) {
            return None;
        }
        let reach = |k: usize| {
            spokes[k]
                .as_ref()
                .and_then(|cells| cells.last())
                .map_or(0.0, |&(u, v)| (u as f32).hypot(v as f32))
        };
        let mut order: Vec<(i32, i32)> = Vec::new();
        let first = RISING.into_iter().find(|&k| spokes[k].is_some())?;
        order.extend(spokes[first].iter().flatten().rev());
        order.push((0, 0));
        for &k in &held {
            if k != first {
                order.extend(spokes[k].iter().flatten());
            }
        }
        for r in RINGS {
            for i in 0..held.len() {
                let (k, span) = (held[i], gap(i));
                let next = held[(i + 1) % held.len()];
                if span > 2 || reach(k) < r + 0.5 || reach(next) < r + 0.5 {
                    continue;
                }
                // along the arc by a third of a cell
                let from = k as f32 * TAU / SPOKES as f32;
                let arc = span as f32 * TAU / SPOKES as f32;
                let steps = (arc * r * 3.0).ceil() as i32;
                for s in 0..=steps {
                    let angle = from + arc * s as f32 / steps as f32;
                    order.push((
                        (r * angle.cos()).round() as i32,
                        (r * angle.sin()).round() as i32,
                    ));
                }
            }
        }
        let mut seen = HashSet::new();
        let cells: Vec<([i32; 3], Spot)> = order
            .into_iter()
            .filter(|at| seen.insert(*at))
            .map(|at| self.at(at))
            .map(|cell| (cell, look(cell)))
            .filter(|(_, spot)| matches!(spot, Spot::Air | Spot::Web))
            .collect();
        (cells.len() >= MIN_CELLS).then_some(cells)
    }

    /// The centre of the hub's cell.
    pub fn centre(self) -> P3 {
        self.hub.map(|v| v as f32 + 0.5)
    }

    /// The eight cells around `cell` in the web's plane.
    fn around(self, cell: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
        let web = Web { hub: cell, ..self };
        (-1..=1)
            .flat_map(|u| (-1..=1).map(move |v| (u, v)))
            .filter(|&at| at != (0, 0))
            .map(move |at| web.at(at))
    }
}

/// The planes a weaver tries for its web, one a turn: across x or z (`Web::flat`), through its
/// home or 3 cells to either side of it (a home by a wall has a web off it).
pub const PLANES: [(usize, i32); 6] = [(0, 0), (2, 0), (0, -3), (0, 3), (2, -3), (2, 3)];

/// A web being planned: the next of `PLANES` to try, and the best web found so far with its
/// cells hung free.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    pub plane: usize,
    pub best: Option<(usize, Web)>,
}

/// The best web of a weaver whose home is `home` in the plane `(flat, shift)` of `PLANES`, by
/// `look`, with its cells hung free (two cells of air on both sides of its plane): of the hubs
/// in the air up to `HUB_REACH` from the home in the plane, the one whose web has the most of
/// them, the nearest the home of those; `None` when none holds.
pub fn best_in(
    home: P3,
    (flat, shift): (usize, i32),
    look: impl Fn([i32; 3]) -> Spot,
) -> Option<(usize, Web)> {
    // the hubs' webs cross the same cells: each is looked at once
    let seen = RefCell::new(HashMap::new());
    let look = |cell: [i32; 3]| *seen.borrow_mut().entry(cell).or_insert_with(|| look(cell));
    let mut home = cell(home);
    home[flat] += shift;
    let offsets = (-HUB_REACH..=HUB_REACH).step_by(HUB_STEP);
    let mut best: Option<(usize, i32, Web)> = None;
    for u in offsets.clone() {
        for v in offsets.clone() {
            let hub = Web { flat, hub: home }.at((u, v));
            let web = Web { flat, hub };
            let Some(cells) = web.cells(&look) else {
                continue;
            };
            let near = u * u + v * v;
            let beaten =
                |size: usize| best.is_some_and(|(s, n, _)| size < s || (size == s && near >= n));
            if beaten(cells.len()) {
                continue;
            }
            // a web is seen across, not on a wall
            let free = |&&(cell, _): &&([i32; 3], Spot)| {
                [-2, -1, 1, 2].iter().all(|side| {
                    let mut across = cell;
                    across[flat] += side;
                    look(across) == Spot::Air
                })
            };
            let size = cells.iter().filter(free).count();
            if !beaten(size) {
                best = Some((size, near, web));
            }
        }
    }
    best.map(|(size, _, web)| (size, web))
}

/// Of two webs and their cells hung free, the one with more of them, the first when even.
fn better(a: Option<(usize, Web)>, b: Option<(usize, Web)>) -> Option<(usize, Web)> {
    match (a, b) {
        (Some(a), Some(b)) if b.0 > a.0 => Some(b),
        (a, b) => a.or(b),
    }
}

/// The web a weaver whose home is `home` weaves, by `look`: the best of `best_in` in all of
/// `PLANES` (a weaver tries them one a turn, `weave`).
pub fn plan(home: P3, look: impl Fn([i32; 3]) -> Spot) -> Option<Web> {
    PLANES
        .iter()
        .fold(None, |best, &plane| {
            better(best, best_in(home, plane, &look))
        })
        .map(|(_, web)| web)
}

/// The cell of a point.
fn cell(at: P3) -> [i32; 3] {
    at.map(|v| v.floor() as i32)
}

/// What each of `views`, the weavers awake, is to do at `now`, with what `weavers` remember of
/// them, where `players` are and their keys, `keys`, in the same order; the weavers no longer
/// among the views are forgotten.
pub fn think(
    now: u64,
    weavers: &mut Vec<(u128, Weaver)>,
    views: &[View],
    players: &[Seen],
    keys: &[u64],
) -> Vec<(u128, Order)> {
    let sound = |w: &Weaver| w.home.iter().all(|v| v.is_finite());
    let new = |view: &View| Weaver {
        home: view.at,
        web: None,
        search: None,
        health: view.health,
        anger: None,
    };
    let slots = remember(weavers, views, sound, new);
    views
        .iter()
        .zip(slots)
        .map(|(view, slot)| {
            let w = &mut weavers[slot].1;
            if distance(w.home, view.at) > LOST {
                (w.home, w.web, w.search) = (view.at, None, None);
            }
            // wounded: the nearest prey did it
            if view.health < w.health {
                let near = |p: &Seen| distance(p.at, view.at) <= HURT_NEAR;
                if let Some(key) =
                    nearest(players, view.at, near).and_then(|i| keys.get(i as usize))
                {
                    w.anger = Some((*key, now + ANGER_TICKS));
                }
            }
            w.health = view.health;
            (view.id, decide(w, view, now, players, keys))
        })
        .collect()
}

/// The order of the weaver `w`, seen as `view`, at `now`: at whom it is angry, while that one
/// is a prey within `CHASE`; else back home, resting or wandering a little.
fn decide(w: &mut Weaver, view: &View, now: u64, players: &[Seen], keys: &[u64]) -> Order {
    if let Some((key, until)) = w.anger {
        let target = keys.iter().position(|k| *k == key).filter(|&i| {
            players
                .get(i)
                .is_some_and(|p| p.prey && distance(p.at, view.at) <= CHASE)
        });
        match target {
            Some(i) if now < until => return Order::Attack(i as u32),
            _ => w.anger = None,
        }
    }
    if distance(w.home, view.at) > LEASH {
        return Order::WalkTo(w.home);
    }
    let offset = hash(view.id, TURN_SALT, u64::MAX) % REST_TICKS;
    let turn = now.wrapping_add(offset) / REST_TICKS;
    if unit(hash(view.id, TURN_SALT, turn)) < RESTING {
        Order::Stand
    } else {
        Order::Wander
    }
}

/// A web broken at `at` by the player of key `key`, at `now`: every weaver whose home is within
/// `ANGER_NEAR` of it is angry at that player.
pub fn web_broken(weavers: &mut [(u128, Weaver)], at: [i32; 3], key: u64, now: u64) {
    let at = at.map(|v| v as f32 + 0.5);
    for (_, w) in weavers.iter_mut() {
        if distance(w.home, at) <= ANGER_NEAR {
            w.anger = Some((key, now + ANGER_TICKS));
        }
    }
}

/// The cells of web the weavers of `views` lay at `now`, by what `weavers` remember of them and
/// what `look` sees of the world: each calm one at its turn, once in `WEAVE_TICKS`, the first
/// cell of its web (`Web::cells`) that is air, out of `CLEAR` of `players` and of its own body,
/// and beside a cell of its web in the web's plane (by a face or an edge), or the web's first
/// cell. A weaver with no web adopts the one of `webs` within `ADOPT` of its home that has a
/// cell of web left (`webs` forgets one with none), else plans one every `REPLAN_TURNS` turns, a
/// plane of `PLANES` a turn (`best_in`), which `webs` keeps in mind; one whose web no longer
/// holds forgets it, and so does `webs`.
pub fn weave(
    now: u64,
    weavers: &mut [(u128, Weaver)],
    views: &[View],
    players: &[Seen],
    webs: &mut Vec<Web>,
    look: impl Fn([i32; 3]) -> Spot,
) -> Vec<[i32; 3]> {
    let mut laid = Vec::new();
    for view in views {
        let Some((_, w)) = weavers.iter_mut().find(|(id, _)| *id == view.id) else {
            continue;
        };
        let offset = hash(view.id, WEAVE_SALT, u64::MAX) % WEAVE_TICKS;
        let turn = now.wrapping_add(offset);
        if w.anger.is_some() || turn % WEAVE_TICKS >= THINK_TICKS {
            continue;
        }
        let Some(web) = w.web else {
            // a web of a weaver gone, or its own, forgotten while it slept
            if w.search.is_none() {
                let home = w.home;
                let near = webs
                    .iter()
                    .position(|web| distance(web.centre(), home) <= ADOPT);
                if let Some(at) = near {
                    let web = webs[at];
                    let woven = web
                        .cells(&look)
                        .is_some_and(|cells| cells.iter().any(|(_, spot)| *spot == Spot::Web));
                    if woven {
                        w.web = Some(web);
                    } else {
                        webs.remove(at);
                    }
                    continue;
                }
            }
            // a plane a turn, from every `REPLAN_TURNS`th
            let search = match w.search {
                Some(search) => search,
                None if (turn / WEAVE_TICKS).is_multiple_of(REPLAN_TURNS) => Search {
                    plane: 0,
                    best: None,
                },
                None => continue,
            };
            let best = better(search.best, best_in(w.home, PLANES[search.plane], &look));
            if search.plane + 1 < PLANES.len() {
                w.search = Some(Search {
                    plane: search.plane + 1,
                    best,
                });
            } else {
                (w.web, w.search) = (best.map(|(_, web)| web), None);
                if let Some(web) = w.web.filter(|web| !webs.contains(web)) {
                    webs.push(web);
                    if webs.len() > WEBS {
                        webs.remove(0);
                    }
                }
            }
            continue;
        };
        let Some(cells) = web.cells(&look) else {
            w.web = None;
            webs.retain(|kept| *kept != web);
            continue;
        };
        let woven: HashSet<[i32; 3]> = cells
            .iter()
            .filter(|(_, spot)| *spot == Spot::Web)
            .map(|(cell, _)| *cell)
            .collect();
        let free = |at: [i32; 3]| {
            let centre = at.map(|v| v as f32 + 0.5);
            distance(centre, view.at) > CLEAR_SELF
                && players.iter().all(|p| distance(centre, p.at) > CLEAR)
                && !laid.contains(&at)
        };
        let next = cells.iter().enumerate().find(|&(i, &(at, spot))| {
            spot == Spot::Air && free(at) && (i == 0 || web.around(at).any(|n| woven.contains(&n)))
        });
        if let Some((_, (at, _))) = next {
            laid.push(*at);
        }
    }
    laid
}

/// Where weavers are to appear at `now`: a spot for each of `players` under the Veil around
/// which `count_near(point, radius)`, the weavers within `radius` of the point, counts fewer
/// than `CAP` within `CAP_RADIUS`; `probe` tells the roots and the air. A spot within
/// `WEB_NEAR` of one of `webs` gives way to a root `BY_WEB` from that web's hub, within `ADOPT`
/// of it, where the weaver adopts it; none when there is no such root.
pub fn spawns(
    shape: &Shape,
    now: u64,
    players: &[Seen],
    count_near: impl Fn(P3, f32) -> u32,
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
    webs: &[Web],
) -> Vec<P3> {
    players
        .iter()
        .enumerate()
        .filter(|(_, p)| deep::under_veil(shape, p.at) && count_near(p.at, CAP_RADIUS) < CAP)
        .filter_map(|(n, player)| {
            let at = deep::spot(
                shape,
                now,
                (n, player),
                RING,
                ATTEMPTS,
                SPAWN_SALT,
                FOOTING,
                deep::under_veil,
                probe,
            )?;
            let Some(web) = webs
                .iter()
                .find(|web| distance(web.centre(), at) <= WEB_NEAR)
            else {
                return Some(at);
            };
            let hub = web.centre();
            let by = |shape: &Shape, at: P3| {
                deep::under_veil(shape, at) && distance(at, hub) <= ADOPT - 1.0
            };
            let from = Seen {
                at: hub,
                prey: player.prey,
            };
            let (salt, footing) = (SPAWN_SALT, FOOTING);
            deep::spot(
                shape,
                now,
                (n, &from),
                BY_WEB,
                ATTEMPTS,
                salt,
                footing,
                by,
                probe,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashSet;

    use super::super::clock;
    use super::super::deep::tests::{air, grass, FLOOR};
    use super::*;
    use crate::*;

    const NOW: u64 = 9 * clock::DAY;
    const HOME: P3 = [20.5, -149.5, 30.5];

    fn view(at: P3, health: u32) -> View {
        View {
            id: 0x7EA7_E400_0000_0017,
            at,
            health,
        }
    }

    fn prey(at: P3) -> Seen {
        Seen { at, prey: true }
    }

    /// A root, a bar of blocks along x at y -151, z 30, under the weaver's home.
    fn root([x, y, z]: [i32; 3]) -> bool {
        y == -151 && z == 30 && (5..=35).contains(&x)
    }

    #[test]
    fn weavers_appear_on_roots_under_the_veil_within_their_cap() {
        let shape = tested();
        let probe = Probe { ground: grass, air };
        let player = prey([10.5, (FLOOR + 1) as f32, 10.5]);
        assert_eq!(
            spawns(shape, NOW + 20, &[player], |_, _| 0, &probe, &[]).len(),
            1
        );
        let counted = |at: P3, radius: f32| {
            assert_eq!((at, radius), (player.at, CAP_RADIUS));
            CAP
        };
        assert!(spawns(shape, NOW + 20, &[player], counted, &probe, &[]).is_empty());
        for at in [
            [10.5, 60.0, 10.5],
            [10.5, -60.0, 10.5],
            [600.5, -200.0, 10.5],
        ] {
            assert!(spawns(shape, NOW + 20, &[prey(at)], |_, _| 0, &probe, &[]).is_empty());
        }
        // on a root only, when the probe's ground is the roots
        let roots = Probe {
            ground: root,
            air: |c: [i32; 3]| !root(c),
        };
        let mut found = 0;
        for now in (NOW..NOW + 4000).step_by(20) {
            let near = prey([20.5, -150.0, 0.5]);
            for at in spawns(shape, now, &[near], |_, _| 0, &roots, &[]) {
                found += 1;
                assert!(
                    root([at[0] as i32, at[1] as i32 - 1, at[2] as i32]),
                    "{at:?}"
                );
            }
        }
        assert!(found > 0);
    }

    /// A frame of roots upright across z 30 round the weaver's home: a bar along x at y -151
    /// under it, posts at x 12 and 28, a bar at y -137 over them.
    fn frame([x, y, z]: [i32; 3]) -> bool {
        z == 30
            && (12..=28).contains(&x)
            && (-151..=-137).contains(&y)
            && (y == -151 || y == -137 || x == 12 || x == 28)
    }

    /// The world of `frame`, with the webs of `webs`.
    fn framed(webs: &HashSet<[i32; 3]>, c: [i32; 3]) -> Spot {
        if frame(c) {
            Spot::Anchor
        } else if webs.contains(&c) {
            Spot::Web
        } else {
            Spot::Air
        }
    }

    /// Whether `webs` are of a piece in the plane z 30, by faces and edges, and held by the
    /// frame.
    fn of_a_piece(webs: &HashSet<[i32; 3]>) -> bool {
        let around = |[x, y, z]: [i32; 3]| {
            (-1..=1)
                .flat_map(move |dx| (-1..=1).map(move |dy| [x + dx, y + dy, z]))
                .filter(move |&n| n != [x, y, z])
        };
        let Some(&start) = webs.iter().next() else {
            return true;
        };
        let mut reached = vec![start];
        let mut k = 0;
        while k < reached.len() {
            for n in around(reached[k]) {
                if webs.contains(&n) && !reached.contains(&n) {
                    reached.push(n);
                }
            }
            k += 1;
        }
        reached.len() == webs.len() && webs.iter().any(|&c| around(c).any(frame))
    }

    /// The web of `webs` drawn in the plane z 30, x from 10 to 30 and y from -136 down.
    fn drawn(webs: &HashSet<[i32; 3]>) -> String {
        (-152..=-136)
            .rev()
            .map(|y| {
                (10..=30)
                    .map(|x| match framed(webs, [x, y, 30]) {
                        Spot::Anchor => '#',
                        Spot::Web => '+',
                        _ => '.',
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_web_hangs_in_its_frame_and_grows_of_a_piece() {
        let webs = RefCell::new(HashSet::<[i32; 3]>::new());
        let look = |c: [i32; 3]| framed(&webs.borrow(), c);
        // the plane of the frame, the hub inside it
        let web = plan(HOME, look).expect("a web in the frame");
        assert_eq!((web.flat, web.hub[2]), (2, 30), "{web:?}");
        assert!((13..28).contains(&web.hub[0]) && (-150..-137).contains(&web.hub[1]));
        let mut weavers = Vec::new();
        let player = prey([20.5, -149.0, 26.5]);
        let me = view(HOME, 30);
        let mut turns = 0;
        for k in 0..3000 {
            let now = NOW + k * THINK_TICKS;
            think(now, &mut weavers, &[me], &[player], &[7]);
            let laid = weave(now, &mut weavers, &[me], &[player], &mut Vec::new(), look);
            assert!(laid.len() <= 1);
            for at in laid {
                turns += 1;
                assert_eq!(at[2], 30);
                let centre = at.map(|v| v as f32 + 0.5);
                assert!(distance(centre, me.at) > CLEAR_SELF);
                assert!(distance(centre, player.at) > CLEAR);
                assert!(webs.borrow_mut().insert(at));
                // never a cell on its own: the web is held, and of a piece, after each cell
                assert!(of_a_piece(&webs.borrow()), "{}", drawn(&webs.borrow()));
            }
        }
        assert_eq!(weavers[0].1.web, Some(web));
        // it is done: every cell of its plan is web but by the weaver, and it lays no more
        let cells = web.cells(&look).unwrap();
        let undone: Vec<_> = cells.iter().filter(|(_, s)| *s == Spot::Air).collect();
        assert!(
            undone
                .iter()
                .all(|(c, _)| distance(c.map(|v| v as f32 + 0.5), me.at) <= CLEAR_SELF),
            "{undone:?}"
        );
        let webs_now = webs.borrow().clone();
        println!("{}\n{} cells", drawn(&webs_now), webs_now.len());
        // a wide web, with its rings: more than the 8 spokes' cells
        assert!(webs_now.len() >= 80, "{}", webs_now.len());
        assert_eq!(turns, webs_now.len());
        // a cell broken is mended, from the web around it
        let broken = cells[cells.len() / 2].0;
        webs.borrow_mut().remove(&broken);
        let mended = (0..2 * WEAVE_TICKS / THINK_TICKS).any(|k| {
            let now = NOW + 4000 + k * THINK_TICKS;
            weave(now, &mut weavers, &[me], &[], &mut Vec::new(), look).contains(&broken)
        });
        assert!(mended);
        // one cell a turn of `WEAVE_TICKS`
        let one_turn = (0..WEAVE_TICKS / THINK_TICKS)
            .map(|k| {
                let now = NOW + 8000 + k * THINK_TICKS;
                let laid = weave(now, &mut weavers, &[me], &[], &mut Vec::new(), |c| {
                    if frame(c) {
                        Spot::Anchor
                    } else {
                        Spot::Air
                    }
                });
                laid.len()
            })
            .sum::<usize>();
        assert_eq!(one_turn, 1);
    }

    #[test]
    fn no_web_where_nothing_spans() {
        // a lone root under it: a strand or two hold, on one side only
        let lone = |c: [i32; 3]| if root(c) { Spot::Anchor } else { Spot::Air };
        assert_eq!(plan(HOME, lone), None);
        // water over the frame's bottom row: no strand goes through it, and the one strand
        // along the row is too small a web
        let wet = |c: [i32; 3]| match c {
            c if frame(c) => Spot::Anchor,
            [_, y, _] if y > -150 => Spot::Other,
            _ => Spot::Air,
        };
        assert_eq!(plan(HOME, wet), None);
        let mut weavers = Vec::new();
        let me = view(HOME, 30);
        for k in 0..3000 {
            let now = NOW + k * THINK_TICKS;
            think(now, &mut weavers, &[me], &[], &[]);
            assert!(weave(now, &mut weavers, &[me], &[], &mut Vec::new(), lone).is_empty());
        }
    }

    #[test]
    fn a_web_is_kept_in_mind_adopted_and_never_doubled() {
        let woven = RefCell::new(HashSet::<[i32; 3]>::new());
        let look = |c: [i32; 3]| framed(&woven.borrow(), c);
        // the first weaver plans its web: kept in mind once, whatever the turns after
        let mut webs = Vec::new();
        let mut weavers = Vec::new();
        let me = view(HOME, 30);
        let mut k = 0;
        while weavers
            .first()
            .is_none_or(|(_, w): &(u128, Weaver)| w.web.is_none())
        {
            let now = NOW + k * THINK_TICKS;
            think(now, &mut weavers, &[me], &[], &[]);
            for at in weave(now, &mut weavers, &[me], &[], &mut webs, look) {
                woven.borrow_mut().insert(at);
            }
            k += 1;
            assert!(k < 10_000);
        }
        let web = weavers[0].1.web.expect("planned");
        assert_eq!(webs, [web]);
        for j in k..k + 400 {
            let now = NOW + j * THINK_TICKS;
            for at in weave(now, &mut weavers, &[me], &[], &mut webs, look) {
                woven.borrow_mut().insert(at);
            }
        }
        assert_eq!(webs, [web]);
        assert!(!woven.borrow().is_empty());
        // the weaver gone, another appears by its web, not 48 from it elsewhere on the roots
        let shape = tested();
        let roots = Probe {
            ground: frame,
            air: |c: [i32; 3]| !frame(c),
        };
        let near = prey([20.5, -150.0, 0.5]);
        let mut found = 0;
        for now in (NOW..NOW + 4000).step_by(20) {
            let alone = spawns(shape, now, &[near], |_, _| 0, &roots, &[]);
            let by_web = spawns(shape, now, &[near], |_, _| 0, &roots, &webs);
            for at in by_web {
                found += 1;
                assert!(distance(at, web.centre()) <= ADOPT, "{at:?}");
            }
            // a web far away changes nothing
            let far = Web {
                hub: [web.hub[0] + 200, web.hub[1], web.hub[2]],
                ..web
            };
            assert_eq!(spawns(shape, now, &[near], |_, _| 0, &roots, &[far]), alone);
        }
        assert!(found > 0);
        // and adopts it at its first turn, with no plan of its own
        let next = View {
            id: 0x7EA7_E400_0000_0099,
            at: [web.centre()[0] + 4.0, -149.5, 30.5],
            health: 30,
        };
        let mut weavers = Vec::new();
        for j in 0..WEAVE_TICKS / THINK_TICKS {
            let now = NOW + j * THINK_TICKS;
            think(now, &mut weavers, &[next], &[], &[]);
            weave(now, &mut weavers, &[next], &[], &mut webs, look);
        }
        assert_eq!(weavers[0].1.web, Some(web));
        assert_eq!(webs, [web]);
        // a web all broken is forgotten, and the weaver by it plans one anew
        woven.borrow_mut().clear();
        let mut weavers = Vec::new();
        for j in 0..WEAVE_TICKS / THINK_TICKS {
            let now = NOW + j * THINK_TICKS;
            think(now, &mut weavers, &[next], &[], &[]);
            weave(now, &mut weavers, &[next], &[], &mut webs, look);
        }
        assert_eq!(weavers[0].1.web, None);
        assert!(webs.is_empty());
    }

    #[test]
    fn a_weaver_rests_at_its_web() {
        let mut weavers = Vec::new();
        let (mut rests, mut wanders) = (0, 0);
        for k in 0..30_000 {
            let now = NOW + k * THINK_TICKS;
            match think(now, &mut weavers, &[view(HOME, 30)], &[], &[])[0].1 {
                Order::Stand => rests += 1,
                Order::Wander => wanders += 1,
                other => panic!("{other:?}"),
            }
        }
        assert!(rests > 2 * wanders && wanders > 3000, "{rests} {wanders}");
        // away from its home, it walks back
        let away = [HOME[0] + 8.0, HOME[1], HOME[2]];
        let orders = think(NOW, &mut weavers, &[view(away, 30)], &[], &[]);
        assert_eq!(orders[0].1, Order::WalkTo(HOME));
        // fallen far, it takes a new home
        let fallen = [HOME[0], HOME[1] - 90.0, HOME[2]];
        think(NOW, &mut weavers, &[view(fallen, 30)], &[], &[]);
        assert_eq!(weavers[0].1.home, fallen);
    }

    #[test]
    fn a_weaver_attacks_only_whoever_breaks_its_web_or_hurts_it() {
        let near = prey([HOME[0] + 3.0, HOME[1], HOME[2]]);
        let other = prey([HOME[0] - 4.0, HOME[1], HOME[2]]);
        let (players, keys) = ([near, other], [7, 9]);
        let mut weavers = Vec::new();
        // never otherwise: a player beside it, all day long
        for k in 0..6000 {
            let now = NOW + k * THINK_TICKS;
            let order = think(now, &mut weavers, &[view(HOME, 30)], &players, &keys)[0].1;
            assert!(!matches!(order, Order::Attack(_)), "{now}: {order:?}");
        }
        // a web broken too far from its home: nothing
        let far = [HOME[0] as i32 + 20, HOME[1] as i32, HOME[2] as i32];
        web_broken(&mut weavers, far, 9, NOW);
        assert_eq!(weavers[0].1.anger, None);
        // a web broken near: it attacks the breaker, the other player, for `ANGER_TICKS`
        let web = cell(HOME).map(|v| v + 3);
        web_broken(&mut weavers, web, 9, NOW);
        for k in 0..ANGER_TICKS / THINK_TICKS {
            let now = NOW + k * THINK_TICKS;
            let order = think(now, &mut weavers, &[view(HOME, 30)], &players, &keys)[0].1;
            assert_eq!(order, Order::Attack(1));
        }
        // then calm again, and no web laid while angry
        let order = think(
            NOW + ANGER_TICKS,
            &mut weavers,
            &[view(HOME, 30)],
            &players,
            &keys,
        )[0]
        .1;
        assert!(!matches!(order, Order::Attack(_)));
        web_broken(&mut weavers, web, 9, NOW);
        let frame = |c: [i32; 3]| framed(&HashSet::new(), c);
        weavers[0].1.web = plan(HOME, frame);
        assert!(weavers[0].1.web.is_some());
        assert!((0..WEAVE_TICKS / THINK_TICKS).all(|k| {
            let now = NOW + k * THINK_TICKS;
            weave(
                now,
                &mut weavers,
                &[view(HOME, 30)],
                &[],
                &mut Vec::new(),
                frame,
            )
            .is_empty()
        }));
        // the breaker gone, out of reach or no prey (creative): calm at once
        for (players, keys) in [
            (vec![near], vec![7]),
            (
                vec![near, prey([HOME[0] + 60.0, HOME[1], HOME[2]])],
                vec![7, 9],
            ),
            (
                vec![
                    near,
                    Seen {
                        prey: false,
                        ..other
                    },
                ],
                vec![7, 9],
            ),
        ] {
            web_broken(&mut weavers, web, 9, NOW);
            let order = think(NOW, &mut weavers, &[view(HOME, 30)], &players, &keys)[0].1;
            assert!(!matches!(order, Order::Attack(_)), "{order:?}");
            assert_eq!(weavers[0].1.anger, None);
        }
        // hurt: it attacks the nearest prey, whoever it is
        let order = think(NOW, &mut weavers, &[view(HOME, 26)], &players, &keys)[0].1;
        assert_eq!(order, Order::Attack(0));
        let order = think(NOW + 40, &mut weavers, &[view(HOME, 26)], &players, &keys)[0].1;
        assert_eq!(order, Order::Attack(0));
        // hurt with no prey near (a fall, a creative player): nothing
        let mut weavers = Vec::new();
        think(NOW, &mut weavers, &[view(HOME, 30)], &[], &[]);
        let watching = [Seen {
            prey: false,
            ..near
        }];
        let order = think(NOW + 4, &mut weavers, &[view(HOME, 25)], &watching, &[7])[0].1;
        assert!(!matches!(order, Order::Attack(_)));
    }
}
