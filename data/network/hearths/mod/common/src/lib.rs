//! The map and the rules of The Hearths, shared by the pack's mod and its tests: four islands of
//! basalt over the void around a forge, each with its Hearth (an ember heart on a plinth of its
//! team's colour), its veins of iron, the stall of its Smith and a bridge to the forge, whose
//! veins of gold everyone wants; a glass gallery high over the forge, where the players wait and
//! come back from a death. The map is a saved map of the pack (`maps/hearths.ron`), which
//! [`saved_map`] writes from [`map`] and the tests check; the gameplay lays it with the kit's
//! `Arena` and puts it back before each round. Pure, with no dependency but serde: tested
//! natively.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const TICKS_PER_SECOND: u64 = 20;

/// The top blocks of the islands, the forge and the bridges: the players' feet are on
/// `FEET_Y`.
pub const SURFACE_Y: i32 = 64;
pub const FEET_Y: f32 = (SURFACE_Y + 1) as f32;
/// How far each island's middle is from the forge's, and how wide the islands and the forge
/// are, from their middles.
pub const ISLAND_DISTANCE: i32 = 24;
pub const ISLAND_RADIUS: f32 = 8.5;
pub const FORGE_RADIUS: f32 = 7.5;
/// The outer ring of an island, in its team's colour, and of the forge.
pub const TRIM: f32 = 1.2;
/// The bridges from the forge to the islands: 3 wide.
pub const BRIDGE_HALF_WIDTH: i32 = 1;
/// The deepest the islands hang under their top.
pub const DEPTH: i32 = 12;
/// Feet under this height fell into the void.
pub const FALL_Y: f32 = (SURFACE_Y - 20) as f32;

/// The saved map: its name, its lowest corner in the world and its size. The gameplay lays it
/// there, unturned.
pub const MAP_NAME: &str = "hearths";
pub const MAP_AT: [i32; 3] = [-33, SURFACE_Y - 16, -33];
pub const MAP_SIZE: [i32; 3] = [67, 45, 67];

/// The gallery: a glass box over the forge, its floor at `GALLERY_Y`, `GALLERY_HALF` from the
/// origin each way, where the players wait and come back from a death, out of reach of the
/// fight. Near the origin, so that a client joining loads it at once.
pub const GALLERY_Y: i32 = 88;
pub const GALLERY_HALF: i32 = 5;
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, 0.5];

/// Where the Ember Mother is summoned: on the obsidian at the middle of the forge.
pub const MOTHER_FEET: [f32; 3] = [0.5, FEET_Y, 0.5];

/// The blocks of the map.
pub const HEARTH_BLOCK: &str = "ember_heart";
pub const COLD_HEARTH_BLOCK: &str = "obsidian";
pub const IRON_VEIN_BLOCK: &str = "iron_ore";
pub const GOLD_VEIN_BLOCK: &str = "gold_ore";
/// What a vein is while it grows back.
pub const SPENT_VEIN_BLOCK: &str = "cobblestone";
const ISLAND_TOP: &str = "polished_basalt";
const ISLAND_ROCK: &str = "basalt";
const FORGE_TOP: &str = "polished_slate";
const FORGE_TRIM: &str = "chiseled_slate";
const FORGE_HEART: &str = "obsidian";
const BRIDGE: &str = "spruce_planks";
const STALL: &str = "spruce_planks";
const STALL_ROOF: &str = "acacia_planks";
const VEIN_CAP: &str = "basalt";
const GLASS: &str = "glass";
const LANTERN: &str = "lantern";

