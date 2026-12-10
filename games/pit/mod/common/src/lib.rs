//! The map of The Pit, its strata and its rules, shared by its worldgen and its gameplay: a shaft
//! 192 blocks deep with octagonal walls (`cell`), a lid the divers stand on until the go and the
//! glowing floor at its bottom; the strata the game lays across it each round from a seed
//! (`layout`): glass to shatter, neutral ledges, magma, targets on the ledges and golden rings;
//! the slam that shatters the glass (`shatter_cells`), the combo and its multiplier (`Diver`),
//! the ember ceiling that comes down behind the divers (`ceiling`), and the medals, the ranking
//! and the side panel.
//!
//! A plain library with no import of the game, tested natively: its tests check that every
//! stratum of every seed lets a diver through, that the ceiling never reaches the bottom, and
//! the combo, the medals and the rankings.

use serde::{Deserialize, Serialize};

/// The half side of the shaft's inside, on x and z: it spans `-HALF..=HALF`, 17 blocks.
pub const HALF: i32 = 8;
/// The inside is an octagon: its corners are cut where `|x| + |z|` passes this.
pub const CORNER: i32 = 13;
/// How thick the walls are, around the inside.
pub const WALL: i32 = 2;
/// The height of the lid, the floor the divers stand on before the go, which the game opens.
pub const RIM_Y: i32 = 176;
/// How deep the shaft is, from the lid to the bottom's floor.
pub const DEPTH: i32 = 192;
/// The height of the glowing floor at the bottom, the block the divers land on.
pub const BOTTOM_Y: i32 = RIM_Y - DEPTH;
/// How high the walls rise over the lid: too high to climb out with a jump, an air jump and a
/// gust.
pub const PARAPET: i32 = 6;
/// The glass gallery south of the shaft, where the players wait and those out watch: its centre
/// on z, its half side, its floor's height (a block under the top of the walls, a railing).
pub const GALLERY_Z: i32 = HALF + WALL + 1 + GALLERY_HALF;
pub const GALLERY_HALF: i32 = 4;
pub const GALLERY_Y: i32 = RIM_Y + PARAPET - 1;
/// Where the players wait for the round, and those out watch from: their feet, in the gallery.
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, GALLERY_Z as f32 + 0.5];
/// A ring of glowing blocks lights the walls every so many blocks of depth.
pub const GLOW_EVERY: i32 = 16;

/// Half the width of a player's box (`shared::players::PLAYER_WIDTH`), and its height.
pub const PLAYER_HALF_WIDTH: f32 = 0.4;
pub const PLAYER_HEIGHT: f32 = 1.8;

/// The blocks of the map.
pub const WALL_BLOCK: &str = "polished_basalt";
pub const GLOW_BLOCK: &str = "glowcrystal";
pub const CORE_BLOCK: &str = "gold_block";
pub const LID_BLOCK: &str = "white_concrete";
pub const GALLERY_BLOCK: &str = "glass";
/// The blocks of the strata, by what they do: the glass a slam shatters, clear and cold; the
/// ember hearts in it, which pay more; the neutral ledges, grey; the magma, red, which burns;
/// the gold of the rings.
pub const GLASS_BLOCKS: [&str; 3] = [
    "cyan_stained_glass",
    "light_blue_stained_glass",
    "lime_stained_glass",
];
pub const EMBER_BLOCK: &str = "ember_heart";
pub const LEDGE_BLOCK: &str = "light_gray_concrete";
pub const MAGMA_BLOCK: &str = "magma";
pub const GOLD_BLOCK: &str = "gold_block";
/// The ember ceiling, which comes down the shaft.
pub const CEILING_BLOCK: &str = "magma";
/// The targets perched on the ledges: a mob of this kind, pinned.
pub const TARGET_MOB: &str = "training_dummy";

/// Whether the column `(x, z)` is inside the shaft.
pub fn inside(x: i32, z: i32) -> bool {
    x.abs() <= HALF && z.abs() <= HALF && x.abs() + z.abs() <= CORNER
}

/// Whether the column `(x, z)` is in the walls around the inside.
pub fn in_wall(x: i32, z: i32) -> bool {
    let (ax, az) = (x.abs(), z.abs());
    !inside(x, z) && ax <= HALF + WALL && az <= HALF + WALL && ax + az <= CORNER + 2 * WALL
}

/// What the map holds in a cell, as the worldgen lays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The walls of the shaft, and the floor under the bottom.
    Wall,
    /// The glowing rings of the walls, and the bottom's floor.
    Glow,
    /// The gold heart of the bottom's floor.
    Core,
    /// The lid the divers stand on before the go.
    Lid,
    /// The floor and the railing of the gallery.
    Gallery,
}

