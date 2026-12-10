//! The map of The Wall, its walls and its rules, shared by its worldgen and its gameplay: a
//! platform floating over the void, which walls of blocks with holes sweep from end to end, one
//! wave after another, faster and faster; the glass gallery east of it, where the players wait
//! and those out watch; the holes of the walls (`Pattern`), the waves and their named traps
//! (`wave`), what a wall does to a player it meets (`contact`), and the scores, the ranking and
//! the side panel.
//!
//! A plain library with no import of the game, tested natively: its tests check that every wall
//! of every wave lets a player's box through, at every width of the platform.

use serde::{Deserialize, Serialize};

/// The height of the platform's top, the block the players stand on: the height a new player of
/// a void world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The half length of the platform, on z: it spans `-HALF_LENGTH..=HALF_LENGTH`, which the walls
/// sweep from end to end.
pub const HALF_LENGTH: i32 = 7;
/// The half width of the widest platform, on x, which the worldgen lays: the game narrows it to
/// `half_width` of its players at the start.
pub const MAX_HALF_WIDTH: i32 = 8;

/// The centre of the glass gallery, on x: east of the platform, out of the walls' way.
pub const GALLERY_X: i32 = MAX_HALF_WIDTH + 7;
/// The half side of the gallery's floor.
pub const GALLERY_HALF: i32 = 4;
/// The height of the gallery's floor, over the platform's, to see it from above.
pub const GALLERY_Y: i32 = FLOOR_Y + 3;
/// The height of the gallery's walls, over its floor.
pub const GALLERY_WALL: i32 = 2;
/// Where the players wait for the round, and those out watch from: their feet, in the gallery.
pub const WAITING_SPAWN: [f32; 3] = [GALLERY_X as f32 + 0.5, (GALLERY_Y + 1) as f32, 0.5];

/// Feet under this height fell off the platform: the player is out.
pub const FALL_Y: f32 = (FLOOR_Y - 6) as f32;

/// The rows of a wall, over the platform: from `FLOOR_Y + 1` to `FLOOR_Y + ROWS`, too high to be
/// jumped over.
pub const ROWS: usize = 4;
/// Half the width of a player's box (`shared::players::PLAYER_WIDTH`), and its height
/// (`PLAYER_HEIGHT`): sneaking does not make it lower.
pub const PLAYER_HALF_WIDTH: f32 = 0.4;
pub const PLAYER_HEIGHT: f32 = 1.8;

/// The rounds of a game of two or more; a game alone is one endless round.
pub const ROUNDS: u32 = 3;
/// The longest a round of two or more lasts: nobody wins it then.
pub const ROUND_CAP_SECS: u64 = 120;
/// The seconds between the start of a round and its first wall, and between two rounds.
pub const READY_SECS: u64 = 3;
pub const BETWEEN_SECS: u64 = 5;
/// The slices the second wall of the Double Blade follows the first by.
pub const BLADE_GAP: i32 = 6;
/// The slices the second of the twin walls follows the first by: closer than the Double Blade,
/// their doors nearer.
pub const TWIN_GAP: i32 = 4;
/// How fast a player sprints, in blocks a second (`shared::players::constants`), and the part
/// of it the doors of two walls in a row ask at most, from one to the other: room for a start
/// not made at once.
const SPRINT_SPEED: f32 = 6.5;
const SPRINT_SLACK: f32 = 0.8;
/// The real-time ticks the bars of the Portcullis take to drop from the top of its wall, where
/// they ride, into its door: a fifth of a second.
pub const BARS_DROP_TICKS: u64 = 12;
/// The Portcullis closes once its wall is this far past the platform's middle, on its way (a
/// negative one is before it).
pub const PORTCULLIS_Z: i32 = -2;

/// The half width of the platform for `players`: narrow for two, wider for more.
pub fn half_width(players: usize) -> i32 {
    match players {
        0..=2 => 4,
        3..=4 => 6,
        _ => MAX_HALF_WIDTH,
    }
}

/// The blocks of the map, the lanes and the walls (`Material::block`).
pub const FLOOR_BLOCK: &str = "white_concrete";
pub const TRIM_BLOCK: &str = "gray_concrete";
/// The step of a high gap, and the bottom of the trench of a low one.
pub const STEP_BLOCK: &str = "yellow_concrete";
pub const TRENCH_BLOCK: &str = "black_concrete";

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The top of the platform, and its edge.
    Floor,
    Trim,
    /// The floor and the walls of the gallery.
    Glass,
}

/// The platform of half width `half_width` at `(x, z)`, on `FLOOR_Y`: its floor, the edge
/// around it, or the void.
pub fn platform(x: i32, z: i32, half_width: i32) -> Cell {
    if x.abs() > half_width || z.abs() > HALF_LENGTH {
        Cell::Air
    } else if x.abs() == half_width || z.abs() == HALF_LENGTH {
        Cell::Trim
    } else {
        Cell::Floor
    }
}

/// What the map, as the worldgen lays it, holds at `(x, y, z)`: the widest platform and the
/// gallery.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let (gx, gz) = ((x - GALLERY_X).abs(), z.abs());
    if gx <= GALLERY_HALF && gz <= GALLERY_HALF {
        let wall = gx == GALLERY_HALF || gz == GALLERY_HALF;
        if y == GALLERY_Y || (wall && y > GALLERY_Y && y <= GALLERY_Y + GALLERY_WALL) {
            return Cell::Glass;
        }
    }
    if y == FLOOR_Y {
        return platform(x, z, MAX_HALF_WIDTH);
    }
    Cell::Air
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-MAX_HALF_WIDTH, FLOOR_Y, -HALF_LENGTH],
        [
            GALLERY_X + GALLERY_HALF,
            GALLERY_Y + GALLERY_WALL,
            HALF_LENGTH,
        ],
    )
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (FLOOR_Y..=GALLERY_Y + GALLERY_WALL)
        .rev()
        .find(|&y| cell(x, y, z) != Cell::Air)
}

/// Whether feet at `feet` fell off the platform.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// Where player `index` of `players` stands at the start of a round, its feet: across the middle
/// of the platform, apart.
pub fn start(index: usize, players: usize, half_width: i32) -> [f32; 3] {
    let width = (2 * half_width - 1) as f32;
    let x = -half_width as f32 + 1.0 + width * (index as f32 + 0.5) / players.max(1) as f32;
    [x, (FLOOR_Y + 1) as f32, 0.5]
}

