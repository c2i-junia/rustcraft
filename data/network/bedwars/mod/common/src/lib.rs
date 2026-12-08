//! The map and the rules of Bed Wars, shared by the pack's mod and its tests: four bases of basalt
//! over the void around a middle island, each with its bed (two bedrolls of its team's colour),
//! its forge (iron and gold dropped on its pad) and its shopkeeper; four small islands of diamonds
//! between the bases, and the crystals at the middle. No bridge joins them: the players build
//! their own. A glass gallery high over the middle, where the players wait and come back from a
//! death. The map is a saved map of the pack (`maps/bedwars.ron`), which [`saved_map`] writes
//! from [`map`] and the tests check; the gameplay lays it with the kit's `Arena` and puts it back
//! before each round. Pure, with no dependency but serde: tested natively.
//!
//! A duel plays the bases of the west and the east, facing each other across the middle; the
//! gameplay takes the bases nobody holds away for the round.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub mod bots;

pub const TICKS_PER_SECOND: u64 = 20;

/// The top blocks of the islands: the players' feet are on `FEET_Y`.
pub const SURFACE_Y: i32 = 64;
pub const FEET_Y: f32 = (SURFACE_Y + 1) as f32;
/// How far each base's middle is from the middle of the map, along its axis.
pub const BASE_DISTANCE: i32 = 26;
/// A base, in its own frame (`a` out from the middle, `b` to its side): from `BASE_FRONT` (the
/// edge toward the middle) to `BASE_BACK`, and `BASE_HALF` to each side.
pub const BASE_FRONT: i32 = -6;
pub const BASE_BACK: i32 = 8;
pub const BASE_HALF: i32 = 7;
/// The middle island, a disk, and the islands of diamonds, smaller, on the diagonals.
pub const MIDDLE_RADIUS: f32 = 7.5;
pub const DIAMOND_ISLAND_AT: i32 = 16;
pub const DIAMOND_RADIUS: f32 = 3.2;
/// The deepest the islands hang under their top.
pub const DEPTH: i32 = 12;
/// Feet under this height fell into the void: a few blocks under the lowest bridge, so that a
/// fall kills within a second.
pub const FALL_Y: f32 = (SURFACE_Y - 16) as f32;
/// The lowest and the highest cells the players build in: no towers to the sky, no bridges
/// far under the islands.
pub const BUILD_LOW: i32 = SURFACE_Y - 10;
pub const BUILD_HIGH: i32 = SURFACE_Y + 16;

/// The saved map: its name, its lowest corner in the world and its size. The gameplay lays it
/// there, unturned.
pub const MAP_NAME: &str = "bedwars";
pub const MAP_AT: [i32; 3] = [-37, SURFACE_Y - 16, -37];
pub const MAP_SIZE: [i32; 3] = [75, 58, 75];

/// The gallery: a glass box over the middle, its floor at `GALLERY_Y`, `GALLERY_HALF` from the
/// origin each way, where the players wait and come back from a death, out of reach of the
/// fight. Near the origin, so that a client joining loads it at once.
pub const GALLERY_Y: i32 = 100;
pub const GALLERY_HALF: i32 = 5;
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, 0.5];

/// The blocks of the map that matter to the rules.
const ISLAND_TOP: &str = "polished_basalt";
const ISLAND_ROCK: &str = "basalt";
const PLAZA: &str = "polished_slate";
const PLAZA_TRIM: &str = "chiseled_slate";
const FORGE_PAD: &str = "iron_block";
const DIAMOND_PAD: &str = "diamond_block";
const CRYSTAL_PAD: &str = "glowcrystal";
const STALL: &str = "spruce_planks";
const STALL_ROOF: &str = "acacia_planks";
const GLASS: &str = "glass";
const LANTERN: &str = "lantern";

/// What the players gather and spend: the forge of their base gives iron and gold, the islands
/// of diamonds diamonds (the team upgrades), the middle crystals (the best wares).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resource {
    Iron,
    Gold,
    Diamond,
    Crystal,
}

impl Resource {
    pub const ALL: [Resource; 4] = [
        Resource::Iron,
        Resource::Gold,
        Resource::Diamond,
        Resource::Crystal,
    ];

    /// The item it is.
    pub fn item(self) -> &'static str {
        match self {
            Resource::Iron => "iron_ingot",
            Resource::Gold => "gold_ingot",
            Resource::Diamond => "diamond",
            Resource::Crystal => "crystal_shard",
        }
    }

    /// Its name in the keys of the language files (`bedwars.loot.iron`).
    pub fn key(self) -> &'static str {
        match self {
            Resource::Iron => "iron",
            Resource::Gold => "gold",
            Resource::Diamond => "diamond",
            Resource::Crystal => "crystal",
        }
    }

    /// The most of it a generator lets lie on its pad: past it, it waits for a player.
    pub fn cap(self) -> u32 {
        match self {
            Resource::Iron => 48,
            Resource::Gold => 12,
            Resource::Diamond => 4,
            Resource::Crystal => 3,
        }
    }
}

/// A team: its name (a key of the language files), its colour, its tag of the side panel, and
/// the blocks of its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Team {
    pub name: &'static str,
    pub colour: u32,
    pub tag: &'static str,
    pub wool: &'static str,
    pub clay: &'static str,
    pub glass: &'static str,
    pub concrete: &'static str,
    pub bed: &'static str,
    pub lantern: &'static str,
}

/// The teams, in the order they take the bases: Braise and Givre first, as everywhere, facing
/// each other.
pub const TEAMS: [Team; 4] = [
    Team {
        name: "bedwars.team.braise",
        colour: 0xFF6A1A,
        tag: "ember",
        wool: "orange_wool",
        clay: "orange_terracotta",
        glass: "orange_stained_glass",
        concrete: "orange_concrete",
        bed: "orange_bedroll",
        lantern: "orange_lantern",
    },
    Team {
        name: "bedwars.team.givre",
        colour: 0x5FE1FF,
        tag: "frost",
        wool: "light_blue_wool",
        clay: "light_blue_terracotta",
        glass: "light_blue_stained_glass",
        concrete: "light_blue_concrete",
        bed: "light_blue_bedroll",
        lantern: "light_blue_lantern",
    },
    Team {
        name: "bedwars.team.moss",
        colour: 0x4ED69A,
        tag: "green",
        wool: "lime_wool",
        clay: "lime_terracotta",
        glass: "lime_stained_glass",
        concrete: "lime_concrete",
        bed: "lime_bedroll",
        lantern: "lime_lantern",
    },
    Team {
        name: "bedwars.team.amethyst",
        colour: 0xB07CFF,
        tag: "white",
        wool: "purple_wool",
        clay: "purple_terracotta",
        glass: "purple_stained_glass",
        concrete: "purple_concrete",
        bed: "purple_bedroll",
        lantern: "purple_lantern",
    },
];

/// A base: its middle, and the way out from the middle of the map (a unit along x or z).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Base {
    pub centre: [i32; 2],
    pub out: [i32; 2],
}

/// The bases, west, east, north and south of the middle: the team `t` holds `BASES[t]`, so that
/// the two teams of a duel face each other across it.
pub const BASES: [Base; 4] = [
    Base {
        centre: [-BASE_DISTANCE, 0],
        out: [-1, 0],
    },
    Base {
        centre: [BASE_DISTANCE, 0],
        out: [1, 0],
    },
    Base {
        centre: [0, -BASE_DISTANCE],
        out: [0, -1],
    },
    Base {
        centre: [0, BASE_DISTANCE],
        out: [0, 1],
    },
];

/// Where things stand in a base's frame: the bed (its head, then its foot, out from it), the
/// forge's pad, the shopkeeper.
const BED_AT: i32 = 3;
const FORGE_AT: i32 = 7;
const SHOP_AT: [i32; 2] = [0, -5];