/// What the map, as the worldgen lays it, holds at `(x, y, z)`: the shaft's walls, its bottom,
/// its lid and the gallery; the strata are the game's.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let (gx, gz) = (x.abs(), (z - GALLERY_Z).abs());
    if gx <= GALLERY_HALF && gz <= GALLERY_HALF {
        // the railing on the three sides away from the shaft
        let railing = gx == GALLERY_HALF || z - GALLERY_Z == GALLERY_HALF;
        if y == GALLERY_Y || (railing && y > GALLERY_Y && y <= GALLERY_Y + 2) {
            return Cell::Gallery;
        }
    }
    if inside(x, z) {
        return match y {
            _ if y == BOTTOM_Y && x.abs() <= 2 && z.abs() <= 2 => Cell::Core,
            _ if y == BOTTOM_Y => Cell::Glow,
            _ if y == BOTTOM_Y - 1 => Cell::Wall,
            _ if y == RIM_Y => Cell::Lid,
            _ => Cell::Air,
        };
    }
    if in_wall(x, z) && (BOTTOM_Y - 1..=RIM_Y + PARAPET).contains(&y) {
        if (RIM_Y - y).rem_euclid(GLOW_EVERY) == GLOW_EVERY / 2 {
            return Cell::Glow;
        }
        return Cell::Wall;
    }
    Cell::Air
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-HALF - WALL, BOTTOM_Y - 1, -HALF - WALL],
        [HALF + WALL, GALLERY_Y + 2, GALLERY_Z + GALLERY_HALF],
    )
}

/// The surface of the column `(x, z)`: the bottom's floor inside the shaft, whose lid is a door
/// the game opens (the server then sees a well, and loads its chunks from top to bottom), else
/// the highest block the map puts there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    if inside(x, z) {
        return Some(BOTTOM_Y);
    }
    (BOTTOM_Y - 1..=GALLERY_Y + 2)
        .rev()
        .find(|&y| cell(x, y, z) != Cell::Air)
}

/// The boxes the inside of the shaft spans between heights `y0` and `y1`, both included: the
/// octagon as rectangles, for `world::fill`.
pub fn inside_boxes(y0: i32, y1: i32) -> Vec<([i32; 3], [i32; 3])> {
    let middle = CORNER - HALF;
    let mut boxes = vec![([-middle, y0, -HALF], [middle, y1, HALF])];
    for x in middle + 1..=HALF {
        let reach = (CORNER - x).min(HALF);
        boxes.push(([x, y0, -reach], [x, y1, reach]));
        boxes.push(([-x, y0, -reach], [-x, y1, reach]));
    }
    boxes
}

/// Where diver `index` of `divers` stands on the lid at the start, its feet: on a ring about the
/// middle, apart.
pub fn start(index: usize, divers: usize) -> [f32; 3] {
    if divers <= 1 {
        return [0.5, (RIM_Y + 1) as f32, 0.5];
    }
    let turn = std::f32::consts::TAU * index as f32 / divers as f32;
    [
        0.5 + 4.0 * turn.cos(),
        (RIM_Y + 1) as f32,
        0.5 + 4.0 * turn.sin(),
    ]
}

/// The depth of feet at height `y`, in blocks under the lid.
pub fn depth(y: f32) -> i32 {
    (RIM_Y as f32 + 1.0 - y).max(0.0).round() as i32
}

/// Whether feet at `feet` stand at the bottom: inside the shaft, on its floor.
pub fn at_bottom(feet: [f32; 3]) -> bool {
    feet[1] < (BOTTOM_Y + 1) as f32 + 0.5 && inside(feet[0].floor() as i32, feet[2].floor() as i32)
}

/// A generator of numbers, for the strata of a round: the same seed, the same shaft.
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

    /// A number in `lo..=hi`.
    pub fn within(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below(hi - lo + 1)
    }
}

/// What a stratum holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tile {
    Air,
    /// Glass, of one of `GLASS_BLOCKS`: a slam shatters it.
    Glass(u8),
    /// An ember heart in the glass: a slam shatters it too, and it pays more.
    Ember,
    /// A neutral ledge: it holds, and landing on it ends the combo.
    Ledge,
    /// Magma: it burns.
    Magma,
    /// The gold frame of a ring.
    Gold,
}

impl Tile {
    /// The name of the block of the tile in the content; none for air.
    pub fn block(self) -> Option<&'static str> {
        match self {
            Tile::Air => None,
            Tile::Glass(colour) => Some(GLASS_BLOCKS[colour as usize % GLASS_BLOCKS.len()]),
            Tile::Ember => Some(EMBER_BLOCK),
            Tile::Ledge => Some(LEDGE_BLOCK),
            Tile::Magma => Some(MAGMA_BLOCK),
            Tile::Gold => Some(GOLD_BLOCK),
        }
    }

    /// Whether a slam shatters it.
    pub fn fragile(self) -> bool {
        matches!(self, Tile::Glass(_) | Tile::Ember)
    }

    /// Whether a diver goes down through it: air, or what a slam shatters.
    pub fn passage(self) -> bool {
        self == Tile::Air || self.fragile()
    }
}

