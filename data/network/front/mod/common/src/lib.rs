//! The map of The Front and its rules, shared by its worldgen and its gameplay: a square of ground
//! floating over the void inside low glass walls, its west half Braise (ember orange) and its east
//! half Givre (frost cyan), with a few pillars of basalt to hide behind; the balls the players
//! throw, their flight and the splash that paints the ground where they land; the share of the
//! ground each side holds, which is the score; and the side panel.
//!
//! A cell `(x, z)` of the ground is Braise's at the start when `x < 0`, Givre's when `x >= 0`.
//! The map is symmetric across that line: the cell `(x, z)` mirrors `(-1 - x, -1 - z)`.
//!
//! A plain library with no import of the game, tested natively: its tests check the ground and
//! its count, the splashes, and the flight of a ball against the floor, the pillars and the
//! players.

use serde::{Deserialize, Serialize};

/// The height of the ground, the block the players stand on: the height a new player of a void
/// world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The half side of the widest map, which the worldgen leaves room for: the ground is the cells
/// `-half..half` on both axes (`half_for`).
pub const MAX_HALF: i32 = 18;
/// The height of the glass walls around the ground, and of the pillars, over the ground.
pub const WALL_HEIGHT: i32 = 3;
pub const PILLAR_HEIGHT: i32 = 2;

/// The centre of the glass gallery, on z: south of the map, where the players wait and the
/// spectators watch.
pub const GALLERY_Z: i32 = MAX_HALF + 7;
/// The half side of the gallery's floor.
pub const GALLERY_HALF: i32 = 4;
/// The height of the gallery's floor, over the ground, to see it from above.
pub const GALLERY_Y: i32 = FLOOR_Y + 5;
/// The height of the gallery's walls, over its floor.
pub const GALLERY_WALL: i32 = 2;
/// Where the players wait for the game, and the spectators watch from: their feet, in the
/// gallery.
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, GALLERY_Z as f32 + 0.5];

/// Feet under this height fell off the map: the player goes back to its start.
pub const FALL_Y: f32 = (FLOOR_Y - 5) as f32;
/// The box of a player (`shared::players::PLAYER_HEIGHT`, half of `PLAYER_WIDTH`), and the
/// height of its eyes over the centre of its box (`shared::players::constants::EYE_HEIGHT`).
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const PLAYER_HALF_WIDTH: f32 = 0.4;
pub const EYE_HEIGHT: f32 = 0.8;

/// The length of a round, and its last seconds, where the ground a ball takes counts double.
pub const ROUND_SECS: u64 = 180;
pub const DOUBLE_SECS: u64 = 30;
/// The gap, in points of the share of the ground, that puts the front of the side behind in
/// peril, and the gap under which the alert may sound again.
pub const PERIL_GAP: u32 = 10;
pub const PERIL_CLEAR_GAP: u32 = 5;
/// The seconds between a round's start and the go (from the second round on), and between two
/// rounds.
pub const READY_SECS: u64 = 3;
pub const BETWEEN_SECS: u64 = 5;
/// A duel is the best of three rounds: two won take it.
pub const DUEL_ROUNDS: u32 = 3;
pub const DUEL_WINS: u32 = 2;

/// The speed of a ball as it leaves the hand, in blocks a tick, and the pull of its fall, in
/// blocks a tick each tick: thrown 30 degrees up, it lands about 28 blocks away.
pub const BALL_SPEED: f32 = 1.1;
pub const GRAVITY: f32 = 0.04;
/// The ticks a ball flies at most before it is lost.
pub const BALL_TICKS: u32 = 60;
/// The radius of a ball, against the players' boxes.
pub const BALL_RADIUS: f32 = 0.25;
/// The radius of the ground a ball paints where it lands, around the cell it lands in.
pub const SPLASH: f32 = 2.5;
/// The knock back of a ball on a player of the other side: along the ball's way, and up, in
/// blocks a second (`players::launch`).
pub const KNOCK: f32 = 9.0;
pub const KNOCK_UP: f32 = 6.0;
/// The ticks between two throws of a player whose side is not outnumbered.
pub const THROW_TICKS: u32 = 8;

const TICKS_PER_SECOND: u64 = 20;

/// The blocks of the map: the ground of each side, the ground a side took while it counts
/// double, a ball in flight, the pillars and the walls.
pub const GROUND_BLOCKS: [&str; 2] = ["orange_concrete", "light_blue_concrete"];
pub const DOUBLE_BLOCKS: [&str; 2] = ["yellow_concrete", "white_concrete"];
pub const BALL_BLOCKS: [&str; 2] = ["magma", "ice"];
pub const PILLAR_BLOCK: &str = "polished_basalt";
pub const WALL_BLOCK: &str = "glass";
/// The balls of the sides: the ember ball melts frost into Braise, the frost ball puts out the
/// ember into Givre.
pub const BALL_ITEMS: [&str; 2] = ["mother_ember", "snowball"];

