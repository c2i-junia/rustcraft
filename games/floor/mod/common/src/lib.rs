//! The map of Collapse (the pack `floor`, once Breaking Ground) and its rules of play, shared by
//! its worldgen and its gameplay: three floors of snow over the void, the glass box the players
//! wait and watch from above them, where the round puts them, when one is out, and which snow
//! crumbles under whom; the second hazard of each round (the floor that colours, the sweeping
//! walls, the rain of embers) and its modifier (low gravity, rocket shovels); the floors that
//! fall one after another; and the scores, the ranking and the side panel.
//!
//! A plain library with no import of the game, tested natively.

use serde::{Deserialize, Serialize};

/// The heights of the floors of snow, the top one first: one block thick, over the void.
pub const FLOORS: [i32; 3] = [50, 38, 26];
/// The radius of the disks of snow, in blocks around the column `(0, 0)`.
pub const FLOOR_RADIUS: i32 = 14;
/// The height of the glass floor of the box the players wait and watch from: the block a new
/// player of a void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where the players out of the round watch it: the box, over the floors.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;
/// The radius of the ring the players start on, on the top floor.
pub const START_RING: f32 = 8.0;
/// A player whose body (its centre) is under this height fell below the last floor: it is out.
pub const ELIMINATION_Y: f32 = FLOORS[2] as f32 - 6.0;

/// The ticks of the round before the snow starts to crumble under the players' feet.
pub const GRACE_TICKS: u64 = 5 * 20;
/// The ticks a block of snow lasts once a player stood on it.
pub const CRUMBLE_TICKS: u64 = 20;

/// The height of a player's body, and its width: the server's `PLAYER_HEIGHT` and
/// `PLAYER_WIDTH`.
const PLAYER_HEIGHT: f32 = 1.8;
const PLAYER_WIDTH: f32 = 0.8;

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    Snow,
    Glass,
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub const REGION: ([i32; 3], [i32; 3]) = (
    [-FLOOR_RADIUS - 1, FLOORS[2], -FLOOR_RADIUS - 1],
    [FLOOR_RADIUS + 1, BOX_Y + BOX_WALL, FLOOR_RADIUS + 1],
);

/// Whether the column `(x, z)` is on the disk of a floor.
pub fn on_disk(x: i32, z: i32) -> bool {
    on_disk_of(x, z, FLOOR_RADIUS)
}

/// What the map holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let in_box = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
    if in_box && y == BOX_Y {
        return Cell::Glass;
    }
    if in_box && y > BOX_Y && y <= BOX_Y + BOX_WALL && (x.abs() == BOX_HALF || z.abs() == BOX_HALF)
    {
        return Cell::Glass;
    }
    if FLOORS.contains(&y) && on_disk(x, z) {
        return Cell::Snow;
    }
    Cell::Air
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    if x.abs() <= BOX_HALF && z.abs() <= BOX_HALF {
        let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
        return Some(if wall { BOX_Y + BOX_WALL } else { BOX_Y });
    }
    on_disk(x, z).then_some(FLOORS[0])
}

/// The radius of the floors for `players`: small for two, so that they meet, wider for more.
pub fn radius_for(players: usize) -> i32 {
    match players {
        0..=2 => 8,
        3..=5 => 11,
        _ => FLOOR_RADIUS,
    }
}

/// Whether the column `(x, z)` is on a disk of `radius`.
pub fn on_disk_of(x: i32, z: i32, radius: i32) -> bool {
    x * x + z * z <= radius * radius + radius
}

/// Whether the column `(x, z)` is on the ring of `radius`: on its disk and not on the next one
/// in; the ring of 0 is the centre.
pub fn on_ring(x: i32, z: i32, radius: i32) -> bool {
    on_disk_of(x, z, radius) && (radius == 0 || !on_disk_of(x, z, radius - 1))
}

/// Where the `count` players of a round on floors of `radius` start, their feet: spread on a
/// ring of the top floor, each in the middle of a block.
pub fn start_positions(count: usize, radius: i32) -> Vec<[f32; 3]> {
    let ring = START_RING.min((radius - 2) as f32);
    (0..count)
        .map(|i| {
            let angle = i as f32 / count.max(1) as f32 * std::f32::consts::TAU;
            let x = (ring * angle.cos()).floor() + 0.5;
            let z = (ring * angle.sin()).floor() + 0.5;
            [x, FLOORS[0] as f32 + 1.0, z]
        })
        .collect()
}