impl Base {
    /// The column `a` blocks out from the middle (away from the middle of the map) and `b` to
    /// its side.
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

    /// The two cells of its bed, on its top: the foot, toward the middle, then the head (a bed
    /// of the game, its head marked and both halves turned toward the foot).
    pub fn bed(&self) -> [[i32; 3]; 2] {
        [BED_AT, BED_AT + 1].map(|a| {
            let [x, z] = self.at(a, 0);
            [x, SURFACE_Y + 1, z]
        })
    }

    /// The way its bed is turned, as a saved map writes it: the side of a cell its foot is
    /// toward (`BlockDirection`, the front north), the head one step the other way.
    pub fn bed_facing(&self) -> &'static str {
        match self.out {
            [-1, 0] => "Right",
            [1, 0] => "Left",
            [0, -1] => "Back",
            _ => "Front",
        }
    }

    /// The middle of its bed.
    pub fn bed_centre(&self) -> [f32; 3] {
        let [head, foot] = self.bed();
        [
            (head[0] + foot[0]) as f32 / 2.0 + 0.5,
            FEET_Y + 0.3,
            (head[2] + foot[2]) as f32 / 2.0 + 0.5,
        ]
    }

    /// Where its players come in, at its middle, looking toward the middle of the map.
    pub fn spawn(&self) -> [f32; 3] {
        [
            self.centre[0] as f32 + 0.5,
            FEET_Y,
            self.centre[1] as f32 + 0.5,
        ]
    }

    /// The yaw looking toward the middle, as `players.teleport-facing` takes it (0 toward -z, 90
    /// toward -x, 180 toward +z, 270 toward +x).
    pub fn spawn_yaw(&self) -> f32 {
        match self.out {
            [0, 1] => 0.0,
            [0, -1] => 180.0,
            [1, 0] => 90.0,
            _ => 270.0,
        }
    }

    /// Where its forge drops the iron and the gold: over its pad.
    pub fn forge(&self) -> [f32; 3] {
        let [x, z] = self.at(FORGE_AT, 0);
        [x as f32 + 0.5, FEET_Y + 0.1, z as f32 + 0.5]
    }

    /// The cell the shopkeeper stands in, in his stall.
    pub fn shop(&self) -> [i32; 3] {
        let [x, z] = self.at(SHOP_AT[0], SHOP_AT[1]);
        [x, SURFACE_Y + 1, z]
    }

    /// The feet of the shopkeeper.
    pub fn shop_feet(&self) -> [f32; 3] {
        let [x, y, z] = self.shop();
        [x as f32 + 0.5, y as f32, z as f32 + 0.5]
    }

    /// Whether `cell` is in the shopkeeper's stall or just in front of its counter: the cells
    /// of the stall up to its roof, and the row before it, two high, where its buyers stand.
    pub fn in_stall(&self, [x, y, z]: [i32; 3]) -> bool {
        let [a, b] = self.local(x, z);
        let (da, db) = (a - SHOP_AT[0], b - SHOP_AT[1]);
        let level = y - SURFACE_Y;
        da.abs() <= 1
            && ((-1..=1).contains(&db) && (1..=3).contains(&level)
                || db == 2 && (1..=2).contains(&level))
    }

    /// Whether the column `(x, z)` is on the base.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        let [a, b] = self.local(x, z);
        let inside = (BASE_FRONT..=BASE_BACK).contains(&a) && b.abs() <= BASE_HALF;
        let corner = b.abs() >= BASE_HALF - 1 && (a <= BASE_FRONT + 1 || a >= BASE_BACK - 1);
        inside && !corner
    }

    /// Whether the feet at `at` are within reach of the base, where its traps spring and its
    /// heal pool heals: over its island, and a little around it.
    pub fn near(&self, at: [f32; 3]) -> bool {
        let [x, z] = [at[0].floor() as i32, at[2].floor() as i32];
        let [a, b] = self.local(x, z);
        (BASE_FRONT - BASE_REACH..=BASE_BACK + 2).contains(&a)
            && b.abs() <= BASE_HALF + 2
            && (SURFACE_Y - 6) as f32 <= at[1]
            && at[1] <= (SURFACE_Y + 14) as f32
    }

    /// The box of its island and what stands on it, which the gameplay takes away when nobody
    /// holds the base.
    pub fn region(&self) -> ([i32; 3], [i32; 3]) {
        let corners = [
            self.at(BASE_FRONT, -BASE_HALF),
            self.at(BASE_BACK, BASE_HALF),
        ];
        let low = [
            corners[0][0].min(corners[1][0]),
            SURFACE_Y - DEPTH,
            corners[0][1].min(corners[1][1]),
        ];
        let high = [
            corners[0][0].max(corners[1][0]),
            SURFACE_Y + 4,
            corners[0][1].max(corners[1][1]),
        ];
        (low, high)
    }
}

/// How far in front of a base's edge its traps and its heal pool reach.
const BASE_REACH: i32 = 4;

/// The middles of the islands of diamonds, on the diagonals between the bases.
pub const DIAMOND_ISLANDS: [[i32; 2]; 4] = [
    [-DIAMOND_ISLAND_AT, -DIAMOND_ISLAND_AT],
    [DIAMOND_ISLAND_AT, -DIAMOND_ISLAND_AT],
    [DIAMOND_ISLAND_AT, DIAMOND_ISLAND_AT],
    [-DIAMOND_ISLAND_AT, DIAMOND_ISLAND_AT],
];

/// Where a generator of diamonds drops them, and the one of crystals at the middle.
pub fn diamond_drops() -> [[f32; 3]; 4] {
    DIAMOND_ISLANDS.map(|[x, z]| [x as f32 + 0.5, FEET_Y + 0.1, z as f32 + 0.5])
}
pub const CRYSTAL_DROP: [f32; 3] = [0.5, FEET_Y + 0.1, 0.5];

fn distance(a: [i32; 2], b: [i32; 2]) -> f32 {
    let (dx, dz) = ((a[0] - b[0]) as f32, (a[1] - b[1]) as f32);
    (dx * dx + dz * dz).sqrt()
}

/// A number of the column `(x, z)`, the same each time, for the ragged undersides.
fn column_hash(x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h
}

/// How deep under its top a column `d` in from the edge of an island hangs.
fn hang(inside: f32, x: i32, z: i32) -> i32 {
    let depth = 2.0 + inside * 1.3 + (column_hash(x, z) % 3) as f32;
    (depth as i32).min(DEPTH)
}

/// The copy of the bed of team `t`, its foot then its head, kept in the rock under the middle:
/// `world.set-block` lays a block unturned, so the gameplay puts a bed back by copying it
/// (`world.copy`), turned and whole.
pub fn bed_vault(t: usize) -> [[i32; 3]; 2] {
    let out = BASES[t].out;
    [2, 3].map(|d| [out[0] * d, SURFACE_Y - 3, out[1] * d])
}

/// How a cell of a bed is turned, as a saved map writes it: its facing and its level (1 for its
/// head); none for any other cell.
pub fn bed_part(at: [i32; 3]) -> Option<(&'static str, u8)> {
    (0..TEAMS.len()).find_map(|t| {
        let facing = BASES[t].bed_facing();
        [BASES[t].bed(), bed_vault(t)]
            .iter()
            .find_map(|cells| cells.iter().position(|&c| c == at))
            .map(|half| (facing, half as u8))
    })
}

