//! The map and the rules of The Descent: a camp over the Abyss, and under it five levels
//! stacked one under the other, each a hall of the Abyss closed by a threshold where a guardian
//! waits. The rooms are saved maps of the pack (`maps/camp.ron`, `maps/level1.ron` to
//! `level5.ron`), which [`camp`] and [`room`] build and the tests write (`UPDATE_MAPS=1`); the
//! gameplay places them with the kit's `Arena` and reads the same constants. Pure, with no
//! dependency but serde: tested natively.
//!
//! Each room is `ROOM_SIZE` blocks, its north (`z` 0) the threshold's side:
//!
//! - the **entry**, south, where the cordée comes down (`ENTRY`), on a pad of basalt;
//! - the **hall**, from the entry to the threshold, with its relics (crystal clusters, the loot),
//!   its embers (ember hearts, which feed the shared ember), its lesser mobs, and on its east
//!   side the **brazier** (a pad round a campfire, where a living player revives a fallen one)
//!   beside the **cairn**, a glass niche where the fallen wait;
//! - the **threshold**, a row of chiseled stone between two pillars at `THRESHOLD_Z`: the first
//!   to cross it wakes the guardian;
//! - the **arena**, north, the guardian's mark at its middle, and at its far end the two pads of
//!   the choice: the **rope** west (gold, under a post), back up to the camp, and the **well**
//!   east (obsidian ringed with purple lanterns), down to the next level. The last level has no
//!   well.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::{Deserialize, Serialize};

pub const TICKS_PER_SECOND: u64 = 20;
/// The levels of the run.
pub const LEVELS: usize = 5;

/// The camp: its lowest corner and its size, its floor the first layer.
pub const CAMP_AT: [i32; 3] = [-7, 96, -7];
pub const CAMP_SIZE: [i32; 3] = [15, 6, 15];
/// Where the players wait, on the camp near the origin, facing the grate over the Abyss
/// (north), and where the cordée comes back up to.
pub const WAITING_SPAWN: [f32; 3] = [0.5, 97.0, 5.5];
/// The yaw facing north, as `players.teleport-facing` takes it.
pub const NORTH_YAW: f32 = 0.0;

/// A room: its size, and how far under each other the levels are.
pub const ROOM_SIZE: [i32; 3] = [21, 10, 37];
pub const LEVEL_STEP: i32 = 16;
/// The lowest corner of the room of `level` (0 the first): under the camp, each level
/// `LEVEL_STEP` under the one before.
pub fn room_at(level: usize) -> [i32; 3] {
    [-10, CAMP_AT[1] - LEVEL_STEP * (level as i32 + 1), -18]
}

/// How deep `level` is, in metres under the camp's floor, as the players read it.
pub fn depth_m(level: usize) -> i32 {
    LEVEL_STEP * (level as i32 + 1)
}

/// The places of a room, from its lowest corner: the feet of the cordée coming down, where the
/// guardian stands, the cells a player's feet stand in to be on a pad (`[x0, z0, x1, z1]`, on its
/// floor), the line it crosses north to wake the guardian, and where the fallen wait.
pub const ENTRY: [i32; 3] = [10, 1, 33];
pub const BOSS: [i32; 3] = [10, 1, 7];
pub const ROPE: [i32; 4] = [2, 2, 4, 4];
pub const WELL: [i32; 4] = [16, 2, 18, 4];
pub const BRAZIER: [i32; 4] = [14, 20, 16, 22];
pub const THRESHOLD_Z: i32 = 15;
pub const CAIRN: [f32; 3] = [19.0, 1.0, 21.5];
/// Where the guardian's escort comes, about its mark.
pub const ESCORT: [[i32; 3]; 4] = [[6, 1, 9], [14, 1, 9], [10, 1, 12], [10, 1, 3]];

/// The shared ember: what it starts at, the most it holds, and what an ember heart and a
/// guardian beaten give it back, in seconds. It burns a second a second.
pub const EMBER_START_SECS: u64 = 240;
pub const EMBER_MAX_SECS: u64 = 300;
pub const EMBER_PICKUP_SECS: u64 = 20;
pub const EMBER_GUARDIAN_SECS: u64 = 30;
/// Under this, the ember is dying: the bar's clock turns red.
pub const EMBER_LOW_SECS: u64 = 30;
/// How long everyone stands on a pad to choose it, and a living player on the brazier to
/// revive a fallen one.
pub const CHOICE_TICKS: u64 = 3 * TICKS_PER_SECOND;
pub const REVIVE_TICKS: u64 = 3 * TICKS_PER_SECOND;
/// How near a pickup a player passes to take it: from its cell's middle, across and up.
pub const PICKUP_REACH: f32 = 1.4;

/// The blocks of the pickups, of the pads, of the brazier and of the cairn.
pub const RELIC_BLOCK: &str = "crystal_cluster";
pub const EMBER_BLOCK: &str = "ember_heart";
pub const ROPE_BLOCK: &str = "gold_block";
pub const WELL_BLOCK: &str = "obsidian";
pub const BRAZIER_BLOCK: &str = "copper_block";
pub const FIRE_BLOCK: &str = "campfire";
pub const GLASS_BLOCK: &str = "glass";