/// The colour tags of the sides in the side panel and the action bar, and their names.
pub const SIDE_TAGS: [&str; 2] = ["{ember}", "{frost}"];
pub const SIDE_NAMES: [&str; 2] = ["Braise", "Givre"];

/// The game, by its players at the start: two, a duel in the best of three rounds; more, two
/// teams in a single round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Duel,
    Teams,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        if players <= 2 {
            Mode::Duel
        } else {
            Mode::Teams
        }
    }

    /// The rounds the game lasts at most, and the rounds a side must win to take it.
    pub fn rounds(self) -> u32 {
        match self {
            Mode::Duel => DUEL_ROUNDS,
            Mode::Teams => 1,
        }
    }

    pub fn wins_needed(self) -> u32 {
        match self {
            Mode::Duel => DUEL_WINS,
            Mode::Teams => 1,
        }
    }
}

/// The half side of the ground for `players`: 24 blocks across for two, 30 for three or four, 36
/// for more.
pub fn half_for(players: usize) -> i32 {
    match players {
        0..=2 => 12,
        3..=4 => 15,
        _ => MAX_HALF,
    }
}

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The ground of a side.
    Ground(usize),
    /// A pillar, from the ground up: cover, and no one's ground.
    Pillar,
    /// The glass walls around the ground, and the gallery.
    Glass,
}

/// The side whose ground the column `x` is at the start.
pub fn side_of(x: i32) -> usize {
    usize::from(x >= 0)
}

/// Whether the column `(x, z)` is on the ground of `half`.
pub fn in_ground(x: i32, z: i32, half: i32) -> bool {
    (-half..half).contains(&x) && (-half..half).contains(&z)
}

/// Whether the column `(x, z)` is a pillar of the map of `half`: six of two by two, one on each
/// quarter and two on the line between the sides, at its ends.
pub fn pillar(x: i32, z: i32, half: i32) -> bool {
    let q = half / 3;
    let corners = [(-q, -q), (-q, q), (q, -q), (q, q), (0, -2 * q), (0, 2 * q)];
    corners
        .iter()
        .any(|&(cx, cz)| (cx - 1..=cx).contains(&x) && (cz - 1..=cz).contains(&z))
}

/// What the map of `half` holds at `(x, y, z)`: the ground, its pillars and its walls.
pub fn arena(x: i32, y: i32, z: i32, half: i32) -> Cell {
    let around = -half - 1..=half;
    let ring = ((x == -half - 1 || x == half) && around.contains(&z))
        || ((z == -half - 1 || z == half) && around.contains(&x));
    if ring && (FLOOR_Y..=FLOOR_Y + WALL_HEIGHT).contains(&y) {
        return Cell::Glass;
    }
    if !in_ground(x, z, half) {
        return Cell::Air;
    }
    if pillar(x, z, half) && (FLOOR_Y..=FLOOR_Y + PILLAR_HEIGHT).contains(&y) {
        return Cell::Pillar;
    }
    if y == FLOOR_Y {
        return Cell::Ground(side_of(x));
    }
    Cell::Air
}

/// What the map, as the worldgen lays it, holds at `(x, y, z)`: the map of two and the
/// gallery.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let (gx, gz) = (x.abs(), (z - GALLERY_Z).abs());
    if gx <= GALLERY_HALF && gz <= GALLERY_HALF {
        let wall = gx == GALLERY_HALF || gz == GALLERY_HALF;
        if y == GALLERY_Y || (wall && y > GALLERY_Y && y <= GALLERY_Y + GALLERY_WALL) {
            return Cell::Glass;
        }
    }
    arena(x, y, z, half_for(2))
}

/// The box of blocks the map fills at its widest, corners included: the worldgen's region, and
/// what the game clears before it lays the map of its players.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-MAX_HALF - 1, FLOOR_Y, -MAX_HALF - 1],
        [MAX_HALF, GALLERY_Y + GALLERY_WALL, GALLERY_Z + GALLERY_HALF],
    )
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (FLOOR_Y..=GALLERY_Y + GALLERY_WALL)
        .rev()
        .find(|&y| cell(x, y, z) != Cell::Air)
}

