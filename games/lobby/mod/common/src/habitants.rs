//! The habitants of Le Brasier (`docs/reference/architecture/habitants.md`): what one does in the
//! lobby, as a plan of steps over the map (`plan`), chosen from its persona, its habits and its
//! mood (`choose`); and which of them answers a line of the chat (`answer`). Pure: the lobby's
//! gameplay carries the plans out with the bots of the server and sends the lines; the tests check
//! every way a plan takes against the map.

use rustcraft_habitants::rng::Rng;
use rustcraft_habitants::{classify, should_speak, Archetype, Mood, Persona, Trigger};
use serde::{Deserialize, Serialize};

use crate::{
    heart_edge, in_ecole, maze_steps, pad_at, pads, portal, portal_at, standable, voie, Isle,
    Ledge, FALL_Y, HALL, HEART, ISLET, ISLETS, SIG, SURFACE_Y,
};

/// The most habitants the lobby holds at once: the server's bots share 1600 nodes of path search
/// a tick (400 at most each), and each keeps chunks loaded round it.
pub const MAX_HABITANTS: usize = 8;
/// The ticks of a second.
pub const SECOND: u32 = 20;
/// How far a person may be from a habitant, on its island, for it to follow them or crouch in
/// front of them.
pub const NEAR: f32 = 16.0;
/// The ticks within which a second "are you a bot?" to the same habitant is an insistence (5
/// minutes).
pub const INSIST_TICKS: u64 = 5 * 60 * SECOND as u64;
/// The point of the Heartcrystal a habitant who admires it looks at.
pub const CRYSTAL_EYE: [f32; 3] = [0.5, (SURFACE_Y + 5) as f32, 0.5];

/// How many habitants the lobby wants with `humans` people in it, as the hub's policy says
/// (`network::habitants_policy`): none while the admins turned them off, else the population's
/// target (`population_target`) times the policy's factor (0 to 3), at most `MAX_HABITANTS`.
pub fn wanted(humans: usize, enabled: bool, factor: f32) -> usize {
    if !enabled || !factor.is_finite() {
        return 0;
    }
    let target = rustcraft_habitants::population_target(humans) as f32 * factor.clamp(0.0, 3.0);
    (target.round() as usize).min(MAX_HABITANTS)
}

/// The ticks after which the habitant of rank `rank` leaves, of those sent away at once (the
/// admins turned them off, or the hub gave their persona to another server): one by one, 1 to 4
/// seconds apart, as people who log off, never on the same tick.
pub fn departure(rank: usize, seed: u64) -> u64 {
    let mut rng = Rng::new(seed);
    let mut at = u64::from(rng.range_u32(SECOND / 2, 2 * SECOND));
    for _ in 0..rank {
        at += u64::from(rng.range_u32(SECOND, 4 * SECOND));
    }
    at
}

/// What a habitant does in the lobby, for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Activity {
    /// Walks to a spot of its island, stops, looks around; a few times.
    Stroll,
    /// Stands where it is, looking around, fidgeting.
    Idle,
    /// Stands still, away from its keyboard, a few minutes.
    Afk,
    /// Takes a jump pad to another island, and strolls there.
    Pads,
    /// Tries the parkour of The Maze's islet, jump after jump; may fall.
    Maze,
    /// Runs La Voie du Vertige after the embers; may fall.
    Embers,
    /// Looks at the Heartcrystal from its plaza.
    Crystal,
    /// Looks at the statues of the Hall of Records.
    Hall,
    /// Follows a person around for a while.
    Follow,
    /// Crouches again and again in front of a person.
    Crouch,
    /// Jumps off the edge of the Heart, for a laugh.
    Void,
    /// Walks into the portal of a game, and goes (`Step::Enter`).
    Portal,
}

impl Activity {
    pub const ALL: [Activity; 12] = [
        Activity::Stroll,
        Activity::Idle,
        Activity::Afk,
        Activity::Pads,
        Activity::Maze,
        Activity::Embers,
        Activity::Crystal,
        Activity::Hall,
        Activity::Follow,
        Activity::Crouch,
        Activity::Void,
        Activity::Portal,
    ];
}

/// Where a habitant stands when it chooses what to do next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Situation {
    /// The island it stands on.
    pub isle: Option<Isle>,
    /// The people in the lobby.
    pub humans: usize,
    /// Whether a person stands within `NEAR` of it, on its island.
    pub human_near: bool,
    /// Whether it ran La Voie du Vertige already in this session.
    pub embers_done: bool,
}

