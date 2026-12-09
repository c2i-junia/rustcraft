//! The map and the rules of Skyblock, shared by the pack's mod and its tests: eight home islands
//! over the void on a ring around Le Comptoir, the middle island where the players wait and the
//! spectators watch. Each home island is the classic L of grass over two layers of dirt, with an
//! oak tree, the stone generator (a lava source whose flow meets water: the cell between them
//! fills with cobblestone again and again, which the forge may turn into an ore), the merchant's
//! stall and the marks of its team's colour on its edge. The map is a saved map of the pack
//! (`maps/skyblock.ron`), which [`saved_map`] writes from [`map`] and the tests check; the
//! gameplay lays it with the kit's `Arena` and puts it back before each round. Pure, with no
//! dependency but serde: tested natively.
//!
//! The islands are laid out in a frame of their own (`a` out from the middle, `b` to its side),
//! turned by quarter turns: an island on a diagonal of the ring takes the turn of the one before
//! it, so that the eight L stand alike.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub mod bots;
pub mod challenges;
pub mod shop;
pub mod timeline;

pub const TICKS_PER_SECOND: u64 = 20;

/// The top blocks of the islands: the players' feet are on `FEET_Y`.
pub const SURFACE_Y: i32 = 64;
pub const FEET_Y: f32 = (SURFACE_Y + 1) as f32;
/// The radius of the ring of the home islands about the middle.
pub const RING: f32 = 52.0;
/// A home island spans `-ISLAND_HALF..=ISLAND_HALF` each way in its frame, but the quarter
/// `a >= 1, b >= 1`: an L.
pub const ISLAND_HALF: i32 = 5;
/// Feet under this height fell off the islands: the winds bring them back.
pub const FALL_Y: f32 = (SURFACE_Y - 16) as f32;
/// The build zone of an island: a box `radius` about its centre, from `ZONE_BELOW` under its top
/// to `ZONE_ABOVE` over it. Its radius grows with the upgrade Expansion.
pub const ZONE_RADII: [i32; 3] = [11, 14, 17];
pub const ZONE_BELOW: i32 = 14;
pub const ZONE_ABOVE: i32 = 24;

/// The saved map: its name, its lowest corner in the world and its size. The gameplay lays it
/// there, unturned.
pub const MAP_NAME: &str = "skyblock";
pub const MAP_AT: [i32; 3] = [-60, SURFACE_Y - 8, -60];
pub const MAP_SIZE: [i32; 3] = [121, 18, 121];

/// Le Comptoir, the middle island: a disk where the players wait for the round and the
/// spectators watch it.
pub const COMPTOIR_RADIUS: f32 = 7.5;
pub const WAITING_SPAWN: [f32; 3] = [0.5, FEET_Y, 0.5];

/// The blocks of the map.
pub const GRASS: &str = "grass";
pub const DIRT: &str = "dirt";
const ROCK: &str = "stone";
pub const COBBLESTONE: &str = "cobblestone";
pub const WATER: &str = "water";
pub const LAVA: &str = "lava";
pub const OBSIDIAN: &str = "obsidian";
/// The stone of the generator's basin, and the glass about and over its lava.
const BASIN: &str = "hewn_stone";
const BASIN_LID: &str = "glass";
const OAK_LOG: &str = "oak_log";
const OAK_LEAVES: &str = "oak_leaves";
const STALL: &str = "spruce_planks";
/// The stripe of the stall's awning between the two of the team's colour.
const AWNING: &str = "white_wool";
const DECK: &str = "spruce_planks";
const DECK_TRIM: &str = "polished_slate";
/// A ring of lighter wood about the middle of the deck, where the players wait.
const DECK_INLAY: &str = "oak_planks";
/// The rock under the deck: the stone of the home islands (basalt made of it a dark blot amid
/// the ring).
const DECK_ROCK: &str = "stone";
const POST: &str = "spruce_log";
const LANTERN: &str = "lantern";

/// A team: its name (a key of the language files), its colour, its tag of the side panel, the
/// wool that marks its island's edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Team {
    pub name: &'static str,
    pub colour: u32,
    pub tag: &'static str,
    pub wool: &'static str,
}

/// The teams, in the order they take the islands: the six colours of the kit (Braise and Givre
/// first, as everywhere), then rose and sun. The side panel has seven tags: the last two share
/// theirs.
pub const TEAMS: [Team; 8] = [
    Team {
        name: "skyblock.team.braise",
        colour: 0xFF6A1A,
        tag: "ember",
        wool: "orange_wool",
    },
    Team {
        name: "skyblock.team.givre",
        colour: 0x5FE1FF,
        tag: "frost",
        wool: "light_blue_wool",
    },
    Team {
        name: "skyblock.team.jade",
        colour: 0x4ED69A,
        tag: "green",
        wool: "lime_wool",
    },
    Team {
        name: "skyblock.team.amethyst",
        colour: 0xB07CFF,
        tag: "white",
        wool: "purple_wool",
    },
    Team {
        name: "skyblock.team.copper",
        colour: 0xD4874A,
        tag: "gold",
        wool: "brown_wool",
    },
    Team {
        name: "skyblock.team.bone",
        colour: 0xF3E9DC,
        tag: "grey",
        wool: "white_wool",
    },
    Team {
        name: "skyblock.team.rose",
        colour: 0xFF7FB0,
        tag: "red",
        wool: "pink_wool",
    },
    Team {
        name: "skyblock.team.sun",
        colour: 0xFFD84A,
        tag: "gold",
        wool: "yellow_wool",
    },
];