/// The colours of the walls: Braise orange, Givre cyan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Material {
    Braise,
    Givre,
}

impl Material {
    /// The block a wall of this colour is made of.
    pub fn block(self) -> &'static str {
        match self {
            Material::Braise => "orange_concrete",
            Material::Givre => "light_blue_concrete",
        }
    }
}

/// What a wall lays along the platform, in some of its columns, for its hole: a trench to get
/// down into, or a step to get up on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lane {
    Trench,
    Step,
}

/// The holes of a wall, by the columns of its width (0 the west edge of the platform).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    /// Holes from the floor up, each `[first column, width, height]`.
    Doors(Vec<[i32; 3]>),
    /// A low gap: a trench is dug along the platform in `width` columns from `col`, and the hole
    /// is its row at the floor's level only: a player gets down into the trench to pass.
    Trench { col: i32, width: i32 },
    /// A high gap: a step is laid along the platform in `width` columns from `col`, and the hole
    /// is the two rows over it: a player gets up on the step to pass.
    Step { col: i32, width: i32 },
    /// A door that slides one column every `every` steps of its wall, back and forth.
    Moving { col: i32, width: i32, every: u32 },
    /// The Portcullis: a door that closes to one half (the east one with `keep_east`) once its
    /// wall is past `PORTCULLIS_Z`; the lintel of the half that stays open is Givre.
    Portcullis {
        col: i32,
        width: i32,
        keep_east: bool,
    },
}

impl Pattern {
    /// The lane the pattern lays, and its columns.
    pub fn lane(&self) -> Option<(Lane, std::ops::Range<i32>)> {
        match *self {
            Pattern::Trench { col, width } => Some((Lane::Trench, col..col + width)),
            Pattern::Step { col, width } => Some((Lane::Step, col..col + width)),
            _ => None,
        }
    }

    /// The first column of the door of a `Moving` pattern after `steps` steps, in `columns`.
    fn slid(col: i32, width: i32, every: u32, steps: u32, columns: i32) -> i32 {
        let range = (columns - width).max(0);
        if range == 0 {
            return 0;
        }
        let t = (col + (steps / every.max(1)) as i32) % (2 * range);
        if t <= range {
            t
        } else {
            2 * range - t
        }
    }

    /// The wall in `columns` columns, each from its lowest row: the colour of each block, `None`
    /// for a hole, after `steps` steps (for a moving door), `closed` once a Portcullis closed.
    pub fn columns(
        &self,
        columns: i32,
        material: Material,
        steps: u32,
        closed: bool,
    ) -> Vec<[Option<Material>; ROWS]> {
        let mut wall = vec![[Some(material); ROWS]; columns.max(0) as usize];
        let mut carve = |col: i32, width: i32, rows: std::ops::Range<usize>| {
            for c in col.max(0)..(col + width).min(columns) {
                for row in rows.clone() {
                    wall[c as usize][row] = None;
                }
            }
        };
        match *self {
            Pattern::Doors(ref doors) => {
                for &[col, width, height] in doors {
                    carve(col, width, 0..height.clamp(0, ROWS as i32) as usize);
                }
            }
            Pattern::Trench { col, width } => carve(col, width, 0..1),
            // the step itself holds the lowest row
            Pattern::Step { col, width } => carve(col, width, 0..3),
            Pattern::Moving { col, width, every } => {
                carve(Self::slid(col, width, every, steps, columns), width, 0..2);
            }
            Pattern::Portcullis {
                col,
                width,
                keep_east,
            } => {
                let half = width / 2;
                let kept = if keep_east { col + width - half } else { col };
                carve(col, width, 0..2);
                for c in kept..kept + half {
                    if let Some(lintel) = wall.get_mut(c as usize) {
                        lintel[2] = Some(Material::Givre);
                    }
                }
                if closed {
                    let shut = if keep_east { col } else { col + half };
                    for c in shut..shut + (width - half) {
                        if let Some(bars) = wall.get_mut(c as usize) {
                            bars[0] = Some(Material::Givre);
                            bars[1] = Some(Material::Givre);
                        }
                    }
                }
            }
        }
        wall
    }
}

/// A wall on its way across the platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wall {
    pub pattern: Pattern,
    pub material: Material,
    /// 1 for a wall going south (towards +z), -1 north.
    pub dir: i32,
    /// The z of its slice of blocks, one block thick.
    pub z: i32,
    /// The steps it took, one block each.
    pub steps: u32,
}

impl Wall {
    /// A wall going `dir`, `behind` slices behind the first slice of a wall of its way: a few
    /// blocks before the end of the platform it comes from.
    pub fn new(pattern: Pattern, material: Material, dir: i32, behind: i32) -> Self {
        Wall {
            pattern,
            material,
            dir,
            z: -dir * (HALF_LENGTH + 4 + behind),
            steps: 0,
        }
    }

    /// One block further on its way.
    pub fn advance(&mut self) {
        self.z += self.dir;
        self.steps += 1;
    }

    /// The slice it set out from.
    pub fn from_z(&self) -> i32 {
        self.z - self.steps as i32 * self.dir
    }

    /// The steps it takes from where it is until it is gone.
    pub fn steps_to_go(&self) -> u32 {
        (HALF_LENGTH + 3 - self.z * self.dir).max(0) as u32
    }

    /// It `steps` blocks further on its way.
    pub fn advanced(&self, steps: u32) -> Wall {
        Wall {
            z: self.z + steps as i32 * self.dir,
            steps: self.steps + steps,
            ..self.clone()
        }
    }

    /// Its blocks `steps` blocks further on its way, in its slice, from the foot of its middle
    /// column: their row over the floor for y, and 0 for z.
    pub fn cells_in_slice(&self, half_width: i32, steps: u32) -> Vec<([i32; 3], Material)> {
        let wall = self.advanced(steps);
        wall.cells(half_width)
            .into_iter()
            .map(|([x, y, _], material)| ([x, y - (FLOOR_Y + 1), 0], material))
            .collect()
    }