/// The cells right under the feet of a player whose body's centre is `at`: those its feet
/// overlap, one to four.
pub fn cells_under(at: [f32; 3]) -> Vec<[i32; 3]> {
    let feet = at[1] - PLAYER_HEIGHT / 2.0;
    let y = (feet - 0.05).floor() as i32;
    let half = PLAYER_WIDTH / 2.0 - 0.05;
    let mut cells = Vec::with_capacity(4);
    for dx in [-half, half] {
        for dz in [-half, half] {
            let cell = [(at[0] + dx).floor() as i32, y, (at[2] + dz).floor() as i32];
            if !cells.contains(&cell) {
                cells.push(cell);
            }
        }
    }
    cells
}

/// The floor a player whose body's centre is `at` is on or above, 1 for the top one; none
/// under the last one.
pub fn floor_of(at: [f32; 3]) -> Option<usize> {
    let feet = at[1] - PLAYER_HEIGHT / 2.0;
    FLOORS
        .iter()
        .position(|&floor| feet >= floor as f32)
        .map(|index| index + 1)
}

/// Whether a player whose body's centre is `at` fell below the last floor.
pub fn is_out(at: [f32; 3]) -> bool {
    at[1] < ELIMINATION_Y
}

/// The game, by its players at the start: two, a duel of 90 s rounds; more, each for
/// themselves, in rounds of 120 s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Duel,
    Melee,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        if players <= 2 {
            Mode::Duel
        } else {
            Mode::Melee
        }
    }

    /// The longest a round lasts, in seconds: those still up then share it, and nobody wins it.
    pub fn cap_secs(self) -> u64 {
        match self {
            Mode::Duel => 90,
            Mode::Melee => 120,
        }
    }
}

/// The rounds of a game.
pub const ROUNDS: u32 = 3;
/// The seconds between the start of a round and its go, and between two rounds.
pub const READY_SECS: u64 = 3;
pub const BETWEEN_SECS: u64 = 5;
/// The points of the one left standing at the end of a round, over its seconds.
pub const WIN_BONUS: u32 = 30;
/// The seconds a floor shows red before it falls whole.
pub const COLLAPSE_WARN_SECS: u64 = 5;

const TICKS_PER_SECOND: u64 = 20;

/// When floor `index` (0 the top) falls whole, in ticks of a round of `mode`: the top one at a
/// third of the round, the second at two thirds; the last one stays.
pub fn collapse_ticks(mode: Mode, index: usize) -> Option<u64> {
    (index + 1 < FLOORS.len()).then(|| mode.cap_secs() * TICKS_PER_SECOND * (index as u64 + 1) / 3)
}

/// A generator of numbers, for the hazards and their places: the same seed, the same game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^ (h >> 31)
    }

    /// A number in `0..n` (0 when `n` is 0 or less).
    pub fn below(&mut self, n: i32) -> i32 {
        if n <= 0 {
            return 0;
        }
        (self.next_u64() % n as u64) as i32
    }
}

/// The second hazard of a round, besides the snow that crumbles under the feet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hazard {
    /// Patches of the floor turn yellow, orange, red, then fall.
    Colours,
    /// Walls with a hole sweep the floors and push off whoever they catch.
    Walls,
    /// Embers fall from above, hurt and break the floor where they land.
    Embers,
}

impl Hazard {
    pub const ALL: [Hazard; 3] = [Hazard::Colours, Hazard::Walls, Hazard::Embers];

    /// Its key in the language files.
    pub fn key(self) -> &'static str {
        match self {
            Hazard::Colours => "floor.hazard.colours",
            Hazard::Walls => "floor.hazard.walls",
            Hazard::Embers => "floor.hazard.embers",
        }
    }

    /// The key of its name in the lang files, for the side panel and the chat.
    pub fn name(self) -> &'static str {
        match self {
            Hazard::Colours => "floor.sidebar.hazard.colours",
            Hazard::Walls => "floor.sidebar.hazard.walls",
            Hazard::Embers => "floor.sidebar.hazard.embers",
        }
    }
}

/// The hazards of the three rounds of a game: each once, in an order drawn from `rng`.
pub fn hazards(rng: &mut Rng) -> [Hazard; 3] {
    let mut all = Hazard::ALL;
    for i in (1..all.len()).rev() {
        let j = rng.below(i as i32 + 1) as usize;
        all.swap(i, j);
    }
    all
}

/// The modifier of a round. (A fog was planned too: the game has no effect that blinds.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Modifier {
    /// Every player jumps higher: jump boost.
    LowGravity,
    /// Every player's shovel launches it where it aims, with a recharge.
    Rockets,
}

impl Modifier {
    /// Its key in the language files.
    pub fn key(self) -> &'static str {
        match self {
            Modifier::LowGravity => "floor.modifier.low_gravity",
            Modifier::Rockets => "floor.modifier.rockets",
        }
    }

    /// The key of its name in the lang files, for the side panel and the chat.
    pub fn name(self) -> &'static str {
        match self {
            Modifier::LowGravity => "floor.sidebar.modifier.low_gravity",
            Modifier::Rockets => "floor.sidebar.modifier.rockets",
        }
    }
}