/// The island of each team, in their order: two teams face each other across the middle, four
/// stand on the axes, then the diagonals.
pub const ISLAND_ORDER: [usize; 8] = [0, 4, 2, 6, 1, 5, 3, 7];

/// A home island: its centre and the way out from the middle, a unit along x or z.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Island {
    pub centre: [i32; 2],
    pub out: [i32; 2],
}

/// The ways out of the four quarter turns, +x first, then +z, -x and -z.
const AXES: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/// The eight islands of the ring, every 45 degrees from +x toward +z.
pub fn islands() -> [Island; 8] {
    std::array::from_fn(|i| {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
        Island {
            centre: [
                (RING * angle.cos()).round() as i32,
                (RING * angle.sin()).round() as i32,
            ],
            out: AXES[i / 2],
        }
    })
}

/// The island of team `t`.
pub fn island_of(t: usize) -> Island {
    islands()[ISLAND_ORDER[t % ISLAND_ORDER.len()]]
}

/// Where things stand in an island's frame: the spawn, the trunk of the tree, the merchant, the
/// generator's cell (where the cobblestone forms) and the lava that feeds it, to its side.
const SPAWN_AT: [i32; 2] = [-1, 0];
const TREE_AT: [i32; 2] = [3, -3];
const SHOP_AT: [i32; 2] = [-3, -3];
const GEN_AT: [i32; 2] = [-3, 3];

/// What the basin of the generator holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasinPart {
    /// The water source under the generator's cell, which hardens the lava flowing in.
    Water,
    /// The lava source beside the generator's cell, which flows into it.
    Lava,
    /// A stone of the basin, or its lid of glass.
    Frame(&'static str),
}

impl BasinPart {
    /// The block it is.
    pub fn block(self) -> &'static str {
        match self {
            BasinPart::Water => WATER,
            BasinPart::Lava => LAVA,
            BasinPart::Frame(block) => block,
        }
    }
}

impl Island {
    /// The column `a` blocks out from the middle and `b` to its side.
    pub fn at(&self, a: i32, b: i32) -> [i32; 2] {
        let side = [-self.out[1], self.out[0]];
        [
            self.centre[0] + a * self.out[0] + b * side[0],
            self.centre[1] + a * self.out[1] + b * side[1],
        ]
    }

    /// The local coordinates `(a, b)` of the column `(x, z)`.
    pub fn local(&self, x: i32, z: i32) -> [i32; 2] {
        let (dx, dz) = (x - self.centre[0], z - self.centre[1]);
        let side = [-self.out[1], self.out[0]];
        [
            dx * self.out[0] + dz * self.out[1],
            dx * side[0] + dz * side[1],
        ]
    }

    fn cell(&self, [a, b]: [i32; 2], level: i32) -> [i32; 3] {
        let [x, z] = self.at(a, b);
        [x, SURFACE_Y + level, z]
    }

    /// Where its players come in, looking toward the middle.
    pub fn spawn(&self) -> [f32; 3] {
        let [x, z] = self.at(SPAWN_AT[0], SPAWN_AT[1]);
        [x as f32 + 0.5, FEET_Y, z as f32 + 0.5]
    }

    /// The yaw looking from its spawn toward the middle of the map, as `players.teleport-facing`
    /// takes it (0 toward -z, 90 toward -x, 180 toward +z, 270 toward +x).
    pub fn spawn_yaw(&self) -> f32 {
        let [x, _, z] = self.spawn();
        let yaw = x.atan2(z).to_degrees();
        yaw.rem_euclid(360.0)
    }

    /// The cell the merchant stands in, in his stall, and his feet.
    pub fn shop(&self) -> [i32; 3] {
        self.cell(SHOP_AT, 1)
    }

    pub fn shop_feet(&self) -> [f32; 3] {
        let [x, y, z] = self.shop();
        [x as f32 + 0.5, y as f32, z as f32 + 0.5]
    }

    /// The generator's cell, where the cobblestone forms: the forge watches it.
    pub fn generator(&self) -> [i32; 3] {
        self.cell(GEN_AT, 1)
    }

    /// The cells of the generator's basin and what each holds: the water under the generator's
    /// cell and the stone around it, the lava beside it, walled and lidded. The gameplay puts
    /// back whatever of them changed, each tick.
    pub fn basin(&self) -> Vec<([i32; 3], BasinPart)> {
        basin_cells()
            .into_iter()
            .map(|([a, b, level], part)| (self.cell([a, b], level), part))
            .collect()
    }