/// What a stratum is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A floor of glass across the shaft, a few ember hearts in it: slam through it.
    Shatter,
    /// Glass with holes in it: fall through a hole, or slam for the combo.
    Sieve,
    /// Neutral ledges along the walls, targets on some: open below.
    Ledges,
    /// Glass with patches of magma: slam on the glass, not on the red.
    Hazard,
    /// Ledges and slabs of magma floating in the open: steer between them.
    Grate,
    /// One or two golden rings in the open: dive through them.
    Rings,
}

/// The side of the grid of a stratum.
pub const SIDE: usize = (2 * HALF + 1) as usize;
/// The fewest and the most blocks between two strata: room for a slam under each (it needs 3
/// blocks of air), and for a gust to brake.
pub const GAP_MIN: i32 = 7;
pub const GAP_MAX: i32 = 10;
/// The first stratum's depth under the lid, and the least room over the bottom.
pub const FIRST_DROP: i32 = 9;
pub const LAST_ROOM: i32 = 7;
/// The most of a stratum's inside magma covers, in percent.
pub const MAGMA_MAX_PERCENT: usize = 45;

/// A layer of the shaft the game lays at its height `y`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stratum {
    pub y: i32,
    pub kind: Kind,
    /// By `(x + HALF) * SIDE + (z + HALF)`; air outside the octagon.
    pub tiles: Vec<Tile>,
}

impl Stratum {
    fn empty(y: i32, kind: Kind) -> Self {
        Stratum {
            y,
            kind,
            tiles: vec![Tile::Air; SIDE * SIDE],
        }
    }

    /// The tile at `(x, z)`: air outside the shaft.
    pub fn tile(&self, x: i32, z: i32) -> Tile {
        if !inside(x, z) {
            return Tile::Air;
        }
        self.tiles[((x + HALF) as usize) * SIDE + (z + HALF) as usize]
    }

    fn set(&mut self, x: i32, z: i32, tile: Tile) {
        if inside(x, z) {
            self.tiles[((x + HALF) as usize) * SIDE + (z + HALF) as usize] = tile;
        }
    }

    /// Fills the rectangle from `(x0, z0)`, `w` by `d`.
    fn rect(&mut self, x0: i32, z0: i32, w: i32, d: i32, tile: Tile) {
        for x in x0..x0 + w {
            for z in z0..z0 + d {
                self.set(x, z, tile);
            }
        }
    }

    /// The cells of the inside, each once.
    pub fn cells() -> impl Iterator<Item = (i32, i32)> {
        (-HALF..=HALF).flat_map(|x| {
            (-HALF..=HALF)
                .map(move |z| (x, z))
                .filter(|&(x, z)| inside(x, z))
        })
    }

    /// How many cells of the inside hold `tile`.
    pub fn count(&self, matches: impl Fn(Tile) -> bool) -> usize {
        Self::cells()
            .filter(|&(x, z)| matches(self.tile(x, z)))
            .count()
    }

    /// Whether a diver can go down through it: a window of 2 by 2 cells of the inside that are
    /// all air or glass, room for its box.
    pub fn passable(&self) -> bool {
        Self::cells().any(|(x, z)| {
            [(0, 0), (1, 0), (0, 1), (1, 1)]
                .iter()
                .all(|&(dx, dz)| inside(x + dx, z + dz) && self.tile(x + dx, z + dz).passage())
        })
    }
}

/// The strata of a round, from the top down, with the targets perched on their ledges (the cell
/// a target's feet stand in) and the rings (the middle cell of each one's hole).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub strata: Vec<Stratum>,
    pub targets: Vec<[i32; 3]>,
    pub rings: Vec<[i32; 3]>,
}

impl Layout {
    /// The stratum at height `y`, if one is there.
    pub fn stratum_at(&self, y: i32) -> Option<&Stratum> {
        self.strata.iter().find(|stratum| stratum.y == y)
    }

    /// The tile the layout puts at `(x, y, z)`.
    pub fn tile(&self, x: i32, y: i32, z: i32) -> Tile {
        self.stratum_at(y)
            .map_or(Tile::Air, |stratum| stratum.tile(x, z))
    }
}

/// The glass of a floor: rings of colours about the middle, so that a floor reads at a glance.
fn glass(x: i32, z: i32) -> Tile {
    Tile::Glass(((x.abs().max(z.abs()) / 3) % GLASS_BLOCKS.len() as i32) as u8)
}