/// The weight of each activity for `persona` in `mood` at `at`, in hundredths: its habits and
/// traits (an explorer after the embers, a joker crouching, a tryhard on the parkour), its
/// boredom (pads, a game) and its tiredness (standing). With nobody in the lobby, it only stands:
/// no path is searched for no one.
pub fn weights(persona: &Persona, mood: &Mood, at: &Situation) -> Vec<(Activity, u32)> {
    let habits = persona.habits();
    let traits = persona.traits;
    let w = |x: f32| (x.max(0.0) * 100.0) as u32;
    let mut weights = vec![
        (
            Activity::Idle,
            w(0.8 + (1.0 - traits.curiosity) * 0.8 + mood.fatigue * 1.5),
        ),
        (Activity::Afk, w(habits.afk_chance * 1.5)),
    ];
    if at.humans == 0 || at.isle.is_none() {
        return weights;
    }
    let keen = matches!(
        persona.archetype,
        Archetype::Tryhard | Archetype::Competitor
    );
    let on_islet = matches!(at.isle, Some(Isle::Islet(_)));
    let near = |x: f32| if at.human_near { w(x) } else { 0 };
    weights.extend([
        (Activity::Stroll, w(2.5 + habits.stays_in_place * 2.0)),
        (
            Activity::Pads,
            w(0.8 + traits.curiosity * 1.5 + mood.boredom + if on_islet { 1.0 } else { 0.0 }),
        ),
        (
            Activity::Maze,
            w(0.2 + traits.skill + if keen { 0.8 } else { 0.0 }),
        ),
        (
            Activity::Embers,
            if at.embers_done {
                0
            } else {
                w(habits.seeks_embers * 4.0)
            },
        ),
        (Activity::Crystal, w(0.5 + traits.curiosity * 0.5)),
        (Activity::Hall, w(0.3 + if keen { 0.7 } else { 0.0 })),
        (Activity::Follow, near(habits.follows_players * 4.0)),
        (Activity::Crouch, near(habits.crouch_spam * 3.0)),
        (Activity::Void, w(habits.jumps_into_void * 2.0)),
        (Activity::Portal, w(0.4 + mood.boredom * 1.5)),
    ]);
    weights
}

/// What `persona` does next, drawn from `weights` with `seed`.
pub fn choose(persona: &Persona, mood: &Mood, at: &Situation, seed: u64) -> Activity {
    Rng::new(seed)
        .weighted(&weights(persona, mood, at))
        .copied()
        .unwrap_or(Activity::Idle)
}

/// Where a habitant looks while it stands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Look {
    /// Ahead, as it stands: the idle gestures of its hand turn it now and then.
    Ahead,
    /// About it: the lobby turns it to a new side every few seconds.
    Around,
    /// At a point.
    At([f32; 3]),
}

/// A step of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    /// Walk to feet at `to` along a way the server finds.
    Walk { to: [f32; 3], sprint: bool },
    /// Go straight at feet `to`, jumping over the gap: a jump of a parkour, or off an edge.
    Hop { to: [f32; 3], sprint: bool },
    /// Stand `ticks`.
    Stand { ticks: u32, look: Look },
    /// Stand still `ticks`, away from the keyboard: no gesture.
    Afk { ticks: u32 },
    /// Walk onto the pad `pad` (an index of `pads()`) and fly to its landing.
    Pad { pad: usize },
    /// Stand in the portal of the islet of slot `slot` until it is taken to its game.
    Enter { slot: usize },
    /// Follow a person `ticks`.
    Follow { ticks: u32 },
    /// Crouch again and again in front of a person, `ticks`.
    Crouch { ticks: u32 },
}

/// The island feet at `feet` stand on or over, if any.
pub fn isle_of(feet: [f32; 3]) -> Option<Isle> {
    if feet[1] < FALL_Y {
        return None;
    }
    let (x, z) = (feet[0], feet[2]);
    if x * x + z * z < (HEART + 6.0).powi(2) {
        return Some(Isle::Heart);
    }
    ISLETS
        .iter()
        .position(|islet| {
            let (cx, cz) = islet.centre();
            let (dx, dz) = (x - cx as f32 - 0.5, z - cz as f32 - 0.5);
            dx * dx + dz * dz < (ISLET + 5.0).powi(2)
        })
        .map(Isle::Islet)
}

/// Feet at the centre of the cell `(x, y, z)`.
fn feet_at(x: i32, y: i32, z: i32) -> [f32; 3] {
    [x as f32 + 0.5, y as f32, z as f32 + 0.5]
}

/// The feet of a player standing in the column `(x, z)` near the height `y`, if one may.
fn ground(x: i32, z: i32, y: i32) -> Option<[f32; 3]> {
    [y, y + 1, y - 1]
        .into_iter()
        .find(|&y| standable(x, y, z))
        .map(|y| feet_at(x, y, z))
}

/// The height of the feet of a player standing on the top of `isle`.
fn top_feet(isle: Isle) -> i32 {
    match isle {
        Isle::Heart => SURFACE_Y + 1,
        Isle::Islet(slot) => ISLETS[slot].top() + 1,
    }
}

/// Whether feet at `feet` are a good place to stop: clear of the pads, the portals, the École
/// and the crystal.
fn clear(feet: [f32; 3]) -> bool {
    let near_pad = pads().iter().any(|pad| {
        let [x, _, z] = pad.start_feet();
        (feet[0] - x).abs() < 3.0 && (feet[2] - z).abs() < 3.0
    });
    let near_portal = ISLETS.iter().any(|islet| {
        let [x, _, z] = islet.sill();
        (feet[0] - x as f32 - 0.5).abs() < 5.0 && (feet[2] - z as f32 - 0.5).abs() < 5.0
    });
    let r = (feet[0] * feet[0] + feet[2] * feet[2]).sqrt();
    !near_pad
        && !near_portal
        && pad_at(feet).is_none()
        && portal_at(feet).is_none()
        && !in_ecole(feet)
        && r > 8.0
}

