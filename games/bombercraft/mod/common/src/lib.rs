//! Bombercraft's arena and rules (the pack `bombercraft`, Sapeurs in French), shared by its
//! worldgen, which lays the arena, and its gameplay, which plays the rounds on it: a plain
//! library, tested natively.
//!
//! The arena is a square grid of cells, one block each, `size` a side (odd): an outer wall, a
//! pillar on every cell inside it whose two coordinates are even (the checkerboard of pillars),
//! and crates on most of the other cells, but where the sappers start: a corner, cleared in an L,
//! or the middle of a side, cleared in a T. A bomb blows up in a cross ([`detonate`]): along each
//! of the four axes as far as its range, stopped by a pillar or the wall, breaking the first
//! crate it meets, burning the first power-up lying in its way and setting off the first bomb it
//! reaches, which blows up at once with its own range (a chain). A crate may hide a power-up
//! ([`PowerUp`]), which lies on its cell once the crate is broken, for whoever walks there.
//!
//! Two modes ([`Mode`]): the versus, the last sapper standing, the arena shrinking in its last
//! minute ([`shrink_order`]); and the arcade, alone or together against waves of mobs
//! ([`wave`]), for points, until the clock runs out.

use serde::{Deserialize, Serialize};

/// The ticks of a second.
pub const TICKS_PER_SECOND: u64 = 20;

/// The height of the floor's blocks: the sappers stand on it, at `FLOOR_Y + 1`.
pub const FLOOR_Y: i32 = 64;
/// How high the outer wall, the pillars and the crates stand over the floor: none can be jumped
/// on.
pub const WALL_HEIGHT: i32 = 4;
pub const PILLAR_HEIGHT: i32 = 3;
pub const CRATE_HEIGHT: i32 = 2;

/// The sizes of the arena, cells a side: each `4k + 3`, so that the middle of a side is in a
/// lane and the spawns there are as far from the corners on both hands.
pub const SIZES: [i32; 3] = [15, 19, 23];
/// The largest arena: the worldgen lays it, and a smaller one is laid inside it, the rest of its
/// box solid wall.
pub const MAX_SIZE: i32 = 23;
/// The half of the largest arena: its box is `-HALF..=HALF` on x and z.
pub const HALF: i32 = MAX_SIZE / 2;

/// The glass gallery over the middle of the arena, where the sappers wait and those out watch.
pub const GALLERY_Y: i32 = FLOOR_Y + 14;
pub const GALLERY_HALF: i32 = 4;
pub const RAIL_HEIGHT: i32 = 2;
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, 0.5];

/// The blocks the arena is made of, by name.
pub const FLOOR_BLOCKS: [&str; 2] = ["polished_slate", "polished_limestone"];
pub const WALL_BLOCK: &str = "polished_basalt";
pub const PILLAR_BLOCK: &str = "obsidian";
pub const CRATE_BLOCK: &str = "brick_wall";
pub const GLASS_BLOCK: &str = "glass";
/// What a blast leaves burning on a cell a moment, and the crystal over a power-up's pad.
pub const FLAME_BLOCK: &str = "fire";
pub const CRYSTAL_BLOCK: &str = "crystal_cluster";
/// The floor of a cell the arena is about to close (sudden death).
pub const WARNING_BLOCK: &str = "yellow_concrete";
/// The bomb: in hand, as many as one may still drop; on the floor, a primed TNT.
pub const BOMB_ITEM: &str = "tnt";

/// How long a bomb burns before it blows up, and the flames of its blast stay.
pub const FUSE_TICKS: u64 = 50;
pub const FLAME_TICKS: u64 = 12;
/// How long a sapper whose shield took a blast is spared, past the flames that broke it.
pub const SHIELD_GRACE_TICKS: u64 = FLAME_TICKS + 8;

/// Out of 100: the crates among the free cells, and the power-ups among the crates.
pub const CRATE_PERCENT: i32 = 72;
pub const HIDDEN_PERCENT: i32 = 35;