/// The modifier of a round after one of `last`: drawn for the first, never the same twice in a
/// row.
pub fn modifier(rng: &mut Rng, last: Option<Modifier>) -> Modifier {
    match last {
        Some(Modifier::LowGravity) => Modifier::Rockets,
        Some(Modifier::Rockets) => Modifier::LowGravity,
        None if rng.below(2) == 0 => Modifier::LowGravity,
        None => Modifier::Rockets,
    }
}

/// The level of jump boost of low gravity (half a block higher a jump per level).
pub const LOW_GRAVITY_LEVEL: u8 = 2;
/// The launch of a rocket shovel, in blocks a second: up, and along toward the block it aims at.
pub const ROCKET_UP: f32 = 11.0;
pub const ROCKET_ALONG: f32 = 7.0;
/// The ticks a rocket shovel takes to recharge.
pub const ROCKET_COOLDOWN_TICKS: u32 = 3 * TICKS_PER_SECOND as u32;

/// The launch of a rocket shovel from a player whose feet are at `feet`, toward the block it
/// aims at, `target`, if any: up, and along toward the block's middle.
pub fn rocket(feet: [f32; 3], target: Option<[i32; 3]>) -> [f32; 3] {
    let Some([x, _, z]) = target else {
        return [0.0, ROCKET_UP, 0.0];
    };
    let (dx, dz) = (x as f32 + 0.5 - feet[0], z as f32 + 0.5 - feet[2]);
    let length = (dx * dx + dz * dz).sqrt();
    if length < 0.5 {
        return [0.0, ROCKET_UP, 0.0];
    }
    [
        dx / length * ROCKET_ALONG,
        ROCKET_UP,
        dz / length * ROCKET_ALONG,
    ]
}

/// The colours a patch of the floor goes through before it falls, a stage each
/// `PATCH_STAGE_TICKS`.
pub const PATCH_BLOCKS: [&str; 3] = ["yellow_concrete", "orange_concrete", "red_concrete"];
pub const PATCH_STAGE_TICKS: u64 = 20;
/// The half side of a patch: 3 by 3.
pub const PATCH_HALF: i32 = 1;

/// The stage of a patch `age` ticks old: its colour (an index of `PATCH_BLOCKS`), or none once
/// it fell.
pub fn patch_stage(age: u64) -> Option<usize> {
    let stage = (age / PATCH_STAGE_TICKS) as usize;
    (stage < PATCH_BLOCKS.len()).then_some(stage)
}

/// The ticks between two patches, `elapsed` ticks into a round: more and more often.
pub fn patch_every(elapsed: u64) -> u64 {
    match elapsed / TICKS_PER_SECOND {
        0..30 => 30,
        30..60 => 20,
        _ => 14,
    }
}

/// The colour of the walls: Braise orange one way, Givre cyan the other.
pub const WALL_BLOCKS: [&str; 2] = ["orange_concrete", "light_blue_concrete"];
/// The height of a wall over its floor, the width of its hole, the ticks of a step and between
/// two waves.
pub const WALL_HEIGHT: i32 = 3;
pub const WALL_GAP: i32 = 3;
pub const WALL_STEP_TICKS: u64 = 5;
pub const WALL_PAUSE_TICKS: u64 = 2 * TICKS_PER_SECOND;
/// Half the width of a player's box (`shared::players::PLAYER_WIDTH`).
pub const PLAYER_HALF_WIDTH: f32 = PLAYER_WIDTH / 2.0;

/// A wall sweeping a floor along z: one slice, a block thick and `WALL_HEIGHT` high, across the
/// disk but for its hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sweep {
    /// The floor (an index of `FLOORS`).
    pub floor: usize,
    /// The row of its slice, and the way it goes (1 toward +z, -1 toward -z).
    pub z: i32,
    pub dir: i32,
    /// The first column of its hole.
    pub gap: i32,
}

impl Sweep {
    /// A wall coming onto floors of `radius` from off their edge, its hole at `gap`.
    pub fn new(floor: usize, dir: i32, gap: i32, radius: i32) -> Self {
        Sweep {
            floor,
            z: -dir * (radius + 1),
            dir,
            gap,
        }
    }

    /// The column of a hole drawn from `rng`, the whole hole on floors of `radius`.
    pub fn random_gap(rng: &mut Rng, radius: i32) -> i32 {
        let room = (2 * radius - 2 - WALL_GAP).max(1);
        -radius + 2 + rng.below(room)
    }

    pub fn advance(&mut self) {
        self.z += self.dir;
    }

    /// Whether it went past the far edge of floors of `radius`.
    pub fn gone(&self, radius: i32) -> bool {
        self.z * self.dir > radius + 1
    }

    /// Whether the column `x` is in its hole.
    pub fn in_gap(&self, x: i32) -> bool {
        (self.gap..self.gap + WALL_GAP).contains(&x)
    }