/// A spot of `isle` to walk to: on its top, clear (`clear`), and reached from the spawn. On an
/// islet, on its side of the Heart, before its frame: behind it stands what tells its mode, which
/// is no ground to stroll on.
pub fn spot(isle: Isle, rng: &mut Rng) -> Option<[f32; 3]> {
    for _ in 0..24 {
        let (x, z) = match isle {
            Isle::Heart => {
                let angle = rng.range_f32(0.0, std::f32::consts::TAU);
                let r = rng.range_f32(9.0, 28.0);
                (
                    (0.5 + r * angle.cos()).floor() as i32,
                    (0.5 + r * angle.sin()).floor() as i32,
                )
            }
            Isle::Islet(slot) => {
                let along = rng.range_u32(4, 12) as i32;
                let across = rng.range_u32(0, 20) as i32 - 10;
                ISLETS[slot].world(-along, across)
            }
        };
        if let Some(feet) = ground(x, z, top_feet(isle)).filter(|&feet| clear(feet)) {
            return Some(feet);
        }
    }
    None
}

/// The pad of `on` to `to`, by its index in `pads()`.
fn pad_index(on: Isle, to: Isle) -> Option<usize> {
    pads().iter().position(|pad| pad.on == on && pad.to == to)
}

/// The steps from `from` to `to`, by the pads: by the fewest flights, the Heart's first.
fn travel(from: Isle, to: Isle, steps: &mut Vec<Step>, sprint: bool) {
    for pad in route(from, to) {
        to_pad(pad, steps, sprint);
    }
}

/// The pads, by their index in `pads()`, of the fewest flights from `from` to `to`: none when
/// they are the same island or no flights link them.
fn route(from: Isle, to: Isle) -> Vec<usize> {
    // the pad that first reached each island, from the Heart's out
    let mut reached_by: Vec<(Isle, Option<usize>)> = vec![(from, None)];
    let mut next = 0;
    while next < reached_by.len() && !reached_by.iter().any(|&(isle, _)| isle == to) {
        let (isle, _) = reached_by[next];
        next += 1;
        for (index, pad) in pads().iter().enumerate() {
            if pad.on == isle && reached_by.iter().all(|&(seen, _)| seen != pad.to) {
                reached_by.push((pad.to, Some(index)));
            }
        }
    }
    let mut route = Vec::new();
    let mut at = to;
    while let Some(&(_, Some(pad))) = reached_by.iter().find(|&&(isle, _)| isle == at) {
        route.push(pad);
        at = pads()[pad].on;
    }
    route.reverse();
    route
}

/// The steps onto the pad `pad` and through its flight: on the Heart, by its path, from the
/// plaza.
fn to_pad(pad: usize, steps: &mut Vec<Step>, sprint: bool) {
    let found = &pads()[pad];
    if found.on == Isle::Heart {
        let [x, _, z] = found.start_feet();
        let r = (x * x + z * z).sqrt();
        let (px, pz) = (x / r * 15.0, z / r * 15.0);
        if let Some(to) = ground(px.floor() as i32, pz.floor() as i32, SURFACE_Y + 1) {
            steps.push(Step::Walk { to, sprint });
        }
    }
    steps.push(Step::Pad { pad });
}

/// The seconds `low` to `high` as ticks.
fn secs(rng: &mut Rng, low: u32, high: u32) -> u32 {
    rng.range_u32(low * SECOND, high * SECOND)
}

/// The steps of a stroll of `legs` over `isle`.
fn stroll(isle: Isle, legs: u32, rng: &mut Rng, steps: &mut Vec<Step>, sprint: bool) {
    for _ in 0..legs {
        if let Some(to) = spot(isle, rng) {
            steps.push(Step::Walk { to, sprint });
        }
        steps.push(Step::Stand {
            ticks: secs(rng, 2, 10),
            look: Look::Around,
        });
    }
}

/// Feet `out` blocks further from `(cx, cz)` than `to`: a jump that misses.
fn missed(to: [f32; 3], (cx, cz): (f32, f32), out: f32) -> [f32; 3] {
    let (dx, dz) = (to[0] - cx, to[2] - cz);
    let r = (dx * dx + dz * dz).sqrt().max(0.1);
    [to[0] + dx / r * out, to[1], to[2] + dz / r * out]
}

/// The chance a jump of a parkour misses for a player of `skill`.
fn miss_chance(skill: f32) -> f32 {
    0.005 + 0.05 * (1.0 - skill).clamp(0.0, 1.0)
}

/// Where the feet stand on `ledge` of La Voie du Vertige: on its middle inner cell, by the
/// cliff; on a ledge with an ember, on the cell next to its lantern, close enough to take it.
fn ledge_feet(ledge: &Ledge) -> [f32; 3] {
    let (x, z) = match ledge.ember {
        Some((ex, ez)) => ledge
            .cells
            .iter()
            .copied()
            .filter(|&cell| cell != (ex, ez))
            .min_by_key(|&(x, z)| (x - ex).abs() + (z - ez).abs())
            .unwrap_or((ex, ez)),
        None => ledge.cells[(ledge.cells.len() / 4) * 2],
    };
    feet_at(x, ledge.y + 1, z)
}

/// A cell on the top of the Heart, `up` over `ledge`, within two cells of it: where La Voie du
/// Vertige is stepped onto or off.
fn by_ledge(ledge: &Ledge, up: i32) -> Option<[f32; 3]> {
    const AROUND: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (2, 0),
        (-2, 0),
        (0, 2),
        (0, -2),
    ];
    ledge.cells.iter().find_map(|&(x, z)| {
        AROUND.iter().find_map(|&(dx, dz)| {
            standable(x + dx, ledge.y + up, z + dz).then(|| feet_at(x + dx, ledge.y + up, z + dz))
        })
    })
}