/// What a sapper may hold at most.
pub const MAX_BOMBS: u32 = 8;
pub const MAX_RANGE: i32 = 10;
pub const MAX_SPEED: u8 = 3;

/// The length of a round of each mode, and when the arena of a versus starts to shrink.
pub const VERSUS_SECS: u64 = 150;
pub const SHRINK_FROM_SECS: u64 = 90;
pub const ARCADE_SECS: u64 = 180;
/// How long a cell's floor warns before the arena closes it.
pub const SHRINK_WARN_TICKS: u64 = 30;
/// The half side of the square in the middle the arena never closes: 3 by 3 cells.
pub const SHRINK_SPARED: i32 = 1;
/// The red of the clock: its last seconds.
pub const URGENT_SECS: u64 = 10;

/// The arcade: the first wave a moment after the start, the next one after a breath, the mobs
/// at least this far from a sapper (cells, along the axes), and the points.
pub const FIRST_WAVE_SECS: u64 = 3;
pub const WAVE_BREAK_SECS: u64 = 4;
pub const FOE_DISTANCE: i32 = 6;
pub const CRATE_POINTS: u32 = 10;
pub const POWER_UP_POINTS: u32 = 25;
pub const WAVE_POINTS: u32 = 250;
/// The most mobs of a wave.
pub const MOST_FOES: usize = 10;

/// A cell of the arena: its column and its row, from 0 to `size - 1`.
pub type Cell = (i32, i32);

/// The four axes a blast follows.
pub const AXES: [Cell; 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// A small generator of numbers, kept in the game's state.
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

/// What a cell of the arena holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tile {
    /// The outer wall: nothing goes through it.
    Wall,
    /// A pillar of the checkerboard: nothing goes through it.
    Pillar,
    /// A crate: a blast breaks it.
    Crate,
    /// Free floor.
    Open,
}

impl Tile {
    /// Whether a blast stops on it without breaking it.
    pub fn is_solid(self) -> bool {
        matches!(self, Tile::Wall | Tile::Pillar)
    }
}

/// The tile of `cell` in an empty arena of `size`: the wall, a pillar, or free floor.
pub fn layout(size: i32, (i, j): Cell) -> Tile {
    if i <= 0 || j <= 0 || i >= size - 1 || j >= size - 1 {
        Tile::Wall
    } else if i % 2 == 0 && j % 2 == 0 {
        Tile::Pillar
    } else {
        Tile::Open
    }
}

/// A power-up a crate may hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerUp {
    /// One more bomb at once.
    Bomb,
    /// One more cell of blast on each axis.
    Range,
    /// Faster on foot.
    Speed,
    /// Takes one blast in the sapper's place.
    Shield,
}

impl PowerUp {
    pub const ALL: [PowerUp; 4] = [
        PowerUp::Bomb,
        PowerUp::Range,
        PowerUp::Speed,
        PowerUp::Shield,
    ];

    /// One drawn from `rng`: the bombs and the range the most often.
    pub fn draw(rng: &mut Rng) -> PowerUp {
        match rng.below(100) {
            0..=34 => PowerUp::Bomb,
            35..=69 => PowerUp::Range,
            70..=84 => PowerUp::Speed,
            _ => PowerUp::Shield,
        }
    }

    /// Its name in the language files.
    pub fn key(self) -> &'static str {
        match self {
            PowerUp::Bomb => "bombercraft.power_up.bomb",
            PowerUp::Range => "bombercraft.power_up.range",
            PowerUp::Speed => "bombercraft.power_up.speed",
            PowerUp::Shield => "bombercraft.power_up.shield",
        }
    }

    /// The pad it lies on, under its crystal, by colour.
    pub fn pad(self) -> &'static str {
        match self {
            PowerUp::Bomb => "red_concrete",
            PowerUp::Range => "orange_concrete",
            PowerUp::Speed => "light_blue_concrete",
            PowerUp::Shield => "lime_concrete",
        }
    }

    /// The colour of its label, as its pad's.
    pub fn colour(self) -> u32 {
        match self {
            PowerUp::Bomb => 0xff5a4a,
            PowerUp::Range => 0xffa23a,
            PowerUp::Speed => 0x6ac8ff,
            PowerUp::Shield => 0x8cf07a,
        }
    }
}