    /// The centre of its top, its feet level, over which its label shows.
    pub fn top(&self) -> [f32; 3] {
        [
            self.centre[0] as f32 + 0.5,
            FEET_Y,
            self.centre[1] as f32 + 0.5,
        ]
    }

    /// Whether the column `(x, z)` is on the island.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        let [a, b] = self.local(x, z);
        in_l(a, b)
    }

    /// The box of the island and what stands on it, which the gameplay takes away when nobody
    /// holds it.
    pub fn region(&self) -> ([i32; 3], [i32; 3]) {
        let reach = ISLAND_HALF + 1;
        (
            [
                self.centre[0] - reach,
                SURFACE_Y - 7,
                self.centre[1] - reach,
            ],
            [
                self.centre[0] + reach,
                SURFACE_Y + 7,
                self.centre[1] + reach,
            ],
        )
    }

    /// The boxes the team builds in with the upgrade Expansion at `expansion` (0 to 2): the box
    /// of its radius about the centre, less the generator's basin and the merchant's stall, cut
    /// into boxes (at most 32, as `players.set-build-zones` takes them). The generator's cell
    /// itself stays in: it is mined.
    pub fn build_zones(&self, expansion: usize) -> Vec<([i32; 3], [i32; 3])> {
        let radius = ZONE_RADII[expansion.min(ZONE_RADII.len() - 1)];
        let zone = (
            [
                self.centre[0] - radius,
                SURFACE_Y - ZONE_BELOW,
                self.centre[1] - radius,
            ],
            [
                self.centre[0] + radius,
                SURFACE_Y + ZONE_ABOVE,
                self.centre[1] + radius,
            ],
        );
        let mut boxes = vec![zone];
        for (low, high) in self.kept_out() {
            boxes = boxes
                .into_iter()
                .flat_map(|b| subtract(b, (low, high)))
                .collect();
        }
        boxes
    }

    /// The boxes no player builds or breaks in: the basin of the generator (the water and the
    /// stone around it, then the lava, its walls and its lid) and the merchant's stall, from its
    /// floor to its roof.
    fn kept_out(&self) -> [([i32; 3], [i32; 3]); 3] {
        let [ga, gb] = GEN_AT;
        let [sa, sb] = SHOP_AT;
        let boxed = |a: [i32; 2], b: [i32; 2], levels: [i32; 2]| {
            let one = self.cell([a[0], b[0]], levels[0]);
            let two = self.cell([a[1], b[1]], levels[1]);
            (
                [0, 1, 2].map(|i| one[i].min(two[i])),
                [0, 1, 2].map(|i| one[i].max(two[i])),
            )
        };
        [
            boxed([ga - 1, ga + 1], [gb - 1, gb + 1], [-1, 0]),
            boxed([ga - 1, ga + 1], [gb + 1, gb + 2], [1, 2]),
            boxed([sa - 1, sa + 1], [sb - 1, sb + 1], [0, 3]),
        ]
    }

    /// Whether `cell` is in a box no player builds in ([`Island::kept_out`]).
    pub fn kept(&self, cell: [i32; 3]) -> bool {
        self.kept_out()
            .iter()
            .any(|(low, high)| (0..3).all(|i| low[i] <= cell[i] && cell[i] <= high[i]))
    }

    /// Whether `cell` is in the build zone of the island at `expansion`, the kept boxes aside.
    pub fn in_zone(&self, cell: [i32; 3], expansion: usize) -> bool {
        self.build_zones(expansion)
            .iter()
            .any(|(low, high)| (0..3).all(|i| low[i] <= cell[i] && cell[i] <= high[i]))
    }
}

/// `whole` less `hole`, as at most six boxes: under and over it, then the four sides of its
/// height.
pub fn subtract(
    whole: ([i32; 3], [i32; 3]),
    hole: ([i32; 3], [i32; 3]),
) -> Vec<([i32; 3], [i32; 3])> {
    let (lo, hi) = whole;
    let cut_lo = [0, 1, 2].map(|i| hole.0[i].max(lo[i]));
    let cut_hi = [0, 1, 2].map(|i| hole.1[i].min(hi[i]));
    if (0..3).any(|i| cut_lo[i] > cut_hi[i]) {
        return vec![whole];
    }
    let mut out = Vec::new();
    let mut push = |a: [i32; 3], b: [i32; 3]| {
        if (0..3).all(|i| a[i] <= b[i]) {
            out.push((a, b));
        }
    };
    // under and over the hole, the whole width
    push(lo, [hi[0], cut_lo[1] - 1, hi[2]]);
    push([lo[0], cut_hi[1] + 1, lo[2]], hi);
    // in its height: the slabs on either side along x, then along z between them
    push([lo[0], cut_lo[1], lo[2]], [cut_lo[0] - 1, cut_hi[1], hi[2]]);
    push([cut_hi[0] + 1, cut_lo[1], lo[2]], [hi[0], cut_hi[1], hi[2]]);
    push(
        [cut_lo[0], cut_lo[1], lo[2]],
        [cut_hi[0], cut_hi[1], cut_lo[2] - 1],
    );
    push(
        [cut_lo[0], cut_lo[1], cut_hi[2] + 1],
        [cut_hi[0], cut_hi[1], hi[2]],
    );
    out
}