/// The steps of a run of La Voie du Vertige, from the Heart's edge down its ledges and back up,
/// each jump missing as its `skill` says.
fn run_voie(rng: &mut Rng, skill: f32, steps: &mut Vec<Step>) {
    let ledges = voie();
    let (Some(first), Some(last)) = (ledges.first(), ledges.last()) else {
        return;
    };
    let (Some(start), Some(end)) = (by_ledge(first, 3), by_ledge(last, 2)) else {
        return;
    };
    steps.push(Step::Walk {
        to: start,
        sprint: false,
    });
    for ledge in ledges {
        let mut to = ledge_feet(ledge);
        if rng.chance(miss_chance(skill)) {
            to = missed(to, (0.5, 0.5), 1.6);
        }
        steps.push(Step::Hop { to, sprint: false });
    }
    steps.push(Step::Hop {
        to: end,
        sprint: false,
    });
}

/// The feet on the step `(a, c, h)` of the parkour of The Maze.
fn maze_feet((a, c, h): (i32, i32, i32)) -> Option<[f32; 3]> {
    let islet = portal("course")?;
    let (x, z) = islet.world(SIG + a, c);
    Some(feet_at(x, islet.top() + h + 1, z))
}

/// The steps of a try of the parkour of The Maze: from the ground by its first step, up as far
/// as it goes (all the way, likelier for a good player), each jump missing as its `skill` says;
/// then off, a jump down to the islet.
fn run_maze(rng: &mut Rng, skill: f32, steps: &mut Vec<Step>) {
    let Some(islet) = portal("course") else {
        return;
    };
    let parkour = maze_steps();
    let Some(first) = parkour.first().copied().and_then(maze_feet) else {
        return;
    };
    let (fx, fy, fz) = (
        first[0].floor() as i32,
        islet.top() + 1,
        first[2].floor() as i32,
    );
    let Some(start) = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .find(|&&(dx, dz)| standable(fx + dx, fy, fz + dz))
        .map(|&(dx, dz)| feet_at(fx + dx, fy, fz + dz))
    else {
        return;
    };
    steps.push(Step::Walk {
        to: start,
        sprint: false,
    });
    let count = if rng.chance(0.3 + skill * 0.5) {
        parkour.len()
    } else {
        rng.range_u32(5, parkour.len() as u32 - 1) as usize
    };
    let (cx, cz) = islet.world(SIG, 0);
    let column = (cx as f32 + 0.5, cz as f32 + 0.5);
    let mut last = start;
    for &step in &parkour[..count] {
        let Some(mut to) = maze_feet(step) else {
            return;
        };
        last = to;
        if rng.chance(miss_chance(skill)) {
            to = missed(to, column, 1.5);
        }
        steps.push(Step::Hop { to, sprint: false });
    }
    steps.push(Step::Stand {
        ticks: secs(rng, 2, 6),
        look: Look::Around,
    });
    // down off the outside of the step it stopped on, onto the islet; else down by a way
    let down = [3.0, 4.0, 5.0, 2.0].into_iter().find_map(|out| {
        let off = missed(last, column, out);
        let to = ground(
            off[0].floor() as i32,
            off[2].floor() as i32,
            islet.top() + 1,
        )?;
        clear(to).then_some(to)
    });
    match down {
        Some(to) => steps.push(Step::Hop { to, sprint: false }),
        None => {
            if let Some(to) = spot(Isle::Islet(islet.slot()), rng) {
                steps.push(Step::Walk { to, sprint: false });
            }
        }
    }
}

/// A spot of the plaza from which the crystal is looked at.
fn crystal_spot(rng: &mut Rng) -> Option<[f32; 3]> {
    (0..16).find_map(|_| {
        let angle = rng.range_f32(0.0, std::f32::consts::TAU);
        let r = rng.range_f32(8.0, 11.0);
        ground(
            (r * angle.cos()).floor() as i32,
            (r * angle.sin()).floor() as i32,
            SURFACE_Y + 1,
        )
    })
}

/// A spot of the aisle of the Hall of Records, and the statue it looks at.
fn hall_spot(rng: &mut Rng) -> Option<([f32; 3], [f32; 3])> {
    let plinths = crate::hall_plinths();
    let (statue, _, _) = rng.pick(&plinths).copied()?;
    let x = (statue[0].floor() as i32).clamp(HALL.0 - 5, HALL.0 + 5);
    let at = ground(x, HALL.1, SURFACE_Y + 1)?;
    Some((at, [statue[0], statue[1] + 1.6, statue[2]]))
}

/// The angles, in degrees, a habitant may jump off the Heart at: clear of La Voie du Vertige
/// under the west cliffs (99 to 262), of the Fisher's Pontoon (288) and of the streams (72,
/// 324).
fn void_angle(rng: &mut Rng) -> f32 {
    const RANGES: [(f32, f32); 3] = [(272.0, 280.0), (296.0, 316.0), (332.0, 412.0)];
    let (low, high) = *rng.pick(&RANGES).unwrap_or(&RANGES[0]);
    rng.range_f32(low, high).rem_euclid(360.0)
}

/// The steps to the edge of the Heart and off it, over the void.
fn jump_off(rng: &mut Rng, steps: &mut Vec<Step>) {
    for _ in 0..8 {
        let angle = void_angle(rng).to_radians();
        let edge = heart_edge(angle);
        let at = |r: f32| {
            (
                (r * angle.cos()).floor() as i32,
                (r * angle.sin()).floor() as i32,
            )
        };
        let (sx, sz) = at(edge - 2.5);
        let Some(start) = ground(sx, sz, SURFACE_Y + 1).filter(|&feet| clear(feet)) else {
            continue;
        };
        let (ox, oz) = at(edge + 5.0);
        if !over_void(ox, oz) {
            continue;
        }
        let out = [ox as f32 + 0.5, start[1], oz as f32 + 0.5];
        steps.push(Step::Walk {
            to: start,
            sprint: false,
        });
        steps.push(Step::Stand {
            ticks: secs(rng, 1, 3),
            look: Look::At([out[0], start[1] - 6.0, out[2]]),
        });
        steps.push(Step::Hop {
            to: out,
            sprint: true,
        });
        return;
    }
}