/// The arena of a round: its tiles, and the power-up each crate hides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arena {
    pub size: i32,
    tiles: Vec<Tile>,
    hidden: Vec<Option<PowerUp>>,
}

impl Arena {
    /// An arena of `size` with no crate: the wall and the pillars.
    pub fn empty(size: i32) -> Arena {
        let cells = (size * size) as usize;
        let mut tiles = Vec::with_capacity(cells);
        for j in 0..size {
            for i in 0..size {
                tiles.push(layout(size, (i, j)));
            }
        }
        Arena {
            size,
            tiles,
            hidden: vec![None; cells],
        }
    }

    /// An arena of `size` for sappers starting at `starts`: crates on most free cells but their
    /// safe zones ([`safe_zone`]), some hiding a power-up.
    pub fn generate(size: i32, starts: &[Cell], rng: &mut Rng) -> Arena {
        let mut arena = Arena::empty(size);
        let safe: Vec<Cell> = starts
            .iter()
            .flat_map(|&start| safe_zone(size, start))
            .collect();
        for j in 0..size {
            for i in 0..size {
                let cell = (i, j);
                if arena.tile(cell) != Tile::Open || safe.contains(&cell) {
                    continue;
                }
                if rng.below(100) < CRATE_PERCENT {
                    let index = arena.index(cell).unwrap();
                    arena.tiles[index] = Tile::Crate;
                    if rng.below(100) < HIDDEN_PERCENT {
                        arena.hidden[index] = Some(PowerUp::draw(rng));
                    }
                }
            }
        }
        arena
    }

    fn index(&self, (i, j): Cell) -> Option<usize> {
        self.contains((i, j)).then(|| (j * self.size + i) as usize)
    }

    /// Whether `cell` is a cell of the arena, its wall included.
    pub fn contains(&self, (i, j): Cell) -> bool {
        (0..self.size).contains(&i) && (0..self.size).contains(&j)
    }

    /// The tile of `cell`; the wall past the arena.
    pub fn tile(&self, cell: Cell) -> Tile {
        self.index(cell)
            .map_or(Tile::Wall, |index| self.tiles[index])
    }

    /// The power-up the crate of `cell` hides.
    pub fn hidden(&self, cell: Cell) -> Option<PowerUp> {
        self.index(cell).and_then(|index| self.hidden[index])
    }

    /// Breaks the crate of `cell`: free floor from now on; the power-up it hid, if any.
    pub fn break_crate(&mut self, cell: Cell) -> Option<PowerUp> {
        let index = self.index(cell)?;
        if self.tiles[index] != Tile::Crate {
            return None;
        }
        self.tiles[index] = Tile::Open;
        self.hidden[index].take()
    }

    /// Closes `cell` for good (the arena shrinking): a wall from now on, its crate and what it
    /// hid gone.
    pub fn close(&mut self, cell: Cell) {
        if let Some(index) = self.index(cell) {
            self.tiles[index] = Tile::Wall;
            self.hidden[index] = None;
        }
    }

    /// Opens `cell` where a mob of the arcade must stand: its crate goes with what it hid.
    pub fn clear(&mut self, cell: Cell) {
        if let Some(index) = self.index(cell) {
            if self.tiles[index] == Tile::Crate {
                self.tiles[index] = Tile::Open;
                self.hidden[index] = None;
            }
        }
    }