fn glass_floor(stratum: &mut Stratum, rng: &mut Rng, embers: i32) {
    for (x, z) in Stratum::cells() {
        stratum.set(x, z, glass(x, z));
    }
    for _ in 0..embers {
        let (x, z) = (
            rng.within(-HALF + 1, HALF - 1),
            rng.within(-HALF + 1, HALF - 1),
        );
        stratum.set(x, z, Tile::Ember);
    }
}

/// A ledge `w` by `d` against a wall: along one of the four sides, somewhere along it.
fn ledge_on_wall(rng: &mut Rng, w: i32, d: i32) -> (i32, i32, i32, i32) {
    let along = rng.within(-HALF + 3, HALF - 3 - w + 1);
    match rng.below(4) {
        0 => (along, -HALF, w, d),
        1 => (along, HALF - d + 1, w, d),
        2 => (-HALF, along, d, w),
        _ => (HALF - d + 1, along, d, w),
    }
}

/// The kind of the stratum `index` at the depth `depth` (0 at the top, 1 at the bottom), after
/// the kinds before it: glass first, the open ones never more than two in a row, the rings never
/// twice, the magma more often deeper.
fn pick_kind(index: usize, depth: f32, before: &[Kind], rng: &mut Rng) -> Kind {
    if index == 0 {
        return Kind::Shatter;
    }
    let open = |kind: &Kind| matches!(kind, Kind::Ledges | Kind::Rings | Kind::Grate);
    let open_run = before.iter().rev().take_while(|kind| open(kind)).count();
    let last = before.last().copied();
    let weights = [
        (Kind::Shatter, 30),
        (Kind::Sieve, 20),
        (Kind::Ledges, 18),
        (Kind::Hazard, 10 + (30.0 * depth) as i32),
        (Kind::Grate, (25.0 * depth) as i32),
        (Kind::Rings, 12),
    ];
    let allowed: Vec<(Kind, i32)> = weights
        .into_iter()
        .filter(|(kind, weight)| {
            *weight > 0
                && !(open(kind) && open_run >= 2)
                && !(*kind == Kind::Rings && last == Some(Kind::Rings))
        })
        .collect();
    let total: i32 = allowed.iter().map(|(_, weight)| weight).sum();
    let mut roll = rng.below(total);
    for (kind, weight) in &allowed {
        if roll < *weight {
            return *kind;
        }
        roll -= weight;
    }
    Kind::Shatter
}

/// Builds the stratum of `kind` at height `y`, `depth` down the shaft (0 to 1), and its
/// targets and rings.
fn build(kind: Kind, y: i32, depth: f32, rng: &mut Rng, layout: &mut Layout) -> Stratum {
    let mut stratum = Stratum::empty(y, kind);
    let deeper = (depth * 3.0) as i32;
    match kind {
        Kind::Shatter => {
            let embers = 1 + rng.below(2 + deeper);
            glass_floor(&mut stratum, rng, embers);
        }
        Kind::Sieve => {
            let embers = rng.below(2 + deeper);
            glass_floor(&mut stratum, rng, embers);
            for _ in 0..rng.within(2, 4) {
                let side = rng.within(2, 3);
                let (x, z) = (
                    rng.within(-HALF + 1, HALF - side),
                    rng.within(-HALF + 1, HALF - side),
                );
                stratum.rect(x, z, side, side, Tile::Air);
            }
        }
        Kind::Hazard => {
            let embers = 1 + rng.below(2);
            glass_floor(&mut stratum, rng, embers);
            let inside = Stratum::cells().count();
            for _ in 0..rng.within(2, 3) + deeper {
                let (w, d) = (rng.within(3, 4), rng.within(3, 4));
                let (x, z) = (
                    rng.within(-HALF, HALF - w + 1),
                    rng.within(-HALF, HALF - d + 1),
                );
                let mut next = stratum.clone();
                next.rect(x, z, w, d, Tile::Magma);
                if next.count(|tile| tile == Tile::Magma) * 100 > inside * MAGMA_MAX_PERCENT {
                    break;
                }
                stratum = next;
            }
        }
        Kind::Ledges => {
            for index in 0..rng.within(3, 5) {
                let (w, d) = (rng.within(3, 5), rng.within(2, 3));
                let (x, z, w, d) = ledge_on_wall(rng, w, d);
                stratum.rect(x, z, w, d, Tile::Ledge);
                // a target on the first ledge, and on a second one now and then
                if index == 0 || (index == 1 && rng.below(2) == 0) {
                    let (tx, tz) = (x + w / 2, z + d / 2);
                    if stratum.tile(tx, tz) == Tile::Ledge {
                        layout.targets.push([tx, y + 1, tz]);
                    }
                }
            }
        }
        Kind::Grate => {
            for _ in 0..rng.within(1, 2) {
                let w = rng.within(3, 4);
                let (x, z, w, d) = ledge_on_wall(rng, w, 2);
                stratum.rect(x, z, w, d, Tile::Ledge);
            }
            let inside = Stratum::cells().count();
            for _ in 0..rng.within(2, 3) + deeper {
                let (x, z) = (rng.within(-HALF, HALF - 2), rng.within(-HALF, HALF - 2));
                let mut next = stratum.clone();
                next.rect(x, z, 3, 3, Tile::Magma);
                if next.count(|tile| tile == Tile::Magma) * 100 > inside * MAGMA_MAX_PERCENT {
                    break;
                }
                stratum = next;
            }
        }
        Kind::Rings => {
            let (cx, cz) = (rng.within(-4, 4), rng.within(-4, 4));
            let mut centres = vec![(cx, cz)];
            // a second one, across the shaft, where they do not touch
            if rng.below(2) == 0 && (cx.abs() >= 3 || cz.abs() >= 3) {
                centres.push((-cx, -cz));
            }
            for (cx, cz) in centres {
                stratum.rect(cx - 2, cz - 2, 5, 5, Tile::Gold);
                stratum.rect(cx - 1, cz - 1, 3, 3, Tile::Air);
                layout.rings.push([cx, y, cz]);
            }
        }
    }
    if !stratum.passable() {
        // never so: a window of glass in the middle all the same
        stratum.rect(-1, -1, 3, 3, Tile::Glass(0));
    }
    stratum
}