/// The block of the map in the cell `(x, y, z)` of the world, none for air: the bases with the
/// colour of the team `t` on `BASES[t]`, their beds, the middle, the islands of diamonds and the
/// gallery.
pub fn cell(x: i32, y: i32, z: i32) -> Option<&'static str> {
    if let Some(t) = (0..TEAMS.len()).find(|&t| bed_vault(t).contains(&[x, y, z])) {
        return Some(TEAMS[t].bed);
    }
    if let Some(block) = gallery(x, y, z) {
        return Some(block);
    }
    for (t, base) in BASES.iter().enumerate() {
        if base.holds(x, z) {
            return base_cell(base, &TEAMS[t], x, y, z);
        }
    }
    let d = distance([x, z], [0, 0]);
    if d <= MIDDLE_RADIUS {
        return middle_cell(d, x, y, z);
    }
    for centre in DIAMOND_ISLANDS {
        let d = distance([x, z], centre);
        if d <= DIAMOND_RADIUS {
            return diamond_cell(d, [x - centre[0], z - centre[1]], x, y, z);
        }
    }
    None
}

fn base_cell(base: &Base, team: &Team, x: i32, y: i32, z: i32) -> Option<&'static str> {
    let [a, b] = base.local(x, z);
    // how far in from the nearest edge, for the underside
    let inside = (a - BASE_FRONT).min(BASE_BACK - a).min(BASE_HALF - b.abs()) as f32;
    if y <= SURFACE_Y {
        if y < SURFACE_Y - hang(inside, x, z) {
            return None;
        }
        if y < SURFACE_Y {
            return Some(ISLAND_ROCK);
        }
        let forge = (a - FORGE_AT).abs() <= 1 && b.abs() <= 1;
        return Some(if [a, b] == [FORGE_AT, 0] {
            FORGE_PAD
        } else if forge {
            PLAZA
        } else if inside < 1.0 {
            team.concrete
        } else {
            ISLAND_TOP
        });
    }
    let level = y - SURFACE_Y;
    if b == 0 && (a == BED_AT || a == BED_AT + 1) && level == 1 {
        return Some(team.bed);
    }
    // two lanterns of its colour either side of the forge
    if a == FORGE_AT && b.abs() == 2 && level == 1 {
        return Some(team.lantern);
    }
    stall_cell(a, b, level)
}

/// The shopkeeper's stall around `SHOP_AT`: walls behind and beside him two high, a counter in
/// front toward the base's middle, a roof over it all, so that he stays in it and is traded with
/// over the counter.
fn stall_cell(a: i32, b: i32, level: i32) -> Option<&'static str> {
    let [sa, sb] = SHOP_AT;
    let (da, db) = (a - sa, b - sb);
    if da.abs() > 1 || db.abs() > 1 {
        return None;
    }
    match level {
        3 => Some(STALL_ROOF),
        // the counter, toward the base's middle (`b` grows toward it)
        1 if (da, db) == (0, 1) => Some(STALL),
        1 | 2 if db <= 0 && (da, db) != (0, 0) => Some(STALL),
        _ => None,
    }
}

fn middle_cell(d: f32, x: i32, y: i32, z: i32) -> Option<&'static str> {
    if y <= SURFACE_Y {
        if y < SURFACE_Y - hang(MIDDLE_RADIUS - d + 1.0, x, z) {
            return None;
        }
        if y < SURFACE_Y {
            return Some(ISLAND_ROCK);
        }
        return Some(if [x, z] == [0, 0] {
            CRYSTAL_PAD
        } else if d > MIDDLE_RADIUS - 1.2 {
            PLAZA_TRIM
        } else {
            PLAZA
        });
    }
    // four posts to fight around, a lantern on each
    if x.abs() == 4 && z.abs() == 4 {
        return match y - SURFACE_Y {
            1 | 2 => Some(ISLAND_ROCK),
            3 => Some(LANTERN),
            _ => None,
        };
    }
    None
}

fn diamond_cell(d: f32, [dx, dz]: [i32; 2], x: i32, y: i32, z: i32) -> Option<&'static str> {
    if y > SURFACE_Y {
        return None;
    }
    if y < SURFACE_Y - hang(DIAMOND_RADIUS - d + 1.0, x, z) {
        return None;
    }
    Some(if y < SURFACE_Y {
        ISLAND_ROCK
    } else if [dx, dz] == [0, 0] {
        DIAMOND_PAD
    } else {
        PLAZA
    })
}

fn gallery(x: i32, y: i32, z: i32) -> Option<&'static str> {
    let inside =
        (-GALLERY_HALF..=GALLERY_HALF).contains(&x) && (-GALLERY_HALF..=GALLERY_HALF).contains(&z);
    if !inside || !(GALLERY_Y..=GALLERY_Y + 4).contains(&y) {
        return None;
    }
    let edge = x.abs() == GALLERY_HALF || z.abs() == GALLERY_HALF;
    let corner = x.abs() == GALLERY_HALF - 1 && z.abs() == GALLERY_HALF - 1;
    match y - GALLERY_Y {
        0 | 4 => Some(GLASS),
        1 if corner => Some(LANTERN),
        _ if edge => Some(GLASS),
        _ => None,
    }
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

/// The marks of the saved map, from its lowest corner: the gallery, the middle, and each base's
/// bed, spawn and shopkeeper.
pub fn marks() -> BTreeMap<String, [i32; 3]> {
    let local = |[x, y, z]: [i32; 3]| [x - MAP_AT[0], y - MAP_AT[1], z - MAP_AT[2]];
    let feet = |[x, y, z]: [f32; 3]| [x.floor() as i32, y as i32, z.floor() as i32];
    let mut marks = BTreeMap::new();
    marks.insert("middle".to_string(), local(feet(CRYSTAL_DROP)));
    marks.insert("gallery".to_string(), local(feet(WAITING_SPAWN)));
    for (t, base) in BASES.iter().enumerate() {
        marks.insert(format!("bed{t}"), local(base.bed()[0]));
        marks.insert(format!("spawn{t}"), local(feet(base.spawn())));
        marks.insert(format!("shop{t}"), local(base.shop()));
    }
    marks
}