    /// Every cell, row after row.
    pub fn cells(&self) -> impl Iterator<Item = Cell> + '_ {
        (0..self.size).flat_map(move |j| (0..self.size).map(move |i| (i, j)))
    }

    /// How many crates stand.
    pub fn crates(&self) -> usize {
        self.tiles
            .iter()
            .filter(|&&tile| tile == Tile::Crate)
            .count()
    }

    /// The world's x and z of `cell`: the arena is centred on the origin.
    pub fn block_of(&self, (i, j): Cell) -> (i32, i32) {
        (i - self.size / 2, j - self.size / 2)
    }

    /// The cell over the world's point `(x, z)`, if it is in the arena.
    pub fn cell_at(&self, x: f32, z: f32) -> Option<Cell> {
        let cell = (
            x.floor() as i32 + self.size / 2,
            z.floor() as i32 + self.size / 2,
        );
        self.contains(cell).then_some(cell)
    }

    /// Where the feet stand in the middle of `cell`, on the floor.
    pub fn feet(&self, cell: Cell) -> [f32; 3] {
        let (x, z) = self.block_of(cell);
        [x as f32 + 0.5, (FLOOR_Y + 1) as f32, z as f32 + 0.5]
    }
}

/// The floor's block at `(x, z)`: a checkerboard, so that the cells read under the feet.
pub fn floor_block(x: i32, z: i32) -> &'static str {
    FLOOR_BLOCKS[(x + z).rem_euclid(2) as usize]
}

/// What the worldgen lays at `(x, y, z)`: the floor of the largest arena, its outer wall and its
/// pillars (the gameplay lays the crates of each round, and a smaller arena inside), and the
/// glass gallery over the middle, railed.
pub fn world_block(x: i32, y: i32, z: i32) -> Option<&'static str> {
    if x.abs() <= HALF && z.abs() <= HALF {
        let height = y - FLOOR_Y;
        if height == 0 {
            return Some(floor_block(x, z));
        }
        if (1..=WALL_HEIGHT).contains(&height) {
            return match layout(MAX_SIZE, (x + HALF, z + HALF)) {
                Tile::Wall => Some(WALL_BLOCK),
                Tile::Pillar if height <= PILLAR_HEIGHT => Some(PILLAR_BLOCK),
                _ => None,
            };
        }
    }
    if x.abs() > GALLERY_HALF || z.abs() > GALLERY_HALF {
        return None;
    }
    let rail = x.abs() == GALLERY_HALF || z.abs() == GALLERY_HALF;
    let height = y - GALLERY_Y;
    (height == 0 || rail && (1..=RAIL_HEIGHT).contains(&height)).then_some(GLASS_BLOCK)
}

/// The box the worldgen lays in, corners included.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-HALF, FLOOR_Y, -HALF],
        [HALF, GALLERY_Y + RAIL_HEIGHT, HALF],
    )
}

/// The ground of the column `(x, z)`: the floor of the arena.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (x.abs() <= HALF && z.abs() <= HALF).then_some(FLOOR_Y)
}

/// The places a round of `size` puts its sappers at, in the order they are dealt: two opposite
/// corners, the other two, then the middles of the sides.
pub fn spawns(size: i32) -> [Cell; 8] {
    let (far, mid) = (size - 2, size / 2);
    [
        (1, 1),
        (far, far),
        (far, 1),
        (1, far),
        (mid, 1),
        (mid, far),
        (1, mid),
        (far, mid),
    ]
}

/// The starts of `count` sappers (8 at most) in an arena of `size`.
pub fn starts(size: i32, count: usize) -> Vec<Cell> {
    spawns(size).into_iter().take(count.min(8)).collect()
}

/// The cells a start keeps free of crates: itself, the two cells along each axis toward the
/// inside of the arena (pillars aside: an L in a corner, a T in the middle of a side), and the
/// free cells beside the far end of each arm, round the corner: off the cross of a bomb dropped
/// at the start, whatever its range, where its sapper shelters from it.
pub fn safe_zone(size: i32, start: Cell) -> Vec<Cell> {
    let mut zone = vec![start];
    for (di, dj) in AXES {
        let mut end = None;
        for step in 1..=2 {
            let cell = (start.0 + di * step, start.1 + dj * step);
            match layout(size, cell) {
                Tile::Open => {
                    zone.push(cell);
                    end = Some(cell);
                }
                _ => break,
            }
        }
        let Some((i, j)) = end else {
            continue;
        };
        for corner in [(i + dj, j + di), (i - dj, j - di)] {
            if layout(size, corner) == Tile::Open && !zone.contains(&corner) {
                zone.push(corner);
            }
        }
    }
    zone
}