    /// The steps from where it is after which its blocks change: each slide of a moving door,
    /// the close of a Portcullis, before it is gone.
    pub fn changes(&self) -> Vec<u32> {
        let to_go = self.steps_to_go();
        match self.pattern {
            Pattern::Moving { every, .. } => (1..to_go)
                .filter(|steps| (self.steps + steps).is_multiple_of(every.max(1)))
                .collect(),
            Pattern::Portcullis { .. } => (0..to_go)
                .find(|steps| self.advanced(*steps).closed())
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether it went past the far end of the platform, and is taken away.
    pub fn gone(&self) -> bool {
        self.z * self.dir > HALF_LENGTH + 2
    }

    /// Whether its slice is over the platform, or has been: a wall still before it has not
    /// passed anyone.
    pub fn reached(&self) -> bool {
        self.z * self.dir >= -HALF_LENGTH
    }

    /// Whether its Portcullis closed.
    pub fn closed(&self) -> bool {
        matches!(self.pattern, Pattern::Portcullis { .. }) && self.z * self.dir >= PORTCULLIS_Z
    }

    /// Its columns now, on a platform of half width `half_width`.
    pub fn columns(&self, half_width: i32) -> Vec<[Option<Material>; ROWS]> {
        self.pattern
            .columns(2 * half_width + 1, self.material, self.steps, self.closed())
    }

    /// Its blocks now, with their colours.
    pub fn cells(&self, half_width: i32) -> Vec<([i32; 3], Material)> {
        let mut cells = Vec::new();
        for (c, column) in self.columns(half_width).iter().enumerate() {
            for (row, block) in column.iter().enumerate() {
                if let Some(material) = block {
                    let at = [c as i32 - half_width, FLOOR_Y + 1 + row as i32, self.z];
                    cells.push((at, *material));
                }
            }
        }
        cells
    }

    /// Whether the box of a player with its feet at `feet`, `shrink` smaller on each side and at
    /// both ends, meets a block of the wall.
    pub fn hits(&self, half_width: i32, feet: [f32; 3], shrink: f32) -> bool {
        let [x, y, z] = feet;
        let (z0, z1) = (z - PLAYER_HALF_WIDTH, z + PLAYER_HALF_WIDTH);
        if z1 <= self.z as f32 || z0 >= (self.z + 1) as f32 {
            return false;
        }
        let (x0, x1) = (
            x - PLAYER_HALF_WIDTH + shrink,
            x + PLAYER_HALF_WIDTH - shrink,
        );
        let (y0, y1) = (y + shrink, y + PLAYER_HEIGHT - shrink);
        self.columns(half_width)
            .iter()
            .enumerate()
            .any(|(c, column)| {
                let bx = (c as i32 - half_width) as f32;
                if x1 <= bx || x0 >= bx + 1.0 {
                    return false;
                }
                column.iter().enumerate().any(|(row, block)| {
                    let by = (FLOOR_Y + 1 + row as i32) as f32;
                    block.is_some() && y1 > by && y0 < by + 1.0
                })
            })
    }

    /// Whether a player's box (whole) gets through the wall somewhere: standing on the floor, in
    /// the trench or on the step of its lane, on the platform of half width `half_width`.
    pub fn passable(&self, half_width: i32) -> bool {
        let lane = self.pattern.lane();
        let lane_x = |range: &std::ops::Range<i32>| {
            (
                (range.start - half_width) as f32,
                (range.end - half_width) as f32,
            )
        };
        let mut x = -half_width as f32 + PLAYER_HALF_WIDTH;
        while x <= (half_width + 1) as f32 - PLAYER_HALF_WIDTH {
            let (x0, x1) = (x - PLAYER_HALF_WIDTH, x + PLAYER_HALF_WIDTH);
            let stances = match &lane {
                // on the floor, off the lane
                None => vec![FLOOR_Y + 1],
                Some((kind, range)) => {
                    let (l0, l1) = lane_x(range);
                    let mut stances = Vec::new();
                    if x1 <= l0 || x0 >= l1 {
                        stances.push(FLOOR_Y + 1);
                    }
                    match kind {
                        Lane::Trench if x0 >= l0 && x1 <= l1 => stances.push(FLOOR_Y),
                        Lane::Step if x1 > l0 && x0 < l1 => stances.push(FLOOR_Y + 2),
                        _ => {}
                    }
                    stances
                }
            };
            for y in stances {
                let feet = [x, y as f32, (self.z as f32) + 0.5];
                if !self.hits(half_width, feet, 0.0) {
                    return true;
                }
            }
            x += 0.05;
        }
        false
    }
}

/// A generator of numbers, for the holes and the traps of a game: the same seed, the same game.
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

/// The named traps, which come back every few waves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trap {
    /// A wide door that closes halfway as it comes.
    Portcullis,
    /// Two walls in quick succession, their doors apart.
    DoubleBlade,
    /// Two walls from both ends at once.
    Bellows,
}

impl Trap {
    /// The key of its name in the language files, for the chat.
    pub fn name(self) -> &'static str {
        match self {
            Trap::Portcullis => "wall.trap.portcullis.name",
            Trap::DoubleBlade => "wall.trap.double_blade.name",
            Trap::Bellows => "wall.trap.bellows.name",
        }
    }

    /// The key of its warning in the language files.
    pub fn key(self) -> &'static str {
        match self {
            Trap::Portcullis => "wall.trap.portcullis",
            Trap::DoubleBlade => "wall.trap.double_blade",
            Trap::Bellows => "wall.trap.bellows",
        }
    }
}

/// The walls sent at once, and what the players are told of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wave {
    pub trap: Option<Trap>,
    pub walls: Vec<Wall>,
    /// The key of the warning over the hotbar in the language files.
    pub warning: String,
}

/// How hard wave `index` (0 for the first) of round `round` is: each round starts a little
/// harder.
pub fn level(index: u32, round: u32) -> u32 {
    index + 2 * round
}

/// The speed of the walls at `level`, in blocks a second: 4 at first, faster at each level,
/// past a walk from the fifth (5 blocks a second), past a sprint from the eleventh, and 10 at
/// most from the thirteenth. It grows level by level, in the steps of old (5, 4, 3 and then 2
/// ticks a block) on average.
pub fn speed(level: u32) -> f32 {
    const KNOTS: [(f32, f32); 4] = [(1.0, 4.0), (4.0, 5.0), (8.5, 20.0 / 3.0), (13.0, 10.0)];
    let level = level as f32;
    if level <= KNOTS[0].0 {
        return KNOTS[0].1;
    }
    for pair in KNOTS.windows(2) {
        let ((l0, s0), (l1, s1)) = (pair[0], pair[1]);
        if level <= l1 {
            return s0 + (s1 - s0) * (level - l0) / (l1 - l0);
        }
    }
    KNOTS[KNOTS.len() - 1].1
}