/// The basin in an island's frame: `[a, b, level]` (level 0 the island's top) and its part.
fn basin_cells() -> Vec<([i32; 3], BasinPart)> {
    let [ga, gb] = GEN_AT;
    let lava = [ga, gb + 1];
    let mut cells = vec![
        ([ga, gb, 0], BasinPart::Water),
        ([ga, gb, -1], BasinPart::Frame(BASIN)),
        ([lava[0], lava[1], 1], BasinPart::Lava),
        ([lava[0], lava[1], 2], BasinPart::Frame(BASIN_LID)),
    ];
    // the stone around the water, under the lava too
    for [da, db] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
        cells.push(([ga + da, gb + db, 0], BasinPart::Frame(BASIN)));
    }
    // the walls of the lava, but toward the generator's cell: glass, so that its glow shows
    for [da, db] in [[1, 0], [-1, 0], [0, 1]] {
        cells.push(([lava[0] + da, lava[1] + db, 1], BasinPart::Frame(BASIN_LID)));
    }
    cells
}

/// Whether `(a, b)` of an island's frame is on its L.
pub(crate) fn in_l(a: i32, b: i32) -> bool {
    a.abs() <= ISLAND_HALF && b.abs() <= ISLAND_HALF && !(a >= 1 && b >= 1)
}

/// How far in from the nearest edge of the L the column `(a, b)` is, 0 on the edge.
fn inside(a: i32, b: i32) -> i32 {
    let edges = (ISLAND_HALF - a.abs()).min(ISLAND_HALF - b.abs());
    let notch = match (a >= 1, b >= 1) {
        (true, false) => -b,
        (false, true) => -a,
        _ => (-a).max(-b),
    };
    edges.min(notch)
}

/// A number of the column `(x, z)`, the same each time, for the ragged undersides.
fn column_hash(x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

/// What of a tree is at `(dx, dy, dz)` from the foot of its trunk: a log, leaves, or nothing. A
/// trunk of five logs, two layers of leaves five wide (their corners cut), one three wide, a
/// cross at the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreePart {
    Log,
    Leaves,
}

pub fn tree_part(dx: i32, dy: i32, dz: i32) -> Option<TreePart> {
    let trunk = dx == 0 && dz == 0;
    match dy {
        0..=4 if trunk => Some(TreePart::Log),
        2 | 3 if dx.abs() <= 2 && dz.abs() <= 2 && !(dx.abs() == 2 && dz.abs() == 2) => {
            Some(TreePart::Leaves)
        }
        4 if dx.abs() <= 1 && dz.abs() <= 1 => Some(TreePart::Leaves),
        5 if dx.abs() + dz.abs() <= 1 => Some(TreePart::Leaves),
        _ => None,
    }
}

/// The cells of a tree grown from a sapling at `foot`, from its trunk up: its log and leaves.
pub fn tree_cells(foot: [i32; 3]) -> Vec<([i32; 3], TreePart)> {
    let mut cells = Vec::new();
    for dy in 0..=5 {
        for dz in -2..=2 {
            for dx in -2..=2 {
                if let Some(part) = tree_part(dx, dy, dz) {
                    cells.push(([foot[0] + dx, foot[1] + dy, foot[2] + dz], part));
                }
            }
        }
    }
    cells
}

/// The log and the leaves of the tree a sapling grows into: its own wood, the apple tree's on
/// oak; none for anything else.
pub fn sapling_tree(sapling: &str) -> Option<(&'static str, &'static str)> {
    Some(match sapling {
        "oak_sapling" => ("oak_log", "oak_leaves"),
        "spruce_sapling" => ("spruce_log", "spruce_leaves"),
        "jungle_sapling" => ("jungle_log", "jungle_leaves"),
        "willow_sapling" => ("willow_log", "willow_leaves"),
        "acacia_sapling" => ("acacia_log", "acacia_leaves"),
        "apple_sapling" => ("oak_log", "apple_leaves"),
        _ => return None,
    })
}

/// The saplings the winds grow.
pub const SAPLINGS: [&str; 6] = [
    "oak_sapling",
    "spruce_sapling",
    "jungle_sapling",
    "willow_sapling",
    "acacia_sapling",
    "apple_sapling",
];