/// The health of a Hearth, full.
pub const HEARTH_HEALTH: u32 = 100;
/// What a break of an enemy's Hearth takes from it: ten breaks put it out.
pub const BREAK_DAMAGE: u32 = 10;
/// Each Cinderling this near a Hearth (its middle) burns it of a point every `BURN_EVERY` ticks;
/// the Ember Mother of `MOTHER_BURN` points.
pub const BURN_REACH: f32 = 10.0;
pub const BURN_EVERY: u64 = 60;
pub const MOTHER_BURN: u32 = 2;
/// What a coal, and an ember of the Mother, given to a Hearth (a right click on it) heals.
pub const COAL_HEAT: u32 = 6;
pub const EMBER_HEAT: u32 = 30;
/// How long a player waits in the gallery after a death, while its Hearth burns.
pub const RESPAWN_SECS: u64 = 4;
/// Every so often each player in the round gets an iron ingot, the bellows of its Hearth.
pub const BELLOWS_SECS: u64 = 4;
/// A vein of iron gives 2 ingots and grows back in 12 s; one of gold 1 ingot, in 20 s.
pub const IRON_YIELD: u32 = 2;
pub const IRON_REGROW_SECS: u64 = 12;
pub const GOLD_YIELD: u32 = 1;
pub const GOLD_REGROW_SECS: u64 = 20;
/// The embers the Ember Mother leaves to each player who fought her, alive within
/// `MOTHER_REACH` of the forge when she falls.
pub const MOTHER_EMBERS: u32 = 3;
pub const MOTHER_REACH: f32 = 36.0;

/// The siege: its waves, the one the Ember Mother wakes with, when the first comes, the rest
/// after one is beaten, and the longest a wave is waited on before the next comes anyway.
pub const WAVES: u32 = 8;
pub const MOTHER_WAVE: u32 = 5;
pub const FIRST_WAVE_SECS: u64 = 30;
pub const BREATHER_SECS: u64 = 12;
pub const WAVE_MAX_SECS: u64 = 75;
/// The siege is lost past this, and a game of teams ends.
pub const SIEGE_LIMIT_SECS: u64 = 14 * 60;
pub const TEAMS_LIMIT_SECS: u64 = 15 * 60;
/// When the Ember Mother wakes in a game of teams, and when the forge warns of it.
pub const MOTHER_AT_SECS: u64 = 5 * 60;
pub const MOTHER_WARN_SECS: u64 = 30;
/// Where the Cinderlings of a wave come from: on an arc around the island's outer side, this
/// far from its middle and this high, within `BURN_REACH` of its Hearth.
const WAVE_RING: f32 = 11.0;
const WAVE_HEIGHT: f32 = 3.0;
const WAVE_ARC_DEGREES: f32 = 55.0;

/// How far out from an island's middle its Hearth stands, toward the void.
const HEARTH_OUT: i32 = 5;
/// The Smith's cell, out and aside of the middle; and the veins of iron, two columns of two.
const SMITH_AT: [i32; 2] = [3, 5];
const VEINS_AT: [[i32; 2]; 2] = [[-1, -5], [-1, 5]];
/// The veins of gold of the forge, two high, at its four corners.
const GOLD_AT: [[i32; 2]; 4] = [[4, 4], [-4, 4], [4, -4], [-4, -4]];

/// A team: its name (a key of the language files), its colour, and the blocks of its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Team {
    pub name: &'static str,
    pub colour: u32,
    pub wool: &'static str,
    pub concrete: &'static str,
    pub lantern: &'static str,
}

/// The teams, in the order they take the islands: Braise and Givre first, as everywhere.
pub const TEAMS: [Team; 4] = [
    Team {
        name: "hearths.team.braise",
        colour: 0xFF6A1A,
        wool: "orange_wool",
        concrete: "orange_concrete",
        lantern: "orange_lantern",
    },
    Team {
        name: "hearths.team.givre",
        colour: 0x5FE1FF,
        wool: "light_blue_wool",
        concrete: "light_blue_concrete",
        lantern: "light_blue_lantern",
    },
    Team {
        name: "hearths.team.moss",
        colour: 0x4ED69A,
        wool: "lime_wool",
        concrete: "lime_concrete",
        lantern: "lime_lantern",
    },
    Team {
        name: "hearths.team.amethyst",
        colour: 0xB07CFF,
        wool: "purple_wool",
        concrete: "purple_concrete",
        lantern: "purple_lantern",
    },
];

/// An island: its middle, and the way out from the forge (a unit along x or z).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Island {
    pub centre: [i32; 2],
    pub out: [i32; 2],
}