/// A level of the Abyss: its name (`descent.level.<n>`), the blocks it is built of, its mobs,
/// what its relics and its guardian's hoard are worth, and where its pickups and mobs are.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub floor: &'static str,
    pub wall: &'static str,
    pub ceiling: &'static str,
    /// The threshold's pillars and the arena's ring.
    pub accent: &'static str,
    /// The threshold's row.
    pub trim: &'static str,
    /// The lights set in the walls.
    pub light: &'static str,
    /// The mobs of the hall.
    pub lesser: &'static str,
    /// The guardian, its title (a key of the language files), and its escort: of which kind,
    /// how many with one player.
    pub guardian: &'static str,
    pub title: &'static str,
    pub escort: &'static str,
    pub escort_base: usize,
    /// The loot of a relic, and of the guardian's hoard.
    pub relic: u32,
    pub hoard: u32,
    pub relics: [[i32; 3]; 4],
    pub embers: [[i32; 3]; 3],
    pub mobs: [[i32; 3]; 4],
}

/// The five levels, from the rim down to the heart.
pub const LEVEL_DEFS: [Level; LEVELS] = [
    // the rim's hollows: stone, moss and vines, Stumplings, the Hollow King alone
    Level {
        floor: "cobblestone",
        wall: "stone",
        ceiling: "stone",
        accent: "hewn_stone",
        trim: "chiseled_stone",
        light: "lantern",
        lesser: "stumpling",
        guardian: "hollow_king",
        title: "descent.guardian.1",
        escort: "stumpling",
        escort_base: 0,
        relic: 1,
        hoard: 2,
        relics: [[3, 2, 28], [17, 1, 30], [8, 1, 18], [11, 1, 24]],
        embers: [[2, 1, 18], [18, 1, 17], [7, 1, 30]],
        mobs: [[5, 1, 25], [15, 1, 26], [10, 1, 20], [4, 1, 19]],
    },
    // the glass galleries: geode and glowing crystal, Shardlings, the Thornwarden
    Level {
        floor: "geodestone",
        wall: "geodestone",
        ceiling: "geodestone",
        accent: "glowcrystal",
        trim: "chiseled_slate",
        light: "glowcrystal",
        lesser: "shardling",
        guardian: "thornwarden",
        title: "descent.guardian.2",
        escort: "shardling",
        escort_base: 0,
        relic: 1,
        hoard: 3,
        relics: [[2, 2, 22], [18, 2, 28], [10, 1, 17], [6, 1, 29]],
        embers: [[13, 1, 18], [3, 1, 30], [10, 1, 26]],
        mobs: [[6, 1, 20], [14, 1, 27], [10, 1, 23], [4, 1, 26]],
    },
    // the drowned nave: slate and pools, Drowners, the Obsidian Sentinel with a Cinderling
    Level {
        floor: "slate",
        wall: "polished_slate",
        ceiling: "slate",
        accent: "chiseled_slate",
        trim: "chiseled_stone",
        light: "glowcrystal",
        lesser: "drowner",
        guardian: "obsidian_sentinel",
        title: "descent.guardian.3",
        escort: "cinderling",
        escort_base: 1,
        relic: 2,
        hoard: 4,
        relics: [[4, 1, 20], [11, 1, 28], [9, 1, 17], [18, 1, 30]],
        embers: [[10, 1, 22], [2, 1, 29], [12, 1, 17]],
        mobs: [[4, 1, 21], [10, 1, 28], [6, 1, 22], [12, 1, 27]],
    },
    // the ember forge: basalt and magma, Slagcrawlers, the Hollow King again, escorted
    Level {
        floor: "polished_basalt",
        wall: "basalt",
        ceiling: "basalt",
        accent: "obsidian",
        trim: "chiseled_gloomrock",
        light: "magma",
        lesser: "slagcrawler",
        guardian: "hollow_king",
        title: "descent.guardian.4",
        escort: "cinderling",
        escort_base: 2,
        relic: 2,
        hoard: 5,
        relics: [[2, 2, 25], [18, 2, 26], [10, 1, 18], [12, 1, 29]],
        embers: [[6, 1, 17], [16, 1, 30], [8, 1, 24]],
        mobs: [[5, 1, 20], [15, 1, 25], [9, 1, 28], [12, 1, 21]],
    },
    // the heart: gloomrock and obsidian, Cinderlings, the Sentinel of the Heart, escorted;
    // no well under it
    Level {
        floor: "cobbled_gloomrock",
        wall: "gloomrock",
        ceiling: "gloomrock",
        accent: "obsidian",
        trim: "chiseled_gloomrock",
        light: "glowcrystal",
        lesser: "cinderling",
        guardian: "obsidian_sentinel",
        title: "descent.guardian.5",
        escort: "cinderling",
        escort_base: 2,
        relic: 3,
        hoard: 6,
        relics: [[3, 1, 17], [17, 1, 29], [10, 1, 24], [5, 2, 27]],
        embers: [[11, 1, 18], [2, 1, 30], [14, 1, 26]],
        mobs: [[5, 1, 21], [15, 1, 27], [10, 1, 29], [7, 1, 18]],
    },
];