/// The strata of the round of `seed`, from `FIRST_DROP` under the lid down to `LAST_ROOM` over
/// the bottom, `GAP_MIN` to `GAP_MAX` apart.
pub fn layout(seed: u64) -> Layout {
    let mut rng = Rng(seed);
    let mut layout = Layout::default();
    let mut kinds: Vec<Kind> = Vec::new();
    let mut y = RIM_Y - FIRST_DROP;
    while y >= BOTTOM_Y + LAST_ROOM {
        let depth = (RIM_Y - y) as f32 / DEPTH as f32;
        let kind = pick_kind(kinds.len(), depth, &kinds, &mut rng);
        let stratum = build(kind, y, depth, &mut rng, &mut layout);
        layout.strata.push(stratum);
        kinds.push(kind);
        y -= rng.within(GAP_MIN, GAP_MAX);
    }
    layout
}

// --- The slam ---

/// How far from where a slam lands the glass shatters, in blocks across.
pub const SHATTER_RADIUS: f32 = 2.3;
/// How far under the feet of a diver slamming the glass shatters before it lands on it, in
/// blocks: it goes through without stopping. A slam falls about 2 blocks a tick, and the client
/// predicts its player a few ticks ahead of the server: the glass must be gone on the client
/// before its player reaches it there, or the server corrects a landing the client predicted.
pub const LOOKAHEAD: i32 = 10;
/// How far from where a slam lands a target is crushed, in blocks across, and how far up or
/// down.
pub const CRUSH_RADIUS: f32 = 2.5;
pub const CRUSH_HEIGHT: f32 = 2.5;
/// How fast a crushed target throws its diver back up, in blocks a second: the combo goes on.
pub const CRUSH_BOUNCE: f32 = 10.0;

/// The columns under the box of feet at `feet`: each corner's.
pub fn under_box(feet: [f32; 3]) -> Vec<(i32, i32)> {
    let mut columns = Vec::new();
    for dx in [-PLAYER_HALF_WIDTH, PLAYER_HALF_WIDTH] {
        for dz in [-PLAYER_HALF_WIDTH, PLAYER_HALF_WIDTH] {
            let column = (
                (feet[0] + dx * 0.95).floor() as i32,
                (feet[2] + dz * 0.95).floor() as i32,
            );
            if !columns.contains(&column) {
                columns.push(column);
            }
        }
    }
    columns
}

/// The cells of the layer `y` a slam landing at `(x, z)` shatters: those of the inside within
/// `SHATTER_RADIUS` of it; the game keeps the glass of them.
pub fn shatter_cells(x: f32, z: f32, y: i32) -> Vec<[i32; 3]> {
    let reach = SHATTER_RADIUS.ceil() as i32 + 1;
    let (cx, cz) = (x.floor() as i32, z.floor() as i32);
    let mut cells = Vec::new();
    for gx in cx - reach..=cx + reach {
        for gz in cz - reach..=cz + reach {
            let (dx, dz) = (gx as f32 + 0.5 - x, gz as f32 + 0.5 - z);
            if inside(gx, gz) && dx * dx + dz * dz <= SHATTER_RADIUS * SHATTER_RADIUS {
                cells.push([gx, y, gz]);
            }
        }
    }
    cells
}