/// Whether feet at `feet` fell off the map.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// Where player `index` of the `count` of `side` starts on the map of `half`: its feet, in the
/// middle of a cell near its side's wall, and the yaw that looks at the other side (degrees, 0
/// toward -z, 90 toward -x, as `players::teleport_facing` takes it).
pub fn start(side: usize, index: usize, count: usize, half: i32) -> ([f32; 3], f32) {
    let x = if side == 0 { -half + 2 } else { half - 3 };
    let spacing = (2 * half - 4) as f32 / count.max(1) as f32;
    let spacing = spacing.min(3.0);
    let across = (index as f32 - (count.max(1) - 1) as f32 / 2.0) * spacing;
    let z = across.floor() as i32;
    let yaw = if side == 0 { 270.0 } else { 90.0 };
    ([x as f32 + 0.5, (FLOOR_Y + 1) as f32, z as f32 + 0.5], yaw)
}

/// A cell of the ground: whose it is, and whether it counts double (a side took it in the last
/// seconds of a round).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    pub side: usize,
    pub double: bool,
}

impl Tile {
    /// What the cell counts for its side.
    pub fn weight(self) -> u32 {
        if self.double {
            2
        } else {
            1
        }
    }
}

/// The ground of a map: each cell's side, and whether it counts double; none under a pillar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ground {
    pub half: i32,
    tiles: Vec<Option<Tile>>,
}

impl Ground {
    /// The ground of the map of `half` at the start: the west half Braise's, the east half
    /// Givre's.
    pub fn new(half: i32) -> Self {
        let side = (2 * half) as usize;
        let mut tiles = Vec::with_capacity(side * side);
        for x in -half..half {
            for z in -half..half {
                tiles.push((!pillar(x, z, half)).then_some(Tile {
                    side: side_of(x),
                    double: false,
                }));
            }
        }
        Ground { half, tiles }
    }

    fn index(&self, x: i32, z: i32) -> Option<usize> {
        in_ground(x, z, self.half)
            .then(|| ((x + self.half) * 2 * self.half + (z + self.half)) as usize)
    }

    /// The tile of the cell `(x, z)`, if it is one of the ground.
    pub fn get(&self, x: i32, z: i32) -> Option<Tile> {
        self.index(x, z).and_then(|i| self.tiles[i])
    }

    /// Every tile, with its cell.
    pub fn tiles(&self) -> impl Iterator<Item = (i32, i32, Tile)> + '_ {
        let half = self.half;
        self.tiles.iter().enumerate().filter_map(move |(i, tile)| {
            let i = i as i32;
            tile.map(|tile| (i / (2 * half) - half, i % (2 * half) - half, tile))
        })
    }

    /// A ball of `side` lands at `at` (a point of the world, on x and z): the cells of the
    /// splash that were the other side's become `side`'s, counting double when `double`. The
    /// cells it changed, with their new tile.
    pub fn paint(&mut self, at: [f32; 2], side: usize, double: bool) -> Vec<(i32, i32, Tile)> {
        let mut changed = Vec::new();
        for (x, z) in splash(at, self.half) {
            let Some(i) = self.index(x, z) else {
                continue;
            };
            if let Some(tile) = self.tiles[i].filter(|tile| tile.side != side) {
                let new = Tile { side, double };
                debug_assert_ne!(tile, new);
                self.tiles[i] = Some(new);
                changed.push((x, z, new));
            }
        }
        changed
    }

    /// What the ground of each side counts: a cell for one, two for one taken in the last
    /// seconds.
    pub fn weights(&self) -> [u32; 2] {
        let mut weights = [0; 2];
        for tile in self.tiles.iter().flatten() {
            weights[tile.side] += tile.weight();
        }
        weights
    }

    /// The share of the ground of each side, in percent, rounded so that both make 100.
    pub fn percents(&self) -> [u32; 2] {
        let [braise, givre] = self.weights();
        let total = (braise + givre).max(1);
        let first = (braise * 100 + total / 2) / total;
        [first, 100 - first]
    }
}

/// The cells of the ground of `half` a ball landing at `at` (a point of the world, on x and z)
/// paints: those whose centre is within `SPLASH` of it, pillars left out.
pub fn splash(at: [f32; 2], half: i32) -> Vec<(i32, i32)> {
    let reach = SPLASH.ceil() as i32 + 1;
    let (cx, cz) = (at[0].floor() as i32, at[1].floor() as i32);
    let mut cells = Vec::new();
    for x in cx - reach..=cx + reach {
        for z in cz - reach..=cz + reach {
            let (dx, dz) = (x as f32 + 0.5 - at[0], z as f32 + 0.5 - at[1]);
            if dx * dx + dz * dz <= SPLASH * SPLASH && in_ground(x, z, half) && !pillar(x, z, half)
            {
                cells.push((x, z));
            }
        }
    }
    cells
}