    /// Its cells on floors of `radius`: over the disk, but for its hole.
    pub fn cells(&self, radius: i32) -> Vec<[i32; 3]> {
        let y = FLOORS[self.floor];
        (-radius..=radius)
            .filter(|&x| on_disk_of(x, self.z, radius) && !self.in_gap(x))
            .flat_map(|x| (1..=WALL_HEIGHT).map(move |up| [x, y + up, self.z]))
            .collect()
    }

    /// Where a player whose feet are at `feet` is pushed to along z, if the slice meets its box:
    /// just ahead of it. One whose box is within the hole passes.
    pub fn push(&self, feet: [f32; 3]) -> Option<f32> {
        let y = FLOORS[self.floor] as f32;
        let on_floor = feet[1] >= y + 0.5 && feet[1] < y + 1.0 + WALL_HEIGHT as f32;
        let (z0, z1) = (feet[2] - PLAYER_HALF_WIDTH, feet[2] + PLAYER_HALF_WIDTH);
        let meets = z1 > self.z as f32 && z0 < (self.z + 1) as f32;
        let (x0, x1) = (feet[0] - PLAYER_HALF_WIDTH, feet[0] + PLAYER_HALF_WIDTH);
        let through = x0 >= self.gap as f32 && x1 <= (self.gap + WALL_GAP) as f32;
        if !on_floor || !meets || through {
            return None;
        }
        Some(if self.dir > 0 {
            (self.z + 1) as f32 + PLAYER_HALF_WIDTH + 0.01
        } else {
            self.z as f32 - PLAYER_HALF_WIDTH - 0.01
        })
    }
}

/// The block of an ember, how high over its floor it starts, the ticks it takes to fall a block,
/// what it takes of a player's health, and how far from where it lands it reaches.
pub const EMBER_BLOCK: &str = "magma";
pub const EMBER_START: i32 = 10;
pub const EMBER_FALL_TICKS: u64 = 2;
pub const EMBER_DAMAGE: u32 = 6;
pub const EMBER_BLAST: f32 = 1.5;
/// The block that marks where an ember will land.
pub const EMBER_MARK: &str = "red_concrete";

/// The ticks between two embers, `elapsed` ticks into a round: more and more often.
pub fn ember_every(elapsed: u64) -> u64 {
    match elapsed / TICKS_PER_SECOND {
        0..30 => 30,
        30..60 => 20,
        _ => 14,
    }
}

/// An ember falling onto a floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ember {
    pub x: i32,
    pub z: i32,
    /// The floor it falls onto (an index of `FLOORS`), and the height of its block now.
    pub floor: usize,
    pub y: i32,
}

impl Ember {
    pub fn new(x: i32, z: i32, floor: usize) -> Self {
        Ember {
            x,
            z,
            floor,
            y: FLOORS[floor] + EMBER_START,
        }
    }

    /// Falls a block; whether it reached its floor.
    pub fn fall(&mut self) -> bool {
        self.y -= 1;
        self.landed()
    }

    /// Whether it lies on its floor.
    pub fn landed(&self) -> bool {
        self.y <= FLOORS[self.floor] + 1
    }

    /// Whether its block meets the box of a player whose feet are at `feet`.
    pub fn hits(&self, feet: [f32; 3]) -> bool {
        let near = |at: f32, cell: i32| (at - (cell as f32 + 0.5)).abs() < 0.5 + PLAYER_HALF_WIDTH;
        near(feet[0], self.x)
            && near(feet[2], self.z)
            && feet[1] < (self.y + 1) as f32
            && feet[1] + PLAYER_HEIGHT > self.y as f32
    }

    /// Whether a player whose feet are at `feet` is caught by its blast once it landed.
    pub fn caught(&self, feet: [f32; 3]) -> bool {
        let y = FLOORS[self.floor] as f32;
        (feet[0] - (self.x as f32 + 0.5)).abs() <= EMBER_BLAST
            && (feet[2] - (self.z as f32 + 0.5)).abs() <= EMBER_BLAST
            && feet[1] >= y + 0.5
            && feet[1] <= y + 3.0
    }

    /// The cells of its floor its blast breaks: where it lands and the four around.
    pub fn blast(&self) -> [[i32; 3]; 5] {
        let (x, y, z) = (self.x, FLOORS[self.floor], self.z);
        [
            [x, y, z],
            [x + 1, y, z],
            [x - 1, y, z],
            [x, y, z + 1],
            [x, y, z - 1],
        ]
    }
}

/// What a player did in the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// Its points: a point a second it stayed up, `WIN_BONUS` a round it was the last one up.
    pub points: u32,
    /// The rounds it won.
    pub wins: u32,
    /// The ticks it stayed up, over the rounds: breaks a tie of points.
    pub survived_ticks: u64,
}