/// The stage a crop or a bush grows into on a gust of the Fertile winds, none for a ripe one or
/// anything else (the game's `growth::next_stage`, with the berries).
pub fn next_stage(block: &str) -> Option<&'static str> {
    Some(match block {
        "rye_sprout" => "young_rye",
        "young_rye" => "ripe_rye",
        "carrot_sprout" => "young_carrots",
        "young_carrots" => "tall_carrots",
        "tall_carrots" => "ripe_carrots",
        "potato_sprout" => "young_potatoes",
        "young_potatoes" => "tall_potatoes",
        "tall_potatoes" => "ripe_potatoes",
        "berry_bush" => "ripe_berry_bush",
        _ => return None,
    })
}

/// The crops and bushes [`next_stage`] grows.
pub const GROWING: [&str; 9] = [
    "rye_sprout",
    "young_rye",
    "carrot_sprout",
    "young_carrots",
    "tall_carrots",
    "potato_sprout",
    "young_potatoes",
    "tall_potatoes",
    "berry_bush",
];

/// The block of the map in the cell `(x, y, z)` of the world, none for air: the islands with the
/// colour of the team `t` on `island_of(t)`, and Le Comptoir.
pub fn cell(x: i32, y: i32, z: i32) -> Option<&'static str> {
    let d = ((x * x + z * z) as f32).sqrt();
    if d <= COMPTOIR_RADIUS + 0.5 {
        return comptoir_cell(d, x, y, z);
    }
    for (t, &i) in ISLAND_ORDER.iter().enumerate() {
        let island = islands()[i];
        let [a, b] = island.local(x, z);
        if a.abs() <= ISLAND_HALF + 1 && b.abs() <= ISLAND_HALF + 1 {
            return island_cell(&TEAMS[t], a, b, y, x, z);
        }
    }
    None
}

fn island_cell(team: &Team, a: i32, b: i32, y: i32, x: i32, z: i32) -> Option<&'static str> {
    let level = y - SURFACE_Y;
    if let Some(&(_, part)) = basin_cells().iter().find(|(at, _)| *at == [a, b, level]) {
        return Some(part.block());
    }
    if [a, b] == GEN_AT && level == 1 {
        return Some(COBBLESTONE);
    }
    let tree = tree_part(a - TREE_AT[0], level - 1, b - TREE_AT[1]);
    if let Some(part) = tree {
        return Some(match part {
            TreePart::Log => OAK_LOG,
            TreePart::Leaves => OAK_LEAVES,
        });
    }
    if level > 0 {
        return stall_cell(team, a, b, level);
    }
    if !in_l(a, b) {
        return None;
    }
    let inside = inside(a, b);
    match level {
        0 if inside == 0 && (a + b).rem_euclid(2) == 0 => Some(team.wool),
        0 => Some(GRASS),
        -2..=-1 => Some(DIRT),
        _ => {
            let hang = inside.min(3) + (column_hash(x, z) % 2) as i32;
            (level >= -2 - hang).then_some(ROCK)
        }
    }
}

/// The merchant's stall around `SHOP_AT`: a counter all about him, a wall behind him (toward the
/// middle: `a` grows away from it) that holds an awning striped with the team's colour over it
/// all, so that he stays in it and is seen and traded with over the counter from the front or
/// the sides: from the spawn, a post at the front hid him.
fn stall_cell(team: &Team, a: i32, b: i32, level: i32) -> Option<&'static str> {
    let (da, db) = (a - SHOP_AT[0], b - SHOP_AT[1]);
    if da.abs() > 1 || db.abs() > 1 {
        return None;
    }
    match level {
        3 if db == 0 => Some(AWNING),
        3 => Some(team.wool),
        1 if (da, db) != (0, 0) => Some(STALL),
        2 if da == -1 => Some(STALL),
        _ => None,
    }
}

fn comptoir_cell(d: f32, x: i32, y: i32, z: i32) -> Option<&'static str> {
    if d > COMPTOIR_RADIUS {
        return None;
    }
    let level = y - SURFACE_Y;
    if level <= 0 {
        let inside = (COMPTOIR_RADIUS - d) as i32;
        let hang = 1 + inside.min(4) + (column_hash(x, z) % 2) as i32;
        return match level {
            0 if d > COMPTOIR_RADIUS - 1.2 => Some(DECK_TRIM),
            0 if (2.5..3.5).contains(&d) => Some(DECK_INLAY),
            0 => Some(DECK),
            _ if level >= -hang => Some(DECK_ROCK),
            _ => None,
        };
    }
    // eight low posts on its rim, a lantern on each, between the islands seen from the middle
    if (x.abs(), z.abs()) == (6, 3) || (x.abs(), z.abs()) == (3, 6) {
        return match level {
            1 => Some(POST),
            2 => Some(LANTERN),
            _ => None,
        };
    }
    None
}

/// Every block of the map, by its cell in the world.
pub fn map() -> Vec<([i32; 3], &'static str)> {
    let mut cells = Vec::new();
    for y in MAP_AT[1]..MAP_AT[1] + MAP_SIZE[1] {
        for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
            for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
                if let Some(block) = cell(x, y, z) {
                    cells.push(([x, y, z], block));
                }
            }
        }
    }
    cells
}