/// Whether a solid block of the map of `half` fills the cell of the point `p`.
pub fn solid(p: [f32; 3], half: i32) -> bool {
    let [x, y, z] = cell_of(p);
    arena(x, y, z, half) != Cell::Air
}

/// The cell the point `p` is in.
pub fn cell_of(p: [f32; 3]) -> [i32; 3] {
    [
        p[0].floor() as i32,
        p[1].floor() as i32,
        p[2].floor() as i32,
    ]
}

/// A player as a ball sees it: its side and the centre of its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub side: usize,
    pub centre: [f32; 3],
}

/// Whether a ball at `p` touches the box of a player whose centre is `centre`.
pub fn touches(p: [f32; 3], centre: [f32; 3]) -> bool {
    let wide = PLAYER_HALF_WIDTH + BALL_RADIUS;
    let high = PLAYER_HEIGHT / 2.0 + BALL_RADIUS;
    (p[0] - centre[0]).abs() <= wide
        && (p[2] - centre[2]).abs() <= wide
        && (p[1] - centre[1]).abs() <= high
}

/// What a ball did in a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flight {
    /// It flies on.
    Flying,
    /// It landed at the point given, on the ground, a pillar or a wall.
    Landed([f32; 3]),
    /// It hit the player of `bodies` given.
    Hit(usize),
    /// It fell into the void, or flew too long.
    Lost,
}

/// A ball in flight.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ball {
    pub side: usize,
    /// Where it is, and its velocity, in blocks a tick.
    pub at: [f32; 3],
    pub velocity: [f32; 3],
    /// The ticks it flew.
    pub age: u32,
}

impl Ball {
    /// A ball of `side` thrown from eyes at `eyes` toward `look` (any length).
    pub fn thrown(side: usize, eyes: [f32; 3], look: [f32; 3]) -> Ball {
        let length = (look[0] * look[0] + look[1] * look[1] + look[2] * look[2]).sqrt();
        let dir = if length > 1e-4 {
            look.map(|c| c / length)
        } else {
            [0.0, 0.0, -1.0]
        };
        Ball {
            side,
            at: [
                eyes[0] + dir[0] * 0.3,
                eyes[1] + dir[1] * 0.3,
                eyes[2] + dir[2] * 0.3,
            ],
            velocity: dir.map(|c| c * BALL_SPEED),
            age: 0,
        }
    }

    /// The ball flies a tick on the map of `half`, by steps of at most a quarter of a block: it
    /// hits the first player of the other side of `bodies` it touches, or lands on the first
    /// solid cell it meets, and else falls a little more.
    pub fn step(&mut self, half: i32, bodies: &[Body]) -> Flight {
        let speed = self.velocity.iter().map(|c| c * c).sum::<f32>().sqrt();
        let steps = (speed / 0.25).ceil().max(1.0) as u32;
        for _ in 0..steps {
            let next = [
                self.at[0] + self.velocity[0] / steps as f32,
                self.at[1] + self.velocity[1] / steps as f32,
                self.at[2] + self.velocity[2] / steps as f32,
            ];
            if let Some(index) = bodies
                .iter()
                .position(|body| body.side != self.side && touches(next, body.centre))
            {
                self.at = next;
                return Flight::Hit(index);
            }
            if solid(next, half) {
                return Flight::Landed(next);
            }
            self.at = next;
        }
        self.velocity[1] -= GRAVITY;
        self.age += 1;
        if self.at[1] < FALL_Y || self.age >= BALL_TICKS {
            return Flight::Lost;
        }
        Flight::Flying
    }

    /// The way a player it hits is knocked: along its way, and up, in blocks a second.
    pub fn knock(&self) -> [f32; 3] {
        let [x, _, z] = self.velocity;
        let length = (x * x + z * z).sqrt().max(1e-4);
        [x / length * KNOCK, KNOCK_UP, z / length * KNOCK]
    }
}

/// The ticks between two throws of a player whose side has `own` players against `other`: a side
/// outnumbered throws faster, in proportion.
pub fn throw_ticks(own: usize, other: usize) -> u32 {
    let most = own.max(other).max(1) as u32;
    (THROW_TICKS * own.max(1) as u32 / most).max(3)
}

/// The ticks left of a round `elapsed` ticks in.
pub fn left_ticks(elapsed: u64) -> u64 {
    (ROUND_SECS * TICKS_PER_SECOND).saturating_sub(elapsed)
}