/// The islands, south, north, east and west of the forge: the team `t` holds `ISLANDS[t]`, so
/// that two teams face each other across the forge.
pub const ISLANDS: [Island; 4] = [
    Island {
        centre: [0, ISLAND_DISTANCE],
        out: [0, 1],
    },
    Island {
        centre: [0, -ISLAND_DISTANCE],
        out: [0, -1],
    },
    Island {
        centre: [ISLAND_DISTANCE, 0],
        out: [1, 0],
    },
    Island {
        centre: [-ISLAND_DISTANCE, 0],
        out: [-1, 0],
    },
];

impl Island {
    /// The column `a` blocks out from the middle (away from the forge) and `b` to its side.
    pub fn at(&self, a: i32, b: i32) -> [i32; 2] {
        let side = [-self.out[1], self.out[0]];
        [
            self.centre[0] + a * self.out[0] + b * side[0],
            self.centre[1] + a * self.out[1] + b * side[1],
        ]
    }

    /// The cell of its Hearth, on its top.
    pub fn hearth(&self) -> [i32; 3] {
        let [x, z] = self.at(HEARTH_OUT, 0);
        [x, SURFACE_Y + 1, z]
    }

    /// The middle of its Hearth.
    pub fn hearth_centre(&self) -> [f32; 3] {
        let [x, y, z] = self.hearth();
        [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5]
    }

    /// Where its players come in, at its middle, looking toward the forge.
    pub fn spawn(&self) -> [f32; 3] {
        [
            self.centre[0] as f32 + 0.5,
            FEET_Y,
            self.centre[1] as f32 + 0.5,
        ]
    }

    /// The yaw looking toward the forge, as `players.teleport-facing` takes it (0 toward -z, 90
    /// toward -x, 180 toward +z, 270 toward +x).
    pub fn spawn_yaw(&self) -> f32 {
        match self.out {
            [0, 1] => 0.0,
            [0, -1] => 180.0,
            [1, 0] => 90.0,
            _ => 270.0,
        }
    }

    /// The cell the Smith stands in, in his stall.
    pub fn smith(&self) -> [i32; 3] {
        let [x, z] = self.at(SMITH_AT[0], SMITH_AT[1]);
        [x, SURFACE_Y + 1, z]
    }

    /// The feet of the Smith.
    pub fn smith_feet(&self) -> [f32; 3] {
        let [x, y, z] = self.smith();
        [x as f32 + 0.5, y as f32, z as f32 + 0.5]
    }

    /// The cells of its veins of iron.
    pub fn veins(&self) -> Vec<[i32; 3]> {
        VEINS_AT
            .iter()
            .flat_map(|&[a, b]| {
                let [x, z] = self.at(a, b);
                [SURFACE_Y + 1, SURFACE_Y + 2].map(|y| [x, y, z])
            })
            .collect()
    }

    /// Where the Cinderlings of a wave of `count` come from: spread on an arc around its outer
    /// side, high over the void, each within `BURN_REACH` of its Hearth.
    pub fn wave_spawns(&self, count: u32) -> Vec<[f32; 3]> {
        (0..count)
            .map(|i| {
                let spread = if count <= 1 {
                    0.0
                } else {
                    -1.0 + 2.0 * i as f32 / (count - 1) as f32
                };
                // a second ring, a little higher, for the odd ones of a large wave
                let lift = (i % 2) as f32;
                let angle = (spread * WAVE_ARC_DEGREES).to_radians();
                let (a, b) = (WAVE_RING * angle.cos(), WAVE_RING * angle.sin());
                let side = [-self.out[1] as f32, self.out[0] as f32];
                let out = [self.out[0] as f32, self.out[1] as f32];
                [
                    self.centre[0] as f32 + 0.5 + a * out[0] + b * side[0],
                    FEET_Y + WAVE_HEIGHT + lift,
                    self.centre[1] as f32 + 0.5 + a * out[1] + b * side[1],
                ]
            })
            .collect()
    }

    /// Whether the column `(x, z)` is on the island, and its distance to the middle.
    fn holds(&self, x: i32, z: i32) -> Option<f32> {
        let d = distance([x, z], self.centre);
        (d <= ISLAND_RADIUS).then_some(d)
    }

    /// The local coordinates `(a, b)` of the column `(x, z)`.
    fn local(&self, x: i32, z: i32) -> [i32; 2] {
        let (dx, dz) = (x - self.centre[0], z - self.centre[1]);
        let side = [-self.out[1], self.out[0]];
        [
            dx * self.out[0] + dz * self.out[1],
            dx * side[0] + dz * side[1],
        ]
    }
}