/// The ticks between the last wall of a wave and the first of the next.
pub fn gap_ticks(level: u32) -> u64 {
    match level {
        0..=5 => 20,
        6..=11 => 10,
        _ => 6,
    }
}

/// The most columns apart the doors of two walls in a row, `gap` slices apart, may be at
/// `level`, from the first column of one to that of the other, for doors `width` wide: a player
/// through the first gets to the second at a sprint before it comes, from the edge of the first
/// door nearest it.
pub fn reachable_apart(gap: i32, level: u32, width: i32) -> i32 {
    let secs = gap as f32 / speed(level);
    let run = SPRINT_SPEED * SPRINT_SLACK * secs;
    (run + width as f32 - 2.0 * PLAYER_HALF_WIDTH).floor() as i32
}

/// The speed of the walls at `level`, in tenths of a block a second.
pub fn speed_tenths(level: u32) -> u64 {
    (speed(level) * 10.0).round() as u64
}

/// The trap of wave `index` of a round, if it is one: the fourth wave, then every third, the
/// Portcullis, the Double Blade and the Bellows in turn.
pub fn trap(index: u32) -> Option<Trap> {
    if index < 3 || !index.is_multiple_of(3) {
        return None;
    }
    Some([Trap::Portcullis, Trap::DoubleBlade, Trap::Bellows][((index / 3 - 1) % 3) as usize])
}

/// A door `width` wide at a column drawn in `columns`, `apart.0` to `apart.1` columns from the
/// door at `other` (or as near to that as there is room).
fn door_near(rng: &mut Rng, columns: i32, width: i32, other: i32, apart: (i32, i32)) -> i32 {
    let span = columns - width + 1;
    let (least, most) = (apart.0, apart.1.max(apart.0));
    let mut fits: Vec<i32> = (0..span)
        .filter(|col| (least..=most).contains(&(col - other).abs()))
        .collect();
    if fits.is_empty() {
        // as far as the most allowed, toward the side with room
        fits = (0..span)
            .filter(|col| (col - other).abs() <= most && *col != other)
            .collect();
    }
    if fits.is_empty() {
        return other;
    }
    fits[rng.below(fits.len() as i32) as usize]
}

/// A door `width` wide at a column drawn in `columns`, away from `avoid` (a column of another
/// door) by at least `apart` when there is room.
fn door_col(rng: &mut Rng, columns: i32, width: i32, avoid: Option<i32>, apart: i32) -> i32 {
    let span = columns - width + 1;
    for _ in 0..16 {
        let col = rng.below(span);
        if avoid.is_none_or(|other| (col - other).abs() >= apart) {
            return col;
        }
    }
    rng.below(span)
}

/// `count` holes one block wide and two high, apart, in `columns`.
fn small_holes(rng: &mut Rng, columns: i32, count: i32) -> Vec<[i32; 3]> {
    let slots = (columns + 1) / 2;
    let mut chosen: Vec<i32> = Vec::new();
    while (chosen.len() as i32) < count.min(slots) {
        let slot = rng.below(slots);
        if !chosen.contains(&slot) {
            chosen.push(slot);
        }
    }
    chosen.sort();
    chosen.into_iter().map(|slot| [2 * slot, 1, 2]).collect()
}

/// Wave `index` of round `round`, for `players` on a platform of half width `half_width`.
pub fn wave(index: u32, round: u32, players: usize, half_width: i32, rng: &mut Rng) -> Wave {
    let columns = 2 * half_width + 1;
    let level = level(index, round);
    let doors = 1 + i32::from(players > 4);
    if let Some(trap) = trap(index) {
        let walls = match trap {
            Trap::Portcullis => {
                let pattern = Pattern::Portcullis {
                    col: rng.below(columns - 3),
                    width: 4,
                    keep_east: rng.below(2) == 1,
                };
                vec![Wall::new(pattern, Material::Braise, 1, 0)]
            }
            Trap::DoubleBlade => {
                let dir = if level >= 6 && rng.below(2) == 1 {
                    -1
                } else {
                    1
                };
                let first = door_col(rng, columns, 2, None, 0);
                let most = reachable_apart(BLADE_GAP, level, 2);
                let second = door_near(rng, columns, 2, first, (4, most));
                vec![
                    Wall::new(
                        Pattern::Doors(vec![[first, 2, 2]]),
                        Material::Braise,
                        dir,
                        0,
                    ),
                    Wall::new(
                        Pattern::Doors(vec![[second, 2, 2]]),
                        Material::Givre,
                        dir,
                        BLADE_GAP,
                    ),
                ]
            }
            Trap::Bellows => {
                let north = door_col(rng, columns, 2, None, 0);
                let south = door_col(rng, columns, 2, Some(north), 4);
                vec![
                    Wall::new(Pattern::Doors(vec![[north, 2, 2]]), Material::Braise, 1, 0),
                    Wall::new(Pattern::Doors(vec![[south, 2, 2]]), Material::Givre, -1, 0),
                ]
            }
        };
        return Wave {
            trap: Some(trap),
            walls,
            warning: trap.key().to_string(),
        };
    }
    let dir = if level >= 6 && rng.below(3) == 0 {
        -1
    } else {
        1
    };
    let material = if dir > 0 {
        Material::Braise
    } else {
        Material::Givre
    };
    let mut warning = "wall.incoming";
    let pattern = if level < 2 {
        let mut placed = Vec::new();
        for _ in 0..doors {
            let col = door_col(rng, columns, 3, placed.first().copied(), 6);
            placed.push(col);
        }
        Pattern::Doors(placed.into_iter().map(|col| [col, 3, 2]).collect())
    } else {
        let kinds = match level {
            0..=3 => 2,
            4..=5 => 3,
            6..=7 => 4,
            8..=9 => 6,
            _ => 7,
        };
        match rng.below(kinds) {
            0 => {
                let mut placed = Vec::new();
                for _ in 0..doors {
                    let col = door_col(rng, columns, 2, placed.first().copied(), 4);
                    placed.push(col);
                }
                Pattern::Doors(placed.into_iter().map(|col| [col, 2, 2]).collect())
            }
            1 => {
                warning = "wall.low";
                Pattern::Trench {
                    col: rng.below(columns - 1),
                    width: 2,
                }
            }
            2 => {
                warning = "wall.high";
                Pattern::Step {
                    col: rng.below(columns - 1),
                    width: 2,
                }
            }
            3 => {
                warning = "wall.small";
                let count = (players as i32).clamp(2, 4);
                Pattern::Doors(small_holes(rng, columns, count))
            }
            4 => {
                warning = "wall.moving";
                Pattern::Moving {
                    col: rng.below(columns - 1),
                    width: 2,
                    every: 2,
                }
            }
            5 => {
                // a false opening: a wide slot a block high, which only a trench would get
                // through and none is dug, and the true hole a block wide elsewhere
                warning = "wall.decoy";
                let decoy = door_col(rng, columns, 3, None, 0);
                let hole = door_near(rng, columns, 1, decoy, (4, columns));
                Pattern::Doors(vec![[decoy, 3, 1], [hole, 1, 2]])
            }
            _ => {
                // two walls close behind each other, their doors a few columns apart
                let first = door_col(rng, columns, 2, None, 0);
                let most = reachable_apart(TWIN_GAP, level, 2);
                let second = door_near(rng, columns, 2, first, (2, most));
                return Wave {
                    trap: None,
                    walls: vec![
                        Wall::new(Pattern::Doors(vec![[first, 2, 2]]), material, dir, 0),
                        Wall::new(
                            Pattern::Doors(vec![[second, 2, 2]]),
                            match material {
                                Material::Braise => Material::Givre,
                                Material::Givre => Material::Braise,
                            },
                            dir,
                            TWIN_GAP,
                        ),
                    ],
                    warning: "wall.twin".to_string(),
                };
            }
        }
    };
    Wave {
        trap: None,
        walls: vec![Wall::new(pattern, material, dir, 0)],
        warning: warning.to_string(),
    }
}