/// The cells a bomb of `range` at `from` would burn in an arena with nothing but its walls,
/// pillars and crates: the cross [`detonate`] lays, without the chains.
pub fn cross(arena: &Arena, from: Cell, range: i32) -> Vec<Cell> {
    let mut cells = vec![from];
    for (di, dj) in AXES {
        for step in 1..=range {
            let cell = (from.0 + di * step, from.1 + dj * step);
            match arena.tile(cell) {
                Tile::Wall | Tile::Pillar => break,
                Tile::Crate => {
                    cells.push(cell);
                    break;
                }
                Tile::Open => cells.push(cell),
            }
        }
    }
    cells
}

/// What a sapper holds: its bombs at once, the range of their blasts, its speed and its shield.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kit {
    pub bombs: u32,
    pub range: i32,
    pub speed: u8,
    pub shield: bool,
}

impl Kit {
    /// The kit of a start: a bomb of range 2, or, with the boosted start of the waiting room,
    /// three of range 3 and a first step of speed.
    pub fn start(boosted: bool) -> Kit {
        if boosted {
            Kit {
                bombs: 3,
                range: 3,
                speed: 1,
                shield: false,
            }
        } else {
            Kit {
                bombs: 1,
                range: 2,
                speed: 0,
                shield: false,
            }
        }
    }

    /// Picks `power_up` up: whether it gave something, none past the most a sapper holds.
    pub fn take(&mut self, power_up: PowerUp) -> bool {
        match power_up {
            PowerUp::Bomb if self.bombs < MAX_BOMBS => self.bombs += 1,
            PowerUp::Range if self.range < MAX_RANGE => self.range += 1,
            PowerUp::Speed if self.speed < MAX_SPEED => self.speed += 1,
            PowerUp::Shield if !self.shield => self.shield = true,
            _ => return false,
        }
        true
    }
}

/// A bomb on the floor: its cell, its sapper, its range, and the tick of the round it blows up at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bomb {
    pub cell: Cell,
    pub owner: u64,
    pub range: i32,
    pub blows_at: u64,
}

/// What a detonation did: the bombs that blew up (the first, then those it set off), the cells
/// it burns with the sapper whose bomb burnt each (the first to reach it), the crates it broke
/// and the power-ups it burnt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blast {
    pub bombs: Vec<Bomb>,
    pub flames: Vec<(Cell, u64)>,
    pub crates: Vec<Cell>,
    pub burnt: Vec<Cell>,
}

/// Blows up `bombs[first]` and every bomb its blast reaches, in a chain: each burns its own cell
/// and, along each axis, as far as its range, stopping at the wall and the pillars, and at the
/// first crate, power-up (of `power_ups`) or bomb, which it breaks, burns or sets off. The arena
/// is read as it was before: a crate a blast of the chain breaks stops the others too. The
/// bombs that blew up leave `bombs`.
pub fn detonate(arena: &Arena, bombs: &mut Vec<Bomb>, first: usize, power_ups: &[Cell]) -> Blast {
    let mut blast = Blast::default();
    if first >= bombs.len() {
        return blast;
    }
    let mut queue = vec![bombs.remove(first)];
    fn burn(blast: &mut Blast, cell: Cell, owner: u64) {
        if !blast.flames.iter().any(|&(other, _)| other == cell) {
            blast.flames.push((cell, owner));
        }
    }
    let mut next = 0;
    while next < queue.len() {
        let bomb = queue[next];
        next += 1;
        burn(&mut blast, bomb.cell, bomb.owner);
        for (di, dj) in AXES {
            for step in 1..=bomb.range {
                let cell = (bomb.cell.0 + di * step, bomb.cell.1 + dj * step);
                match arena.tile(cell) {
                    Tile::Wall | Tile::Pillar => break,
                    Tile::Crate => {
                        burn(&mut blast, cell, bomb.owner);
                        if !blast.crates.contains(&cell) {
                            blast.crates.push(cell);
                        }
                        break;
                    }
                    Tile::Open => {
                        burn(&mut blast, cell, bomb.owner);
                        if let Some(index) = bombs.iter().position(|other| other.cell == cell) {
                            queue.push(bombs.remove(index));
                            break;
                        }
                        if power_ups.contains(&cell) {
                            if !blast.burnt.contains(&cell) {
                                blast.burnt.push(cell);
                            }
                            break;
                        }
                    }
                }
            }
        }
    }
    blast.bombs = queue;
    blast
}