/// The cells of the veins of gold of the forge.
pub fn gold_veins() -> Vec<[i32; 3]> {
    GOLD_AT
        .iter()
        .flat_map(|&[x, z]| [SURFACE_Y + 1, SURFACE_Y + 2].map(|y| [x, y, z]))
        .collect()
}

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

/// How deep under its top a column `d` from the middle of a disk of `radius` hangs.
fn hang(radius: f32, d: f32, x: i32, z: i32) -> i32 {
    let depth = 2.0 + (radius - d) * 1.4 + (column_hash(x, z) % 3) as f32;
    (depth as i32).min(DEPTH)
}

/// The block of the map in the cell `(x, y, z)` of the world, none for air: the islands with
/// the colour of the team `t` on `ISLANDS[t]`, their Hearths lit, the forge, the bridges and the
/// gallery.
pub fn cell(x: i32, y: i32, z: i32) -> Option<&'static str> {
    if let Some(block) = gallery(x, y, z) {
        return Some(block);
    }
    for (t, island) in ISLANDS.iter().enumerate() {
        if let Some(d) = island.holds(x, z) {
            return island_cell(island, &TEAMS[t], d, x, y, z);
        }
    }
    let d = distance([x, z], [0, 0]);
    if d <= FORGE_RADIUS {
        return forge_cell(d, x, y, z);
    }
    // the bridges, along the axes between the forge and the islands
    let along = x.abs().max(z.abs());
    let across = x.abs().min(z.abs());
    let on_bridge = across <= BRIDGE_HALF_WIDTH
        && (x.abs() <= BRIDGE_HALF_WIDTH || z.abs() <= BRIDGE_HALF_WIDTH)
        && along < ISLAND_DISTANCE;
    (on_bridge && y == SURFACE_Y).then_some(BRIDGE)
}

fn island_cell(
    island: &Island,
    team: &Team,
    d: f32,
    x: i32,
    y: i32,
    z: i32,
) -> Option<&'static str> {
    let [a, b] = island.local(x, z);
    if y <= SURFACE_Y {
        if y < SURFACE_Y - hang(ISLAND_RADIUS, d, x, z) {
            return None;
        }
        if y < SURFACE_Y {
            return Some(ISLAND_ROCK);
        }
        let plinth = (a - HEARTH_OUT).abs() <= 1 && b.abs() <= 1;
        return Some(if plinth || d > ISLAND_RADIUS - TRIM {
            team.concrete
        } else {
            ISLAND_TOP
        });
    }
    let level = y - SURFACE_Y;
    if [a, b] == [HEARTH_OUT, 0] && level == 1 {
        return Some(HEARTH_BLOCK);
    }
    // two lanterns of its colour beside the Hearth
    if a == HEARTH_OUT + 1 && b.abs() == 2 && level == 1 {
        return Some(team.lantern);
    }
    // the veins of iron, capped
    if VEINS_AT.contains(&[a, b]) {
        return match level {
            1 | 2 => Some(IRON_VEIN_BLOCK),
            3 => Some(VEIN_CAP),
            _ => None,
        };
    }
    stall_cell(a, b, level)
}

/// The Smith's stall around `SMITH_AT`: walls on three sides two high, a counter in front, a
/// roof over it all, so that he stays in it and is traded with over the counter.
fn stall_cell(a: i32, b: i32, level: i32) -> Option<&'static str> {
    let [sa, sb] = SMITH_AT;
    let (da, db) = (a - sa, b - sb);
    if da.abs() > 1 || !(-1..=1).contains(&db) {
        return None;
    }
    match level {
        3 => Some(STALL_ROOF),
        // the counter, toward the island's middle
        1 if (da, db) == (0, -1) => Some(STALL),
        1 | 2 if db >= 0 && (da, db) != (0, 0) => Some(STALL),
        _ => None,
    }
}