/// The marks of the saved map, from its lowest corner: Le Comptoir, and each island's spawn,
/// merchant and generator, by its team.
pub fn marks() -> BTreeMap<String, [i32; 3]> {
    let local = |[x, y, z]: [i32; 3]| [x - MAP_AT[0], y - MAP_AT[1], z - MAP_AT[2]];
    let feet = |[x, y, z]: [f32; 3]| [x.floor() as i32, y as i32, z.floor() as i32];
    let mut marks = BTreeMap::new();
    marks.insert("comptoir".to_string(), local(feet(WAITING_SPAWN)));
    for t in 0..TEAMS.len() {
        let island = island_of(t);
        marks.insert(format!("spawn{t}"), local(feet(island.spawn())));
        marks.insert(format!("shop{t}"), local(island.shop()));
        marks.insert(format!("gen{t}"), local(island.generator()));
    }
    marks
}

/// The map as the saved map of the pack, `maps/skyblock.ron` (`docs/MODS.md`, "Saved maps"):
/// its palette in the order of the first cell of each block, its cells in runs over x, then z,
/// then y, and its marks. Its liquids are sources (level 0), its blocks unturned.
pub fn saved_map() -> String {
    let mut palette: Vec<&str> = Vec::new();
    let mut runs: Vec<(u32, usize)> = Vec::new();
    for y in MAP_AT[1]..MAP_AT[1] + MAP_SIZE[1] {
        for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
            for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
                let index = cell(x, y, z).map_or(0, |block| {
                    match palette.iter().position(|&known| known == block) {
                        Some(i) => i + 1,
                        None => {
                            palette.push(block);
                            palette.len()
                        }
                    }
                });
                match runs.last_mut() {
                    Some((count, last)) if *last == index => *count += 1,
                    _ => runs.push((1, index)),
                }
            }
        }
    }
    let mut text = String::from(
        "// The map of Skyblock, written by `common::saved_map` (`UPDATE_MAP=1 cargo test -p common`\n\
         // in data/network/skyblock/mod), whose tests check that it is the map of `common`.\n(\n",
    );
    text.push_str("    version: 1,\n");
    let [sx, sy, sz] = MAP_SIZE;
    text.push_str(&format!("    size: ({sx}, {sy}, {sz}),\n    palette: [\n"));
    for block in &palette {
        text.push_str(&format!("        (block: \"{block}\"),\n"));
    }
    text.push_str("    ],\n    marks: {\n");
    for (name, [x, y, z]) in marks() {
        text.push_str(&format!("        \"{name}\": ({x}, {y}, {z}),\n"));
    }
    text.push_str("    },\n    cells: [\n");
    for line in runs.chunks(12) {
        let line: Vec<String> = line.iter().map(|(n, c)| format!("({n}, {c})")).collect();
        text.push_str(&format!("        {},\n", line.join(", ")));
    }
    text.push_str("    ],\n)\n");
    text
}

/// The ores the forge turns the generator's cobblestone into, in the order of the columns of
/// [`FORGE`]: cobblestone first (it stays).
pub const ORES: [&str; 7] = [
    COBBLESTONE,
    "coal_ore",
    "copper_ore",
    "iron_ore",
    "tin_ore",
    "gold_ore",
    "diamond_ore",
];

/// The chances, in percents, of each of [`ORES`] at each tier of the forge (0, then the upgrades
/// Forge I to IV): each row sums to 100.
pub const FORGE: [[u32; 7]; 5] = [
    [100, 0, 0, 0, 0, 0, 0],
    [84, 8, 5, 3, 0, 0, 0],
    [72, 9, 6, 7, 3, 3, 0],
    [61, 9, 6, 10, 4, 7, 3],
    [50, 10, 6, 12, 5, 10, 7],
];
pub const MAX_FORGE: usize = FORGE.len() - 1;

/// What the cobblestone formed at a forge of `tier` becomes for a roll of `roll` (0 to 99): an
/// index of [`ORES`].
pub fn forged(tier: usize, roll: u32) -> usize {
    let row = FORGE[tier.min(MAX_FORGE)];
    let mut left = roll % 100;
    for (i, &chance) in row.iter().enumerate() {
        if left < chance {
            return i;
        }
        left -= chance;
    }
    0
}

/// The level of the blocks a pickaxe harvests (the game's `ToolTier::mining_level`); none for
/// what is no pickaxe.
pub fn pickaxe_level(item: &str) -> Option<u32> {
    Some(match item {
        "wooden_pickaxe" | "golden_pickaxe" => 0,
        "stone_pickaxe" | "bronze_pickaxe" => 1,
        "iron_pickaxe" => 2,
        "diamond_pickaxe" => 3,
        _ => return None,
    })
}