/// The index of the first bomb of `bombs` due to blow up at the tick `now`: its fuse burnt out,
/// or the flames of another blast on its cell.
pub fn due(bombs: &[Bomb], now: u64, burning: &[Cell]) -> Option<usize> {
    bombs
        .iter()
        .position(|bomb| bomb.blows_at <= now || burning.contains(&bomb.cell))
}

/// The cells the arena of a versus closes in its last minute, in the order it closes them: ring
/// after ring from the outer wall in, each turned clockwise from its top left corner, the
/// pillars skipped (they stand already) and the 3 by 3 cells of the middle spared.
pub fn shrink_order(size: i32) -> Vec<Cell> {
    let mid = size / 2;
    let mut order = Vec::new();
    for ring in 1..=mid {
        let (low, high) = (ring, size - 1 - ring);
        if low > high {
            break;
        }
        let mut cells = Vec::new();
        for i in low..=high {
            cells.push((i, low));
        }
        for j in low + 1..=high {
            cells.push((high, j));
        }
        for i in (low..high).rev() {
            cells.push((i, high));
        }
        for j in (low + 1..high).rev() {
            cells.push((low, j));
        }
        for cell in cells {
            let spared =
                (cell.0 - mid).abs() <= SHRINK_SPARED && (cell.1 - mid).abs() <= SHRINK_SPARED;
            if !spared && layout(size, cell) == Tile::Open && !order.contains(&cell) {
                order.push(cell);
            }
        }
    }
    order
}

/// How many cells of [`shrink_order`] (`cells` of them) the arena has closed `elapsed` ticks into
/// a versus: none before `SHRINK_FROM_SECS`, then evenly until the end of the round, the last
/// one a second before it.
pub fn shrunk_by(cells: usize, elapsed: u64) -> usize {
    let from = SHRINK_FROM_SECS * TICKS_PER_SECOND;
    let span = (VERSUS_SECS - SHRINK_FROM_SECS - 1) * TICKS_PER_SECOND;
    if elapsed < from || cells == 0 {
        return 0;
    }
    let closed = (elapsed - from) * cells as u64 / span + 1;
    closed.min(cells as u64) as usize
}

/// What a round plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Every sapper against the others: the last one standing wins.
    Versus,
    /// The sappers against waves of mobs, for points, until the clock runs out.
    Arcade,
}

impl Mode {
    /// The mode of the option Mode of the waiting room for `players`: `auto` plays the arcade
    /// alone and the versus together.
    pub fn of(choice: &str, players: usize) -> Mode {
        match choice {
            "versus" => Mode::Versus,
            "arcade" => Mode::Arcade,
            _ if players <= 1 => Mode::Arcade,
            _ => Mode::Versus,
        }
    }

    /// The length of its round, in ticks.
    pub fn round_ticks(self) -> u64 {
        match self {
            Mode::Versus => VERSUS_SECS * TICKS_PER_SECOND,
            Mode::Arcade => ARCADE_SECS * TICKS_PER_SECOND,
        }
    }
}

/// The size of the arena of the option Arena for `players`: `auto` takes the small one up to
/// four, the middle one past.
pub fn size_of(choice: &str, players: usize) -> i32 {
    match choice {
        "small" => SIZES[0],
        "medium" => SIZES[1],
        "large" => SIZES[2],
        _ if players <= 4 => SIZES[0],
        _ => SIZES[1],
    }
}