/// Whether `level` has a well down to another.
pub fn has_well(level: usize) -> bool {
    level + 1 < LEVELS
}

/// The mobs of a hall, and of a guardian's escort, for `players` in the cordée: one more of each
/// for each player past the first, at most as many as their places.
pub fn hall_mobs(players: usize) -> usize {
    (1 + players.max(1)).min(4)
}

pub fn escort(level: usize, players: usize) -> usize {
    (LEVEL_DEFS[level].escort_base + players.max(1) - 1).min(ESCORT.len())
}

/// What reviving a fallen partner costs: half the loot carried, rounded up.
pub fn revive_cost(loot: u32) -> u32 {
    loot.div_ceil(2)
}

/// The ember, in ticks, after `gain` seconds are added to `ember`: at most `EMBER_MAX_SECS`.
pub fn rekindle(ember: u64, gain: u64) -> u64 {
    (ember + gain * TICKS_PER_SECOND).min(EMBER_MAX_SECS * TICKS_PER_SECOND)
}

/// Whether the feet `feet`, in the room's own coordinates, are on the pad `pad`.
pub fn on_pad(feet: [f32; 3], pad: [i32; 4]) -> bool {
    let [x0, z0, x1, z1] = pad;
    feet[1] >= 0.9
        && feet[1] < 1.6
        && feet[0] >= x0 as f32
        && feet[0] < (x1 + 1) as f32
        && feet[2] >= z0 as f32
        && feet[2] < (z1 + 1) as f32
}

/// Whether the feet `feet`, in the room's own coordinates, crossed the threshold north.
pub fn past_threshold(feet: [f32; 3]) -> bool {
    feet[2] < THRESHOLD_Z as f32
}

/// Whether the feet `feet`, in the room's own coordinates, reach the pickup of cell `cell`.
pub fn reaches(feet: [f32; 3], cell: [i32; 3]) -> bool {
    let dx = feet[0] - (cell[0] as f32 + 0.5);
    let dz = feet[2] - (cell[2] as f32 + 0.5);
    let dy = feet[1] - cell[1] as f32;
    dx * dx + dz * dz <= PICKUP_REACH * PICKUP_REACH && (-1.5..=0.5).contains(&dy)
}

/// `feet` in the world, in the coordinates of the room of `level`.
pub fn local(level: usize, feet: [f32; 3]) -> [f32; 3] {
    let at = room_at(level);
    [
        feet[0] - at[0] as f32,
        feet[1] - at[1] as f32,
        feet[2] - at[2] as f32,
    ]
}

/// The cell `cell` of the room of `level`, in the world.
pub fn world_cell(level: usize, cell: [i32; 3]) -> [i32; 3] {
    let at = room_at(level);
    [at[0] + cell[0], at[1] + cell[1], at[2] + cell[2]]
}

/// Feet standing in the middle of the cell `cell` of the room of `level`, in the world.
pub fn world_feet(level: usize, cell: [i32; 3]) -> [f32; 3] {
    let [x, y, z] = world_cell(level, cell);
    [x as f32 + 0.5, y as f32, z as f32 + 0.5]
}

/// The feet of the cairn of `level`, in the world.
pub fn cairn_feet(level: usize) -> [f32; 3] {
    let at = room_at(level);
    [
        at[0] as f32 + CAIRN[0],
        at[1] as f32 + CAIRN[1],
        at[2] as f32 + CAIRN[2],
    ]
}