/// Whether nothing stands in the column `(x, z)` from the top of the Heart down to where a
/// player has fallen.
pub fn over_void(x: i32, z: i32) -> bool {
    (FALL_Y as i32..=SURFACE_Y + 3).all(|y| !standable(x, y, z))
}

/// The steps up to and into the portal of the islet of slot `slot`.
fn into_portal(slot: usize, steps: &mut Vec<Step>, sprint: bool) {
    let islet = &ISLETS[slot];
    steps.push(Step::Walk {
        to: islet.point(-4.0, 0.0, 0.0),
        sprint,
    });
    steps.push(Step::Walk {
        to: islet.point(0.0, 0.0, 0.0),
        sprint: false,
    });
    steps.push(Step::Enter { slot });
}

/// The plan of `persona` for `activity`, its feet at `feet`, drawn with `seed`: empty when it
/// stands nowhere a plan starts from.
pub fn plan(activity: Activity, persona: &Persona, feet: [f32; 3], seed: u64) -> Vec<Step> {
    let mut rng = Rng::new(seed);
    let Some(isle) = isle_of(feet) else {
        return Vec::new();
    };
    let habits = persona.habits();
    let skill = persona.traits.skill;
    let sprint = rng.chance(habits.sprint);
    let mut steps = Vec::new();
    match activity {
        Activity::Idle => steps.push(Step::Stand {
            ticks: secs(&mut rng, 8, 40),
            look: Look::Around,
        }),
        Activity::Afk => {
            let (low, high) = habits.afk_minutes;
            steps.push(Step::Afk {
                ticks: secs(&mut rng, 60 * low.clamp(1, 4), 60 * high.clamp(1, 5)),
            });
        }
        Activity::Stroll => {
            let legs = rng.range_u32(1, 3);
            stroll(isle, legs, &mut rng, &mut steps, sprint);
        }
        Activity::Pads => {
            let here: Vec<usize> = (0..pads().len())
                .filter(|&i| pads()[i].on == isle)
                .collect();
            // from an islet, home to the Heart half the time
            let home = pad_index(isle, Isle::Heart).filter(|_| rng.chance(0.5));
            if let Some(pad) = home.or_else(|| rng.pick(&here).copied()) {
                to_pad(pad, &mut steps, sprint);
                let legs = rng.range_u32(1, 2);
                stroll(pads()[pad].to, legs, &mut rng, &mut steps, sprint);
            }
        }
        Activity::Portal => {
            let slot = match isle {
                Isle::Islet(slot) if rng.chance(0.7) => slot,
                _ => rng.index(ISLETS.len()),
            };
            travel(isle, Isle::Islet(slot), &mut steps, sprint);
            into_portal(slot, &mut steps, sprint);
        }
        Activity::Maze => {
            if let Some(course) = portal("course") {
                travel(isle, Isle::Islet(course.slot()), &mut steps, sprint);
                run_maze(&mut rng, skill, &mut steps);
            }
        }
        Activity::Embers => {
            travel(isle, Isle::Heart, &mut steps, sprint);
            run_voie(&mut rng, skill, &mut steps);
        }
        Activity::Crystal => {
            travel(isle, Isle::Heart, &mut steps, sprint);
            if let Some(to) = crystal_spot(&mut rng) {
                steps.push(Step::Walk { to, sprint });
                steps.push(Step::Stand {
                    ticks: secs(&mut rng, 15, 45),
                    look: Look::At(CRYSTAL_EYE),
                });
            }
        }
        Activity::Hall => {
            travel(isle, Isle::Heart, &mut steps, sprint);
            if let Some((to, statue)) = hall_spot(&mut rng) {
                steps.push(Step::Walk { to, sprint });
                steps.push(Step::Stand {
                    ticks: secs(&mut rng, 10, 30),
                    look: Look::At(statue),
                });
            }
        }
        Activity::Follow => steps.push(Step::Follow {
            ticks: secs(&mut rng, 20, 60),
        }),
        Activity::Crouch => steps.push(Step::Crouch {
            ticks: secs(&mut rng, 3, 7),
        }),
        Activity::Void => {
            travel(isle, Isle::Heart, &mut steps, sprint);
            jump_off(&mut rng, &mut steps);
        }
    }
    steps
}

/// Whether `text` names the habitant `name`: its name, or its first letters as a person writes
/// them ("kevlar_92" → "kevlar", "Zeyrox" → "zeyrox"), whatever the case.
pub fn names(text: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    let short: String = name.chars().take_while(|c| c.is_alphabetic()).collect();
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == name || (short.len() >= 3 && word == short))
}

/// The "are you a bot?" of the last minutes, by their author and the habitant they were to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Asks {
    asked: Vec<(String, u32, u64)>,
}