/// Whether a round of `mode` begun with `started` sappers is over, `alive` of them still in it
/// `elapsed` ticks in: the clock, nobody left, or, in a versus of two or more, one left.
pub fn is_over(mode: Mode, started: usize, alive: usize, elapsed: u64) -> bool {
    if elapsed >= mode.round_ticks() || alive == 0 {
        return true;
    }
    mode == Mode::Versus && started >= 2 && alive <= 1
}

/// A mob of the arcade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Foe {
    /// Quick and weak: it bites.
    Gnawer,
    /// Slow and tall: it strikes.
    Stumpling,
    /// It rolls at the sappers and throws them.
    Roller,
}

impl Foe {
    /// The name of its mob in the content.
    pub fn mob(self) -> &'static str {
        match self {
            Foe::Gnawer => "gnawer",
            Foe::Stumpling => "stumpling",
            Foe::Roller => "roller",
        }
    }

    /// The points a blast that kills it is worth.
    pub fn points(self) -> u32 {
        match self {
            Foe::Gnawer => 100,
            Foe::Stumpling => 150,
            Foe::Roller => 250,
        }
    }
}

/// The mobs of the wave `number` (the first is 1): two gnawers and one more each wave, the
/// stumplings from the second, the rollers from the third, at most `MOST_FOES`.
pub fn wave(number: u32) -> Vec<Foe> {
    let count = (number as usize + 1).min(MOST_FOES);
    (0..count)
        .map(|k| match (number, k % 4) {
            (3.., 3) => Foe::Roller,
            (2.., 1) => Foe::Stumpling,
            _ => Foe::Gnawer,
        })
        .collect()
}

/// Where the `count` mobs of a wave come in: cells of floor or crate at least `FOE_DISTANCE`
/// from every sapper of `sappers`, the free ones first, drawn from `rng`; when too few are that
/// far, the farthest of the others. A crate there is the gameplay's to clear.
pub fn foe_cells(arena: &Arena, sappers: &[Cell], count: usize, rng: &mut Rng) -> Vec<Cell> {
    let distance = |cell: Cell| {
        sappers
            .iter()
            .map(|s| (s.0 - cell.0).abs() + (s.1 - cell.1).abs())
            .min()
            .unwrap_or(i32::MAX)
    };
    let mut free = Vec::new();
    let mut crates = Vec::new();
    let mut near = Vec::new();
    for cell in arena.cells() {
        let tile = arena.tile(cell);
        if tile.is_solid() {
            continue;
        }
        if distance(cell) < FOE_DISTANCE {
            near.push(cell);
        } else if tile == Tile::Open {
            free.push(cell);
        } else {
            crates.push(cell);
        }
    }
    let mut shuffle = |cells: &mut Vec<Cell>| {
        for k in (1..cells.len()).rev() {
            let other = rng.below(k as i32 + 1) as usize;
            cells.swap(k, other);
        }
    };
    shuffle(&mut free);
    shuffle(&mut crates);
    // the farthest first, and never a sapper's own cell
    near.sort_by_key(|&cell| std::cmp::Reverse(distance(cell)));
    near.retain(|&cell| distance(cell) > 0);
    free.into_iter()
        .chain(crates)
        .chain(near)
        .take(count)
        .collect()
}

/// A sapper as the standings read it: still in, out (the order it went out in, the first 0),
/// its kills and its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub alive: bool,
    pub out: Option<u32>,
    pub kills: u32,
    pub points: u32,
}