fn forge_cell(d: f32, x: i32, y: i32, z: i32) -> Option<&'static str> {
    if y <= SURFACE_Y {
        if y < SURFACE_Y - hang(FORGE_RADIUS + 3.0, d, x, z) {
            return None;
        }
        if y < SURFACE_Y {
            return Some(ISLAND_ROCK);
        }
        return Some(if x.abs() <= 1 && z.abs() <= 1 {
            FORGE_HEART
        } else if d > FORGE_RADIUS - TRIM {
            FORGE_TRIM
        } else {
            FORGE_TOP
        });
    }
    if GOLD_AT.contains(&[x, z]) {
        return match y - SURFACE_Y {
            1 | 2 => Some(GOLD_VEIN_BLOCK),
            3 => Some(LANTERN),
            _ => None,
        };
    }
    None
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

/// The marks of the saved map, from its lowest corner: where the Ember Mother comes, the
/// gallery, and each island's Hearth and spawn.
pub fn marks() -> BTreeMap<String, [i32; 3]> {
    let local = |[x, y, z]: [i32; 3]| [x - MAP_AT[0], y - MAP_AT[1], z - MAP_AT[2]];
    let feet = |[x, y, z]: [f32; 3]| [x.floor() as i32, y as i32, z.floor() as i32];
    let mut marks = BTreeMap::new();
    marks.insert("mother".to_string(), local(feet(MOTHER_FEET)));
    marks.insert("gallery".to_string(), local(feet(WAITING_SPAWN)));
    for (t, island) in ISLANDS.iter().enumerate() {
        marks.insert(format!("hearth{t}"), local(island.hearth()));
        marks.insert(format!("spawn{t}"), local(feet(island.spawn())));
        marks.insert(format!("smith{t}"), local(island.smith()));
    }
    marks
}

/// The map as the saved map of the pack, `maps/hearths.ron` (`docs/MODS.md`, "Saved maps"):
/// its palette in the order of the first cell of each block, its cells in runs over x, then z,
/// then y, and its marks.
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
        "// The map of The Hearths, written by `common::saved_map` (`UPDATE_MAP=1 cargo test -p common`\n\
         // in data/network/hearths/mod), whose tests check that it is the map of `common`.\n(\n",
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

/// The box players may build in: the map under the gallery.
pub fn build_zone() -> ([i32; 3], [i32; 3]) {
    (
        [MAP_AT[0], SURFACE_Y - DEPTH, MAP_AT[2]],
        [
            MAP_AT[0] + MAP_SIZE[0] - 1,
            SURFACE_Y + 16,
            MAP_AT[2] + MAP_SIZE[2] - 1,
        ],
    )
}

/// How a game is played, by the players at its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Two or three: one Cordée holds one Hearth against waves of Cinderlings.
    Siege,
    /// Four and more: teams of two (one of three when they are odd), each with its Hearth.
    Teams(usize),
}

impl Mode {
    pub fn of(players: usize) -> Self {
        match players {
            0..=3 => Mode::Siege,
            n => Mode::Teams((n / 2).min(TEAMS.len())),
        }
    }

    /// How many teams, and Hearths, play.
    pub fn teams(self) -> usize {
        match self {
            Mode::Siege => 1,
            Mode::Teams(n) => n,
        }
    }

    /// The team of the `index`-th player, in the order of arrival: dealt in turn.
    pub fn team_of(self, index: usize) -> usize {
        index % self.teams()
    }
}

/// The Cinderlings of the wave `wave` (from 1) of a siege of `players`: three at the first,
/// one more each wave, and half as many more for each player past two.
pub fn wave_size(wave: u32, players: usize) -> u32 {
    let extra = players.saturating_sub(2) as u32 * wave / 2;
    (2 + wave + extra).min(16)
}

/// What the end of a round ranks a team by: whether a player of it is still in the round, when
/// it was put out (the later the better), and the health of its Hearth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamScore {
    pub standing: bool,
    pub out_order: u32,
    pub health: u32,
}

/// The placement of each team, from 1, ties sharing theirs.
pub fn placements(scores: &[TeamScore]) -> Vec<u32> {
    let key = |s: &TeamScore| (s.standing, s.out_order, s.health);
    scores
        .iter()
        .map(|score| 1 + scores.iter().filter(|o| key(o) > key(score)).count() as u32)
        .collect()
}