/// The game, by its players at the start: alone, endless; two, a duel of rounds won; more, the
/// longest survival.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Solo,
    Duel,
    Melee,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        match players {
            0..=1 => Mode::Solo,
            2 => Mode::Duel,
            _ => Mode::Melee,
        }
    }
}

/// What a player did in the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    /// The rounds it won.
    pub wins: u32,
    /// The ticks it stayed on the platform, over the rounds.
    pub survived_ticks: u64,
    /// The walls that went by while it was on the platform.
    pub walls: u32,
}

/// Whether a game of `mode` is over after `played` rounds, the wins of its players `wins`: a duel
/// once one of them won two, or after the third.
pub fn decided(mode: Mode, played: u32, wins: &[u32]) -> bool {
    match mode {
        Mode::Solo => played >= 1,
        Mode::Duel => played >= ROUNDS || wins.iter().any(|&won| won * 2 > ROUNDS),
        Mode::Melee => played >= ROUNDS,
    }
}

/// The number a game of `mode` ranks its players by, the best the greatest: alone the walls
/// passed; in a duel the rounds won, then the time survived; with more, the time survived.
fn rank_key(mode: Mode, score: &Score) -> (u64, u64) {
    match mode {
        Mode::Solo => (u64::from(score.walls), 0),
        Mode::Duel => (u64::from(score.wins), score.survived_ticks),
        Mode::Melee => (score.survived_ticks, 0),
    }
}

/// The places of `scores`, in the same order: 1 for the best, ties sharing a place.
pub fn placements(mode: Mode, scores: &[Score]) -> Vec<u32> {
    scores
        .iter()
        .map(|score| {
            let key = rank_key(mode, score);
            1 + scores
                .iter()
                .filter(|other| rank_key(mode, other) > key)
                .count() as u32
        })
        .collect()
}

/// The score a game of `mode` reports for a player: the walls passed alone, the rounds won in a
/// duel, the seconds survived with more.
pub fn reported(mode: Mode, score: &Score) -> i64 {
    match mode {
        Mode::Solo => i64::from(score.walls),
        Mode::Duel => i64::from(score.wins),
        Mode::Melee => (score.survived_ticks / 20) as i64,
    }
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
}