/// Whether the ground taken `elapsed` ticks into a round counts double: its last `DOUBLE_SECS`.
pub fn double(elapsed: u64) -> bool {
    left_ticks(elapsed) <= DOUBLE_SECS * TICKS_PER_SECOND
}

/// The side behind by `PERIL_GAP` or more, and by how much, for the shares `percents`.
pub fn in_peril(percents: [u32; 2]) -> Option<(usize, u32)> {
    let gap = percents[0].abs_diff(percents[1]);
    (gap >= PERIL_GAP).then(|| (usize::from(percents[1] < percents[0]), gap))
}

/// The side that wins a round over at the shares `percents`: the one with more ground, none
/// when they hold as much.
pub fn round_winner(percents: [u32; 2]) -> Option<usize> {
    match percents[0].cmp(&percents[1]) {
        std::cmp::Ordering::Greater => Some(0),
        std::cmp::Ordering::Less => Some(1),
        std::cmp::Ordering::Equal => None,
    }
}

/// Whether the game of `mode` is over after `played` rounds, the rounds won by each side `wins`.
pub fn decided(mode: Mode, played: u32, wins: [u32; 2]) -> bool {
    played >= mode.rounds() || wins.iter().any(|&won| won >= mode.wins_needed())
}

/// The places of the two sides by their keys (the rounds won), 1 for the more, a tie sharing it.
pub fn placements(keys: [u32; 2]) -> [u32; 2] {
    [
        1 + u32::from(keys[1] > keys[0]),
        1 + u32::from(keys[0] > keys[1]),
    ]
}

/// Whether the side of place `placement` among `placements` won the game: first, and alone.
pub fn won(placement: u32, placements: [u32; 2]) -> bool {
    placement == 1 && placements.iter().filter(|&&p| p == 1).count() == 1
}

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub side: usize,
    /// The cells it took, and the players of the other side its balls hit, in the game.
    pub painted: u32,
    pub hits: u32,
}

/// The state of the game the side panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub mode: Mode,
    /// The round, 0 for the first.
    pub round: u32,
    /// The rounds won by each side, and the share of the ground of each.
    pub wins: [u32; 2],
    pub percents: [u32; 2],
    /// The ticks left of the round.
    pub left: u64,
}