/// The map as the saved map of the pack, `maps/bedwars.ron` (`docs/MODS.md`, "Saved maps"):
/// its palette in the order of the first cell of each block, its cells in runs over x, then z,
/// then y, and its marks.
pub fn saved_map() -> String {
    let mut palette: Vec<(&str, Option<(&str, u8)>)> = Vec::new();
    let mut runs: Vec<(u32, usize)> = Vec::new();
    for y in MAP_AT[1]..MAP_AT[1] + MAP_SIZE[1] {
        for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
            for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
                let index = cell(x, y, z).map_or(0, |block| {
                    let block = (block, bed_part([x, y, z]));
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
        "// The map of Bed Wars, written by `common::saved_map` (`UPDATE_MAP=1 cargo test -p common`\n\
         // in data/network/bedwars/mod), whose tests check that it is the map of `common`.\n(\n",
    );
    text.push_str("    version: 1,\n");
    let [sx, sy, sz] = MAP_SIZE;
    text.push_str(&format!("    size: ({sx}, {sy}, {sz}),\n    palette: [\n"));
    for (block, part) in &palette {
        match part {
            Some((facing, 0)) => text.push_str(&format!(
                "        (block: \"{block}\", facing: {facing}),\n"
            )),
            Some((facing, level)) => text.push_str(&format!(
                "        (block: \"{block}\", facing: {facing}, level: {level}),\n"
            )),
            None => text.push_str(&format!("        (block: \"{block}\"),\n")),
        }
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

/// The box players may build in: the map's width, from `BUILD_LOW` to `BUILD_HIGH`.
pub fn build_zone() -> ([i32; 3], [i32; 3]) {
    (
        [MAP_AT[0], BUILD_LOW, MAP_AT[2]],
        [
            MAP_AT[0] + MAP_SIZE[0] - 1,
            BUILD_HIGH,
            MAP_AT[2] + MAP_SIZE[2] - 1,
        ],
    )
}

/// Whether a block may not be placed in `cell`. Only what must stay free is: the cell a player
/// of a base comes back in and the one over it (so that nobody walls a spawn in), the cell over
/// the pad of each generator and the one over it (so that its drops stay reachable), and the
/// shopkeeper's stall, from his cell to the counter and the cells in front of it (so that he
/// stays traded with and nobody builds in his place). The rest of the islands, the forge's
/// sides and the bed's included, is the players' to build on.
pub fn protected([x, y, z]: [i32; 3]) -> bool {
    let column =
        |[cx, cz]: [i32; 2]| [x, z] == [cx, cz] && (SURFACE_Y + 1..=SURFACE_Y + 2).contains(&y);
    let pads = DIAMOND_ISLANDS.iter().copied().chain([[0, 0]]);
    BASES
        .iter()
        .any(|base| column(base.centre) || column(base.at(FORGE_AT, 0)) || base.in_stall([x, y, z]))
        || pads.into_iter().any(column)
}

/// The blocks a blast (a fireball's) breaks, of those the players placed: wool, clay, wood and
/// ladders; never glass (blast-proof), copper plating, obsidian, nor a bed.
pub fn blast_breaks(block: &str) -> bool {
    block.ends_with("_wool")
        || block.ends_with("_terracotta")
        || block == "oak_planks"
        || block == "ladder"
}

/// The id of the option of the waiting room that sets the players of a team: one (`solo`, each
/// player its base, 4 players at most) or two (`duo`, the default, 8 at most).
pub const TEAM_SIZE: &str = "team_size";

/// The players of a team of the choice `choice` of [`TEAM_SIZE`]: one for `solo`, else two.
pub fn per_team(choice: &str) -> usize {
    if choice == "solo" {
        1
    } else {
        2
    }
}

/// The players a round takes at most with `per_team` players a team: one team a base.
pub fn max_players(per_team: usize) -> usize {
    BASES.len() * per_team.max(1)
}

/// How a game is played, by the players at its start: how many teams, the duel's two first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub teams: usize,
    pub players: usize,
}

impl Mode {
    /// `players` in teams of `per_team` ([`per_team`]), two teams at least (two players are a
    /// duel) and one a base at most. One a team: two to four alone. Two a team: two a duel;
    /// three, two against one; four, two teams of two; five and six, three teams (one alone at
    /// five); seven and eight, four teams.
    pub fn of(players: usize, per_team: usize) -> Self {
        let teams = players.div_ceil(per_team.max(1)).clamp(2, BASES.len());
        Mode { teams, players }
    }

    /// The team of the `index`-th player, in the order of arrival: dealt in blocks, so that two
    /// friends who came together play together.
    pub fn team_of(self, index: usize) -> usize {
        (index * self.teams / self.players.max(1)).min(self.teams - 1)
    }

    /// How many players team `t` has.
    pub fn size(self, t: usize) -> usize {
        (0..self.players).filter(|&i| self.team_of(i) == t).count()
    }

    /// Whether team `t` has fewer players than another (the lone team of five or seven): its
    /// forge starts a level up, to make up for the hands it lacks.
    pub fn short(self, t: usize) -> bool {
        (0..self.teams).any(|other| self.size(other) > self.size(t))
    }

    /// Whether it is a duel of one against one.
    pub fn duel(self) -> bool {
        self.teams == 2 && self.players <= 2
    }
}

/// The generators: the forge of a base drops an iron every `IRON_TICKS[forge]` and a gold every
/// `GOLD_TICKS[forge]` (the forge's level, from its upgrades), and from its last level a crystal
/// every `FORGE_CRYSTAL_TICKS`; an island of diamonds a diamond every `DIAMOND_TICKS[tier]`, the
/// middle a crystal every `CRYSTAL_TICKS[tier]`, their tiers rising with the timeline.
pub const IRON_TICKS: [u64; 4] = [20, 14, 11, 9];
pub const GOLD_TICKS: [u64; 4] = [160, 110, 85, 70];
pub const FORGE_CRYSTAL_TICKS: u64 = 60 * TICKS_PER_SECOND;
pub const DIAMOND_TICKS: [u64; 3] = [
    30 * TICKS_PER_SECOND,
    23 * TICKS_PER_SECOND,
    15 * TICKS_PER_SECOND,
];
pub const CRYSTAL_TICKS: [u64; 3] = [
    55 * TICKS_PER_SECOND,
    40 * TICKS_PER_SECOND,
    28 * TICKS_PER_SECOND,
];

/// What happens on the timeline of a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    DiamondsII,
    CrystalsII,
    DiamondsIII,
    CrystalsIII,
    /// Every bed still standing is broken: the next death is the last.
    BedsGone,
    /// The void rises, a block every `VOID_RISE_SECS`, up the islands and over them: the last
    /// standing on the highest ground wins.
    SuddenDeath,
    /// The round ends: the teams standing are ranked.
    End,
}

impl Event {
    /// The key of its title, and of the line of the bar that waits for it.
    pub fn key(self) -> &'static str {
        match self {
            Event::DiamondsII => "bedwars.event.diamonds2",
            Event::CrystalsII => "bedwars.event.crystals2",
            Event::DiamondsIII => "bedwars.event.diamonds3",
            Event::CrystalsIII => "bedwars.event.crystals3",
            Event::BedsGone => "bedwars.event.beds_gone",
            Event::SuddenDeath => "bedwars.event.sudden_death",
            Event::End => "bedwars.event.end",
        }
    }
}

/// The timeline, in seconds from the start: the generators rise until 7 minutes, the beds go at
/// 9, the void rises from 10:30 and has swallowed the islands by about 11:40 and every tower by
/// 12:50; the round ends at 13 at the latest.
pub const TIMELINE: [(u64, Event); 7] = [
    (150, Event::DiamondsII),
    (240, Event::CrystalsII),
    (330, Event::DiamondsIII),
    (420, Event::CrystalsIII),
    (540, Event::BedsGone),
    (630, Event::SuddenDeath),
    (780, Event::End),
];

/// The sudden death: the void rises a block every `VOID_RISE_SECS`, from `FALL_Y` up to
/// `VOID_TOP`, over the highest block a player may place.
pub const VOID_RISE_SECS: u64 = 4;
pub const VOID_TOP: f32 = (BUILD_HIGH + 2) as f32;

/// The height under which feet fell into the void, `secs` into the round.
pub fn void_y(secs: u64) -> f32 {
    let start = TIMELINE
        .iter()
        .find(|&&(_, e)| e == Event::SuddenDeath)
        .map_or(u64::MAX, |&(at, _)| at);
    if secs < start {
        return FALL_Y;
    }
    (FALL_Y + ((secs - start) / VOID_RISE_SECS) as f32).min(VOID_TOP)
}

/// The tier (0 to 2) of the diamonds and of the crystals `secs` into the round.
pub fn tiers(secs: u64) -> (usize, usize) {
    let passed = |event: Event| TIMELINE.iter().any(|&(at, e)| e == event && secs >= at);
    let diamonds = passed(Event::DiamondsII) as usize + passed(Event::DiamondsIII) as usize;
    let crystals = passed(Event::CrystalsII) as usize + passed(Event::CrystalsIII) as usize;
    (diamonds, crystals)
}

/// The next event `secs` into the round, and the seconds left before it.
pub fn next_event(secs: u64) -> Option<(Event, u64)> {
    TIMELINE
        .iter()
        .find(|&&(at, _)| at > secs)
        .map(|&(at, event)| (event, at - secs))
}

/// The roman number of a tier, from 1.
pub fn roman(level: u32) -> &'static str {
    ["", "I", "II", "III", "IV"]
        .get(level as usize)
        .copied()
        .unwrap_or("")
}