impl Score {
    /// Adds a round it stayed up `ticks` in, and won if `won`; returns the points of the round.
    pub fn add_round(&mut self, ticks: u64, won: bool) -> u32 {
        let points = (ticks / TICKS_PER_SECOND) as u32 + if won { WIN_BONUS } else { 0 };
        self.points += points;
        self.survived_ticks += ticks;
        self.wins += u32::from(won);
        points
    }
}

/// The places of `scores`, in the same order: 1 for the most points, then the longest time up,
/// ties sharing a place.
pub fn placements(scores: &[Score]) -> Vec<u32> {
    let key = |s: &Score| (s.points, s.survived_ticks);
    scores
        .iter()
        .map(|score| 1 + scores.iter().filter(|o| key(o) > key(score)).count() as u32)
        .collect()
}

/// Whether the player of place `placement` among `placements` won the game: first, and alone.
pub fn won(placement: u32, placements: &[u32]) -> bool {
    placement == 1 && placements.iter().filter(|&&p| p == 1).count() == 1
}

/// `secs` as `m:ss`.
pub fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// A line of the side panel that each client shows in its language: the text of `key`, its
/// `{0}`, `{1}`... replaced by `args`, each translated when it is a key too (the kit's
/// `sidebar::lang`, which this crate, without the kit, writes the same way).
pub fn lang(key: &str, args: &[&str]) -> String {
    let mut line = format!("\u{1F}{key}");
    for arg in args {
        line.push('\u{1F}');
        line.push_str(arg);
    }
    line
}

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// Out of this round.
    pub out: bool,
    pub score: Score,
    /// The floor it is on or over, 1 for the top one.
    pub floor: Option<usize>,
}

/// The round the side panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    /// The round, 0 for the first, and its seconds left; none once it is over.
    pub round: u32,
    pub left_secs: Option<u64>,
    pub hazard: Hazard,
    pub modifier: Modifier,
}

/// Who looks at a side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewer {
    /// A player in the game, on this floor (`floor_of`).
    On(Option<usize>),
    /// A player out, or who came late.
    Spectating,
}