/// Where a revived player stands up: by the brazier, on the hall's side.
pub fn revived_feet(level: usize) -> [f32; 3] {
    world_feet(level, [BRAZIER[0] + 1, 1, BRAZIER[3] + 2])
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// The cordée climbed back with its loot.
    Climbed,
    /// The ember went out.
    EmberOut,
    /// Every player of the cordée fell.
    Wiped,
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

/// A player of the cordée as the side panel shows it.
pub struct Row {
    pub name: String,
    pub fallen: bool,
}

/// The side panel: the level and its depth, the ember, the loot and what a revive costs (not
/// alone, with nobody to revive), then each player of the cordée, the fallen marked.
pub fn sidebar(
    level: usize,
    ember_ticks: u64,
    loot: u32,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let seconds = ember_ticks.div_ceil(TICKS_PER_SECOND);
    let ember = if seconds <= EMBER_LOW_SECS {
        format!("{{red}}{}:{:02}{{/}}", seconds / 60, seconds % 60)
    } else {
        format!("{{ember}}{}:{:02}{{/}}", seconds / 60, seconds % 60)
    };
    let mut lines = vec![
        lang(
            "descent.sidebar.level",
            &[
                &(level + 1).to_string(),
                &LEVELS.to_string(),
                &depth_m(level).to_string(),
            ],
        ),
        lang("descent.sidebar.ember", &[&ember]),
        lang("descent.sidebar.loot", &[&loot.to_string()]),
    ];
    if rows.len() > 1 {
        lines.push(lang(
            "descent.sidebar.revive",
            &[&revive_cost(loot).to_string()],
        ));
    }
    lines.push(String::new());
    for (i, row) in rows.iter().enumerate() {
        let mark = if Some(i) == viewer { "> " } else { "" };
        let state = if row.fallen {
            "descent.sidebar.fallen"
        } else {
            "descent.sidebar.up"
        };
        lines.push(lang("descent.sidebar.row", &[mark, &row.name, state]));
    }
    lines
}

/// A saved map as it is built: its size, its palette (the blocks' names, 1 the first), each cell
/// by `x`, then `z`, then `y`, and its marks.
pub struct Map {
    pub size: [i32; 3],
    palette: Vec<&'static str>,
    cells: Vec<u16>,
    pub marks: BTreeMap<String, [i32; 3]>,
}

impl Map {
    fn new(size: [i32; 3]) -> Self {
        Map {
            size,
            palette: Vec::new(),
            cells: vec![0; (size[0] * size[1] * size[2]) as usize],
            marks: BTreeMap::new(),
        }
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        let [sx, sy, sz] = self.size;
        ((0..sx).contains(&x) && (0..sy).contains(&y) && (0..sz).contains(&z))
            .then(|| (x + sx * (z + sz * y)) as usize)
    }

    /// Puts `block` in the cell `at` (none is air); a cell out of the box is left out.
    pub fn set(&mut self, at: [i32; 3], block: Option<&'static str>) {
        let Some(index) = self.index(at) else {
            return;
        };
        self.cells[index] = match block {
            None => 0,
            Some(name) => match self.palette.iter().position(|&known| known == name) {
                Some(i) => i as u16 + 1,
                None => {
                    self.palette.push(name);
                    self.palette.len() as u16
                }
            },
        };
    }

    /// Puts `block` in every cell from `a` to `b`, both included.
    pub fn fill(&mut self, a: [i32; 3], b: [i32; 3], block: Option<&'static str>) {
        for x in a[0].min(b[0])..=a[0].max(b[0]) {
            for y in a[1].min(b[1])..=a[1].max(b[1]) {
                for z in a[2].min(b[2])..=a[2].max(b[2]) {
                    self.set([x, y, z], block);
                }
            }
        }
    }

    /// The block of the cell `at`; none for air or a cell out of the box.
    pub fn get(&self, at: [i32; 3]) -> Option<&'static str> {
        let cell = self.cells[self.index(at)?];
        (cell > 0).then(|| self.palette[cell as usize - 1])
    }

    fn mark(&mut self, name: &str, at: [i32; 3]) {
        self.marks.insert(name.to_string(), at);
    }

    /// The map as the server reads it (`server/src/world/saved_map.rs`).
    pub fn to_ron(&self) -> String {
        let mut out = String::new();
        out.push_str(
            "// A saved map of The Descent, built by its common crate (`room`, `camp`):\n",
        );
        out.push_str("// UPDATE_MAPS=1 on its tests writes it again.\n(\n    version: 1,\n");
        let [x, y, z] = self.size;
        let _ = writeln!(out, "    size: ({x}, {y}, {z}),");
        out.push_str("    palette: [\n");
        for name in &self.palette {
            let _ = writeln!(out, "        (block: \"{name}\"),");
        }
        out.push_str("    ],\n    marks: {\n");
        for (name, [x, y, z]) in &self.marks {
            let _ = writeln!(out, "        \"{name}\": ({x}, {y}, {z}),");
        }
        out.push_str("    },\n    cells: [\n");
        let mut runs: Vec<(u32, u16)> = Vec::new();
        for &cell in &self.cells {
            match runs.last_mut() {
                Some((count, last)) if *last == cell => *count += 1,
                _ => runs.push((1, cell)),
            }
        }
        for line in runs.chunks(12) {
            let parts: Vec<String> = line.iter().map(|(n, c)| format!("({n}, {c})")).collect();
            let _ = writeln!(out, "        {},", parts.join(", "));
        }
        out.push_str("    ],\n)\n");
        out
    }
}

/// The camp over the Abyss: a ledge of basalt walled low, a grate of glass over the dark at its
/// middle, the rope's post at its north, and lanterns.
pub fn camp() -> Map {
    let mut map = Map::new(CAMP_SIZE);
    let [sx, _, sz] = CAMP_SIZE;
    map.fill([0, 0, 0], [sx - 1, 0, sz - 1], Some("basalt"));
    map.fill([2, 0, 2], [sx - 3, 0, sz - 3], Some("polished_basalt"));
    for x in 0..sx {
        for z in 0..sz {
            if x == 0 || z == 0 || x == sx - 1 || z == sz - 1 {
                map.set([x, 1, z], Some("cobbled_gloomrock_low_wall"));
            }
        }
    }
    // the grate over the Abyss, ringed
    map.fill([4, 0, 4], [10, 0, 10], Some("chiseled_gloomrock"));
    map.fill([5, 0, 5], [9, 0, 9], Some(GLASS_BLOCK));
    // the rope's post, north of the grate
    map.fill([7, 1, 2], [7, 4, 2], Some("fence"));
    map.set([7, 5, 2], Some("hanging_lantern"));
    for [x, z] in [[1, 1], [13, 1], [1, 13], [13, 13]] {
        map.set([x, 1, z], Some("orange_lantern"));
    }
    map.set([4, 1, 12], Some("campfire"));
    map.mark("spawn", [7, 1, 12]);
    map
}