/// The side panel: the round and the wave, the speed of the walls, who is left, then the players
/// by rank, and the viewer's place (`None` for a spectator).
pub fn sidebar(
    mode: Mode,
    round: u32,
    wave: u32,
    level: u32,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let speed = speed_tenths(level);
    let mut lines = vec![
        match mode {
            Mode::Solo => lang("wall.sidebar.endless", &[&(wave + 1).to_string()]),
            _ => lang(
                "wall.sidebar.round",
                &[
                    &(round + 1).to_string(),
                    &ROUNDS.to_string(),
                    &(wave + 1).to_string(),
                ],
            ),
        },
        lang(
            "wall.sidebar.speed",
            &[&format!("{}.{}", speed / 10, speed % 10)],
        ),
    ];
    if mode == Mode::Solo {
        if let Some(row) = rows.first() {
            lines.push(String::new());
            lines.push(lang("wall.sidebar.walls", &[&row.score.walls.to_string()]));
            lines.push(lang(
                "wall.sidebar.time",
                &[&clock(row.score.survived_ticks / 20)],
            ));
        }
        return lines;
    }
    let alive = rows.iter().filter(|row| !row.out).count();
    lines.push(lang(
        "wall.sidebar.standing",
        &[&alive.to_string(), &rows.len().to_string()],
    ));
    lines.push(String::new());
    lines.push(match mode {
        Mode::Duel => lang("wall.sidebar.header_duel", &[]),
        _ => lang("wall.sidebar.header", &[]),
    });
    let scores: Vec<Score> = rows.iter().map(|row| row.score).collect();
    let places = placements(mode, &scores);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&index| places[index]);
    // 15 lines at most: the five above, a row per player, a blank and the viewer's place
    for &index in order.iter().take(8) {
        let row = &rows[index];
        let name: String = row.name.chars().take(14).collect();
        let name = format!("{name}{}", if row.out { " x" } else { "" });
        let time = clock(row.score.survived_ticks / 20);
        lines.push(match mode {
            Mode::Duel => format!("{name:<18}{:>5}{time:>6}", row.score.wins),
            _ => format!("{name:<18}{time:>11}"),
        });
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => lang(
            "wall.sidebar.you",
            &[&places[index].to_string(), &rows.len().to_string()],
        ),
        None => lang("minigame.spectating", &[]),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTHS: [i32; 3] = [4, 6, MAX_HALF_WIDTH];

    #[test]
    fn the_platform_narrows_for_two_and_the_gallery_is_out_of_the_walls_way() {
        assert_eq!(half_width(1), 4);
        assert_eq!(half_width(2), 4, "nine blocks for a duel");
        assert_eq!(half_width(4), 6);
        assert_eq!(half_width(8), MAX_HALF_WIDTH);
        for half in WIDTHS {
            assert_eq!(platform(0, 0, half), Cell::Floor);
            assert_eq!(platform(half, 0, half), Cell::Trim);
            assert_eq!(platform(0, HALF_LENGTH, half), Cell::Trim);
            assert_eq!(platform(half + 1, 0, half), Cell::Air);
            assert_eq!(platform(0, HALF_LENGTH + 1, half), Cell::Air);
            for players in 1..=8 {
                if half_width(players) != half {
                    continue;
                }
                let mut xs = Vec::new();
                for index in 0..players {
                    let [x, y, z] = start(index, players, half);
                    assert_eq!(y as i32, FLOOR_Y + 1);
                    assert_eq!(
                        platform(x.floor() as i32, z.floor() as i32, half),
                        Cell::Floor,
                        "{players}: {index} at {x}"
                    );
                    assert!(x - PLAYER_HALF_WIDTH > -half as f32);
                    assert!(x + PLAYER_HALF_WIDTH < (half + 1) as f32);
                    xs.push(x);
                }
                for pair in xs.windows(2) {
                    assert!(pair[1] - pair[0] >= 1.0, "apart: {xs:?}");
                }
            }
        }
        // the gallery: its floor under the waiting spawn, east of every wall's columns
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(cell(x as i32, y as i32, z as i32), Cell::Air);
        assert!(GALLERY_X - GALLERY_HALF > MAX_HALF_WIDTH + 1);
        assert_eq!(surface(0, 0), Some(FLOOR_Y));
        assert_eq!(surface(GALLERY_X, 0), Some(GALLERY_Y));
        assert_eq!(
            surface(GALLERY_X + GALLERY_HALF, 0),
            Some(GALLERY_Y + GALLERY_WALL)
        );
        assert_eq!(surface(0, HALF_LENGTH + 1), None);
        let ([x0, y0, z0], [x1, y1, z1]) = region();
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
        assert!(!fallen(start(0, 2, 4)));
        assert!(fallen([0.5, FALL_Y - 0.5, 0.5]));
    }

    /// Every wall of the first 40 waves of each round, for each count of players and many seeds,
    /// lets a player's box through at every step of its way across the platform; a moving door
    /// keeps a column in common with where it was, to be followed.
    #[test]
    fn every_wall_lets_a_player_through_at_every_step() {
        for players in 1..=8 {
            let half = half_width(players);
            for seed in 0..40 {
                let mut rng = Rng(seed);
                for round in 0..ROUNDS {
                    for index in 0..40 {
                        let wave = wave(index, round, players, half, &mut rng);
                        assert!(!wave.walls.is_empty());
                        for wall in wave.walls {
                            let mut wall = wall;
                            let mut before: Option<Vec<[Option<Material>; ROWS]>> = None;
                            while !wall.gone() {
                                assert!(
                                    wall.passable(half),
                                    "{players} players, seed {seed}, wave {index}: {wall:?}"
                                );
                                let now = wall.columns(half);
                                if let (Some(before), Pattern::Moving { .. }) =
                                    (&before, &wall.pattern)
                                {
                                    let common = (0..now.len()).any(|c| {
                                        now[c][0].is_none()
                                            && now[c][1].is_none()
                                            && before[c][0].is_none()
                                            && before[c][1].is_none()
                                    });
                                    assert!(common, "the door jumps: {wall:?}");
                                }
                                before = Some(now);
                                wall.advance();
                            }
                        }
                    }
                }
            }
        }
    }

    /// The holes a player's box gets through standing on the floor: the x of its feet.
    fn ways_through(wall: &Wall, half: i32) -> Vec<f32> {
        let mut ways = Vec::new();
        let mut x = -half as f32 + PLAYER_HALF_WIDTH;
        while x <= (half + 1) as f32 - PLAYER_HALF_WIDTH {
            let feet = [x, (FLOOR_Y + 1) as f32, wall.z as f32 + 0.5];
            if !wall.hits(half, feet, 0.0) {
                ways.push(x);
            }
            x += 0.05;
        }
        ways
    }

    #[test]
    fn two_walls_in_a_row_leave_the_time_to_run_from_one_door_to_the_other() {
        for players in 1..=8 {
            let half = half_width(players);
            for seed in 0..40 {
                let mut rng = Rng(seed);
                for round in 0..ROUNDS {
                    for index in 0..40 {
                        let wave = wave(index, round, players, half, &mut rng);
                        let [a, b] = &wave.walls[..] else { continue };
                        if a.dir != b.dir {
                            continue;
                        }
                        // the shortest run from a way through the first to one through the second,
                        // in the time the second takes to come
                        let (first, second) = (ways_through(a, half), ways_through(b, half));
                        let run = first
                            .iter()
                            .flat_map(|x| second.iter().map(move |y| (x - y).abs()))
                            .fold(f32::MAX, f32::min);
                        let gap = (a.z - b.z) * a.dir;
                        let level = level(index, round);
                        let secs = gap as f32 / speed(level);
                        assert!(
                            run <= SPRINT_SPEED * SPRINT_SLACK * secs + 0.05,
                            "{players} players, seed {seed}, wave {index}: {run} in {secs} s"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_false_opening_is_too_low_and_the_true_hole_apart() {
        let wall = Wall::new(
            Pattern::Doors(vec![[0, 3, 1], [6, 1, 2]]),
            Material::Braise,
            1,
            0,
        );
        let ways = ways_through(&wall, 4);
        assert!(!ways.is_empty());
        // only through the hole of column 6, x 2
        assert!(ways.iter().all(|x| (2.0..3.0).contains(x)), "{ways:?}");
        assert!(wall.passable(4));
    }

    #[test]
    fn a_wall_comes_from_off_the_platform_and_leaves_it() {
        for dir in [1, -1] {
            let mut wall = Wall::new(Pattern::Doors(vec![[0, 2, 2]]), Material::Braise, dir, 0);
            assert!(!wall.reached());
            assert!(wall.z.abs() > HALF_LENGTH + 2, "seen coming");
            let mut steps = 0;
            while !wall.gone() {
                wall.advance();
                steps += 1;
            }
            assert!(wall.reached());
            assert_eq!(steps, 2 * HALF_LENGTH + 7);
            assert_eq!(wall.z, dir * (HALF_LENGTH + 3));
        }
        let second = Wall::new(Pattern::Doors(vec![]), Material::Givre, 1, BLADE_GAP);
        assert_eq!(second.z, -(HALF_LENGTH + 4 + BLADE_GAP), "behind the first");
    }

    /// The blocks of a wall as a mover change exactly where its blocks of old did: at each slide
    /// of a moving door and at the close of a Portcullis, and never otherwise; told ahead, they
    /// are those the wall has at that step.
    #[test]
    fn a_wall_as_a_mover_changes_its_blocks_where_its_slices_did() {
        let half = 4;
        let walls = [
            Pattern::Doors(vec![[2, 2, 2]]),
            Pattern::Moving {
                col: 1,
                width: 2,
                every: 2,
            },
            Pattern::Portcullis {
                col: 2,
                width: 4,
                keep_east: false,
            },
        ]
        .map(|pattern| Wall::new(pattern, Material::Braise, 1, 0));
        for wall in walls {
            let changes = wall.changes();
            let mut stepped = wall.clone();
            for steps in 1..wall.steps_to_go() {
                let before = stepped.cells_in_slice(half, 0);
                stepped.advance();
                let after = stepped.cells_in_slice(half, 0);
                assert_eq!(
                    before != after,
                    changes.contains(&steps),
                    "{wall:?} at {steps}"
                );
                assert_eq!(after, wall.cells_in_slice(half, steps));
            }
            stepped.advance();
            assert!(stepped.gone(), "{wall:?}");
        }
    }

    /// The holes of each kind, on the platform of a duel (columns 0 to 8 are x -4 to 4).
    #[test]
    fn the_holes_are_what_their_names_say() {
        let half = 4;
        let at = |pattern: Pattern, z: i32| Wall {
            pattern,
            material: Material::Braise,
            dir: 1,
            z,
            steps: 0,
        };
        let on_floor = |x: f32| [x, (FLOOR_Y + 1) as f32, 0.5];
        // a doorway two wide: x -2 to 0
        let door = at(Pattern::Doors(vec![[2, 2, 2]]), 0);
        assert!(!door.hits(half, on_floor(-1.0), 0.0), "in the door");
        assert!(door.hits(half, on_floor(1.5), 0.0), "beside it");
        assert!(!door.hits(half, [1.5, 65.0, 3.5], 0.0), "not in its slice");
        // the low gap: the trench is x 0 to 2, the hole its row at the floor's level
        let trench = at(Pattern::Trench { col: 4, width: 2 }, 0);
        assert_eq!(trench.pattern.lane(), Some((Lane::Trench, 4..6)));
        assert!(trench.hits(half, on_floor(1.0), 0.0), "standing over it");
        assert!(!trench.hits(half, [1.0, FLOOR_Y as f32, 0.5], 0.0), "in it");
        // the high gap: the step is x 0 to 2, the hole the two rows over it
        let step = at(Pattern::Step { col: 4, width: 2 }, 0);
        assert!(step.hits(half, on_floor(-2.0), 0.0), "on the floor");
        assert!(
            !step.hits(half, [1.0, (FLOOR_Y + 2) as f32, 0.5], 0.0),
            "on the step"
        );
        assert_eq!(step.columns(half)[4][0], None, "the step's own row");
        assert_eq!(step.columns(half)[4][3], Some(Material::Braise), "the top");
        // small holes fit one player each: one block wide, and a box is 0.8
        let holes = at(Pattern::Doors(vec![[0, 1, 2], [4, 1, 2]]), 0);
        assert!(!holes.hits(half, on_floor(0.5), 0.0));
        assert!(2.0 * PLAYER_HALF_WIDTH > 0.5, "two boxes do not fit in one");
        // the Portcullis: four wide, the east half open once it closed, under a Givre lintel
        let mut portcullis = at(
            Pattern::Portcullis {
                col: 2,
                width: 4,
                keep_east: true,
            },
            -HALF_LENGTH,
        );
        assert!(!portcullis.closed());
        assert!(
            !portcullis.hits(half, on_floor(-1.0), 0.0),
            "the west half, open"
        );
        assert_eq!(portcullis.columns(half)[4][2], Some(Material::Givre));
        assert_eq!(portcullis.columns(half)[2][2], Some(Material::Braise));
        while !portcullis.closed() {
            portcullis.advance();
        }
        assert_eq!(portcullis.z, PORTCULLIS_Z);
        assert!(portcullis.hits(half, [-1.0, 65.0, PORTCULLIS_Z as f32 + 0.5], 0.0));
        assert!(!portcullis.hits(half, [1.0, 65.0, PORTCULLIS_Z as f32 + 0.5], 0.0));
        assert_eq!(
            portcullis.columns(half)[2][0],
            Some(Material::Givre),
            "bars"
        );
        // a moving door slides a column every two steps, and bounces off the edge
        let columns = 9;
        let moving = |steps| Pattern::slid(6, 2, 2, steps, columns);
        assert_eq!([0, 1, 2, 3, 4, 5].map(moving), [6, 6, 7, 7, 6, 6]);
    }

    /// A named trap every four waves from the fifth, in turn: at the speeds of a round, the
    /// first comes within a minute, and the next ones 30 to 60 s apart at the start.
    #[test]
    fn a_named_trap_comes_back_every_ten_to_forty_seconds() {
        let traps: Vec<Option<Trap>> = (0..12).map(trap).collect();
        assert_eq!(traps[3], Some(Trap::Portcullis));
        assert_eq!(traps[6], Some(Trap::DoubleBlade));
        assert_eq!(traps[9], Some(Trap::Bellows));
        assert_eq!(traps.iter().flatten().count(), 3);
        let mut rng = Rng(3);
        let mut ticks = 0;
        let mut at = Vec::new();
        for index in 0..13 {
            let wave = wave(index, 0, 2, 4, &mut rng);
            if wave.trap.is_some() {
                at.push(ticks / 20);
            }
            let steps = wave
                .walls
                .iter()
                .map(|wall| {
                    let mut wall = wall.clone();
                    let mut steps = 0;
                    while !wall.gone() {
                        wall.advance();
                        steps += 1;
                    }
                    steps
                })
                .max()
                .unwrap();
            let level = level(index, 0);
            ticks += (steps as f32 * 20.0 / speed(level)) as u64 + gap_ticks(level);
        }
        assert!((10..=40).contains(&at[0]), "{at:?}");
        for pair in at.windows(2) {
            assert!((10..=40).contains(&(pair[1] - pair[0])), "{at:?}");
        }
        // faster and faster, from slower than a sprint to past it
        assert!(speed(0) < SPRINT_SPEED);
        assert!(speed(30) > SPRINT_SPEED);
        assert!((0..30).all(|level| speed(level + 1) >= speed(level)));
        assert!(speed(12) > speed(2), "no plateau of many levels");
        assert!(level(0, 1) > level(0, 0), "a later round starts harder");
    }

    #[test]
    fn the_waves_vary_and_warn() {
        let mut kinds = std::collections::HashSet::new();
        let mut dirs = std::collections::HashSet::new();
        for seed in 0..20 {
            let mut rng = Rng(seed);
            for index in 0..30 {
                let wave = wave(index, 0, 2, 4, &mut rng);
                kinds.insert(wave.warning.clone());
                for wall in &wave.walls {
                    dirs.insert(wall.dir);
                }
                if let Some(Trap::Bellows) = wave.trap {
                    let [a, b] = &wave.walls[..] else { panic!() };
                    assert_eq!((a.dir, b.dir), (1, -1), "from both ends");
                    assert_ne!(a.material, b.material, "Braise and Givre");
                }
                if wave.warning == "wall.twin" {
                    let [a, b] = &wave.walls[..] else { panic!() };
                    assert_eq!(a.dir, b.dir);
                    assert_eq!((a.z - b.z) * a.dir, TWIN_GAP, "the second close behind");
                    assert_ne!(a.material, b.material);
                }
                if let Some(Trap::DoubleBlade) = wave.trap {
                    let [a, b] = &wave.walls[..] else { panic!() };
                    assert_eq!(a.dir, b.dir);
                    assert_eq!((a.z - b.z) * a.dir, BLADE_GAP, "the second right behind");
                    assert_ne!(a.pattern, b.pattern, "their doors apart");
                }
            }
        }
        for warning in [
            "wall.incoming",
            "wall.low",
            "wall.high",
            "wall.small",
            "wall.moving",
            "wall.decoy",
            "wall.twin",
            "wall.trap.portcullis",
            "wall.trap.double_blade",
            "wall.trap.bellows",
        ] {
            assert!(kinds.contains(warning), "{warning}: {kinds:?}");
        }
        assert_eq!(dirs.len(), 2, "from both ends");
        let mut a = Rng(9);
        let mut b = Rng(9);
        assert_eq!(
            wave(7, 1, 2, 4, &mut a),
            wave(7, 1, 2, 4, &mut b),
            "a seed, a game"
        );
    }

    #[test]
    fn duels_count_rounds_won_and_more_players_count_time() {
        let score = |wins, secs: u64, walls| Score {
            wins,
            survived_ticks: secs * 20,
            walls,
        };
        // a duel: the rounds won, then the time
        let duel = [score(1, 200, 30), score(2, 90, 12)];
        assert_eq!(placements(Mode::Duel, &duel), [2, 1]);
        assert_eq!(reported(Mode::Duel, &duel[1]), 2);
        let tied = [score(1, 100, 0), score(1, 120, 0)];
        assert_eq!(
            placements(Mode::Duel, &tied),
            [2, 1],
            "the time breaks a tie"
        );
        assert!(decided(Mode::Duel, 2, &[2, 0]), "two won of three");
        assert!(!decided(Mode::Duel, 2, &[1, 1]));
        assert!(decided(Mode::Duel, 3, &[1, 1]));
        // more: the time survived over the rounds
        let melee = [score(2, 100, 0), score(0, 150, 0), score(1, 150, 0)];
        assert_eq!(placements(Mode::Melee, &melee), [3, 1, 1]);
        assert_eq!(reported(Mode::Melee, &melee[0]), 100);
        assert!(
            !decided(Mode::Melee, 2, &[2, 0, 0]),
            "every round is played"
        );
        // alone: the walls passed
        assert_eq!(reported(Mode::Solo, &score(0, 50, 17)), 17);
        assert!(decided(Mode::Solo, 1, &[0]));
        assert_eq!(Mode::of(1), Mode::Solo);
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(3), Mode::Melee);
    }

    #[test]
    fn the_side_panel_ranks_the_players_and_fits_the_screen() {
        let row = |name: &str, out, wins, secs: u64| Row {
            name: name.into(),
            out,
            score: Score {
                wins,
                survived_ticks: secs * 20,
                walls: 0,
            },
        };
        let rows = [row("Bob", true, 0, 58), row("Ann", false, 1, 83)];
        // the speed of the level, in blocks a second to a tenth
        let speed = |level| {
            let tenths = speed_tenths(level);
            format!("{}.{}", tenths / 10, tenths % 10)
        };
        assert_eq!(
            sidebar(Mode::Duel, 1, 6, 8, &rows, Some(0)),
            [
                lang("wall.sidebar.round", &["2", "3", "7"]),
                lang("wall.sidebar.speed", &[&speed(8)]),
                lang("wall.sidebar.standing", &["1", "2"]),
                String::new(),
                lang("wall.sidebar.header_duel", &[]),
                "Ann                   1  1:23".to_string(),
                "Bob x                 0  0:58".to_string(),
                String::new(),
                lang("wall.sidebar.you", &["2", "2"]),
            ]
        );
        let solo = [Row {
            score: Score {
                walls: 11,
                survived_ticks: 61 * 20,
                wins: 0,
            },
            ..row("Ann", false, 0, 0)
        }];
        assert_eq!(
            sidebar(Mode::Solo, 0, 11, 11, &solo, Some(0)),
            [
                lang("wall.sidebar.endless", &["12"]),
                lang("wall.sidebar.speed", &[&speed(11)]),
                String::new(),
                lang("wall.sidebar.walls", &["11"]),
                lang("wall.sidebar.time", &["1:01"]),
            ]
        );
        let many: Vec<Row> = (0..8)
            .map(|i| row(&format!("a_very_long_player_name_{i}"), i % 2 == 0, 0, 5999))
            .collect();
        let lines = sidebar(Mode::Melee, 2, 99, 99, &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(
            lines
                .iter()
                .filter(|line| !line.starts_with('\u{1F}'))
                .all(|line| line.len() <= 40),
            "{lines:?}"
        );
        assert_eq!(lines.last().unwrap(), &lang("minigame.spectating", &[]));
    }
}