/// The side panel: the round and its time, its hazard and its modifier, who is up, then the
/// players by rank with their points and their floor, and the viewer's floor. In a duel the two
/// players are Braise and Givre (their colour tags, not counted in the 40 characters).
pub fn sidebar(mode: Mode, panel: Panel, rows: &[Row], viewer: Viewer) -> Vec<String> {
    let up = rows.iter().filter(|row| !row.out).count();
    let mut lines = vec![
        match panel.left_secs {
            Some(secs) => lang(
                "floor.sidebar.round_left",
                &[
                    &(panel.round + 1).to_string(),
                    &ROUNDS.to_string(),
                    &clock(secs),
                ],
            ),
            None => lang(
                "floor.sidebar.round",
                &[&(panel.round + 1).to_string(), &ROUNDS.to_string()],
            ),
        },
        lang("floor.sidebar.hazard", &[panel.hazard.name()]),
        lang("floor.sidebar.modifier", &[panel.modifier.name()]),
        lang(
            "floor.sidebar.standing",
            &[&up.to_string(), &rows.len().to_string()],
        ),
        String::new(),
        lang("floor.sidebar.header", &[]),
    ];
    let scores: Vec<Score> = rows.iter().map(|row| row.score).collect();
    let places = placements(&scores);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&index| places[index]);
    // 15 lines at most: the six above, the players, a blank and the viewer's floor
    const SHOWN: usize = 7;
    let shown = if rows.len() > SHOWN { SHOWN - 1 } else { SHOWN };
    for &index in order.iter().take(shown) {
        let row = &rows[index];
        let name: String = row.name.chars().take(14).collect();
        let tag = match (mode, row.out) {
            (_, true) => "{grey}",
            (Mode::Duel, _) => ["{ember}", "{frost}"][index % 2],
            _ => "",
        };
        let floor = match (row.out, row.floor) {
            (false, Some(floor)) => floor.to_string(),
            _ => "x".to_string(),
        };
        lines.push(format!(
            "{tag}{name:<20}{{/}}{:>6}{floor:>6}",
            row.score.points
        ));
    }
    if rows.len() > shown {
        lines.push(lang(
            "minigame.sidebar.more",
            &[&(rows.len() - shown).to_string()],
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Viewer::On(Some(floor)) => lang(
            "floor.sidebar.you",
            &[&floor.to_string(), &FLOORS.len().to_string()],
        ),
        Viewer::On(None) => lang("floor.sidebar.falling", &[]),
        Viewer::Spectating => lang("minigame.spectating", &[]),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_floors_of_snow_under_a_glass_box() {
        for &y in &FLOORS {
            assert_eq!(cell(0, y, 0), Cell::Snow);
            assert_eq!(cell(FLOOR_RADIUS, y, 0), Cell::Snow);
            assert_eq!(cell(FLOOR_RADIUS + 1, y, 0), Cell::Air);
            assert_eq!(cell(FLOOR_RADIUS, y, FLOOR_RADIUS), Cell::Air, "a disk");
            assert_eq!(cell(0, y + 1, 0), Cell::Air);
        }
        assert!(FLOORS.windows(2).all(|pair| pair[0] - pair[1] >= 10));
        assert_eq!(cell(0, BOX_Y, 0), Cell::Glass);
        assert_eq!(cell(BOX_HALF, BOX_Y + 1, 0), Cell::Glass, "a wall");
        assert_eq!(cell(0, BOX_Y + 1, 0), Cell::Air);
        assert_eq!(cell(BOX_HALF, BOX_Y + BOX_WALL + 1, 0), Cell::Air);
        assert_eq!(cell(0, FLOORS[2] - 1, 0), Cell::Air);
        assert_eq!(surface(0, 0), Some(BOX_Y));
        assert_eq!(surface(10, 0), Some(FLOORS[0]));
        assert_eq!(surface(20, 0), None);
    }

    #[test]
    fn the_map_fits_its_region() {
        let ([x0, y0, z0], [x1, y1, z1]) = REGION;
        for x in x0 - 3..=x1 + 3 {
            for z in z0 - 3..=z1 + 3 {
                for y in y0 - 3..=y1 + 3 {
                    let inside =
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                    if !inside {
                        assert_eq!(cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
                    }
                }
            }
        }
    }

    #[test]
    fn the_spawns_stand_on_the_map() {
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(SPECTATOR_SPAWN, WAITING_SPAWN);
        for count in 1..=12 {
            let radius = radius_for(count);
            let starts = start_positions(count, radius);
            assert_eq!(starts.len(), count);
            for [x, y, z] in starts {
                let (bx, by, bz) = (x.floor() as i32, y as i32 - 1, z.floor() as i32);
                assert_eq!(by, FLOORS[0]);
                assert_eq!(cell(bx, by, bz), Cell::Snow, "{count}: ({x}, {z})");
                assert!(
                    on_disk_of(bx, bz, radius - 1),
                    "{count}: away from the edge"
                );
                assert!(
                    bx.abs() > BOX_HALF || bz.abs() > BOX_HALF,
                    "not under the box"
                );
            }
        }
        let twelve = start_positions(12, radius_for(12));
        for (i, a) in twelve.iter().enumerate() {
            for b in &twelve[i + 1..] {
                assert!(
                    (a[0] - b[0]).abs() + (a[2] - b[2]).abs() >= 2.0,
                    "{a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn the_cells_under_a_player_are_those_its_feet_cover() {
        let centre = |x: f32, feet: f32, z: f32| [x, feet + PLAYER_HEIGHT / 2.0, z];
        assert_eq!(cells_under(centre(0.5, 51.0, 0.5)), vec![[0, 50, 0]]);
        let mut edge = cells_under(centre(1.0, 51.0, -3.0));
        edge.sort();
        assert_eq!(
            edge,
            vec![[0, 50, -4], [0, 50, -3], [1, 50, -4], [1, 50, -3]]
        );
    }

    #[test]
    fn a_player_is_on_a_floor_until_it_falls_below_the_last() {
        let centre = |feet: f32| [0.5, feet + PLAYER_HEIGHT / 2.0, 0.5];
        assert_eq!(floor_of(centre(51.0)), Some(1));
        assert_eq!(floor_of(centre(45.0)), Some(2));
        assert_eq!(floor_of(centre(27.0)), Some(3));
        assert_eq!(floor_of(centre(20.0)), None);
        assert!(!is_out(centre(27.0)));
        assert!(!is_out(centre(ELIMINATION_Y)));
        assert!(is_out(centre(ELIMINATION_Y - 1.0)));
    }

    #[test]
    fn the_floors_are_smaller_for_two_and_fall_one_after_another() {
        assert_eq!(radius_for(2), 8);
        assert_eq!(radius_for(4), 11);
        assert_eq!(radius_for(12), FLOOR_RADIUS);
        assert!(on_ring(8, 0, 8) && !on_ring(7, 0, 8) && on_ring(0, 0, 0));
        for x in -8..=8 {
            for z in -8..=8 {
                let rings = (0..=8).filter(|&r| on_ring(x, z, r)).count();
                assert_eq!(rings, usize::from(on_disk_of(x, z, 8)), "({x}, {z})");
            }
        }
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(3), Mode::Melee);
        for mode in [Mode::Duel, Mode::Melee] {
            let cap = mode.cap_secs() * 20;
            let top = collapse_ticks(mode, 0).unwrap();
            let second = collapse_ticks(mode, 1).unwrap();
            assert!(COLLAPSE_WARN_SECS * 20 < top && top < second && second < cap);
            assert_eq!(collapse_ticks(mode, 2), None, "the last floor stays");
        }
        assert_eq!(Mode::Duel.cap_secs(), 90);
        assert_eq!(collapse_ticks(Mode::Duel, 0), Some(30 * 20));
    }

    #[test]
    fn each_round_draws_its_hazard_and_its_modifier() {
        let mut orders = Vec::new();
        for seed in 0..60 {
            let mut rng = Rng(seed);
            let order = hazards(&mut rng);
            for hazard in Hazard::ALL {
                assert!(order.contains(&hazard), "each once: {order:?}");
            }
            if !orders.contains(&order) {
                orders.push(order);
            }
            let first = modifier(&mut rng, None);
            let second = modifier(&mut rng, Some(first));
            assert_ne!(first, second, "never twice in a row");
            assert_eq!(modifier(&mut rng, Some(second)), first);
        }
        assert_eq!(orders.len(), 6, "every order comes");
        for hazard in Hazard::ALL {
            assert!(hazard.key().starts_with("floor.hazard."));
        }
        // a rocket goes up, and along toward the block aimed at
        assert_eq!(rocket([0.5, 51.0, 0.5], None), [0.0, ROCKET_UP, 0.0]);
        let [x, y, z] = rocket([0.5, 51.0, 0.5], Some([4, 50, 0]));
        assert_eq!((x, y, z), (ROCKET_ALONG, ROCKET_UP, 0.0));
    }

    #[test]
    fn a_patch_colours_then_falls() {
        assert_eq!(patch_stage(0), Some(0));
        assert_eq!(patch_stage(PATCH_STAGE_TICKS), Some(1));
        assert_eq!(patch_stage(3 * PATCH_STAGE_TICKS - 1), Some(2));
        assert_eq!(patch_stage(3 * PATCH_STAGE_TICKS), None);
        assert!(patch_every(0) > patch_every(90 * 20), "more and more often");
    }

    #[test]
    fn a_wall_sweeps_a_floor_and_pushes_who_it_catches_but_through_its_hole() {
        let radius = 8;
        for seed in 0..50 {
            let gap = Sweep::random_gap(&mut Rng(seed), radius);
            // the whole hole is over the floor where the wall meets the middle
            assert!(gap > -radius && gap + WALL_GAP - 1 < radius, "{gap}");
        }
        let mut sweep = Sweep::new(0, 1, -1, radius);
        assert!(sweep.cells(radius).is_empty(), "it comes from off the edge");
        let mut steps = 0;
        while !sweep.gone(radius) {
            sweep.advance();
            steps += 1;
            assert!(sweep
                .cells(radius)
                .iter()
                .all(|&[x, _, _]| !(-1..2).contains(&x)));
        }
        assert_eq!(steps, 2 * radius + 3, "it crosses the floor and leaves it");
        let sweep = Sweep {
            floor: 0,
            z: 2,
            dir: 1,
            gap: -1,
        };
        let cells = sweep.cells(radius);
        assert!(cells.contains(&[5, FLOORS[0] + 1, 2]) && cells.contains(&[5, FLOORS[0] + 3, 2]));
        assert!(!cells.iter().any(|&[_, y, _]| y > FLOORS[0] + WALL_HEIGHT));
        let feet = |x: f32, z: f32| [x, FLOORS[0] as f32 + 1.0, z];
        assert_eq!(sweep.push(feet(5.5, 2.5)), Some(3.41));
        assert_eq!(
            sweep.push(feet(5.5, 1.7)),
            Some(3.41),
            "the edge of its box"
        );
        assert_eq!(sweep.push(feet(5.5, 1.5)), None, "just before it");
        assert_eq!(sweep.push(feet(0.5, 2.5)), None, "in the hole");
        assert_eq!(sweep.push(feet(-1.2, 2.5)), Some(3.41), "half in the hole");
        assert_eq!(
            sweep.push([5.5, FLOORS[1] as f32 + 1.0, 2.5]),
            None,
            "another floor"
        );
        let back = Sweep { dir: -1, ..sweep };
        assert_eq!(back.push(feet(5.5, 2.5)), Some(1.59));
    }

    #[test]
    fn an_ember_falls_hurts_and_breaks_the_floor() {
        let mut ember = Ember::new(3, -2, 1);
        assert_eq!(ember.y, FLOORS[1] + EMBER_START);
        assert!(EMBER_START < FLOORS[0] - FLOORS[1], "under the floor above");
        let mut falls = 0;
        while !ember.fall() {
            falls += 1;
        }
        assert_eq!(falls, EMBER_START - 2);
        assert_eq!(ember.y, FLOORS[1] + 1);
        let feet = |x: f32, z: f32| [x, FLOORS[1] as f32 + 1.0, z];
        assert!(ember.hits(feet(3.5, -1.5)));
        assert!(!ember.hits(feet(5.5, -1.5)));
        assert!(ember.caught(feet(4.9, -1.5)));
        assert!(!ember.caught(feet(5.5, -1.5)));
        assert!(
            !ember.caught([3.5, FLOORS[0] as f32 + 1.0, -1.5]),
            "another floor"
        );
        assert!(ember.blast().contains(&[3, FLOORS[1], -2]));
        assert!(ember.blast().contains(&[4, FLOORS[1], -2]));
        assert!(ember_every(0) > ember_every(90 * 20));
    }

    #[test]
    fn the_points_count_the_seconds_up_and_the_rounds_won() {
        let (mut ann, mut bob) = (Score::default(), Score::default());
        assert_eq!(ann.add_round(61 * 20, true), 61 + WIN_BONUS);
        assert_eq!(bob.add_round(60 * 20 + 19, false), 60);
        assert_eq!(placements(&[ann, bob]), [1, 2]);
        // a narrow loss still counts: Bob wins the next two, narrowly
        ann.add_round(40 * 20, false);
        bob.add_round(41 * 20, true);
        bob.add_round(30 * 20, true);
        ann.add_round(29 * 20, false);
        assert_eq!((ann.points, bob.points), (160, 191));
        assert_eq!(placements(&[ann, bob]), [2, 1]);
        assert_eq!((ann.wins, bob.wins), (1, 2));
        // the same points: the longest up first
        let a = Score {
            points: 10,
            wins: 0,
            survived_ticks: 201,
        };
        let b = Score {
            survived_ticks: 200,
            ..a
        };
        assert_eq!(placements(&[a, b]), [1, 2]);
        assert_eq!(placements(&[a, a]), [1, 1]);
        assert!(won(1, &[1, 2]));
        assert!(!won(1, &[1, 1]), "a draw is no one's victory");
    }

    #[test]
    fn the_side_panel_shows_the_round_and_ranks_the_players() {
        let row = |name: &str, out, points, floor| Row {
            name: name.into(),
            out,
            score: Score {
                points,
                wins: 0,
                survived_ticks: 0,
            },
            floor,
        };
        let panel = Panel {
            round: 1,
            left_secs: Some(65),
            hazard: Hazard::Walls,
            modifier: Modifier::LowGravity,
        };
        let rows = [row("Ann", false, 40, Some(2)), row("Bob", true, 75, None)];
        assert_eq!(
            sidebar(Mode::Duel, panel, &rows, Viewer::On(Some(2))),
            [
                lang("floor.sidebar.round_left", &["2", "3", "1:05"]),
                lang("floor.sidebar.hazard", &["floor.sidebar.hazard.walls"]),
                lang(
                    "floor.sidebar.modifier",
                    &["floor.sidebar.modifier.low_gravity"]
                ),
                lang("floor.sidebar.standing", &["1", "2"]),
                String::new(),
                lang("floor.sidebar.header", &[]),
                "{grey}Bob                 {/}    75     x".to_string(),
                "{ember}Ann                 {/}    40     2".to_string(),
                String::new(),
                lang("floor.sidebar.you", &["2", "3"]),
            ]
        );
        // between two rounds, no time left to show
        let over = Panel {
            left_secs: None,
            ..panel
        };
        assert_eq!(
            sidebar(Mode::Duel, over, &rows, Viewer::Spectating)[0],
            lang("floor.sidebar.round", &["2", "3"])
        );
        let many: Vec<Row> = (0..12)
            .map(|i| {
                row(
                    &format!("a_very_long_player_name_{i}"),
                    i % 3 == 0,
                    i,
                    Some(1),
                )
            })
            .collect();
        let lines = sidebar(Mode::Melee, panel, &many, Viewer::Spectating);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(
            lines.contains(&lang("minigame.sidebar.more", &["6"])),
            "{lines:?}"
        );
        let shown = |line: &str| {
            ["{grey}", "{ember}", "{frost}", "{red}", "{gold}", "{/}"]
                .iter()
                .fold(line.to_string(), |text, tag| text.replace(tag, ""))
                .chars()
                .count()
        };
        // a line of the lang files is cut by each client once translated
        assert!(
            lines
                .iter()
                .filter(|line| !line.starts_with('\u{1F}'))
                .all(|line| shown(line) <= 40),
            "{lines:?}"
        );
        assert_eq!(lines.last().unwrap(), &lang("minigame.spectating", &[]));
        assert_eq!(
            sidebar(Mode::Melee, panel, &rows, Viewer::On(None))
                .last()
                .unwrap(),
            &lang("floor.sidebar.falling", &[])
        );
    }
}