/// The places and whether each won, of a versus: those still in share the first place, and win
/// when they are one (two or more at the clock is a draw); then those out, the last out first. A
/// sapper hit but not out yet (`out` None: the blow that ends the round) is the last out.
pub fn versus_places(entries: &[Entry]) -> Vec<(u32, bool)> {
    let key = |entry: &Entry| match (entry.alive, entry.out) {
        (true, _) => u64::MAX,
        (false, Some(order)) => u64::from(order),
        (false, None) => u64::MAX - 1,
    };
    let alive = entries.iter().filter(|entry| entry.alive).count();
    entries
        .iter()
        .map(|entry| {
            let place = 1 + entries
                .iter()
                .filter(|other| key(other) > key(entry))
                .count() as u32;
            (place, entry.alive && alive == 1)
        })
        .collect()
}

/// The places and whether each won, of an arcade: by the points; those still in when the clock
/// ran out (`time_up`) win.
pub fn arcade_places(entries: &[Entry], time_up: bool) -> Vec<(u32, bool)> {
    entries
        .iter()
        .map(|entry| {
            let place = 1 + entries
                .iter()
                .filter(|other| other.points > entry.points)
                .count() as u32;
            (place, entry.alive && time_up)
        })
        .collect()
}

/// A text of the language files as a line of the side panel: `"\u{1F}key\u{1F}arg0..."`, as
/// `client::lang_line` makes it.
pub fn lang(key: &str, args: &[&str]) -> String {
    let mut line = format!("\u{1F}{key}");
    for arg in args {
        line.push('\u{1F}');
        line.push_str(arg);
    }
    line
}

/// `ticks` as a clock, `m:ss`, the seconds begun counted.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The round as the side panel shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    pub mode: Mode,
    /// The ticks left on the clock.
    pub left: u64,
    /// Whether the arena shrinks.
    pub shrinking: bool,
    /// The wave of the arcade, and its mobs still about.
    pub wave: u32,
    pub foes: usize,
}

/// A sapper as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub alive: bool,
    pub kills: u32,
    pub points: u32,
}

/// The side panel: the mode (the wave of an arcade), the clock (sudden death in red), the
/// viewer's kit (`None` for a spectator), then the sappers, by their points or kills. 15 lines
/// at most, a line of plain text 40 characters at most, its colour tags not counted.
pub fn sidebar(panel: Panel, rows: &[Row], viewer: Option<Kit>) -> Vec<String> {
    let mut lines = vec![match panel.mode {
        Mode::Versus => lang("bombercraft.sidebar.versus", &[]),
        Mode::Arcade => lang(
            "bombercraft.sidebar.wave",
            &[&panel.wave.to_string(), &panel.foes.to_string()],
        ),
    }];
    let time = clock(panel.left);
    lines.push(if panel.shrinking {
        lang("bombercraft.sidebar.sudden_death", &[&time])
    } else {
        lang("bombercraft.sidebar.time_left", &[&time])
    });
    lines.push(String::new());
    match viewer {
        Some(kit) => {
            lines.push(lang(
                "bombercraft.sidebar.kit",
                &[&kit.bombs.to_string(), &kit.range.to_string()],
            ));
            lines.push(if kit.shield {
                lang(
                    "bombercraft.sidebar.speed_shield",
                    &[&kit.speed.to_string()],
                )
            } else {
                lang("bombercraft.sidebar.speed", &[&kit.speed.to_string()])
            });
        }
        None => lines.push(lang("minigame.spectating", &[])),
    }
    lines.push(String::new());
    lines.push(match panel.mode {
        Mode::Versus => lang("bombercraft.sidebar.header.kills", &[]),
        Mode::Arcade => lang("bombercraft.sidebar.header.points", &[]),
    });
    let value = |row: &Row| match panel.mode {
        Mode::Versus => row.kills,
        Mode::Arcade => row.points,
    };
    let mut order: Vec<&Row> = rows.iter().collect();
    order.sort_by_key(|row| (!row.alive, std::cmp::Reverse(value(row))));
    for row in order.into_iter().take(8) {
        let name: String = row.name.chars().take(16).collect();
        let tag = if row.alive { "" } else { "{grey}" };
        lines.push(format!("{tag}{name:<20}{{/}}{:>8}", value(row)));
    }
    lines
}

#[cfg(test)]
mod tests;