/// What a block of the generator's cell (one of [`ORES`]) yields to a pickaxe of `level`: the
/// item and how many, as the content drops it (`ores.ron`); none when the pickaxe is too weak.
/// The gameplay gives it to the miner's hand: what the engine drops there pops back into the
/// cell and sinks into the water under it, out of reach.
pub fn generator_yield(block: &str, level: u32) -> Option<(&'static str, u32)> {
    let (item, needs) = match block {
        "cobblestone" => ("cobblestone", 0),
        "coal_ore" => ("coal", 0),
        "copper_ore" => ("copper_ore", 0),
        "iron_ore" => ("iron_ore", 1),
        "tin_ore" => ("tin_ore", 1),
        "gold_ore" => ("gold_ore", 2),
        "diamond_ore" => ("diamond", 2),
        _ => return None,
    };
    (level >= needs).then_some((item, 1))
}

/// A small random draw of the round (SplitMix64), seeded when it starts: the same seed draws the
/// same ores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw(pub u64);

impl Draw {
    pub fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`.
    pub fn below(&mut self, n: u32) -> u32 {
        (self.roll() % u64::from(n.max(1))) as u32
    }
}

/// The points a block is worth to the island level when a player of its team places it in its
/// zone (and takes back when it is broken): the rarer and the more worked, the more. A block not
/// named here is worth `DEFAULT_POINTS`; the plants, the liquids and what a click places but is
/// no building (a torch, a sapling) nothing.
pub fn points(block: &str) -> u32 {
    match block {
        "diamond_block" => 400,
        "gold_block" => 120,
        "iron_block" | "bronze_block" => 60,
        "tin_block" => 50,
        "copper_block" => 40,
        "coal_block" => 30,
        "obsidian" => 10,
        "furnace" | "crafting_table" | "chest" | "barrel" => 5,
        "stone" | "hewn_stone" | "brick_wall" | "glass" | "slate" | "limestone" => 3,
        name if name.ends_with("_log") || name.ends_with("_wool") => 2,
        name if name.ends_with("_sapling")
            || name.ends_with("_leaves")
            || next_stage(name).is_some()
            || name.starts_with("ripe_")
            || matches!(name, "water" | "lava" | "torch" | "wall_torch" | "fire") =>
        {
            0
        }
        _ => DEFAULT_POINTS,
    }
}
pub const DEFAULT_POINTS: u32 = 1;

/// The blocks whose points are not `DEFAULT_POINTS`: the gameplay, which knows a block by its
/// number only, reads their numbers once and counts every other block at the default.
pub fn valued_blocks() -> Vec<String> {
    let mut names: Vec<String> = [
        "diamond_block",
        "gold_block",
        "iron_block",
        "bronze_block",
        "tin_block",
        "copper_block",
        "coal_block",
        "obsidian",
        "furnace",
        "crafting_table",
        "chest",
        "barrel",
        "stone",
        "hewn_stone",
        "brick_wall",
        "glass",
        "slate",
        "limestone",
        "water",
        "lava",
        "torch",
        "wall_torch",
        "fire",
        "ripe_rye",
        "ripe_carrots",
        "ripe_potatoes",
        "ripe_berry_bush",
    ]
    .iter()
    .chain(&GROWING)
    .chain(&SAPLINGS)
    .map(|name| name.to_string())
    .collect();
    for wood in ["oak", "spruce", "jungle", "willow", "acacia"] {
        names.push(format!("{wood}_log"));
        names.push(format!("{wood}_leaves"));
    }
    names.push("apple_leaves".to_string());
    for colour in WOOL_COLOURS {
        names.push(format!("{colour}_wool"));
    }
    names
}

/// The colours of the wool.
const WOOL_COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The points of a level.
pub const POINTS_PER_LEVEL: u32 = 100;

/// The level of `points`, and the percent of the way to the next.
pub fn level(points: u32) -> (u32, u32) {
    (points / POINTS_PER_LEVEL, points % POINTS_PER_LEVEL)
}

/// The id of the option of the waiting room that sets the players of an island: one (`solo`, the
/// default) or two (`duo`).
pub const TEAM_SIZE: &str = "team_size";

/// The players of an island for the choice `choice` of [`TEAM_SIZE`].
pub fn per_team(choice: &str) -> usize {
    if choice == "duo" {
        2
    } else {
        1
    }
}

/// The id of the option of the waiting room that sets the length of the round, and its seconds
/// for each choice (`normal`, 15 minutes, by default).
pub const LENGTH: &str = "length";

pub fn length_secs(choice: &str) -> u64 {
    match choice {
        "short" => 10 * 60,
        "long" => 20 * 60,
        _ => 15 * 60,
    }
}

/// How the players of a round are dealt into islands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub teams: usize,
    pub players: usize,
}

impl Mode {
    /// `players` in teams of `per_team`: one island a team, eight at most.
    pub fn of(players: usize, per_team: usize) -> Self {
        let teams = players.div_ceil(per_team.max(1)).clamp(1, TEAMS.len());
        Mode { teams, players }
    }

    /// The team of the `index`-th player, in the order of arrival: dealt in blocks, so that two
    /// friends who came together share an island.
    pub fn team_of(self, index: usize) -> usize {
        (index * self.teams / self.players.max(1)).min(self.teams - 1)
    }

    /// The team of each player, in the order of arrival ([`Mode::team_of`]), which the kit
    /// changes to put the members of a group of the network together (`Ctx::party_teams`).
    pub fn usual(self) -> Vec<usize> {
        (0..self.players).map(|index| self.team_of(index)).collect()
    }
}

/// The placement of each team by its points, from 1, ties sharing theirs.
pub fn placements(points: &[u32]) -> Vec<u32> {
    points
        .iter()
        .map(|p| 1 + points.iter().filter(|o| *o > p).count() as u32)
        .collect()
}

/// The roman number of a tier, from 1; empty for 0.
pub fn roman(level: u32) -> &'static str {
    ["", "I", "II", "III", "IV"]
        .get(level as usize)
        .copied()
        .unwrap_or("")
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

/// An island as the side panel shows it.
pub struct Row<'a> {
    pub name: &'a str,
    pub tag: &'a str,
    pub points: u32,
    pub mine: bool,
}

/// What the viewer of the side panel holds: its island's points, its forge's tier, its coins,
/// the challenges its team did.
pub struct Mine {
    pub points: u32,
    pub forge: usize,
    pub coins: u32,
    pub done: challenges::Done,
}

/// What goes on in the round, for the side panel: the order open (the key of its name, its
/// seconds left, the name of the team that took it first) and the next moment of the timeline
/// (the key of its name, its seconds to come).
#[derive(Default)]
pub struct Life {
    pub order: Option<(String, u64, Option<&'static str>)>,
    pub next: Option<(&'static str, u64)>,
}

/// The side panel holds 15 lines at most.
pub const SIDEBAR_LINES: usize = 15;
/// The challenges to come it names.
const NEXT_CHALLENGES: usize = 2;

/// `secs` as `m:ss`.
pub fn mm_ss(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// The side panel: the time left, the viewer's level and its progress, its forge and its coins,
/// its challenges and the next two, the order open and the next event, then the islands, the
/// best first, the viewer's always; lines of the lang files. When the islands do not fit under
/// all that (8 of them under a viewer's lines), the next challenges go first, then the blank
/// lines between the viewer's and the round's, so that every island is ranked.
pub fn sidebar(left: &str, mine: Option<Mine>, life: &Life, rows: &mut [Row]) -> Vec<String> {
    // each line with the rank it goes at when room lacks, 0 for never
    let mut head = vec![(0, lang("skyblock.sidebar.left", &[left]))];
    if let Some(mine) = &mine {
        let (level, percent) = level(mine.points);
        head.push((3, String::new()));
        head.push((
            0,
            lang(
                "skyblock.sidebar.level",
                &[&level.to_string(), &percent.to_string()],
            ),
        ));
        let forge = match mine.forge {
            0 => "skyblock.sidebar.forge_none".to_string(),
            tier => roman(tier as u32).to_string(),
        };
        head.push((
            0,
            lang("skyblock.sidebar.forge", &[&forge, &mine.coins.to_string()]),
        ));
        head.push((
            0,
            lang(
                "skyblock.sidebar.challenges",
                &[
                    &mine.done.count().to_string(),
                    &challenges::CHALLENGES.len().to_string(),
                ],
            ),
        ));
        for c in mine.done.next().take(NEXT_CHALLENGES) {
            head.push((1, lang("skyblock.sidebar.next_challenge", &[&c.key()])));
        }
    }
    if life.order.is_some() || life.next.is_some() {
        head.push((2, String::new()));
    }
    if let Some((order, secs, first)) = &life.order {
        head.push((
            0,
            match first {
                None => lang("skyblock.sidebar.order", &[order, &mm_ss(*secs)]),
                Some(team) => lang("skyblock.sidebar.order_taken", &[order, team]),
            },
        ));
    }
    if let Some((event, secs)) = life.next {
        head.push((0, lang("skyblock.sidebar.next", &[event, &mm_ss(secs)])));
    }
    head.push((0, String::new()));
    for rank in 1..=3 {
        if head.len() + rows.len() <= SIDEBAR_LINES {
            break;
        }
        head.retain(|&(r, _)| r != rank);
    }
    let mut lines: Vec<String> = head.into_iter().map(|(_, line)| line).collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.points));
    let room = SIDEBAR_LINES.saturating_sub(lines.len()).max(1);
    let mine_at = rows.iter().position(|row| row.mine);
    for (i, row) in rows.iter().enumerate() {
        // the last line of room kept for the viewer's island when it is lower
        let shown = match mine_at {
            Some(m) if m >= room => i + 1 < room || i == m,
            _ => i < room,
        };
        if !shown {
            continue;
        }
        let mark = if row.mine { ">" } else { " " };
        let tag = format!("{{{}}}", row.tag);
        let (level, _) = level(row.points);
        lines.push(lang(
            "skyblock.sidebar.island",
            &[mark, &tag, row.name, &level.to_string()],
        ));
    }
    lines
}

#[cfg(test)]
mod tests;