/// What the Smith offers: (what it costs, how many), (what it gives, how many), `WOOL` being
/// the wool of the buyer's team.
pub const WOOL: &str = "wool";
/// An item by its name, and how many.
pub type Stack = (&'static str, u32);
pub const SHOP: [(Stack, Stack); 6] = [
    (("iron_ingot", 4), (WOOL, 16)),
    (("iron_ingot", 3), ("arrow", 8)),
    (("iron_ingot", 6), ("stone_sword", 1)),
    (("gold_ingot", 3), ("iron_sword", 1)),
    (("gold_ingot", 2), ("coal", 3)),
    (("gold_ingot", 5), ("iron_chestplate", 1)),
];

/// What each player starts with, `WOOL` its team's.
pub const KIT: [(&str, u32); 5] = [
    ("wooden_sword", 1),
    ("stone_pickaxe", 1),
    ("bow", 1),
    ("arrow", 12),
    (WOOL, 16),
];

/// A team as the side panel shows it.
pub struct Row<'a> {
    pub name: &'a str,
    pub health: u32,
    pub players: usize,
    pub mine: bool,
}

/// The side panel: the time, the wave of a siege, each Hearth's health and players, and what
/// the viewer has to do.
pub fn sidebar(clock: &str, wave: Option<(u32, u32)>, rows: &[Row]) -> Vec<String> {
    let mut lines = vec![format!("Time: {clock}")];
    if let Some((wave, left)) = wave {
        lines.push(format!("Wave {wave}/{WAVES}: {left} Cinderlings"));
    }
    lines.push(String::new());
    for row in rows {
        let mark = if row.mine { ">" } else { " " };
        let health = match row.health {
            0 => "out".to_string(),
            health => format!("{health}"),
        };
        lines.push(format!("{mark}{} {health} ({})", row.name, row.players));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    fn solid(at: [i32; 3]) -> bool {
        cell(at[0], at[1], at[2]).is_some()
    }

    /// The cells a player walks to from `from` (its feet), on top of blocks, a block up or down.
    fn walkable(from: [i32; 3]) -> HashSet<[i32; 3]> {
        let mut seen = HashSet::from([from]);
        let mut open = VecDeque::from([from]);
        let stands = |[x, y, z]: [i32; 3]| {
            solid([x, y - 1, z]) && !solid([x, y, z]) && !solid([x, y + 1, z])
        };
        while let Some([x, y, z]) = open.pop_front() {
            for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                for dy in [-1, 0, 1] {
                    let next = [x + dx, y + dy, z + dz];
                    if stands(next) && seen.insert(next) {
                        open.push_back(next);
                    }
                }
            }
        }
        seen
    }

    fn feet([x, y, z]: [f32; 3]) -> [i32; 3] {
        [x.floor() as i32, y as i32, z.floor() as i32]
    }

    #[test]
    fn the_saved_map_of_the_pack_is_the_map_of_common() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/hearths.ron");
        let made = saved_map();
        if std::env::var_os("UPDATE_MAP").is_some() {
            std::fs::write(path, &made).unwrap();
        }
        let saved =
            std::fs::read_to_string(path).expect("maps/hearths.ron, UPDATE_MAP=1 writes it");
        assert!(
            saved == made,
            "maps/hearths.ron is not the map of common: UPDATE_MAP=1 writes it"
        );
        // within what a saved map holds, every block in the box
        let cells = MAP_SIZE.iter().product::<i32>();
        assert!(cells <= 1 << 21);
        for ([x, y, z], _) in map() {
            assert!((0..MAP_SIZE[0]).contains(&(x - MAP_AT[0])));
            assert!((0..MAP_SIZE[1]).contains(&(y - MAP_AT[1])));
            assert!((0..MAP_SIZE[2]).contains(&(z - MAP_AT[2])));
        }
        for (name, at) in marks() {
            for i in 0..3 {
                assert!((0..MAP_SIZE[i]).contains(&at[i]), "{name}");
            }
        }
        // nothing at the edge of the box: islands and their undersides within it
        for y in MAP_AT[1]..MAP_AT[1] + MAP_SIZE[1] {
            for i in 0..MAP_SIZE[0] {
                for [x, z] in [[MAP_AT[0] + i, MAP_AT[2]], [MAP_AT[0], MAP_AT[2] + i]] {
                    assert!(!solid([x, y, z]), "{x} {y} {z}");
                }
            }
        }
        assert!(!solid([0, MAP_AT[1], 0]), "the forge hangs within the box");
    }

    #[test]
    fn each_island_has_its_hearth_its_veins_its_smith_and_a_way_to_the_forge() {
        let forge = feet(MOTHER_FEET);
        let from_forge = walkable(forge);
        for (t, island) in ISLANDS.iter().enumerate() {
            let [x, y, z] = island.hearth();
            assert_eq!(cell(x, y, z), Some(HEARTH_BLOCK));
            assert_eq!(cell(x, y - 1, z), Some(TEAMS[t].concrete), "its plinth");
            for [x, y, z] in island.veins() {
                assert_eq!(cell(x, y, z), Some(IRON_VEIN_BLOCK));
            }
            assert_eq!(island.veins().len(), 4);
            // the spawn stands free, walks to the forge, the Hearth and the counter
            let spawn = feet(island.spawn());
            assert!(from_forge.contains(&spawn), "island {t} reaches the forge");
            let [hx, hy, hz] = island.hearth();
            let near_hearth = [
                [hx - 1, hy, hz],
                [hx + 1, hy, hz],
                [hx, hy, hz - 1],
                [hx, hy, hz + 1],
            ];
            assert!(
                near_hearth.iter().any(|at| from_forge.contains(at)),
                "its Hearth"
            );
            // the Smith is shut in his stall: no cell around him he could step to
            let smith = island.smith();
            assert!(!solid(smith) && !solid([smith[0], smith[1] + 1, smith[2]]));
            assert!(solid([smith[0], smith[1] - 1, smith[2]]), "he stands");
            assert!(solid([smith[0], smith[1] + 2, smith[2]]), "his roof");
            let walk = walkable(smith);
            assert_eq!(walk.len(), 1, "he cannot leave: {walk:?}");
            // and a player reaches the counter
            let [a, b] = SMITH_AT;
            let [cx, cz] = island.at(a, b - 2);
            assert!(
                from_forge.contains(&[cx, SURFACE_Y + 1, cz]),
                "before the counter"
            );
            // the waves come within reach of the Hearth, over the void
            for at in island.wave_spawns(16) {
                let d = ((at[0] - island.hearth_centre()[0]).powi(2)
                    + (at[2] - island.hearth_centre()[2]).powi(2))
                .sqrt();
                assert!(d <= BURN_REACH, "{at:?} is {d} from the Hearth");
                assert!(!solid(feet(at)), "{at:?}");
            }
            // the island's yaw looks at the forge
            let yaw = island.spawn_yaw().to_radians();
            let look = [-yaw.sin(), -yaw.cos()];
            let to_forge = [-island.out[0] as f32, -island.out[1] as f32];
            assert!((look[0] - to_forge[0]).abs() < 1e-4 && (look[1] - to_forge[1]).abs() < 1e-4);
        }
        for [x, y, z] in gold_veins() {
            assert_eq!(cell(x, y, z), Some(GOLD_VEIN_BLOCK));
        }
    }

    #[test]
    fn the_map_turns_into_itself_but_for_the_colours_of_the_teams() {
        let colours: HashSet<&str> = TEAMS
            .iter()
            .flat_map(|team| [team.concrete, team.lantern])
            .collect();
        let plain = |block: Option<&'static str>| {
            block.map(|b| if colours.contains(b) { "colour" } else { b })
        };
        // over the undersides, which are ragged: a quarter turn, (x, z) to (-z, x)
        for y in SURFACE_Y..=GALLERY_Y + 4 {
            for x in -32..=32 {
                for z in -32..=32 {
                    assert_eq!(plain(cell(x, y, z)), plain(cell(-z, y, x)), "{x} {y} {z}");
                }
            }
        }
        // the four Hearths are as far from the forge
        for island in ISLANDS {
            let [x, _, z] = island.hearth();
            assert_eq!(x.abs() + z.abs(), ISLAND_DISTANCE + HEARTH_OUT);
        }
    }

    #[test]
    fn the_gallery_holds_the_waiting_players_over_the_fight() {
        let spawn = feet(WAITING_SPAWN);
        assert!(solid([spawn[0], spawn[1] - 1, spawn[2]]));
        let inside = walkable(spawn);
        assert!(inside.len() > 50, "room to stand");
        for [x, y, z] in &inside {
            assert!(x.abs() < GALLERY_HALF && z.abs() < GALLERY_HALF);
            assert!(
                (GALLERY_Y + 1..=GALLERY_Y + 2).contains(y),
                "on its floor or a lantern"
            );
        }
        // out of the Mother's lair (36 across, 18 over her ground) and of the build zone
        assert!(GALLERY_Y > SURFACE_Y + 1 + 18);
        assert!(build_zone().1[1] < GALLERY_Y);
        assert!(
            WAITING_SPAWN[0].abs() < 16.0 && WAITING_SPAWN[2].abs() < 16.0,
            "near the origin"
        );
    }

    #[test]
    fn the_players_make_a_siege_or_teams_of_two() {
        assert_eq!(Mode::of(2), Mode::Siege);
        assert_eq!(Mode::of(3), Mode::Siege);
        assert_eq!(Mode::of(4), Mode::Teams(2));
        assert_eq!(Mode::of(5), Mode::Teams(2));
        assert_eq!(Mode::of(6), Mode::Teams(3));
        assert_eq!(Mode::of(7), Mode::Teams(3));
        assert_eq!(Mode::of(8), Mode::Teams(4));
        for players in 2..=8 {
            let mode = Mode::of(players);
            let mut sizes = vec![0; mode.teams()];
            for i in 0..players {
                sizes[mode.team_of(i)] += 1;
            }
            let (least, most) = (sizes.iter().min().unwrap(), sizes.iter().max().unwrap());
            assert!(most - least <= 1, "{players}: {sizes:?}");
            if players >= 4 {
                assert!(*least >= 2, "teams of two at least: {players}");
            }
        }
    }

    #[test]
    fn the_waves_grow_and_grow_with_the_players() {
        let two: Vec<u32> = (1..=WAVES).map(|w| wave_size(w, 2)).collect();
        assert_eq!(two, [3, 4, 5, 6, 7, 8, 9, 10]);
        for wave in 1..=WAVES {
            assert!(wave_size(wave, 3) >= wave_size(wave, 2));
            assert!(wave_size(wave, 3) <= 16);
        }
        assert!(wave_size(WAVES, 3) > wave_size(WAVES, 2));
        assert!((1..=WAVES).contains(&MOTHER_WAVE));
        assert!(FIRST_WAVE_SECS + WAVES as u64 * WAVE_MAX_SECS <= SIEGE_LIMIT_SECS);
    }

    #[test]
    fn teams_rank_by_who_stands_then_who_fell_last_then_their_hearth() {
        let score = |standing, out_order, health| TeamScore {
            standing,
            out_order,
            health,
        };
        let places = placements(&[
            score(false, 1, 0),
            score(true, 0, 40),
            score(false, 2, 0),
            score(true, 0, 40),
        ]);
        assert_eq!(places, [4, 1, 3, 1]);
        let places = placements(&[score(true, 0, 70), score(true, 0, 30)]);
        assert_eq!(places, [1, 2], "at the time limit, the healthier Hearth");
    }

    #[test]
    fn the_smith_sells_six_things_and_the_side_panel_fits() {
        assert_eq!(SHOP.len(), 6);
        for ((cost, price), (_, count)) in SHOP {
            assert!(cost == "iron_ingot" || cost == "gold_ingot");
            assert!(price > 0 && count > 0);
        }
        let rows = [
            Row {
                name: "Braise",
                health: 100,
                players: 2,
                mine: true,
            },
            Row {
                name: "Givre",
                health: 0,
                players: 1,
                mine: false,
            },
        ];
        let lines = sidebar("12:34", Some((3, 5)), &rows);
        assert_eq!(lines[1], "Wave 3/8: 5 Cinderlings");
        assert_eq!(lines[3], ">Braise 100 (2)");
        assert_eq!(lines[4], " Givre out (1)");
        assert!(lines.iter().all(|line| line.chars().count() <= 40));
    }
}