/// Whether a slam landing with the feet at `feet` crushes a target whose feet are at `target`.
pub fn crushes(feet: [f32; 3], target: [f32; 3]) -> bool {
    let (dx, dz) = (feet[0] - target[0], feet[2] - target[2]);
    dx * dx + dz * dz <= CRUSH_RADIUS * CRUSH_RADIUS && (feet[1] - target[1]).abs() <= CRUSH_HEIGHT
}

/// Whether feet that went from `from` to `to` in a tick went down through the hole of the ring
/// whose hole's middle cell is `ring`.
pub fn through_ring(from: [f32; 3], to: [f32; 3], ring: [i32; 3]) -> bool {
    let level = ring[1] as f32 + 0.5;
    let (cx, cz) = (ring[0] as f32 + 0.5, ring[2] as f32 + 0.5);
    from[1] >= level && to[1] < level && (to[0] - cx).abs() <= 1.5 && (to[2] - cz).abs() <= 1.5
}

// --- The combo ---

/// What a diver does that the combo counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A slam shattered glass, with `embers` ember hearts in it.
    Shatter { embers: u32 },
    /// A slam crushed a target.
    Crush,
    /// A dive through a ring.
    Ring,
}

/// The points of a hit before the multiplier.
pub const SHATTER_POINTS: i64 = 10;
pub const EMBER_POINTS: i64 = 25;
pub const CRUSH_POINTS: i64 = 30;
pub const RING_POINTS: i64 = 50;
/// What a burn of the magma costs a diver alone.
pub const BURN_POINTS: i64 = 50;
/// The ticks a diver stands on the ground before its combo ends: the tick a slam lands on glass
/// before it shatters does not end it.
pub const COMBO_GROUND_TICKS: u32 = 5;
/// The ticks a diver alone is not burnt again after a burn.
pub const BURN_COOLDOWN_TICKS: u64 = 20;

/// The multiplier of the hit that makes the combo `combo`: ×1, then ×2 from the third hit, ×4
/// from the sixth, ×8 from the ninth.
pub fn multiplier(combo: u32) -> i64 {
    1 << (combo / 3).min(3)
}

/// What a diver did in the round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diver {
    /// The hits in a row without standing on the ground, and the most of them.
    pub combo: u32,
    pub best_combo: u32,
    pub points: i64,
    pub shattered: u32,
    pub crushed: u32,
    pub rings: u32,
    pub burns: u32,
    /// The ticks it has stood on the ground since its last hit.
    pub grounded: u32,
    /// The tick of the round it reached the bottom at, and in which place.
    pub arrived: Option<u64>,
    /// Out of the round: burnt (`true` by the ceiling).
    pub out: Option<bool>,
    /// The lowest its feet went.
    pub deepest: i32,
}

impl Diver {
    pub fn new() -> Self {
        Diver {
            deepest: RIM_Y + 1,
            ..Default::default()
        }
    }

    /// Counts `hit`: the combo grows and the points with its multiplier. Returns the points.
    pub fn hit(&mut self, hit: Hit) -> i64 {
        self.combo += 1;
        self.best_combo = self.best_combo.max(self.combo);
        self.grounded = 0;
        let base = match hit {
            Hit::Shatter { embers } => {
                self.shattered += 1;
                SHATTER_POINTS + EMBER_POINTS * i64::from(embers)
            }
            Hit::Crush => {
                self.crushed += 1;
                CRUSH_POINTS
            }
            Hit::Ring => {
                self.rings += 1;
                RING_POINTS
            }
        };
        let gained = base * multiplier(self.combo);
        self.points += gained;
        gained
    }

    /// A tick on the ground (`on_ground`) or in the air: the combo ends once it stood
    /// `COMBO_GROUND_TICKS`, which returns it (none for no combo or none ended).
    pub fn ground(&mut self, on_ground: bool) -> Option<u32> {
        if !on_ground {
            self.grounded = 0;
            return None;
        }
        self.grounded += 1;
        if self.grounded < COMBO_GROUND_TICKS || self.combo == 0 {
            return None;
        }
        Some(std::mem::take(&mut self.combo))
    }

    /// A burn of the magma, alone: the combo ends and `BURN_POINTS` are lost.
    pub fn burn(&mut self) {
        self.burns += 1;
        self.combo = 0;
        self.points = (self.points - BURN_POINTS).max(0);
    }

    /// Its feet went down to `y`.
    pub fn reached(&mut self, y: f32) {
        self.deepest = self.deepest.min(y.floor() as i32);
    }

    /// Whether it still dives: neither at the bottom nor out.
    pub fn diving(&self) -> bool {
        self.arrived.is_none() && self.out.is_none()
    }
}