impl Asks {
    /// `author` asks the habitant `persona` at `now` whether it is a bot: a second time within
    /// `INSIST_TICKS` is an insistence.
    pub fn ask(&mut self, author: &str, persona: u32, now: u64) -> Trigger {
        self.asked.retain(|&(_, _, at)| now < at + INSIST_TICKS);
        let again = self
            .asked
            .iter()
            .any(|(who, to, _)| who == author && *to == persona);
        self.asked.push((author.to_string(), persona, now));
        if again {
            Trigger::InsistedIfBot
        } else {
            Trigger::AskedIfBot
        }
    }
}

/// A habitant that hears a line of the chat.
#[derive(Clone, Copy, Debug)]
pub struct Listener<'a> {
    pub persona: &'a Persona,
    pub mood: &'a Mood,
    /// Whether it is away from its keyboard: it reads nothing.
    pub afk: bool,
    /// Whether it last talked with the author of the line: a line naming nobody is for it first.
    pub talked: bool,
}

/// Who answers a line of the chat, at most one habitant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Nobody.
    Silence,
    /// The listener of this index, on this trigger.
    Speak(usize, Trigger),
    /// The line named the listener of this index while it was away: it may answer once back.
    Missed(usize),
}

/// Who of `listeners` answers `text` of `author`, with `recent_lines` said in the last minute,
/// drawn with `seed`. A line that names a habitant is for it alone; one that names none is for
/// the one that last talked with the author, then for another at most: one answer a line at
/// most, never all. A second "are you a bot?" to the same habitant is an insistence, which is
/// always answered (`Asks`).
pub fn answer(
    text: &str,
    author: &str,
    listeners: &[Listener],
    asks: &mut Asks,
    recent_lines: u32,
    now: u64,
    seed: u64,
) -> Answer {
    let mut rng = Rng::new(seed);
    let named: Vec<usize> = (0..listeners.len())
        .filter(|&i| names(text, &listeners[i].persona.name))
        .collect();
    let order: Vec<usize> = match named.first() {
        Some(&first) => vec![first],
        None => {
            let mut rest: Vec<usize> = (0..listeners.len())
                .filter(|&i| !listeners[i].afk)
                .collect();
            // shuffled, the one it talked with first
            for i in (1..rest.len()).rev() {
                rest.swap(i, rng.index(i + 1));
            }
            rest.sort_by_key(|&i| !listeners[i].talked);
            rest.truncate(2);
            rest
        }
    };
    for index in order {
        let listener = listeners[index];
        if listener.afk {
            return Answer::Missed(index);
        }
        let Some(mut trigger) = classify(text, &listener.persona.name) else {
            continue;
        };
        if trigger == Trigger::AskedIfBot {
            trigger = asks.ask(author, listener.persona.id, now);
        }
        if should_speak(
            listener.persona,
            listener.mood,
            trigger,
            recent_lines,
            rng.f32(),
        ) {
            return Answer::Speak(index, trigger);
        }
    }
    Answer::Silence
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::reached;
    use rustcraft_habitants::{by_name, population};

    const NOW: u64 = 1_796_000_000;

    fn cell(feet: [f32; 3]) -> (i32, i32, i32) {
        (
            feet[0].floor() as i32,
            feet[1].floor() as i32,
            feet[2].floor() as i32,
        )
    }

    fn all_isles() -> Vec<Isle> {
        std::iter::once(Isle::Heart)
            .chain((0..ISLETS.len()).map(Isle::Islet))
            .collect()
    }

    /// Where a plan's feet stand on `isle`: a spot of it.
    fn on(isle: Isle) -> [f32; 3] {
        let mut rng = Rng::new(7);
        spot(isle, &mut rng).expect("a spot")
    }

    #[test]
    fn the_hub_policy_sets_how_many_habitants_the_lobby_wants() {
        // off: none, whoever is there
        assert_eq!(wanted(0, false, 1.0), 0);
        assert_eq!(wanted(1, false, 3.0), 0);
        // on: the population's target, times the factor, rounded, at most the lobby's room
        assert_eq!(wanted(1, true, 1.0), 7);
        assert_eq!(wanted(0, true, 0.5), 3);
        assert_eq!(wanted(1, true, 0.0), 0);
        assert_eq!(wanted(1, true, 3.0), MAX_HABITANTS);
        assert_eq!(wanted(30, true, 3.0), 0);
        assert_eq!(wanted(1, true, f32::NAN), 0);
        assert_eq!(wanted(1, true, -1.0), 0);
    }

    #[test]
    fn habitants_sent_away_at_once_leave_one_by_one() {
        for seed in 0..50 {
            let ticks: Vec<u64> = (0..MAX_HABITANTS)
                .map(|rank| departure(rank, seed))
                .collect();
            assert!(ticks[0] >= u64::from(SECOND / 2) && ticks[0] <= u64::from(2 * SECOND));
            for pair in ticks.windows(2) {
                let gap = pair[1] - pair[0];
                assert!(
                    (u64::from(SECOND)..=u64::from(4 * SECOND)).contains(&gap),
                    "{ticks:?}"
                );
            }
        }
    }

    #[test]
    fn the_spots_of_every_island_are_clear_and_reached_from_the_spawn() {
        let reached = reached();
        for isle in all_isles() {
            let mut rng = Rng::new(3);
            for _ in 0..60 {
                let feet = spot(isle, &mut rng).expect("a spot");
                assert!(reached.contains(&cell(feet)), "{isle:?}: {feet:?}");
                assert_eq!(isle_of(feet), Some(isle));
                assert!(clear(feet));
            }
        }
        assert_eq!(isle_of(crate::SPAWN), Some(Isle::Heart));
        assert_eq!(isle_of([0.5, FALL_Y - 1.0, 0.5]), None);
    }

    /// The pads a plan's steps take, in order, checked to follow each other from `from`.
    fn check_route(from: Isle, steps: &[Step]) -> Isle {
        let reached = reached();
        let mut isle = from;
        for step in steps {
            match *step {
                Step::Pad { pad } => {
                    assert_eq!(pads()[pad].on, isle, "{steps:?}");
                    isle = pads()[pad].to;
                }
                Step::Walk { to, .. } => {
                    assert!(reached.contains(&cell(to)), "{to:?} of {steps:?}");
                    assert_eq!(isle_of(to), Some(isle), "{to:?}");
                }
                _ => {}
            }
        }
        isle
    }

    #[test]
    fn the_pads_portals_and_walks_of_every_plan_are_on_the_map() {
        let persona = &population()[0];
        let reached = reached();
        for isle in all_isles() {
            for activity in Activity::ALL {
                for seed in 0..12 {
                    let steps = plan(activity, persona, on(isle), seed);
                    let end = check_route(isle, &steps);
                    if let Some(Step::Enter { slot }) = steps.last() {
                        assert_eq!(end, Isle::Islet(*slot));
                        let Some(Step::Walk { to, .. }) = steps.iter().rev().nth(1) else {
                            panic!("{steps:?}");
                        };
                        assert_eq!(portal_at(*to).map(|i| i.slot()), Some(*slot));
                        assert!(reached.contains(&cell(*to)));
                    }
                    let must_move = !matches!(
                        activity,
                        Activity::Idle | Activity::Afk | Activity::Follow | Activity::Crouch
                    );
                    assert!(
                        !(must_move && steps.is_empty()),
                        "{activity:?} from {isle:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_portal_plan_ends_in_the_portal_of_its_islet() {
        let persona = &population()[1];
        let portals: std::collections::BTreeSet<usize> = (0..40)
            .filter_map(
                |seed| match plan(Activity::Portal, persona, crate::SPAWN, seed).last() {
                    Some(Step::Enter { slot }) => Some(*slot),
                    _ => None,
                },
            )
            .collect();
        assert!(portals.len() >= 5, "{portals:?}");
    }

    #[test]
    fn the_run_of_the_voie_takes_every_ember_and_climbs_back() {
        let persona = by_name("Zeyrox").unwrap();
        let mut good = None;
        for seed in 0..50 {
            let steps = plan(Activity::Embers, persona, crate::SPAWN, seed);
            let hops: Vec<[f32; 3]> = steps
                .iter()
                .filter_map(|s| match s {
                    Step::Hop { to, .. } => Some(*to),
                    _ => None,
                })
                .collect();
            if hops
                .iter()
                .all(|&to| standable(cell(to).0, cell(to).1, cell(to).2))
            {
                good = Some(hops);
                break;
            }
        }
        let hops = good.unwrap_or_else(|| {
            let steps = plan(Activity::Embers, persona, crate::SPAWN, 0);
            let bad: Vec<_> = steps
                .iter()
                .filter_map(|s| match s {
                    Step::Hop { to, .. } if !standable(cell(*to).0, cell(*to).1, cell(*to).2) => {
                        Some(*to)
                    }
                    _ => None,
                })
                .collect();
            panic!("no run without a miss: {bad:?}")
        });
        assert_eq!(hops.len(), voie().len() + 1);
        let taken: std::collections::BTreeSet<usize> = hops
            .iter()
            .filter_map(|&feet| crate::ember_at(feet))
            .collect();
        assert_eq!(taken.len(), crate::EMBERS);
        let last = *hops.last().unwrap();
        assert!(reached().contains(&cell(last)), "back up on the Heart");
        let Some(Step::Walk { to, .. }) = plan(Activity::Embers, persona, crate::SPAWN, 0)
            .into_iter()
            .find(|s| matches!(s, Step::Walk { .. }))
        else {
            panic!("a walk to the start");
        };
        assert!(reached().contains(&cell(to)));
    }

    #[test]
    fn the_maze_is_climbed_step_by_step_and_left_by_a_jump_down() {
        let persona = by_name("Zeyrox").unwrap();
        let course = portal("course").unwrap();
        for seed in 0..20 {
            let steps = plan(Activity::Maze, persona, on(Isle::Heart), seed);
            let hops: Vec<[f32; 3]> = steps
                .iter()
                .filter_map(|s| match s {
                    Step::Hop { to, .. } => Some(*to),
                    _ => None,
                })
                .collect();
            assert!(hops.len() >= 6, "{steps:?}");
            let down = match steps.last() {
                Some(Step::Hop { to, .. } | Step::Walk { to, .. }) => *to,
                other => panic!("{other:?}"),
            };
            assert!(reached().contains(&cell(down)), "{down:?}");
            assert!((down[1] as i32 - course.top() - 1).abs() <= 1, "{down:?}");
            for pair in hops[..hops.len() - 1].windows(2) {
                let rise = pair[1][1] - pair[0][1];
                assert!(rise <= 1.0);
            }
        }
    }

    #[test]
    fn a_jump_off_the_heart_starts_at_its_edge_and_lands_over_the_void() {
        let persona = &population()[4];
        for seed in 0..30 {
            let steps = plan(Activity::Void, persona, crate::SPAWN, seed);
            let [Step::Walk { to: start, .. }, Step::Stand { .. }, Step::Hop { to: out, .. }] =
                steps[..]
            else {
                panic!("{steps:?}");
            };
            assert!(reached().contains(&cell(start)));
            assert!(over_void(cell(out).0, cell(out).2));
            let (x, z) = (out[0], out[2]);
            let angle = z.atan2(x).to_degrees().rem_euclid(360.0);
            assert!(!(99.0..=262.0).contains(&angle), "{angle}");
        }
    }

    #[test]
    fn the_habits_tell_in_what_a_habitant_does() {
        let at = Situation {
            isle: Some(Isle::Heart),
            humans: 2,
            human_near: true,
            embers_done: false,
        };
        let share = |archetype: Archetype, activity: Activity| {
            let persona = population()
                .iter()
                .find(|p| p.archetype == archetype)
                .unwrap();
            let mood = Mood::new(persona, NOW);
            let hits = (0..4000)
                .filter(|&seed| choose(persona, &mood, &at, seed) == activity)
                .count();
            hits as f32 / 4000.0
        };
        assert!(
            share(Archetype::Explorer, Activity::Embers)
                > 2.0 * share(Archetype::Tryhard, Activity::Embers)
        );
        assert!(
            share(Archetype::Joker, Activity::Crouch) > share(Archetype::Quiet, Activity::Crouch)
        );
        assert!(
            share(Archetype::Tryhard, Activity::Maze) > share(Archetype::Newcomer, Activity::Maze)
        );
        assert!(share(Archetype::Joker, Activity::Void) < 0.1, "rare");
        // alone, it only stands
        let alone = Situation { humans: 0, ..at };
        for persona in &population()[..20] {
            let mood = Mood::new(persona, NOW);
            for seed in 0..50 {
                let chosen = choose(persona, &mood, &alone, seed);
                assert!(
                    matches!(chosen, Activity::Idle | Activity::Afk),
                    "{chosen:?}"
                );
            }
        }
        // nobody near, nobody to follow
        let far = Situation {
            human_near: false,
            ..at
        };
        let weights = weights(&population()[0], &Mood::new(&population()[0], NOW), &far);
        for (activity, weight) in weights {
            if matches!(activity, Activity::Follow | Activity::Crouch) {
                assert_eq!(weight, 0);
            }
        }
    }

    #[test]
    fn a_line_names_a_habitant_by_its_name_or_its_first_letters() {
        assert!(names("slt kevlar", "kevlar_92"));
        assert!(names("KEVLAR_92 t ou", "kevlar_92"));
        assert!(names("zeyrox?", "Zeyrox"));
        assert!(!names("kev", "kevlar_92"));
        assert!(!names("salut tout le monde", "kevlar_92"));
        assert!(names("lea dispo ?", "lea_mp4"));
    }

    fn listeners<'a>(personas: &'a [&'a Persona], moods: &'a [Mood]) -> Vec<Listener<'a>> {
        personas
            .iter()
            .zip(moods)
            .map(|(persona, mood)| Listener {
                persona,
                mood,
                afk: false,
                talked: false,
            })
            .collect()
    }

    #[test]
    fn one_habitant_at_most_answers_a_line_and_a_named_one_alone() {
        let personas: Vec<&Persona> = ["Zeyrox", "Mathou", "tonio13", "lea_mp4"]
            .iter()
            .map(|name| by_name(name).unwrap())
            .collect();
        let moods: Vec<Mood> = personas.iter().map(|p| Mood::new(p, NOW)).collect();
        let all = listeners(&personas, &moods);
        let mut asks = Asks::default();
        let mut spoke = 0;
        for seed in 0..200 {
            match answer("salut mathou", "Alex", &all, &mut asks, 0, 0, seed) {
                Answer::Speak(index, _) => {
                    assert_eq!(personas[index].name, "Mathou");
                    spoke += 1;
                }
                Answer::Silence => {}
                Answer::Missed(_) => panic!("nobody is away"),
            }
        }
        assert!(spoke > 20, "{spoke}");
        // away, the named one misses it
        let mut away = all.clone();
        away[1].afk = true;
        assert_eq!(
            answer("salut mathou", "Alex", &away, &mut asks, 0, 0, 1),
            Answer::Missed(1)
        );
        // a line to the room: one at most, and some silence
        let silent = (0..200)
            .filter(|&seed| answer("slt", "Alex", &all, &mut asks, 0, 0, seed) == Answer::Silence)
            .count();
        assert!(silent > 0);
    }

    #[test]
    fn a_second_are_you_a_bot_to_the_same_habitant_is_answered_plainly() {
        let personas = [by_name("nyx").unwrap()];
        let moods = [Mood::new(personas[0], NOW)];
        let all = listeners(&personas, &moods);
        let mut asks = Asks::default();
        let first = answer("t'es un bot nyx ?", "Alex", &all, &mut asks, 0, 100, 5);
        assert!(matches!(
            first,
            Answer::Speak(0, Trigger::AskedIfBot) | Answer::Silence
        ));
        let second = answer("nyx t'es un bot ?", "Alex", &all, &mut asks, 0, 200, 6);
        assert_eq!(second, Answer::Speak(0, Trigger::InsistedIfBot));
        // another author, or much later, asks anew
        let mut fresh = Asks::default();
        assert_eq!(fresh.ask("Alex", 3, 0), Trigger::AskedIfBot);
        assert_eq!(fresh.ask("Sam", 3, 10), Trigger::AskedIfBot);
        assert_eq!(fresh.ask("Alex", 3, 20 + INSIST_TICKS), Trigger::AskedIfBot);
        assert_eq!(
            fresh.ask("Alex", 3, 30 + INSIST_TICKS),
            Trigger::InsistedIfBot
        );
    }
}