/// The room of `level`.
pub fn room(level: usize) -> Map {
    let def = &LEVEL_DEFS[level];
    let mut map = Map::new(ROOM_SIZE);
    let [sx, sy, sz] = ROOM_SIZE;
    let (top, east, south) = (sy - 1, sx - 1, sz - 1);
    // the shell
    map.fill([0, 0, 0], [east, 0, south], Some(def.floor));
    map.fill([0, top, 0], [east, top, south], Some(def.ceiling));
    map.fill([0, 1, 0], [0, top - 1, south], Some(def.wall));
    map.fill([east, 1, 0], [east, top - 1, south], Some(def.wall));
    map.fill([0, 1, 0], [east, top - 1, 0], Some(def.wall));
    map.fill([0, 1, south], [east, top - 1, south], Some(def.wall));
    // lights in the long walls, and hanging over the hall
    for z in [4, 10, 19, 25, 31] {
        map.set([0, 4, z], Some(def.light));
        map.set([east, 4, z], Some(def.light));
    }
    for [x, z] in [[6, 22], [14, 30], [10, 10]] {
        map.set([x, top - 1, z], Some("hanging_lantern"));
    }
    // the entry, where the cordée comes down
    map.fill([7, 0, 31], [13, 0, 35], Some("polished_basalt"));
    map.set([6, 1, 31], Some("orange_lantern"));
    map.set([14, 1, 31], Some("orange_lantern"));
    // the threshold: a row between two pillars, under a lintel
    map.fill(
        [1, 0, THRESHOLD_Z],
        [east - 1, 0, THRESHOLD_Z],
        Some(def.trim),
    );
    map.fill(
        [1, 1, THRESHOLD_Z - 1],
        [3, top - 1, THRESHOLD_Z + 1],
        Some(def.accent),
    );
    map.fill(
        [east - 3, 1, THRESHOLD_Z - 1],
        [east - 1, top - 1, THRESHOLD_Z + 1],
        Some(def.accent),
    );
    map.fill(
        [4, top - 2, THRESHOLD_Z],
        [east - 4, top - 1, THRESHOLD_Z],
        Some(def.accent),
    );
    // the arena: a ring round the guardian's mark
    for x in 1..east {
        for z in 1..THRESHOLD_Z - 1 {
            let (dx, dz) = (x - BOSS[0], z - BOSS[2]);
            let d2 = dx * dx + dz * dz;
            if (20..=30).contains(&d2) {
                map.set([x, 0, z], Some(def.accent));
            }
        }
    }
    // the rope: its gold pad under a post up to the ceiling
    map.fill(
        [ROPE[0], 0, ROPE[1]],
        [ROPE[2], 0, ROPE[3]],
        Some(ROPE_BLOCK),
    );
    map.fill(
        [ROPE[0] + 1, 1, 1],
        [ROPE[0] + 1, top - 1, 1],
        Some("fence"),
    );
    // the well, ringed with purple lanterns; the last level's is sealed, an altar of the heart
    if has_well(level) {
        map.fill(
            [WELL[0], 0, WELL[1]],
            [WELL[2], 0, WELL[3]],
            Some(WELL_BLOCK),
        );
        for [x, z] in [
            [WELL[0] - 1, WELL[1] - 1],
            [WELL[2] + 1, WELL[1] - 1],
            [WELL[0] - 1, WELL[3] + 1],
            [WELL[2] + 1, WELL[3] + 1],
        ] {
            map.set([x, 1, z], Some("purple_lantern"));
        }
    } else {
        map.fill([WELL[0], 0, WELL[1]], [WELL[2], 0, WELL[3]], Some("magma"));
        map.fill(
            [WELL[0], 1, WELL[1]],
            [WELL[2], 1, WELL[3]],
            Some("obsidian"),
        );
        map.set([WELL[0] + 1, 2, WELL[1] + 1], Some("purple_lantern"));
    }
    // the brazier, and the cairn beside it, closed in glass
    map.fill(
        [BRAZIER[0], 0, BRAZIER[1]],
        [BRAZIER[2], 0, BRAZIER[3]],
        Some(BRAZIER_BLOCK),
    );
    map.set([BRAZIER[0] + 1, 1, BRAZIER[1] + 1], Some(FIRE_BLOCK));
    let (cz0, cz1) = (BRAZIER[1] - 1, BRAZIER[3] + 1);
    map.fill([east - 3, 1, cz0], [east - 3, 3, cz1], Some(GLASS_BLOCK));
    map.fill([east - 2, 1, cz0], [east - 1, 3, cz0], Some(GLASS_BLOCK));
    map.fill([east - 2, 1, cz1], [east - 1, 3, cz1], Some(GLASS_BLOCK));
    map.fill([east - 3, 4, cz0], [east - 1, 4, cz1], Some(GLASS_BLOCK));
    map.fill(
        [east - 2, 0, cz0 + 1],
        [east - 1, 0, cz1 - 1],
        Some("polished_basalt"),
    );
    decorate(level, &mut map);
    // the pickups last, so that nothing covers them
    for &at in &def.relics {
        map.set(at, Some(RELIC_BLOCK));
    }
    for &at in &def.embers {
        map.set(at, Some(EMBER_BLOCK));
    }
    map.mark("enter", ENTRY);
    map.mark("boss", BOSS);
    map
}