/// The tabs of the shop, the quick buy first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Quick,
    Blocks,
    Melee,
    Armour,
    Tools,
    Ranged,
    Utility,
    Upgrades,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Quick,
        Tab::Blocks,
        Tab::Melee,
        Tab::Armour,
        Tab::Tools,
        Tab::Ranged,
        Tab::Utility,
        Tab::Upgrades,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Tab::Quick => "bedwars.tab.quick",
            Tab::Blocks => "bedwars.tab.blocks",
            Tab::Melee => "bedwars.tab.melee",
            Tab::Armour => "bedwars.tab.armour",
            Tab::Tools => "bedwars.tab.tools",
            Tab::Ranged => "bedwars.tab.ranged",
            Tab::Utility => "bedwars.tab.utility",
            Tab::Upgrades => "bedwars.tab.upgrades",
        }
    }

    /// The item drawn before it.
    pub fn icon(self) -> &'static str {
        match self {
            Tab::Quick => "gold_ingot",
            Tab::Blocks => "white_wool",
            Tab::Melee => "iron_sword",
            Tab::Armour => "iron_chestplate",
            Tab::Tools => "iron_pickaxe",
            Tab::Ranged => "bow",
            Tab::Utility => FIREBALL,
            Tab::Upgrades => "diamond",
        }
    }
}

/// What the shop sells. Its number is the id of its offer, which the command `/buy` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ware {
    Wool = 1,
    Clay,
    Glass,
    Copper,
    Ladder,
    Planks,
    Obsidian,
    StoneSword,
    IronSword,
    DiamondSword,
    BronzeArmour,
    IronArmour,
    DiamondArmour,
    Pickaxe,
    Axe,
    Arrows,
    Bow,
    PowerBow,
    Healing,
    Swiftness,
    Fireball,
    BridgeEgg,
    RiftPearl,
    Sharpness,
    Protection,
    Haste,
    Forge,
    HealPool,
    Alarm,
    Snare,
    Rally,
    Tnt,
    KnockbackSword,
    GoldenApple,
    Leap,
    Tower,
}

/// Every ware, in the order of their tabs.
pub const WARES: [Ware; 36] = [
    Ware::Wool,
    Ware::Clay,
    Ware::Glass,
    Ware::Copper,
    Ware::Ladder,
    Ware::Planks,
    Ware::Obsidian,
    Ware::StoneSword,
    Ware::IronSword,
    Ware::DiamondSword,
    Ware::KnockbackSword,
    Ware::BronzeArmour,
    Ware::IronArmour,
    Ware::DiamondArmour,
    Ware::Pickaxe,
    Ware::Axe,
    Ware::Arrows,
    Ware::Bow,
    Ware::PowerBow,
    Ware::GoldenApple,
    Ware::Healing,
    Ware::Swiftness,
    Ware::Leap,
    Ware::Fireball,
    Ware::Tnt,
    Ware::Tower,
    Ware::BridgeEgg,
    Ware::RiftPearl,
    Ware::Sharpness,
    Ware::Protection,
    Ware::Haste,
    Ware::Forge,
    Ware::HealPool,
    Ware::Alarm,
    Ware::Snare,
    Ware::Rally,
];

/// The quick buy, the first tab, whose first nine the keys 1 to 9 buy: what a round buys most,
/// in the order it buys it (blocks, a sword, armour, a pickaxe, then the fight).
pub const QUICK: [Ware; 15] = [
    Ware::Wool,
    Ware::StoneSword,
    Ware::BronzeArmour,
    Ware::Pickaxe,
    Ware::GoldenApple,
    Ware::Fireball,
    Ware::Clay,
    Ware::IronSword,
    Ware::Tnt,
    Ware::IronArmour,
    Ware::Axe,
    Ware::KnockbackSword,
    Ware::Tower,
    Ware::Arrows,
    Ware::BridgeEgg,
];

/// The tiers of the pickaxe and of the axe, bought one after the other; a death takes one back,
/// never the first.
pub const PICKAXES: [&str; 4] = [
    "wooden_pickaxe",
    "iron_pickaxe",
    "golden_pickaxe",
    "diamond_pickaxe",
];
pub const AXES: [&str; 4] = ["wooden_axe", "stone_axe", "iron_axe", "diamond_axe"];
/// The cost of each tier of the pickaxe and of the axe.
const TOOL_COSTS: [(Resource, u32); 4] = [
    (Resource::Iron, 10),
    (Resource::Iron, 10),
    (Resource::Gold, 3),
    (Resource::Gold, 6),
];
/// The armour of each tier (leather at first), its leggings and boots: the helmet and the
/// chestplate stay leather. Kept through deaths.
pub const ARMOUR: [[&str; 2]; 4] = [
    ["leather_leggings", "leather_boots"],
    ["bronze_leggings", "bronze_boots"],
    ["iron_leggings", "iron_boots"],
    ["diamond_leggings", "diamond_boots"],
];
pub const SWORDS: [&str; 4] = ["wooden_sword", "stone_sword", "iron_sword", "diamond_sword"];

/// The upgrades of a team, bought with diamonds and kept for the round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upgrades {
    /// Sharpness I on the swords and the axes.
    pub sharpness: bool,
    /// Protection on the armour, up to III.
    pub protection: u8,
    /// Efficiency on the pickaxes and the axes, up to II.
    pub haste: u8,
    /// The forge's level, up to III (crystals at the base).
    pub forge: u8,
    /// Regeneration near the base.
    pub heal_pool: bool,
}

/// The diamonds each level of an upgrade costs, the last its top.
const PROTECTION_COSTS: [u32; 3] = [2, 4, 8];
const HASTE_COSTS: [u32; 2] = [2, 4];
const FORGE_COSTS: [u32; 3] = [2, 4, 6];
const SHARPNESS_COST: u32 = 4;
const HEAL_POOL_COST: u32 = 1;
/// The diamonds a trap costs, by how many wait already, and the most that wait.
const TRAP_COSTS: [u32; 3] = [1, 2, 3];
pub const MAX_TRAPS: usize = 3;

/// The traps a team sets at its base: the next enemy who comes near springs the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trap {
    /// The team is warned, and who came.
    Alarm,
    /// The intruder is slowed and weakened for a while.
    Snare,
    /// The team runs and jumps faster for a while.
    Rally,
}

impl Trap {
    pub fn key(self) -> &'static str {
        match self {
            Trap::Alarm => "bedwars.trap.alarm",
            Trap::Snare => "bedwars.trap.snare",
            Trap::Rally => "bedwars.trap.rally",
        }
    }
}

/// The seconds a trap's effect lasts, and the seconds after a trap springs before the next can.
pub const TRAP_EFFECT_SECS: u64 = 8;
pub const TRAP_REST_SECS: u64 = 15;

/// What a buyer holds, which the offers depend on: its team, the tiers of its armour (0 to 3),
/// of its pickaxe and of its axe (0 for none, to 4), its team's upgrades and traps waiting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holding {
    pub team: usize,
    pub armour: u8,
    pub pickaxe: u8,
    pub axe: u8,
    pub upgrades: Upgrades,
    pub traps: usize,
}

/// An offer of the shop to a buyer: what it gives (an item and how many), its name and a line
/// under it (keys of the language files, with a parameter), its cost, and whether it can be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub ware: Ware,
    pub goods: &'static str,
    pub count: u32,
    pub name: &'static str,
    pub note: (&'static str, String),
    pub cost: (Resource, u32),
    pub enabled: bool,
}

impl Ware {
    /// Its id, which `/buy` takes, and the ware of an id.
    pub fn id(self) -> u32 {
        self as u32
    }

    pub fn of(id: u32) -> Option<Ware> {
        WARES.iter().copied().find(|ware| ware.id() == id)
    }