// --- The ceiling ---

/// How fast the ember ceiling comes down: the option `pace` of the waiting room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pace {
    Calm,
    Normal,
    Fierce,
}

impl Pace {
    pub fn of(choice: &str) -> Pace {
        match choice {
            "calm" => Pace::Calm,
            "fierce" => Pace::Fierce,
            _ => Pace::Normal,
        }
    }

    /// How much faster than `Normal`, in tenths.
    fn tenths(self) -> f32 {
        match self {
            Pace::Calm => 7.0,
            Pace::Normal => 10.0,
            Pace::Fierce => 14.0,
        }
    }
}

/// The ticks a diver stands on glass before it cracks under it, for no points: a slam needs 3
/// blocks of air under it, which a jump from a floor of glass does not reach.
pub const CRACK_TICKS: u64 = 20;

/// The ticks after the go before the ceiling moves.
pub const CEILING_GRACE_TICKS: u64 = 3 * 20;
/// Where the ceiling starts, at the top of the parapet over the lid (out of reach of a jump and
/// an air jump from it), and the lowest it comes: over the heads of the divers at the bottom,
/// who are safe there.
pub const CEILING_START: f32 = (RIM_Y + PARAPET + 1) as f32;
pub const CEILING_STOP: f32 = (BOTTOM_Y + 6) as f32;
/// The speed it starts at, in blocks a second, and how much faster it goes each second.
const CEILING_SPEED: f32 = 1.6;
const CEILING_ACCEL: f32 = 0.045;
/// The ceiling's thickness, in blocks: a band of embers that sweeps the shaft, air over it.
pub const CEILING_BAND: i32 = 2;
/// The highest layer the ceiling is laid in.
pub const CEILING_TOP: i32 = CEILING_START as i32 + CEILING_BAND - 1;

/// The height of the underside of the ember ceiling `ticks` after the go at `pace`: it waits
/// `CEILING_GRACE_TICKS`, then comes down faster and faster, never under `CEILING_STOP`.
pub fn ceiling(ticks: u64, pace: Pace) -> f32 {
    let secs = ticks.saturating_sub(CEILING_GRACE_TICKS) as f32 / 20.0;
    let drop = pace.tenths() / 10.0 * (CEILING_SPEED * secs + CEILING_ACCEL * secs * secs / 2.0);
    (CEILING_START - drop).max(CEILING_STOP)
}

/// Whether a diver whose feet are at height `feet` touches the ceiling at `ceiling`.
pub fn burnt_by_ceiling(feet: f32, ceiling: f32) -> bool {
    feet + PLAYER_HEIGHT >= ceiling
}

/// The longest a round lasts: the ceiling has come down long before.
pub const ROUND_CAP_SECS: u64 = 150;
/// The seconds between the start of the round and the go, the divers on the lid.
pub const READY_SECS: u64 = 3;

// --- The scores ---

/// What a round of two or more is won by: the option `goal` of the waiting room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Goal {
    /// The first at the bottom wins.
    Race,
    /// The most points win, the bottom paying by the order of arrival.
    Score,
}

impl Goal {
    pub fn of(choice: &str) -> Goal {
        match choice {
            "score" => Goal::Score,
            _ => Goal::Race,
        }
    }
}

/// The game of the players there: alone, a run for a medal; else a round of `Goal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Solo,
    Multi(Goal),
}

impl Mode {
    pub fn of(players: usize, goal: Goal) -> Mode {
        match players {
            0..=1 => Mode::Solo,
            _ => Mode::Multi(goal),
        }
    }
}

/// The points the bottom pays alone: 10 a second under `PAR_SECS`.
pub const PAR_SECS: u64 = 90;
pub fn time_bonus(ticks: u64) -> i64 {
    ((PAR_SECS * 20).saturating_sub(ticks) / 2) as i64
}

/// The points the bottom pays in a round for points, by the place of arrival (0 the first).
pub fn arrival_bonus(order: usize) -> i64 {
    const BONUS: [i64; 8] = [200, 150, 120, 100, 80, 60, 40, 20];
    BONUS.get(order).copied().unwrap_or(20)
}

/// The medals of a run alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Medal {
    None,
    Bronze,
    Silver,
    Gold,
    Braise,
}

impl Medal {
    /// Its key in the language files.
    pub fn key(self) -> &'static str {
        match self {
            Medal::None => "pit.medal.none",
            Medal::Bronze => "pit.medal.bronze",
            Medal::Silver => "pit.medal.silver",
            Medal::Gold => "pit.medal.gold",
            Medal::Braise => "pit.medal.braise",
        }
    }
}

/// The points of a run alone, the time's bonus in, each medal past the bottom asks.
pub const MEDAL_POINTS: [(Medal, i64); 3] = [
    (Medal::Silver, 600),
    (Medal::Gold, 1100),
    (Medal::Braise, 1600),
];