/// `ticks` as `m:ss`.
fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The side panel: the round, the share of the ground of each side, the time left (and the
/// double), then the players and the viewer's side (`None` for a spectator). The kit cuts a line
/// at 40 characters, its colour tags counted: each line fits with them.
pub fn sidebar(panel: &Panel, rows: &[Row], viewer: Option<usize>) -> Vec<String> {
    let mut lines = vec![match panel.mode {
        Mode::Duel => format!(
            "Round {}, best of {DUEL_ROUNDS}: {{ember}}{}{{/}}-{{frost}}{}",
            panel.round + 1,
            panel.wins[0],
            panel.wins[1]
        ),
        Mode::Teams => "One round: hold the most ground".to_string(),
    }];
    lines.push(format!(
        "{{ember}}{} {}%{{/}} - {{frost}}{}% {}",
        SIDE_NAMES[0], panel.percents[0], panel.percents[1], SIDE_NAMES[1],
    ));
    lines.push(if panel.left <= DOUBLE_SECS * TICKS_PER_SECOND {
        format!("Time left: {} {{gold}}ground x2!", clock(panel.left))
    } else {
        format!("Time left: {}", clock(panel.left))
    });
    lines.push(String::new());
    lines.push(format!("{:<14}{:>8}{:>6}", "Player", "Painted", "Hits"));
    for row in rows.iter().take(8) {
        let name: String = row.name.chars().take(13).collect();
        let tag = SIDE_TAGS[row.side % 2];
        lines.push(format!(
            "{tag}{name:<14}{{/}}{:>8}{:>6}",
            row.painted, row.hits
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => {
            let side = rows[index].side % 2;
            format!("You: {}{}", SIDE_TAGS[side], SIDE_NAMES[side])
        }
        None => "Spectating".to_string(),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_is_split_in_two_halves_walled_in_glass_with_pillars() {
        for players in [2, 3, 4, 5, 8] {
            let half = half_for(players);
            assert!(half <= MAX_HALF);
            assert_eq!(arena(-1, FLOOR_Y, 1, half), Cell::Ground(0));
            assert_eq!(arena(0, FLOOR_Y, 1, half), Cell::Ground(1));
            assert_eq!(arena(-half, FLOOR_Y, -half, half), Cell::Ground(0));
            assert_eq!(arena(half - 1, FLOOR_Y, half - 1, half), Cell::Ground(1));
            assert_eq!(arena(half, FLOOR_Y, 0, half), Cell::Glass);
            assert_eq!(
                arena(-half - 1, FLOOR_Y + WALL_HEIGHT, 0, half),
                Cell::Glass
            );
            assert_eq!(arena(0, FLOOR_Y + WALL_HEIGHT + 1, half, half), Cell::Air);
            assert_eq!(arena(half + 1, FLOOR_Y, 0, half), Cell::Air);
            assert_eq!(arena(6, FLOOR_Y + 1, 1, half), Cell::Air);
            // the map mirrors itself across the line between the sides
            for x in -half - 2..half + 2 {
                for z in -half - 2..half + 2 {
                    for y in FLOOR_Y - 1..=FLOOR_Y + WALL_HEIGHT + 1 {
                        let (a, b) = (arena(x, y, z, half), arena(-1 - x, y, -1 - z, half));
                        match (a, b) {
                            (Cell::Ground(s), Cell::Ground(t)) => assert_eq!(s, 1 - t),
                            _ => assert_eq!(a, b, "({x}, {y}, {z}) of {half}"),
                        }
                    }
                }
            }
            let pillars = (-half..half)
                .flat_map(|x| (-half..half).map(move |z| (x, z)))
                .filter(|&(x, z)| pillar(x, z, half))
                .count();
            assert_eq!(pillars, 24, "six of two by two");
        }
        assert_eq!(cell(0, GALLERY_Y, GALLERY_Z), Cell::Glass, "the gallery");
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(cell(x as i32, y as i32, z as i32), Cell::Air);
        assert!(
            GALLERY_Z - GALLERY_HALF > MAX_HALF + 1,
            "apart from the map"
        );
        assert_eq!(surface(-5, 1), Some(FLOOR_Y));
        assert_eq!(surface(-4, -4), Some(FLOOR_Y + PILLAR_HEIGHT));
        assert_eq!(surface(0, GALLERY_Z), Some(GALLERY_Y));
        assert_eq!(surface(40, 0), None);
    }

    #[test]
    fn the_map_fits_its_region() {
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0 - 3..=x1 + 3 {
            for z in z0 - 3..=z1 + 3 {
                for y in y0 - 3..=y1 + 3 {
                    let inside =
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                    if !inside {
                        assert_eq!(cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
                        assert_eq!(arena(x, y, z, MAX_HALF), Cell::Air, "({x}, {y}, {z})");
                    }
                }
            }
        }
    }

    #[test]
    fn each_side_starts_with_half_the_ground_and_paint_moves_the_count() {
        let mut ground = Ground::new(half_for(2));
        let cells = 24 * 24 - 24;
        assert_eq!(ground.weights(), [cells / 2, cells / 2]);
        assert_eq!(ground.percents(), [50, 50]);
        assert_eq!(ground.get(-1, 0).map(|t| t.side), Some(0));
        assert_eq!(ground.get(0, 0).map(|t| t.side), Some(1));
        assert_eq!(ground.get(-4, -4), None, "a pillar");
        assert_eq!(ground.get(12, 0), None, "past the ground");
        let tiles: Vec<_> = ground.tiles().collect();
        assert_eq!(tiles.len() as u32, cells);
        assert!(tiles.contains(&(
            -12,
            11,
            Tile {
                side: 0,
                double: false
            }
        )));

        // an ember ball on Givre's ground, far from the line: a disk of 21 cells
        let changed = ground.paint([6.5, 0.5], 0, false);
        assert_eq!(changed.len(), 21, "{changed:?}");
        assert!(changed.iter().all(|&(x, _, tile)| x >= 0 && tile.side == 0));
        assert_eq!(ground.weights(), [cells / 2 + 21, cells / 2 - 21]);
        assert_eq!(ground.percents(), [54, 46]);
        // the same again changes nothing; a frost ball on it gives it back
        assert!(ground.paint([6.5, 0.5], 0, false).is_empty());
        assert_eq!(ground.paint([6.5, 0.5], 1, false).len(), 21);
        assert_eq!(ground.percents(), [50, 50]);

        // on the line, a ball takes only the other side's half of its splash
        let changed = ground.paint([0.0, 0.5], 1, false);
        assert!(changed.iter().all(|&(x, _, _)| x < 0), "{changed:?}");
        assert_eq!(changed.len(), 11);

        // in the last seconds the ground taken counts double, for whoever holds it after
        let mut ground = Ground::new(half_for(2));
        let changed = ground.paint([6.5, 0.5], 0, true);
        assert!(changed.iter().all(|&(_, _, tile)| tile.double));
        assert_eq!(ground.weights(), [cells / 2 + 42, cells / 2 - 21]);
        ground.paint([6.5, 0.5], 1, true);
        assert_eq!(ground.weights(), [cells / 2, cells / 2 + 21]);
    }

    #[test]
    fn a_splash_is_a_disk_cut_by_the_walls_and_the_pillars() {
        let half = half_for(2);
        let disk = splash([0.5, 0.5], half);
        assert_eq!(disk.len(), 21);
        for &(x, z) in &disk {
            let (dx, dz) = (x as f32 + 0.5 - 0.5, z as f32 + 0.5 - 0.5);
            assert!(dx * dx + dz * dz <= SPLASH * SPLASH);
        }
        assert!(disk.contains(&(2, 0)) && disk.contains(&(-2, 1)) && !disk.contains(&(2, 2)));
        // in a corner a quarter is left
        let corner = splash([-11.5, -11.5], half);
        assert!(corner.iter().all(|&(x, z)| in_ground(x, z, half)));
        assert_eq!(corner.len(), 8);
        // a pillar takes no paint
        let near = splash([-3.5, -3.5], half);
        assert!(near.iter().all(|&(x, z)| !pillar(x, z, half)));
        assert!(near.len() < 21);
    }

    #[test]
    fn a_ball_flies_lands_and_hits_only_the_other_side() {
        let half = half_for(2);
        // thrown level from the eyes of a player at the west end, toward the east, along a lane
        // with no pillar: it lands on the ground some way off
        let eyes = [-9.5, (FLOOR_Y + 1) as f32 + 0.9 + EYE_HEIGHT, 1.5];
        let mut ball = Ball::thrown(0, eyes, [1.0, 0.0, 0.0]);
        let landed = loop {
            match ball.step(half, &[]) {
                Flight::Flying => continue,
                Flight::Landed(at) => break at,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(cell_of(landed)[1], FLOOR_Y, "{landed:?}");
        assert!((landed[0] - eyes[0]) > 8.0, "{landed:?}");
        // thrown 30 degrees up it goes about 28 blocks, on the widest map
        let (sin, cos) = 30f32.to_radians().sin_cos();
        let far = [-16.5, eyes[1], eyes[2]];
        let mut ball = Ball::thrown(0, far, [cos, sin, 0.0]);
        let landed = loop {
            match ball.step(MAX_HALF, &[]) {
                Flight::Flying => continue,
                Flight::Landed(at) => break at,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(cell_of(landed)[1], FLOOR_Y, "{landed:?}");
        let reach = landed[0] - far[0];
        assert!((24.0..32.0).contains(&reach), "{reach}");
        // on the map of two it flies over the far wall, and is lost
        let mut ball = Ball::thrown(0, eyes, [cos, sin, 0.0]);
        assert!((0..BALL_TICKS).any(|_| ball.step(half, &[]) == Flight::Lost));
        // the walls stop a lower one
        let mut ball = Ball::thrown(0, [5.5, eyes[1], 1.5], [1.0, 0.1, 0.0]);
        let landed = loop {
            match ball.step(half, &[]) {
                Flight::Flying => continue,
                Flight::Landed(at) => break at,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(cell_of(landed)[0], half, "{landed:?}");

        // a pillar stops it: thrown toward the pillar at (-5..=-4, -5..=-4)
        let mut ball = Ball::thrown(0, [-9.5, (FLOOR_Y + 2) as f32, -3.9], [1.0, 0.0, 0.0]);
        let landed = loop {
            match ball.step(half, &[]) {
                Flight::Flying => continue,
                Flight::Landed(at) => break at,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(cell_of(landed), [-5, FLOOR_Y + 1, -4]);

        // a player of its own side lets it through; one of the other is hit
        let centre = [-5.5, (FLOOR_Y + 1) as f32 + 0.9, 1.5];
        let friend = Body { side: 0, centre };
        let foe = Body { side: 1, centre };
        let mut ball = Ball::thrown(0, eyes, [1.0, 0.0, 0.0]);
        let hit = loop {
            match ball.step(half, &[friend, foe]) {
                Flight::Flying => continue,
                other => break other,
            }
        };
        assert_eq!(hit, Flight::Hit(1));
        let [x, up, z] = ball.knock();
        assert!(x > 8.0 && up == KNOCK_UP && z.abs() < 1e-3);
        let mut ball = Ball::thrown(0, eyes, [1.0, 0.0, 0.0]);
        assert!(!(0..40).any(|_| matches!(ball.step(half, &[friend]), Flight::Hit(_))));

        // thrown up into the sky over the wall it is lost
        let mut ball = Ball::thrown(1, [10.5, 70.0, 0.5], [1.0, 1.0, 0.0]);
        assert!((0..=BALL_TICKS).any(|_| ball.step(half, &[]) == Flight::Lost));
    }

    #[test]
    fn the_players_start_on_their_side_facing_the_other() {
        for players in 2..=8 {
            let half = half_for(players);
            let counts = [players.div_ceil(2), players / 2];
            let mut starts = Vec::new();
            for side in 0..2 {
                for index in 0..counts[side] {
                    let (feet, yaw) = start(side, index, counts[side], half);
                    let [x, y, z] = cell_of(feet);
                    assert_eq!(y, FLOOR_Y + 1);
                    assert_eq!(arena(x, FLOOR_Y, z, half), Cell::Ground(side), "{players}");
                    assert_eq!(arena(x, y, z, half), Cell::Air);
                    assert_eq!(yaw, if side == 0 { 270.0 } else { 90.0 });
                    starts.push(feet);
                }
            }
            for (i, a) in starts.iter().enumerate() {
                for b in &starts[i + 1..] {
                    assert!(
                        (a[0] - b[0]).abs() + (a[2] - b[2]).abs() >= 2.0,
                        "{a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_time_the_double_the_peril_and_the_scoring() {
        let second = TICKS_PER_SECOND;
        assert_eq!(left_ticks(0), ROUND_SECS * second);
        assert!(!double((ROUND_SECS - DOUBLE_SECS) * second - 1));
        assert!(double((ROUND_SECS - DOUBLE_SECS) * second));
        assert_eq!(left_ticks(ROUND_SECS * second + 5), 0);
        assert_eq!(in_peril([55, 45]), Some((1, 10)));
        assert_eq!(in_peril([40, 60]), Some((0, 20)));
        assert_eq!(in_peril([54, 46]), None);
        assert_eq!(round_winner([51, 49]), Some(0));
        assert_eq!(round_winner([50, 50]), None);
        assert!(!decided(Mode::Duel, 1, [1, 0]));
        assert!(decided(Mode::Duel, 2, [2, 0]));
        assert!(decided(Mode::Duel, 3, [1, 1]), "three rounds at most");
        assert!(decided(Mode::Teams, 1, [0, 0]));
        assert_eq!(placements([2, 1]), [1, 2]);
        assert_eq!(placements([1, 1]), [1, 1]);
        assert!(won(1, placements([2, 1])));
        assert!(!won(1, placements([1, 1])), "a draw is no one's victory");
        assert_eq!(throw_ticks(1, 1), THROW_TICKS);
        assert_eq!(throw_ticks(1, 2), THROW_TICKS / 2);
        assert_eq!(throw_ticks(2, 1), THROW_TICKS);
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(3), Mode::Teams);
    }

    #[test]
    fn the_side_panel_shows_the_ground_the_time_and_the_players() {
        let row = |name: &str, side, painted, hits| Row {
            name: name.into(),
            side,
            painted,
            hits,
        };
        let panel = Panel {
            mode: Mode::Duel,
            round: 1,
            wins: [1, 0],
            percents: [54, 46],
            left: 25 * TICKS_PER_SECOND,
        };
        let rows = [row("Ann", 0, 120, 3), row("Bob", 1, 80, 1)];
        let lines = sidebar(&panel, &rows, Some(1));
        assert_eq!(
            lines,
            [
                "Round 2, best of 3: {ember}1{/}-{frost}0",
                "{ember}Braise 54%{/} - {frost}46% Givre",
                "Time left: 0:25 {gold}ground x2!",
                "",
                "Player         Painted  Hits",
                "{ember}Ann           {/}     120     3",
                "{frost}Bob           {/}      80     1",
                "",
                "You: {frost}Givre",
            ]
        );
        assert!(
            lines.iter().all(|line| line.chars().count() <= 40),
            "{lines:?}"
        );
        let many: Vec<Row> = (0..8)
            .map(|i| row(&format!("a_very_long_player_name_{i}"), i % 2, 9999, 99))
            .collect();
        let panel = Panel {
            mode: Mode::Teams,
            left: 100 * TICKS_PER_SECOND,
            ..panel
        };
        let lines = sidebar(&panel, &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(
            lines.iter().all(|line| line.chars().count() <= 40),
            "{lines:?}"
        );
        assert_eq!(lines[2], "Time left: 1:40");
        assert_eq!(lines.last().unwrap(), "Spectating");
    }
}