    pub fn tab(self) -> Tab {
        use Ware::*;
        match self {
            Wool | Clay | Glass | Copper | Ladder | Planks | Obsidian => Tab::Blocks,
            StoneSword | IronSword | DiamondSword | KnockbackSword => Tab::Melee,
            BronzeArmour | IronArmour | DiamondArmour => Tab::Armour,
            Pickaxe | Axe => Tab::Tools,
            Arrows | Bow | PowerBow => Tab::Ranged,
            GoldenApple | Healing | Swiftness | Leap | Fireball | Tnt | Tower | BridgeEgg
            | RiftPearl => Tab::Utility,
            Sharpness | Protection | Haste | Forge | HealPool | Alarm | Snare | Rally => {
                Tab::Upgrades
            }
        }
    }

    /// The key of its name.
    pub fn key(self) -> &'static str {
        use Ware::*;
        match self {
            Wool => "bedwars.ware.wool",
            Clay => "bedwars.ware.clay",
            Glass => "bedwars.ware.glass",
            Copper => "bedwars.ware.copper",
            Ladder => "bedwars.ware.ladder",
            Planks => "bedwars.ware.planks",
            Obsidian => "bedwars.ware.obsidian",
            StoneSword => "bedwars.ware.stone_sword",
            IronSword => "bedwars.ware.iron_sword",
            DiamondSword => "bedwars.ware.diamond_sword",
            BronzeArmour => "bedwars.ware.bronze_armour",
            IronArmour => "bedwars.ware.iron_armour",
            DiamondArmour => "bedwars.ware.diamond_armour",
            Pickaxe => "bedwars.ware.pickaxe",
            Axe => "bedwars.ware.axe",
            Arrows => "bedwars.ware.arrows",
            Bow => "bedwars.ware.bow",
            PowerBow => "bedwars.ware.power_bow",
            Healing => "bedwars.ware.healing",
            Swiftness => "bedwars.ware.swiftness",
            Fireball => "bedwars.ware.fireball",
            BridgeEgg => "bedwars.ware.bridge_egg",
            RiftPearl => "bedwars.ware.rift_pearl",
            Sharpness => "bedwars.ware.sharpness",
            Protection => "bedwars.ware.protection",
            Haste => "bedwars.ware.haste",
            Forge => "bedwars.ware.forge",
            HealPool => "bedwars.ware.heal_pool",
            Alarm => "bedwars.ware.alarm",
            Snare => "bedwars.ware.snare",
            Rally => "bedwars.ware.rally",
            Tnt => "bedwars.ware.tnt",
            KnockbackSword => "bedwars.ware.knockback_sword",
            GoldenApple => "bedwars.ware.golden_apple",
            Leap => "bedwars.ware.leap",
            Tower => "bedwars.ware.tower",
        }
    }

    /// Whether the shop draws its goods enchanted: the wares that are an enchantment, of the
    /// knockback sword and the bow of power, of the team's swords, armour and tools.
    pub fn enchanted(self) -> bool {
        use Ware::*;
        matches!(
            self,
            KnockbackSword | PowerBow | Sharpness | Protection | Haste
        )
    }

    /// Its offer to a buyer holding `holding`.
    pub fn offer(self, holding: &Holding) -> Offer {
        use Resource::*;
        use Ware::*;
        let team = &TEAMS[holding.team.min(TEAMS.len() - 1)];
        let up = holding.upgrades;
        let plain = |goods, count, cost| Offer {
            ware: self,
            goods,
            count,
            name: self.key(),
            note: ("", String::new()),
            cost,
            enabled: true,
        };
        // a ware of tiers: the next one, or the last greyed once it is had
        let tiered = |goods: &'static str, level: u32, cost: Option<(Resource, u32)>| Offer {
            note: match cost {
                Some(_) => ("bedwars.note.tier", roman(level).to_string()),
                None => ("bedwars.note.max", String::new()),
            },
            enabled: cost.is_some(),
            ..plain(goods, 1, cost.unwrap_or((Diamond, 0)))
        };
        let armour = |tier: u8, cost| Offer {
            note: if holding.armour >= tier {
                ("bedwars.note.owned", String::new())
            } else {
                ("bedwars.note.kept", String::new())
            },
            enabled: holding.armour < tier,
            ..plain(ARMOUR[tier as usize][1], 1, cost)
        };
        let trap = |goods| Offer {
            note: (
                "bedwars.note.traps",
                format!("{}/{MAX_TRAPS}", holding.traps),
            ),
            enabled: holding.traps < MAX_TRAPS,
            ..plain(
                goods,
                1,
                (Diamond, TRAP_COSTS[holding.traps.min(MAX_TRAPS - 1)]),
            )
        };
        // a ware with a line saying what it is for
        let noted = |goods, count, cost, note| Offer {
            note: (note, String::new()),
            ..plain(goods, count, cost)
        };
        match self {
            Wool => plain(team.wool, 16, (Iron, 4)),
            Clay => noted(team.clay, 16, (Iron, 12), "bedwars.note.clay"),
            Glass => noted(team.glass, 4, (Iron, 12), "bedwars.note.glass"),
            Copper => noted("copper_block", 12, (Iron, 24), "bedwars.note.copper"),
            Ladder => plain("ladder", 8, (Iron, 4)),
            Planks => noted("oak_planks", 16, (Gold, 4), "bedwars.note.planks"),
            Obsidian => noted("obsidian", 4, (Crystal, 4), "bedwars.note.obsidian"),
            StoneSword => noted("stone_sword", 1, (Iron, 10), "bedwars.note.sword"),
            IronSword => noted("iron_sword", 1, (Gold, 7), "bedwars.note.sword"),
            DiamondSword => noted("diamond_sword", 1, (Crystal, 4), "bedwars.note.sword"),
            BronzeArmour => armour(1, (Iron, 24)),
            IronArmour => armour(2, (Gold, 12)),
            DiamondArmour => armour(3, (Crystal, 6)),
            Pickaxe => {
                let next = holding.pickaxe as usize;
                let goods = PICKAXES[next.min(3)];
                tiered(goods, next as u32 + 1, TOOL_COSTS.get(next).copied())
            }
            Axe => {
                let next = holding.axe as usize;
                let goods = AXES[next.min(3)];
                tiered(goods, next as u32 + 1, TOOL_COSTS.get(next).copied())
            }
            Arrows => plain("arrow", 8, (Gold, 2)),
            Bow => plain("bow", 1, (Gold, 12)),
            PowerBow => Offer {
                note: ("bedwars.note.power", String::new()),
                ..plain("bow", 1, (Gold, 20))
            },
            Healing => noted("healing_potion", 1, (Gold, 3), "bedwars.note.healing"),
            Swiftness => noted(
                "swiftness_potion",
                1,
                (Crystal, 1),
                "bedwars.note.swiftness",
            ),
            Fireball => noted(FIREBALL, 1, (Iron, 40), "bedwars.note.fireball"),
            BridgeEgg => noted(BRIDGE_EGG, 1, (Crystal, 1), "bedwars.note.bridge_egg"),
            RiftPearl => noted(RIFT_PEARL, 1, (Crystal, 4), "bedwars.note.pearl"),
            Tnt => noted(TNT, 1, (Gold, 4), "bedwars.note.tnt"),
            KnockbackSword => Offer {
                note: ("bedwars.note.knockback", String::new()),
                ..plain(KNOCKBACK_SWORD, 1, (Gold, 5))
            },
            GoldenApple => Offer {
                note: ("bedwars.note.apple", String::new()),
                ..plain(GOLDEN_APPLE, 1, (Gold, 3))
            },
            Leap => Offer {
                note: ("bedwars.note.leap", String::new()),
                ..plain(LEAP, 1, (Crystal, 1))
            },
            Tower => Offer {
                note: ("bedwars.note.tower", String::new()),
                ..plain(TOWER, 1, (Iron, 24))
            },
            Sharpness => Offer {
                note: if up.sharpness {
                    ("bedwars.note.owned", String::new())
                } else {
                    ("bedwars.note.team", String::new())
                },
                enabled: !up.sharpness,
                ..plain("iron_sword", 1, (Diamond, SHARPNESS_COST))
            },
            Protection => tiered(
                "iron_chestplate",
                u32::from(up.protection) + 1,
                PROTECTION_COSTS
                    .get(up.protection as usize)
                    .map(|&cost| (Diamond, cost)),
            ),
            Haste => tiered(
                "golden_pickaxe",
                u32::from(up.haste) + 1,
                HASTE_COSTS
                    .get(up.haste as usize)
                    .map(|&cost| (Diamond, cost)),
            ),
            Forge => tiered(
                "furnace",
                u32::from(up.forge) + 1,
                FORGE_COSTS
                    .get(up.forge as usize)
                    .map(|&cost| (Diamond, cost)),
            ),
            HealPool => Offer {
                note: if up.heal_pool {
                    ("bedwars.note.owned", String::new())
                } else {
                    ("bedwars.note.team", String::new())
                },
                enabled: !up.heal_pool,
                ..plain("regeneration_potion", 1, (Diamond, HEAL_POOL_COST))
            },
            Alarm => trap("signal_lamp"),
            Snare => trap("splash_slowness_potion"),
            Rally => trap(LEAP),
        }
    }
}