/// The medal of a run alone: bronze at the bottom, then by its points, the time's bonus in.
pub fn medal(arrived: bool, points: i64) -> Medal {
    if !arrived {
        return Medal::None;
    }
    MEDAL_POINTS
        .iter()
        .rev()
        .find(|(_, needed)| points >= *needed)
        .map_or(Medal::Bronze, |(medal, _)| *medal)
}

/// What a diver is ranked by, the best the smallest.
fn rank_key(mode: Mode, diver: &Diver) -> (u8, i64, i64) {
    match mode {
        Mode::Multi(Goal::Race) => match diver.arrived {
            Some(tick) => (0, tick as i64, -diver.points),
            None => (1, i64::from(diver.deepest), -diver.points),
        },
        Mode::Solo | Mode::Multi(Goal::Score) => (0, -diver.points, i64::from(diver.deepest)),
    }
}

/// The places of `divers`, in the same order: 1 for the best, ties sharing a place. A race is
/// won by the first at the bottom, then the deepest; a round of points by the points.
pub fn placements(mode: Mode, divers: &[Diver]) -> Vec<u32> {
    divers
        .iter()
        .map(|diver| {
            let key = rank_key(mode, diver);
            1 + divers
                .iter()
                .filter(|other| rank_key(mode, other) < key)
                .count() as u32
        })
        .collect()
}

/// Whether the diver of `placement` won: alone, a run that reached the bottom; a race, the
/// first at the bottom; a round of points, the most points, someone having scored.
pub fn won(mode: Mode, diver: &Diver, placement: u32) -> bool {
    match mode {
        Mode::Solo => diver.arrived.is_some(),
        Mode::Multi(Goal::Race) => placement == 1 && diver.arrived.is_some(),
        Mode::Multi(Goal::Score) => placement == 1 && diver.points > 0,
    }
}

/// `ticks` as `m:ss.t`.
pub fn clock(ticks: u64) -> String {
    let tenths = ticks / 2;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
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

/// A diver as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub diver: Diver,
    /// Its depth now.
    pub depth: i32,
}

/// The side panel: the depth of the ceiling, then alone the points, the combo and the medals;
/// with more, who still dives and the divers by rank, and the viewer's place (`None` for a
/// spectator).
pub fn sidebar(mode: Mode, ceiling: f32, rows: &[Row], viewer: Option<usize>) -> Vec<String> {
    let mut lines = vec![lang(
        "pit.sidebar.ceiling",
        &[&depth(ceiling).to_string(), &DEPTH.to_string()],
    )];
    if mode == Mode::Solo {
        if let Some(row) = rows.first() {
            let diver = &row.diver;
            lines.push(lang(
                "pit.sidebar.depth",
                &[&row.depth.to_string(), &DEPTH.to_string()],
            ));
            lines.push(String::new());
            lines.push(lang("pit.sidebar.points", &[&diver.points.to_string()]));
            lines.push(lang(
                "pit.sidebar.combo",
                &[
                    &diver.combo.to_string(),
                    &multiplier(diver.combo.max(1)).to_string(),
                ],
            ));
            lines.push(lang("pit.sidebar.best", &[&diver.best_combo.to_string()]));
            lines.push(String::new());
            let [silver, gold, braise] = MEDAL_POINTS.map(|(_, points)| points.to_string());
            lines.push(lang("pit.sidebar.medals", &[&silver, &gold, &braise]));
        }
        return lines;
    }
    let diving = rows.iter().filter(|row| row.diver.diving()).count();
    lines.push(lang(
        "pit.sidebar.diving",
        &[&diving.to_string(), &rows.len().to_string()],
    ));
    lines.push(String::new());
    lines.push(lang("pit.sidebar.header", &[]));
    let divers: Vec<Diver> = rows.iter().map(|row| row.diver.clone()).collect();
    let places = placements(mode, &divers);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&index| places[index]);
    // 15 lines at most: the four above, a row per diver, a blank and the viewer's place
    for &index in order.iter().take(8) {
        let row = &rows[index];
        let name: String = row.name.chars().take(14).collect();
        let state = match (row.diver.arrived, row.diver.out) {
            (Some(_), _) => "v",
            (_, Some(_)) => "x",
            _ => "",
        };
        let name = format!("{name} {state}");
        lines.push(format!(
            "{name:<18}{:>5}{:>6}",
            format!("{}m", row.depth),
            row.diver.points
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => lang(
            "pit.sidebar.you",
            &[&places[index].to_string(), &rows.len().to_string()],
        ),
        None => lang("minigame.spectating", &[]),
    });
    lines
}

#[cfg(test)]
mod tests;