/// What sets each level's hall apart.
fn decorate(level: usize, map: &mut Map) {
    let top = ROOM_SIZE[1] - 1;
    match level {
        0 => {
            // moss on the floor, vines from the ceiling, two pillars and a ledge of rubble
            for [x, z] in [
                [4, 22],
                [5, 22],
                [12, 19],
                [13, 19],
                [13, 20],
                [8, 27],
                [9, 27],
            ] {
                map.set([x, 0, z], Some("moss"));
            }
            for [x, z] in [[3, 20], [8, 23], [12, 28], [16, 18], [5, 16]] {
                map.set([x, top - 1, z], Some("cave_vine"));
                map.set([x, top - 2, z], Some("cave_vine"));
            }
            map.fill([5, 1, 20], [6, top - 1, 21], Some("hewn_stone"));
            map.fill([13, 1, 25], [14, top - 1, 26], Some("hewn_stone"));
            map.fill([2, 1, 27], [4, 1, 29], Some("cobblestone"));
        }
        1 => {
            // pillars of glowing crystal, and two ledges of geode
            map.fill([6, 1, 24], [6, top - 1, 24], Some("glowcrystal"));
            map.fill([11, 1, 20], [11, top - 1, 20], Some("glowcrystal"));
            map.fill([10, 1, 29], [10, top - 1, 29], Some("glowcrystal"));
            map.fill([1, 1, 21], [3, 1, 23], Some("geodestone"));
            map.fill([17, 1, 27], [19, 1, 29], Some("geodestone"));
            for [x, z] in [[8, 20], [12, 25], [4, 27]] {
                map.set([x, top - 1, z], Some("glowcrystal"));
            }
        }
        2 => {
            // two pools in rims of slate, where the Drowners wait
            for (a, b) in [([2, 19], [7, 23]), ([9, 26], [13, 29])] {
                map.fill(
                    [a[0] - 1, 1, a[1] - 1],
                    [b[0] + 1, 1, b[1] + 1],
                    Some("slate"),
                );
                map.fill([a[0], 1, a[1]], [b[0], 1, b[1]], Some("water"));
            }
            for [x, z] in [[10, 20], [5, 28], [15, 24]] {
                map.set([x, top - 1, z], Some("cave_vine"));
            }
        }
        3 => {
            // columns of basalt veined with magma, ledges of obsidian
            for [x, z] in [[7, 20], [13, 18], [7, 27], [13, 27]] {
                map.fill([x, 1, z], [x, top - 1, z], Some("basalt"));
                map.set([x, 4, z], Some("magma"));
            }
            map.fill([1, 1, 24], [3, 1, 26], Some("obsidian"));
            map.fill([17, 1, 25], [19, 1, 27], Some("obsidian"));
        }
        _ => {
            // obsidian spires and a ledge, purple lanterns
            for [x, z] in [[8, 20], [12, 20], [8, 26], [12, 26]] {
                map.fill([x, 1, z], [x, 3, z], Some("obsidian"));
            }
            map.fill([4, 1, 26], [6, 1, 28], Some("polished_gloomrock"));
            for [x, z] in [[3, 23], [17, 25], [10, 17]] {
                map.set([x, 1, z], Some("purple_lantern"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};
    use std::path::PathBuf;

    /// The blocks a player walks through.
    fn passable(block: Option<&str>) -> bool {
        matches!(
            block,
            None | Some("crystal_cluster" | "cave_vine" | "water")
        )
    }

    /// The blocks a player cannot stand on: too tall to climb onto, or burning.
    fn unstandable(block: Option<&str>) -> bool {
        passable(block)
            || matches!(block, Some("campfire" | "magma" | "fence"))
            || block.is_some_and(|name| name.ends_with("_low_wall"))
    }

    /// The cells whose feet a player stands in, from `start`, walking and jumping a block up.
    fn walkable(map: &Map, start: [i32; 3]) -> HashSet<[i32; 3]> {
        let stands = |[x, y, z]: [i32; 3]| {
            passable(map.get([x, y, z]))
                && passable(map.get([x, y + 1, z]))
                && !unstandable(map.get([x, y - 1, z]))
                && y >= 1
        };
        let mut seen = HashSet::from([start]);
        let mut todo = VecDeque::from([start]);
        while let Some([x, y, z]) = todo.pop_front() {
            for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                for dy in -2..=1 {
                    let next = [x + dx, y + dy, z + dz];
                    // up a block needs the room over the head
                    if dy == 1 && !passable(map.get([x, y + 2, z])) {
                        continue;
                    }
                    if stands(next) && seen.insert(next) {
                        todo.push_back(next);
                        break;
                    }
                }
            }
        }
        seen
    }

    fn maps_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../maps")
    }

    #[test]
    fn the_saved_maps_are_those_the_crate_builds() {
        let mut maps = vec![("camp".to_string(), camp())];
        for level in 0..LEVELS {
            maps.push((format!("level{}", level + 1), room(level)));
        }
        let update = std::env::var_os("UPDATE_MAPS").is_some();
        for (name, map) in maps {
            let path = maps_dir().join(format!("{name}.ron"));
            let text = map.to_ron();
            if update {
                std::fs::write(&path, &text).unwrap();
            }
            let saved = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(
                saved == text,
                "{name}.ron is not the one built: UPDATE_MAPS=1 writes it"
            );
        }
    }

    #[test]
    fn the_rooms_stand_under_each_other_and_under_the_camp() {
        for level in 0..LEVELS {
            let at = room_at(level);
            let top = at[1] + ROOM_SIZE[1] - 1;
            let above = if level == 0 {
                CAMP_AT[1]
            } else {
                room_at(level - 1)[1]
            };
            assert!(top < above, "level {level} under the one above");
            assert!(at[1] >= 0, "level {level} above y 0");
            // its middle under the origin, so that its chunks are near those of the camp
            assert!(at[0] < 0 && at[0] + ROOM_SIZE[0] > 0 && at[2] < 0 && at[2] + ROOM_SIZE[2] > 0);
        }
        let camp = camp();
        let spawn = camp.marks["spawn"];
        let feet = [
            CAMP_AT[0] + spawn[0],
            CAMP_AT[1] + spawn[1],
            CAMP_AT[2] + spawn[2],
        ];
        assert_eq!(
            [feet[0] as f32 + 0.5, feet[1] as f32, feet[2] as f32 + 0.5],
            WAITING_SPAWN
        );
        assert_eq!(camp.get(spawn), None);
        assert!(
            camp.get([spawn[0], 0, spawn[2]]).is_some(),
            "a floor under the spawn"
        );
        // the camp is walled: from its spawn nothing leads off it
        let walk = walkable(&camp, spawn);
        assert!(walk
            .iter()
            .all(|&[x, _, z]| x > 0 && z > 0 && x < CAMP_SIZE[0] - 1 && z < CAMP_SIZE[2] - 1));
    }

    #[test]
    fn every_pickup_pad_and_the_threshold_are_reached_from_the_entry() {
        for (level, def) in LEVEL_DEFS.iter().enumerate() {
            let map = room(level);
            assert_eq!(map.marks["enter"], ENTRY);
            assert_eq!(map.marks["boss"], BOSS);
            let walk = walkable(&map, ENTRY);
            let reached = |cell: [i32; 3]| {
                walk.iter()
                    .any(|&[x, y, z]| reaches([x as f32 + 0.5, y as f32, z as f32 + 0.5], cell))
            };
            let mut cells = HashSet::new();
            for &cell in def.relics.iter().chain(&def.embers) {
                assert!(cells.insert(cell), "level {level}: {cell:?} twice");
                assert!(reached(cell), "level {level}: the pickup {cell:?}");
                assert!(
                    cell[2] > THRESHOLD_Z + 1 && cell[2] < ENTRY[2],
                    "in the hall"
                );
                assert!(
                    !unstandable(map.get([cell[0], cell[1] - 1, cell[2]])),
                    "on something"
                );
            }
            for &[x, _, z] in &def.relics {
                assert!(!on_pad([x as f32 + 0.5, 1.0, z as f32 + 0.5], BRAZIER));
            }
            for &mob in &def.mobs {
                assert!(
                    walk.contains(&mob),
                    "level {level}: the mob at {mob:?} stands"
                );
                assert!(mob[2] > THRESHOLD_Z + 1, "in the hall");
            }
            for &spot in ESCORT.iter().chain([&BOSS]) {
                assert!(walk.contains(&spot), "level {level}: {spot:?} in the arena");
                assert!(spot[2] < THRESHOLD_Z);
            }
            let on = |pad: [i32; 4]| {
                walk.iter()
                    .any(|&[x, y, z]| on_pad([x as f32 + 0.5, y as f32, z as f32 + 0.5], pad))
            };
            assert!(
                on(ROPE) && on(BRAZIER),
                "level {level}: the rope and the brazier"
            );
            assert_eq!(on(WELL), has_well(level), "level {level}: the well");
            assert!(
                walk.iter().any(|&[_, _, z]| z < THRESHOLD_Z),
                "past the threshold"
            );
        }
    }

    #[test]
    fn the_cairn_is_closed_and_beside_the_brazier() {
        for level in 0..LEVELS {
            let map = room(level);
            let cairn = [CAIRN[0] as i32, CAIRN[1] as i32, CAIRN[2] as i32];
            let inside = walkable(&map, cairn);
            assert!(
                !inside.contains(&ENTRY),
                "level {level}: nothing walks into the cairn"
            );
            assert!(inside.len() <= 6, "a niche");
            let hall = walkable(&map, ENTRY);
            assert!(!hall.contains(&cairn));
            // the fallen see the brazier through the glass, a few blocks away
            let brazier = [BRAZIER[0] as f32 + 1.5, BRAZIER[1] as f32 + 1.5];
            let d = ((CAIRN[0] - brazier[0]).powi(2) + (CAIRN[2] - brazier[1]).powi(2)).sqrt();
            assert!(d < 5.0, "{d}");
            let up = local(level, revived_feet(level));
            let cell = [up[0] as i32, up[1] as i32, up[2] as i32];
            assert!(
                hall.contains(&cell),
                "level {level}: a revived player stands in the hall"
            );
        }
    }

    #[test]
    fn the_threshold_splits_the_hall_from_the_arena() {
        let map = room(0);
        let entry = local(0, world_feet(0, ENTRY));
        assert!(!past_threshold(entry));
        assert!(past_threshold([10.5, 1.0, THRESHOLD_Z as f32 - 0.2]));
        // the guardian's mark and the pads are past it
        for pad in [ROPE, WELL] {
            assert!(pad[3] < THRESHOLD_Z);
        }
        assert!(BOSS[2] < THRESHOLD_Z);
        // the way through it is between the pillars
        for x in 4..=16 {
            assert_eq!(map.get([x, 1, THRESHOLD_Z]), None, "{x}");
        }
        assert!(map.get([2, 1, THRESHOLD_Z]).is_some());
    }

    #[test]
    fn the_pads_hold_feet_on_them_only() {
        assert!(on_pad([3.5, 1.0, 3.5], ROPE));
        assert!(on_pad([2.0, 1.0, 2.0], ROPE));
        assert!(!on_pad([5.0, 1.0, 3.5], ROPE));
        assert!(!on_pad([3.5, 2.0, 3.5], ROPE), "over it");
        assert!(on_pad([17.5, 1.0, 3.0], WELL));
        assert!(reaches([3.5, 1.0, 28.5], [3, 1, 28]));
        assert!(reaches([4.6, 1.0, 28.5], [3, 1, 28]));
        assert!(!reaches([5.5, 1.0, 28.5], [3, 1, 28]));
        assert!(reaches([3.5, 1.0, 28.5], [3, 2, 28]), "on a ledge");
        assert!(!reaches([3.5, 4.0, 28.5], [3, 1, 28]), "from far over it");
    }

    #[test]
    fn the_ember_the_loot_and_the_revives() {
        assert_eq!(rekindle(0, EMBER_PICKUP_SECS), 400);
        assert_eq!(rekindle(290 * 20, 30), EMBER_MAX_SECS * TICKS_PER_SECOND);
        assert_eq!(revive_cost(0), 0);
        assert_eq!(revive_cost(9), 5);
        assert_eq!(revive_cost(10), 5);
        // deeper pays more, and a whole run a few dozen shards
        for pair in LEVEL_DEFS.windows(2) {
            assert!(pair[1].relic >= pair[0].relic && pair[1].hoard > pair[0].hoard);
        }
        let whole: u32 = LEVEL_DEFS.iter().map(|l| l.relic * 4 + l.hoard).sum();
        assert_eq!(whole, 56);
        assert!(has_well(3) && !has_well(4));
    }

    #[test]
    fn the_danger_grows_with_the_cordee() {
        assert_eq!(hall_mobs(1), 2);
        assert_eq!(hall_mobs(2), 3);
        assert_eq!(hall_mobs(4), 4);
        assert_eq!(escort(0, 1), 0);
        assert_eq!(escort(0, 2), 1);
        assert_eq!(escort(4, 1), 2);
        assert_eq!(escort(4, 4), 4);
        for (level, def) in LEVEL_DEFS.iter().enumerate() {
            assert!(escort(level, 4) <= ESCORT.len() && hall_mobs(4) <= def.mobs.len());
        }
    }

    #[test]
    fn the_side_panel_tells_the_level_the_ember_the_loot_and_the_fallen() {
        let rows = [
            Row {
                name: "Ann".into(),
                fallen: false,
            },
            Row {
                name: "Bob".into(),
                fallen: true,
            },
        ];
        let lines = sidebar(2, 125 * 20, 9, &rows, Some(1));
        assert_eq!(lines[0], lang("descent.sidebar.level", &["3", "5", "48"]));
        assert_eq!(lines[1], lang("descent.sidebar.ember", &["{ember}2:05{/}"]));
        assert_eq!(lines[2], lang("descent.sidebar.loot", &["9"]));
        assert_eq!(lines[3], lang("descent.sidebar.revive", &["5"]));
        assert_eq!(
            lines[5],
            lang("descent.sidebar.row", &["", "Ann", "descent.sidebar.up"])
        );
        assert_eq!(
            lines[6],
            lang(
                "descent.sidebar.row",
                &["> ", "Bob", "descent.sidebar.fallen"]
            )
        );
        let alone = sidebar(0, 20 * 20, 0, &rows[..1], Some(0));
        assert_eq!(alone[1], lang("descent.sidebar.ember", &["{red}0:20{/}"]));
        assert_eq!(
            alone[3..],
            [
                String::new(),
                lang("descent.sidebar.row", &["> ", "Ann", "descent.sidebar.up"])
            ],
            "no revive alone"
        );
    }
}