/// The items of the throws: a fireball, a bridge egg (items of their own,
/// `data/content/rustcraft/minigames.ron`), a rift pearl (the game's tide pearl: the game's rift
/// pearl would fly by itself).
pub const FIREBALL: &str = "fireball";
pub const BRIDGE_EGG: &str = "bridge_egg";
pub const RIFT_PEARL: &str = "tide_pearl";
/// The TNT of the base game, which lights itself once placed.
pub const TNT: &str = "tnt";
/// The sword of knockback, a golden sword with `KNOCKBACK_LEVEL` of Knockback: little damage,
/// much push, to throw the others off the edge. Lost at a death, as the other swords.
pub const KNOCKBACK_SWORD: &str = "golden_sword";
pub const KNOCKBACK_LEVEL: u8 = 2;
/// The golden apple, eaten at once by a right click (the mod takes it from the game's eating):
/// `APPLE_HEAL` at once and Regeneration II for `APPLE_REGEN_TICKS`.
pub const GOLDEN_APPLE: &str = "golden_apple";
pub const APPLE_HEAL: u32 = 4;
pub const APPLE_REGEN_TICKS: u32 = 100;
/// The feather of the leap, used by a right click: Jump Boost III for `LEAP_TICKS`.
pub const LEAP: &str = "leap_feather";
pub const LEAP_LEVEL: u8 = 3;
pub const LEAP_TICKS: u32 = 30 * TICKS_PER_SECOND as u32;
/// The instant tower, used by a right click: it rises around its user (`tower_cells`).
pub const TOWER: &str = "pop_up_tower";
/// The ticks between two uses of the apple, the feather or the tower.
pub const USE_COOLDOWN: u32 = 20;

/// What a respawn gives back of a player's tools: a tier of each fewer, never under the first
/// once it had one.
pub fn tool_after_death(tier: u8) -> u8 {
    if tier > 1 {
        tier - 1
    } else {
        tier
    }
}

/// A thing thrown, flying: where it is, and its velocity in blocks a tick.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flight {
    pub at: [f32; 3],
    pub velocity: [f32; 3],
}

/// What a tick of flight came to: still flying, into a cell (the last point free before it), or
/// lost under the islands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Landing {
    Flying,
    Hit { at: [f32; 3], cell: [i32; 3] },
    Lost,
}

/// The steps a tick of flight is cut into, so that nothing is passed through.
const FLIGHT_STEPS: u32 = 4;

impl Flight {
    /// A tick of flight under `gravity` (blocks a tick, each tick), through the cells `solid`
    /// says are not air.
    pub fn step(&mut self, gravity: f32, solid: impl Fn([i32; 3]) -> bool) -> Landing {
        self.velocity[1] -= gravity;
        for _ in 0..FLIGHT_STEPS {
            let next = [0, 1, 2].map(|i| self.at[i] + self.velocity[i] / FLIGHT_STEPS as f32);
            let cell = next.map(|v| v.floor() as i32);
            if solid(cell) {
                return Landing::Hit { at: self.at, cell };
            }
            self.at = next;
        }
        if self.at[1] < FALL_Y {
            Landing::Lost
        } else {
            Landing::Flying
        }
    }

    /// The cell it is in.
    pub fn cell(&self) -> [i32; 3] {
        self.at.map(|v| v.floor() as i32)
    }
}

/// A fireball: its speed in blocks a tick, how long it flies at most, and the blast. It flies
/// straight; a blast throws the players within `BLAST_REACH` away and up, the farther the less,
/// and hurts them (its thrower a little: a fireball jump), and breaks the blocks of
/// `blast_breaks` within `BLAST_RADIUS`.
pub const FIREBALL_SPEED: f32 = 0.9;
pub const FIREBALL_TICKS: u32 = 60;
pub const BLAST_RADIUS: f32 = 2.6;
pub const BLAST_REACH: f32 = 4.0;
pub const BLAST_THROW: f32 = 15.0;
pub const BLAST_LIFT: f32 = 8.0;
pub const BLAST_DAMAGE: u32 = 4;
pub const BLAST_SELF_DAMAGE: u32 = 1;
/// The power of a fireball's blast, as the base game's explosion takes it (`world::explode`):
/// it breaks within about 2 blocks and throws within 4, as `BLAST_REACH`.
pub const FIREBALL_POWER: f32 = 2.0;

/// The TNT: the fuse of one placed, which lights itself at once, in ticks (2.5 s), and its
/// blast, the base game's (`world::explode`) at the power of a TNT, which breaks the blocks the
/// players placed (`blast_breaks`) and the enemies' beds within about 4 blocks, and throws the
/// players within 8. It hurts an enemy `TNT_DAMAGE` at most, the farther the less, its placer
/// `TNT_SELF_DAMAGE` (a TNT jump), and a teammate nothing.
pub const TNT_FUSE_TICKS: u32 = 50;
pub const TNT_POWER: f32 = 4.0;
pub const TNT_REACH: f32 = 8.0;
pub const TNT_DAMAGE: u32 = 10;
pub const TNT_SELF_DAMAGE: u32 = 2;

/// What a TNT's blast at `centre` takes from a body whose centre is at `body`: none past
/// `TNT_REACH`, `TNT_SELF_DAMAGE` from its placer (`own`), else `TNT_DAMAGE` the nearer, at
/// least 1.
pub fn tnt_damage(centre: [f32; 3], body: [f32; 3], own: bool) -> Option<u32> {
    let length = (0..3)
        .map(|i| (body[i] - centre[i]).powi(2))
        .sum::<f32>()
        .sqrt();
    if length.is_nan() || length > TNT_REACH {
        return None;
    }
    if own {
        return Some(TNT_SELF_DAMAGE);
    }
    let near = 1.0 - length / TNT_REACH;
    Some(((TNT_DAMAGE as f32 * (0.3 + 0.7 * near)).round() as u32).max(1))
}
/// The ticks between two fireballs of a player.
pub const FIREBALL_COOLDOWN: u32 = 10;
/// A rift pearl: its speed, its gravity, the most it flies and what the landing costs.
pub const PEARL_SPEED: f32 = 1.5;
pub const PEARL_GRAVITY: f32 = 0.03;
pub const PEARL_TICKS: u32 = 100;
pub const PEARL_DAMAGE: u32 = 2;
/// A bridge egg lays its wool this many cells long at most, so many a tick.
pub const EGG_LENGTH: u32 = 28;
pub const EGG_CELLS_PER_TICK: usize = 2;

/// The throw of a blast at `centre` on a body whose centre is at `body`: its velocity (blocks a
/// second) and its damage before armour, none out of reach.
pub fn blast_push(centre: [f32; 3], body: [f32; 3], own: bool) -> Option<([f32; 3], u32)> {
    let d = [0, 1, 2].map(|i| body[i] - centre[i]);
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length > BLAST_REACH {
        return None;
    }
    let near = 1.0 - length / BLAST_REACH;
    let flat = (d[0] * d[0] + d[2] * d[2]).sqrt();
    let away = if flat > 0.05 {
        [d[0] / flat, d[2] / flat]
    } else {
        [0.0, 0.0]
    };
    let throw = BLAST_THROW * (0.35 + 0.65 * near);
    let velocity = [
        away[0] * throw,
        BLAST_LIFT * (0.5 + 0.5 * near),
        away[1] * throw,
    ];
    let damage = if own {
        BLAST_SELF_DAMAGE
    } else {
        ((BLAST_DAMAGE as f32 * (0.4 + 0.6 * near)).round() as u32).max(1)
    };
    Some((velocity, damage))
}

/// The cells a bridge egg thrown from feet at `feet`, looking along `(dx, dz)`, lays its wool in:
/// under the feet's level, one after the other along the throw, from the first ahead.
pub fn egg_cells(feet: [f32; 3], look: [f32; 2]) -> Vec<[i32; 3]> {
    let length = (look[0] * look[0] + look[1] * look[1]).sqrt();
    if length < 1e-3 {
        return Vec::new();
    }
    let dir = [look[0] / length, look[1] / length];
    let y = feet[1].floor() as i32 - 1;
    let mut cells: Vec<[i32; 3]> = Vec::new();
    let mut travelled = 1.0;
    while cells.len() < EGG_LENGTH as usize && travelled < EGG_LENGTH as f32 * 1.5 {
        let x = (feet[0] + dir[0] * travelled).floor() as i32;
        let z = (feet[2] + dir[1] * travelled).floor() as i32;
        if cells.last() != Some(&[x, y, z]) {
            // a step across a corner lays the cell beside it too, so that the bridge holds
            if let Some(&[lx, _, lz]) = cells.last() {
                if lx != x && lz != z {
                    cells.push([x, y, lz]);
                }
            }
            cells.push([x, y, z]);
        }
        travelled += 0.4;
    }
    cells.truncate(EGG_LENGTH as usize);
    cells
}

/// The instant tower: a ring of wool `TOWER_HEIGHT` high around its user's column, a pillar in
/// the column that lifts it as it rises, and a merlon on each corner over the ring.
pub const TOWER_HEIGHT: i32 = 5;
pub const TOWER_CELLS_PER_TICK: usize = 3;

/// A cell of a tower, and whether laying it lifts the tower's user onto it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TowerCell {
    pub at: [i32; 3],
    pub lift: bool,
}

/// The cells of a tower raised by feet at `feet`, level by level from the feet's: the ring
/// around the column, then the column's cell (but at the top), which lifts its user onto it. Its
/// user ends standing `TOWER_HEIGHT - 1` up, the ring's top at its feet and the merlons at its
/// head: a perch to shoot from, walled to the knee.
pub fn tower_cells(feet: [f32; 3]) -> Vec<TowerCell> {
    let [x, y, z] = [
        feet[0].floor() as i32,
        feet[1].floor() as i32,
        feet[2].floor() as i32,
    ];
    let mut cells = Vec::new();
    for level in 0..=TOWER_HEIGHT {
        for (dx, dz) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
        ] {
            let corner = dx != 0 && dz != 0;
            if level < TOWER_HEIGHT || corner {
                cells.push(TowerCell {
                    at: [x + dx, y + level, z + dz],
                    lift: false,
                });
            }
        }
        if level < TOWER_HEIGHT - 1 {
            cells.push(TowerCell {
                at: [x, y + level, z],
                lift: true,
            });
        }
    }
    cells
}

/// How long a dead player waits in the gallery before it comes back to its base, while its bed
/// stands; how long after a blow a death into the void is still the striker's kill; and how long
/// a player back at its base cannot be hurt there (`SPAWN_SHIELD_SECS`, its shield gone once it
/// leaves the base), so that nobody camps a spawn.
pub const RESPAWN_SECS: u64 = 5;
pub const LAST_HIT_SECS: u64 = 8;
pub const SPAWN_SHIELD_SECS: u64 = 3;

/// What the end of a round ranks a team by: whether a player of it is still in the round, when
/// it was put out (the later the better), whether its bed stands, and its final kills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamScore {
    pub standing: bool,
    pub out_order: u32,
    pub bed: bool,
    pub finals: u32,
}

/// The placement of each team, from 1, ties sharing theirs.
pub fn placements(scores: &[TeamScore]) -> Vec<u32> {
    let key = |s: &TeamScore| (s.standing, s.out_order, s.bed, s.finals);
    scores
        .iter()
        .map(|score| 1 + scores.iter().filter(|o| key(o) > key(score)).count() as u32)
        .collect()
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

/// A team as the side panel shows it: `name` the key of its name in the lang files.
pub struct Row<'a> {
    pub name: &'a str,
    pub tag: &'a str,
    pub bed: bool,
    pub players: usize,
    pub mine: bool,
}

/// The key of the name of `event` in the side panel.
pub fn event_key(event: Event) -> &'static str {
    match event {
        Event::DiamondsII => "bedwars.event.diamonds2",
        Event::CrystalsII => "bedwars.event.crystals2",
        Event::DiamondsIII => "bedwars.event.diamonds3",
        Event::CrystalsIII => "bedwars.event.crystals3",
        Event::BedsGone => "bedwars.sidebar.beds_gone",
        Event::SuddenDeath => "bedwars.sidebar.sudden_death",
        Event::End => "bedwars.event.end",
    }
}

/// The side panel: the next event (its key, and the clock), the void's height once it rises,
/// each team's bed and players (a green heart for a bed standing, a red cross for a bed broken,
/// grey once out), and the viewer's kills, final kills and beds broken; lines of the lang files.
pub fn sidebar(
    next: Option<(&str, &str)>,
    void: Option<i32>,
    rows: &[Row],
    counts: Option<[u32; 3]>,
) -> Vec<String> {
    let mut lines = Vec::new();
    match next {
        Some((event, clock)) => lines.push(lang("bedwars.sidebar.next", &[event, clock])),
        None => lines.push(lang("bedwars.sidebar.last_stand", &[])),
    }
    if let Some(y) = void {
        lines.push(lang("bedwars.sidebar.void", &[&y.to_string()]));
    }
    lines.push(String::new());
    for row in rows {
        let mark = if row.mine { ">" } else { " " };
        let you = if row.mine { "bedwars.sidebar.you" } else { "" };
        let state = match (row.players, row.bed) {
            (0, _) => "bedwars.sidebar.out".to_string(),
            (n, true) => format!("{{green}}\u{2665}{{/}} {n}"),
            (n, false) => format!("{{red}}\u{d7}{{/}} {n}"),
        };
        let tag = format!("{{{}}}", row.tag);
        lines.push(lang(
            "bedwars.sidebar.team",
            &[mark, &tag, row.name, &state, you],
        ));
    }
    if let Some([kills, finals, beds]) = counts {
        lines.push(String::new());
        lines.push(lang("bedwars.sidebar.kills", &[&kills.to_string()]));
        lines.push(lang("bedwars.sidebar.final_kills", &[&finals.to_string()]));
        lines.push(lang("bedwars.sidebar.beds", &[&beds.to_string()]));
    }
    lines
}

#[cfg(test)]
mod tests;
