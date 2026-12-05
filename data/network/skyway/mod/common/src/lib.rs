//! The course of The Skyway and its rules of play, shared by its worldgen and its gameplay: a race
//! from a gold start to a gold finish through three light blue checkpoints, as in The Maze, each
//! of its four sections asking for a move of the mobility overhaul (`docs/design/skyway.md`):
//!
//! 1. **La Piste** (lime): the body. Bars to slide under, a gap a slide's long jump clears, a
//!    wall of two to mantle.
//! 2. **La Cheminée** (yellow): a chimney climbed by wall kicks, then an ice wall for the ice axes
//!    with one ledge to rest on.
//! 3. **Les Îles crochets** (orange): islets, an iron anchor lit by a lantern to swing from with
//!    the chain grapple, a bounce mushroom, and a zipline down to the checkpoint.
//! 4. **Le Grand Vol** (red): a spire to launch from, a brazier's thermal, and the gold finish.
//!
//! Each section is a **module**, a saved map of the pack (`maps/<section>-<variant>.ron`) that
//! [`module`] builds and its tests write (`UPDATE_MAPS=1`). A module holds what lies between two
//! checkpoints and the checkpoint at its end, and names two cells: `start`, the cell just past
//! the checkpoint before it, at the height of its feet, and `checkpoint`, the feet over the centre
//! of its own. [`Course::new`] lays the chosen variant of each section one after the other from
//! the start, each `start` against the checkpoint before. Lot 1 has one variant a section; lot 2
//! adds three handmade ones, assembled by the month's seed ([`Course::layout`]).
//!
//! The runner's kit grows at each checkpoint ([`kit`]): nothing at the start, two ice axes at the
//! first, the chain grapple at the second, the Ember Wings at the third, kept to the finish.
//!
//! A plain library with no import of the game, tested natively.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rustcraft_minigame_kit::race::Track;
pub use rustcraft_minigame_kit::race::{Medals, CHECKPOINTS, FINISH, SECTIONS};

/// The height of the glass floor of the box the players wait in: the block a new player of a
/// void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box at the spawn of the
/// void world, where a client gets its chunks first (as The Maze).
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where those who came late, and those out at a gate, watch from: the box too.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;

/// The start: a square of gold east of the box, its centre block and its half side.
pub const START: [i32; 3] = [10, 64, 0];
const START_HALF: i32 = 2;
/// The half side of the checkpoints between the start and the finish, and of the finish.
const CHECKPOINT_HALF: i32 = 1;
const FINISH_HALF: i32 = 2;

/// The longest a round lasts, in seconds: then the players still on the course are ranked by
/// how far they went. Provisional, until the reference runs of lot 3.
pub const TIME_LIMIT_SECS: u64 = 8 * 60;
/// The medals' times, in milliseconds: ember, gold, silver, bronze. Provisional: lot 3 derives
/// them from the reference runs of the modules.
pub const PROVISIONAL_MEDALS: Medals = Medals([75_000, 100_000, 140_000, 200_000]);
/// How far under the lowest block of its section a player's feet go before it is taken back to
/// its last checkpoint.
pub const FALL_MARGIN: i32 = 4;

/// The height of a player's body, and its width: the server's `PLAYER_HEIGHT` and
/// `PLAYER_WIDTH`.
pub const PLAYER_HEIGHT: f32 = 1.8;
const PLAYER_WIDTH: f32 = 0.8;

/// The blocks of the course, as the content names them.
pub const GOLD: &str = "gold_block";
pub const CHECKPOINT: &str = "light_blue_wool";
pub const GLASS: &str = "glass";
/// The colours of the sections, easy to hard: lime, yellow, orange, red.
pub const COLOURS: [&str; SECTIONS] = ["lime_wool", "yellow_wool", "orange_wool", "red_wool"];

/// The sections, by the name of their modules' maps.
pub const SECTION_NAMES: [&str; SECTIONS] = ["piste", "cheminee", "iles", "vol"];
/// The variants of each section's module: lot 1 has one a section.
pub const VARIANTS: [usize; SECTIONS] = [1, 1, 1, 1];

/// The key of the title of the section after the checkpoint `index` (`skyway.section.<name>`,
/// "Section 2 · La Cheminée").
pub fn section_key(index: usize) -> String {
    format!("skyway.section.{}", SECTION_NAMES[index.min(SECTIONS - 1)])
}

/// What a runner is given on its way, one piece at a checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gear {
    /// Two ice axes, one in the main hand and one in the off hand.
    IceAxes,
    /// The chain grapple.
    Grapple,
    /// The Ember Wings, worn as the chestplate.
    Wings,
}

/// The slot of the hotbar of the ice axe of the main hand, and of the grapple.
pub const AXE_SLOT: u8 = 0;
pub const GRAPPLE_SLOT: u8 = 1;

impl Gear {
    pub const ALL: [Gear; 3] = [Gear::IceAxes, Gear::Grapple, Gear::Wings];

    /// The item, as the content names it.
    pub fn item(self) -> &'static str {
        match self {
            Gear::IceAxes => "ice_axe",
            Gear::Grapple => "chain_grapple",
            Gear::Wings => "elytra",
        }
    }

    /// The checkpoint where it is given.
    pub fn checkpoint(self) -> usize {
        match self {
            Gear::IceAxes => 1,
            Gear::Grapple => 2,
            Gear::Wings => 3,
        }
    }

    /// The key of the line under the section's title, when it is given.
    pub fn key(self) -> &'static str {
        match self {
            Gear::IceAxes => "skyway.gear.ice_axes",
            Gear::Grapple => "skyway.gear.grapple",
            Gear::Wings => "skyway.gear.wings",
        }
    }
}

/// The kit of a runner whose last checkpoint is `checkpoint`: what it was given there and before.
pub fn kit(checkpoint: usize) -> Vec<Gear> {
    Gear::ALL
        .into_iter()
        .filter(|gear| gear.checkpoint() <= checkpoint)
        .collect()
}

/// The piece given at `checkpoint`, if any.
pub fn given_at(checkpoint: usize) -> Option<Gear> {
    Gear::ALL
        .into_iter()
        .find(|gear| gear.checkpoint() == checkpoint)
}

/// The hotbar slot a runner holds from `checkpoint`: the grapple through the islets, else the
/// ice axe (the chimney's wall, the spire).
pub fn held_slot(checkpoint: usize) -> u8 {
    if checkpoint == Gear::Grapple.checkpoint() {
        GRAPPLE_SLOT
    } else {
        AXE_SLOT
    }
}

/// A saved map as it is built: its size, its palette (the blocks' names, 1 the first), each cell
/// by `x`, then `z`, then `y`, and its marks.
#[derive(Clone, Debug, PartialEq)]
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
    pub fn fill(&mut self, a: [i32; 3], b: [i32; 3], block: &'static str) {
        for x in a[0].min(b[0])..=a[0].max(b[0]) {
            for y in a[1].min(b[1])..=a[1].max(b[1]) {
                for z in a[2].min(b[2])..=a[2].max(b[2]) {
                    self.set([x, y, z], Some(block));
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

    /// The mark `name`. Panics without it: every module has its marks, as its tests check.
    pub fn at(&self, name: &str) -> [i32; 3] {
        self.marks[name]
    }

    /// The map as the server reads it (`server/src/world/saved_map.rs`).
    pub fn to_ron(&self) -> String {
        let mut out = String::new();
        out.push_str("// A module of The Skyway, built by its common crate (`module`):\n");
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

/// The name of the saved map of the module `variant` of the section `section`.
pub fn module_name(section: usize, variant: usize) -> String {
    format!("{}-{variant}", SECTION_NAMES[section])
}

/// The module `variant` of the section `section`, as its saved map. Lot 1 has the variant 0 of
/// each section.
pub fn module(section: usize, variant: usize) -> Map {
    assert!(
        variant < VARIANTS[section],
        "no variant {variant} of {section}"
    );
    match section {
        0 => piste(),
        1 => cheminee(),
        2 => iles(),
        _ => vol(),
    }
}

/// The width of the modules across the course (z), and the row of their centre.
const WIDTH: i32 = 9;
const MID: i32 = WIDTH / 2;

/// La Piste: a lime runway from the start, under two bars (a slide's height), over a gap of four
/// (a slide's long jump), then up a wall of two (a mantle) to the first checkpoint.
fn piste() -> Map {
    let lime = COLOURS[0];
    let mut map = Map::new([37, 5, WIDTH]);
    map.mark("start", [0, 1, MID]);
    map.fill([0, 0, MID - 1], [14, 0, MID + 1], lime);
    // two bars across the runway, two blocks over it, in frames
    for x in [5, 9] {
        map.fill([x, 3, MID - 1], [x, 3, MID + 1], "lime_concrete");
        for z in [MID - 2, MID + 2] {
            map.fill([x, 1, z], [x, 3, z], "lime_concrete");
        }
    }
    map.mark("bar", [5, 3, MID]);
    // the gap: four columns, past a sprint's jump and within a slide's long one
    map.mark("slide_gap", [15, 1, MID]);
    map.fill([19, 0, MID - 1], [25, 0, MID + 1], lime);
    // the wall: two blocks over the runway, its top the floor on to the checkpoint
    map.fill([26, 0, MID - 1], [33, 2, MID + 1], lime);
    map.mark("wall", [26, 1, MID]);
    map.fill([34, 2, MID - 1], [36, 2, MID + 1], CHECKPOINT);
    map.mark("checkpoint", [35, 3, MID]);
    map
}

/// The height of a ledge of the chimney over the one before, and their number; the chimney's
/// walls, two blocks apart, take two kicks between two ledges.
pub const CHIMNEY_STEP: i32 = 4;
const CHIMNEY_LEDGES: i32 = 3;
/// The height of each of the two faces of the ice wall, a ledge between: more than the ice axes'
/// stamina whole (20 blocks), less on each face.
pub const ICE_FACE: i32 = 12;

/// La Cheminée: a yellow floor to a chimney two blocks wide, climbed by wall kicks from ledge to
/// ledge, one a side in turn; out of its top, a landing at the foot of an ice wall of two faces
/// with a yellow ledge between to rest on, and the second checkpoint on top.
fn cheminee() -> Map {
    let yellow = COLOURS[1];
    let top = CHIMNEY_STEP * CHIMNEY_LEDGES;
    let ledge = top + ICE_FACE;
    let summit = ledge + ICE_FACE;
    let mut map = Map::new([17, summit + 2, WIDTH]);
    map.mark("start", [0, 1, MID]);
    map.fill([0, 0, MID - 1], [8, 0, MID + 1], yellow);
    // the chimney: walls west (open at the bottom, its door) and east, two apart, and its sides
    map.fill([5, 0, MID - 2], [8, 0, MID + 2], yellow);
    map.fill([5, 3, MID - 2], [5, top, MID + 2], "basalt");
    map.fill([8, 1, MID - 2], [8, top, MID + 2], "basalt");
    for z in [MID - 2, MID + 2] {
        map.fill([5, 1, z], [8, top, z], "basalt");
    }
    map.mark("chimney", [6, 1, MID]);
    // a ledge every step, one a side in turn, the last level with the top of the east wall
    for step in 1..=CHIMNEY_LEDGES {
        let x = if step % 2 == 1 { 7 } else { 6 };
        map.fill(
            [x, step * CHIMNEY_STEP, MID - 1],
            [x, step * CHIMNEY_STEP, MID + 1],
            yellow,
        );
    }
    // the landing out of the chimney, at the foot of the ice
    map.fill([8, top, MID - 2], [12, top, MID + 2], yellow);
    // the ice wall: a lower face, the ledge on top of it, and an upper face set back a block
    map.fill([13, top + 1, MID - 2], [13, ledge - 1, MID + 2], "ice");
    map.fill([13, ledge, MID - 2], [13, ledge, MID + 2], yellow);
    map.fill([14, top + 1, MID - 2], [15, summit - 1, MID + 2], "ice");
    map.mark("ice", [12, top + 1, MID]);
    map.mark("ledge", [13, ledge + 1, MID]);
    map.fill([14, summit, MID - 1], [16, summit, MID + 1], CHECKPOINT);
    map.mark("checkpoint", [15, summit + 1, MID]);
    map
}

/// The height of the islets over the bottom of their module.
const ISLETS_Y: i32 = 10;

/// Les Îles crochets: orange islets over the void, the first a jump away; over the gap to the
/// second, too wide to jump, an iron anchor hangs under a small islet, lit by a lantern, to swing
/// from with the grapple; past the second, a bounce mushroom down below throws the runner up to a
/// high third islet, whose zipline post strings a cable down to a post by the third checkpoint.
fn iles() -> Map {
    let orange = COLOURS[2];
    let y = ISLETS_Y;
    let high = y + 8;
    let mut map = Map::new([71, high + 3, WIDTH]);
    map.mark("start", [0, y + 1, MID]);
    // the first islet, three columns away
    map.fill([3, y, MID - 2], [7, y, MID + 2], orange);
    // the anchor over the gap: an iron block under a small islet, a lantern under it
    map.fill([11, high, MID - 1], [15, high, MID + 1], orange);
    map.set([13, high - 1, MID], Some("iron_block"));
    map.set([13, high - 2, MID], Some("lantern"));
    map.mark("anchor", [13, high - 1, MID]);
    // the second islet, ten columns on
    map.fill([18, y, MID - 2], [22, y, MID + 2], orange);
    // the bounce mushroom, eight blocks down, on its stem
    map.fill([25, 2, MID - 1], [27, 2, MID + 1], "bounce_mushroom_cap");
    map.fill([26, 0, MID], [26, 1, MID], "bounce_mushroom_stem");
    map.mark("bounce", [26, 2, MID]);
    // the high islet, and its post
    map.fill([29, high, MID - 2], [34, high, MID + 2], orange);
    map.set([34, high + 1, MID], Some("zipline_post"));
    map.mark("zip_top", [34, high + 1, MID]);
    // the landing by the checkpoint, its post up a pillar so that a rider hangs clear of it
    map.fill([62, y, MID - 2], [66, y, MID + 2], orange);
    map.fill([66, y + 1, MID], [66, y + 2, MID], orange);
    map.set([66, y + 3, MID], Some("zipline_post"));
    map.mark("zip_bottom", [66, y + 3, MID]);
    map.fill([68, y, MID - 1], [70, y, MID + 1], CHECKPOINT);
    map.mark("checkpoint", [69, y + 1, MID]);
    map
}

/// The height of the spire of Le Grand Vol over its foot.
pub const SPIRE: i32 = 15;

/// Le Grand Vol: a red spire to climb with the ice axes and jump off, wings open; far out, a
/// brazier of campfires on a pillar, whose thermal gives the flaps back; and the gold finish,
/// lower down at the end.
fn vol() -> Map {
    let red = COLOURS[3];
    let mut map = Map::new([47, SPIRE + 2, WIDTH]);
    map.mark("start", [0, 1, MID]);
    map.fill([0, 0, MID - 1], [2, 0, MID + 1], red);
    map.fill([3, 0, MID - 1], [5, SPIRE, MID + 1], red);
    map.mark("spire", [4, SPIRE + 1, MID]);
    map.fill([24, 0, MID - 1], [26, 2, MID + 1], red);
    map.fill([24, 3, MID - 1], [26, 3, MID + 1], "campfire");
    map.mark("brazier", [25, 3, MID]);
    map.fill([42, 6, MID - 2], [46, 6, MID + 2], GOLD);
    map.mark("checkpoint", [44, 7, MID]);
    map
}

/// A platform a runner stands on to reach a checkpoint: a square of blocks one thick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pad {
    /// Its centre block.
    pub centre: [i32; 3],
    /// Half its side: it spans `centre ± half` on x and z.
    pub half: i32,
}

impl Pad {
    /// The feet of a player standing at its centre.
    pub fn top(&self) -> [f32; 3] {
        let [x, y, z] = self.centre;
        [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5]
    }

    /// Whether the feet `at` stand on it or just over it: in its columns (or the body over
    /// their edge), up to three blocks over it.
    pub fn zone_holds(&self, at: [f32; 3]) -> bool {
        let reach = self.half as f32 + 0.5 + PLAYER_WIDTH / 2.0 - 0.1;
        let [cx, top, cz] = self.top();
        (at[0] - cx).abs() <= reach
            && (at[2] - cz).abs() <= reach
            && at[1] >= top - 0.25
            && at[1] <= top + 3.0
    }

    /// Whether the column `(x, z)` is on it.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        (x - self.centre[0]).abs() <= self.half && (z - self.centre[2]).abs() <= self.half
    }
}

/// A module laid in the world: its map's name, its lowest corner and its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub name: String,
    pub corner: [i32; 3],
    pub size: [i32; 3],
    /// Its marks, in the world.
    pub marks: BTreeMap<String, [i32; 3]>,
}

impl Placed {
    /// The mark `name` in the world.
    pub fn at(&self, name: &str) -> Option<[i32; 3]> {
        self.marks.get(name).copied()
    }

    /// Whether the cell `at` is in its box.
    pub fn contains(&self, at: [i32; 3]) -> bool {
        (0..3).all(|axis| {
            (self.corner[axis]..self.corner[axis] + self.size[axis]).contains(&at[axis])
        })
    }
}

/// The course of a month: the start, then the module of each section, laid one after the other.
#[derive(Clone, Debug)]
pub struct Course {
    /// The variant of each section's module.
    pub variants: [usize; SECTIONS],
    /// The modules, the first section's first.
    pub modules: Vec<Placed>,
    /// The start, the three checkpoints and the finish.
    pub pads: [Pad; CHECKPOINTS],
    pub medals: Medals,
}

impl Default for Course {
    fn default() -> Self {
        Self::new([0; SECTIONS])
    }
}

impl Course {
    /// Lays the module `variants[k]` of each section `k`: each `start` against the east edge of
    /// the checkpoint before, at the height of its feet, on its centre row.
    pub fn new(variants: [usize; SECTIONS]) -> Self {
        let start = Pad {
            centre: START,
            half: START_HALF,
        };
        let mut pads = [start; CHECKPOINTS];
        let mut modules = Vec::with_capacity(SECTIONS);
        for (section, &variant) in variants.iter().enumerate() {
            let map = module(section, variant);
            let before = pads[section];
            let [sx, sy, sz] = map.at("start");
            let corner = [
                before.centre[0] + before.half + 1 - sx,
                before.centre[1] + 1 - sy,
                before.centre[2] - sz,
            ];
            let world = |[x, y, z]: [i32; 3]| [corner[0] + x, corner[1] + y, corner[2] + z];
            let [x, y, z] = world(map.at("checkpoint"));
            pads[section + 1] = Pad {
                centre: [x, y - 1, z],
                half: if section + 1 == FINISH {
                    FINISH_HALF
                } else {
                    CHECKPOINT_HALF
                },
            };
            modules.push(Placed {
                name: module_name(section, variant),
                corner,
                size: map.size,
                marks: map
                    .marks
                    .iter()
                    .map(|(name, &at)| (name.clone(), world(at)))
                    .collect(),
            });
        }
        Self {
            variants,
            modules,
            pads,
            medals: PROVISIONAL_MEDALS,
        }
    }

    /// The index of this assembly among all of them, which names its records and ghosts on the
    /// hub (`skyway-00`, ...): the variants as the digits of a number, the first section's
    /// lowest.
    pub fn layout(&self) -> usize {
        let mut index = 0;
        for section in (0..SECTIONS).rev() {
            index = index * VARIANTS[section] + self.variants[section];
        }
        index
    }

    /// The checkpoint `index` (0 the start, [`FINISH`] the finish).
    pub fn checkpoint(&self, index: usize) -> Pad {
        self.pads[index.min(FINISH)]
    }

    /// The posts of the zipline to string, top first, in the world: those of the module that has
    /// them.
    pub fn zipline(&self) -> Option<([i32; 3], [i32; 3])> {
        self.modules
            .iter()
            .find_map(|module| Some((module.at("zip_top")?, module.at("zip_bottom")?)))
    }

    /// The height under which the feet of a player whose last checkpoint is `index` fell: some
    /// blocks under the bottom of its section's module and of its checkpoint.
    pub fn fall_y(&self, index: usize) -> f32 {
        let module = &self.modules[index.min(SECTIONS - 1)];
        let lowest = module.corner[1].min(self.checkpoint(index).centre[1]);
        (lowest - FALL_MARGIN) as f32
    }

    /// The box of the start, the gold square east of the waiting box: a region of the worldgen.
    pub fn start_region(&self) -> ([i32; 3], [i32; 3]) {
        let [x, y, z] = START;
        (
            [x - START_HALF, y, z - START_HALF],
            [x + START_HALF, y, z + START_HALF],
        )
    }
}

impl Track for Course {
    fn ghost_course(&self) -> String {
        format!("skyway-{:02}", self.layout())
    }

    fn checkpoint_at(&self, at: [f32; 3]) -> Option<usize> {
        (0..CHECKPOINTS).find(|&index| self.checkpoint(index).zone_holds(at))
    }

    fn fallen(&self, at: [f32; 3], checkpoint: usize) -> bool {
        at[1] < self.fall_y(checkpoint)
    }

    fn respawn(&self, checkpoint: usize) -> [f32; 3] {
        self.checkpoint(checkpoint).top()
    }

    /// Spread on the start, each in the middle of a block, in rows across the way.
    fn start_positions(&self, count: usize) -> Vec<[f32; 3]> {
        let side = (2 * START_HALF + 1) as usize;
        let [x0, y, z0] = START;
        (0..count)
            .map(|i| {
                let row = (i / side % side) as i32;
                let column = (i % side) as i32;
                [
                    (x0 - START_HALF + row) as f32 + 0.5,
                    (y + 1) as f32,
                    (z0 - START_HALF + column) as f32 + 0.5,
                ]
            })
            .collect()
    }

    fn medals(&self) -> Medals {
        self.medals
    }
}

/// What the worldgen lays at `(x, y, z)`: the glass box at the spawn and the gold start. The
/// modules are saved maps the gameplay places.
pub fn cell(x: i32, y: i32, z: i32) -> Option<&'static str> {
    let inside = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
    let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
    if inside && (y == BOX_Y || (wall && y > BOX_Y && y <= BOX_Y + BOX_WALL)) {
        return Some(GLASS);
    }
    let start = Pad {
        centre: START,
        half: START_HALF,
    };
    (y == START[1] && start.holds(x, z)).then_some(GOLD)
}

/// The highest block the worldgen lays in the column `(x, z)`, if any.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (BOX_Y..=BOX_Y + BOX_WALL)
        .rev()
        .find(|&y| cell(x, y, z).is_some())
}

/// The physics of a jump (`shared::players::constants`): the gravity, the velocity a jump starts
/// with, the sprint, and a slide's start and long jump, in blocks and seconds.
const GRAVITY: f32 = 30.0;
const JUMP_VELOCITY: f32 = 8.66;
const SPRINT: f32 = 5.0 * 1.3;
const SLIDE_START_BOOST: f32 = 1.05;
const LONG_JUMP_BOOST: f32 = 0.1;
/// The part of a jump's reach a course asks at most, as The Maze: room for a jump not made at
/// the very edge.
const JUMP_SLACK: f32 = 0.8;

/// How far a jump at `speed` goes along the ground before its feet come back to where they left.
fn reach(speed: f32) -> f32 {
    2.0 * JUMP_VELOCITY / GRAVITY * speed
}

/// The widest gap of empty columns, on the level, a jump at `speed` clears with The Maze's slack:
/// the body may hang over both edges by almost half its width.
fn clears(speed: f32) -> i32 {
    ((reach(speed) * JUMP_SLACK + PLAYER_WIDTH - 0.2).floor()) as i32
}

/// The widest gap a sprinting jump clears, and the widest a slide's long jump clears.
pub fn sprint_gap() -> i32 {
    clears(SPRINT)
}

pub fn long_jump_gap() -> i32 {
    clears(SPRINT * SLIDE_START_BOOST * (1.0 + LONG_JUMP_BOOST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn maps_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../maps")
    }

    /// Every module: its section, its name and its map.
    fn all_modules() -> Vec<(usize, String, Map)> {
        (0..SECTIONS)
            .flat_map(|section| {
                (0..VARIANTS[section]).map(move |variant| {
                    let name = module_name(section, variant);
                    (section, name, module(section, variant))
                })
            })
            .collect()
    }

    #[test]
    fn the_saved_maps_are_those_the_crate_builds() {
        let update = std::env::var_os("UPDATE_MAPS").is_some();
        for (_, name, map) in all_modules() {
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
    fn each_module_starts_open_and_ends_on_its_checkpoint() {
        for (section, name, map) in all_modules() {
            let [sx, sy, sz] = map.at("start");
            assert_eq!(sx, 0, "{name}: the start on the west face");
            assert_eq!(sz, MID, "{name}: on the centre row");
            // room for a body where it comes in
            assert_eq!(map.get([sx, sy, sz]), None, "{name}");
            assert_eq!(map.get([sx, sy + 1, sz]), None, "{name}");
            let [x, y, z] = map.at("checkpoint");
            let (pad, half) = if section + 1 == FINISH {
                (GOLD, FINISH_HALF)
            } else {
                (CHECKPOINT, CHECKPOINT_HALF)
            };
            for dx in -half..=half {
                for dz in -half..=half {
                    assert_eq!(map.get([x + dx, y - 1, z + dz]), Some(pad), "{name}");
                    assert_eq!(map.get([x + dx, y, z + dz]), None, "{name}: room over it");
                }
            }
            // the east face of the box is the checkpoint's edge: the next module starts past it
            assert_eq!(x + half, map.size[0] - 1, "{name}");
            for (mark, at) in &map.marks {
                assert!(map.index(*at).is_some(), "{name}: {mark} in its box");
            }
            // its own colour, and no checkpoint block but its own
            assert!(map.palette.contains(&COLOURS[section]), "{name}");
            let checkpoints = map
                .cells
                .iter()
                .filter(|&&cell| cell > 0 && map.palette[cell as usize - 1] == CHECKPOINT)
                .count();
            let expected = if section + 1 == FINISH { 0 } else { 9 };
            assert_eq!(checkpoints, expected, "{name}");
        }
    }

    #[test]
    fn la_piste_asks_for_a_slide_a_long_jump_and_a_mantle() {
        let map = module(0, 0);
        let lime = COLOURS[0];
        // the bars leave two blocks under them: a slide passes, its eyes low (the body of a slide
        // is a standing one's: a walker passes too)
        let [x, y, z] = map.at("bar");
        assert_eq!(map.get([x, y, z]), Some("lime_concrete"));
        assert_eq!(map.get([x, 0, z]), Some(lime));
        assert_eq!((map.get([x, 1, z]), map.get([x, 2, z])), (None, None));
        // the gap: wider than a sprint's jump clears, within a slide's long jump
        let [gx, gy, gz] = map.at("slide_gap");
        let width = (gx..)
            .take_while(|&x| map.get([x, gy - 1, gz]).is_none())
            .count() as i32;
        assert_eq!(map.get([gx - 1, gy - 1, gz]), Some(lime));
        assert!(
            width > sprint_gap() && width <= long_jump_gap(),
            "{width}: {} {}",
            sprint_gap(),
            long_jump_gap()
        );
        // the wall: two blocks over the runway, more than a jump rises (1.25), a mantle's reach
        let [wx, wy, wz] = map.at("wall");
        assert_eq!(map.get([wx - 1, wy, wz]), None);
        assert_eq!(map.get([wx, wy, wz]), Some(lime));
        assert_eq!(map.get([wx, wy + 1, wz]), Some(lime));
        assert_eq!(map.get([wx, wy + 2, wz]), None);
    }

    #[test]
    fn la_cheminee_asks_for_wall_kicks_and_the_ice_axes() {
        let map = module(1, 0);
        let [cx, cy, cz] = map.at("chimney");
        // two blocks wide between its walls, closed on its sides
        assert_eq!(map.get([cx - 1, cy + 4, cz]), Some("basalt"));
        assert_eq!(map.get([cx + 2, cy + 4, cz]), Some("basalt"));
        assert_eq!(map.get([cx, cy + 4, cz - 2]), Some("basalt"));
        // its ledges, a side in turn, each farther up than a jump and its mantle reach (2.85)
        let ledges: Vec<[i32; 3]> = (1..=CHIMNEY_LEDGES)
            .map(|step| {
                let x = if step % 2 == 1 { cx + 1 } else { cx };
                [x, step * CHIMNEY_STEP, cz]
            })
            .collect();
        for ledge in &ledges {
            assert_eq!(map.get(*ledge), Some(COLOURS[1]), "{ledge:?}");
        }
        assert!(CHIMNEY_STEP as f32 > 1.25 + 1.6);
        // the ice: two faces, each within the stamina of the axes (20 blocks), not both
        let [ix, iy, iz] = map.at("ice");
        assert_eq!(map.get([ix, iy - 1, iz]), Some(COLOURS[1]), "the landing");
        assert_eq!(map.get([ix + 1, iy, iz]), Some("ice"));
        let [lx, ly, lz] = map.at("ledge");
        assert_eq!(map.get([lx, ly - 1, lz]), Some(COLOURS[1]), "the ledge");
        assert_eq!(map.get([lx + 1, ly, lz]), Some("ice"), "the upper face");
        assert!(ICE_FACE < 20 && 2 * ICE_FACE > 20);
        // about thirty blocks up from the floor to the checkpoint
        let rise = map.at("checkpoint")[1] - map.at("start")[1];
        assert!((30..=40).contains(&rise), "{rise}");
    }

    #[test]
    fn les_iles_ask_for_the_grapple_a_bounce_and_the_zipline() {
        let map = module(2, 0);
        let orange = COLOURS[2];
        // the anchor: iron, a lantern under it, within the grapple's reach of the first islet's
        // edge, over the gap too wide to jump
        let [ax, ay, az] = map.at("anchor");
        assert_eq!(map.get([ax, ay, az]), Some("iron_block"));
        assert_eq!(map.get([ax, ay - 1, az]), Some("lantern"));
        let y = ISLETS_Y;
        let first_edge = (0..ax)
            .rev()
            .find(|&x| map.get([x, y, az]) == Some(orange))
            .unwrap();
        let second = (ax..map.size[0])
            .find(|&x| map.get([x, y, az]) == Some(orange))
            .unwrap();
        assert!(second - first_edge - 1 > long_jump_gap(), "no jump across");
        let eyes = [first_edge as f32 + 0.5, (y + 1) as f32 + 1.6];
        let reach =
            ((ax as f32 + 0.5 - eyes[0]).powi(2) + (ay as f32 + 0.5 - eyes[1]).powi(2)).sqrt();
        assert!(reach < 18.0, "{reach}");
        // the bounce mushroom, under the way from the second islet to the high one
        let [bx, by, bz] = map.at("bounce");
        assert_eq!(map.get([bx, by, bz]), Some("bounce_mushroom_cap"));
        assert!(by < y);
        // the zipline: two posts within its reach (48), going down, nothing in between
        let top = map.at("zip_top");
        let bottom = map.at("zip_bottom");
        assert_eq!(map.get(top), Some("zipline_post"));
        assert_eq!(map.get(bottom), Some("zipline_post"));
        let length = (0..3)
            .map(|axis| ((top[axis] - bottom[axis]) as f32).powi(2))
            .sum::<f32>()
            .sqrt();
        assert!((3.0..=48.0).contains(&length), "{length}");
        assert!(top[1] > bottom[1] && bottom[0] > top[0]);
        for step in 1..64 {
            let t = step as f32 / 64.0;
            let at = |axis: usize| {
                (top[axis] as f32 + 0.5 + (bottom[axis] - top[axis]) as f32 * t).floor() as i32
            };
            let cell = [
                at(0),
                (top[1] as f32 + 0.9 + (bottom[1] - top[1]) as f32 * t) as i32,
                at(2),
            ];
            if cell != top && cell != bottom {
                assert_eq!(map.get(cell), None, "{cell:?} in the way");
            }
        }
        // the high islet: above the second, too high to jump, under the bounce's height (14)
        let rise = top[1] - (y + 1);
        assert!(rise > 2 && rise < 14, "{rise}");
    }

    #[test]
    fn le_grand_vol_asks_for_the_wings() {
        let map = module(3, 0);
        let [sx, sy, sz] = map.at("spire");
        assert_eq!(map.get([sx, sy - 1, sz]), Some(COLOURS[3]));
        // within the ice axes' stamina from its foot
        assert!(SPIRE < 20);
        let [bx, by, bz] = map.at("brazier");
        assert_eq!(map.get([bx, by, bz]), Some("campfire"));
        // the finish: far from the spire and under it, a glide's way, the brazier between
        let [fx, fy, _] = map.at("checkpoint");
        assert!(fx - sx > 30 && fy < sy);
        assert!(sx < bx && bx < fx);
        // within a thermal's reach of a campfire (24) under the way of a glide
        assert!(sy - by < 24);
    }

    #[test]
    fn the_course_leads_from_the_start_through_the_modules_to_the_finish() {
        let course = Course::default();
        assert_eq!(course.layout(), 0);
        assert_eq!(course.ghost_course(), "skyway-00");
        assert_eq!(course.modules.len(), SECTIONS);
        assert_eq!(course.checkpoint(0).centre, START);
        for (section, module) in course.modules.iter().enumerate() {
            let before = course.checkpoint(section);
            let after = course.checkpoint(section + 1);
            // each module just past the checkpoint before, the next one inside it
            assert_eq!(module.corner[0], before.centre[0] + before.half + 1);
            assert_eq!(module.at("start").unwrap()[1], before.centre[1] + 1);
            assert!(module.contains(after.centre), "{section}");
            assert_eq!(
                module.at("checkpoint"),
                Some([after.centre[0], after.centre[1] + 1, after.centre[2]])
            );
            // the modules do not overlap, nor the start
            for other in &course.modules[section + 1..] {
                assert!(other.corner[0] >= module.corner[0] + module.size[0]);
            }
            assert!(!module.contains(START));
            // a section climbs on: its checkpoint is not lower than the one before... but the
            // finish, which the wings glide down to
            if section + 1 < FINISH {
                assert!(after.centre[1] >= before.centre[1], "{section}");
            }
        }
        // the start apart from the box
        assert!(START[0] - START_HALF > BOX_HALF + 1);
        let (posts_top, posts_bottom) = course.zipline().expect("the islets' zipline");
        assert!(course.modules[2].contains(posts_top) && course.modules[2].contains(posts_bottom));
    }

    #[test]
    fn the_checkpoints_their_zones_and_the_falls() {
        let course = Course::default();
        for index in 0..CHECKPOINTS {
            let pad = course.checkpoint(index);
            let feet = course.respawn(index);
            assert_eq!(course.checkpoint_at(feet), Some(index), "{index}");
            assert!(!course.fallen(feet, index));
            let [x, y, z] = feet;
            let edge = pad.half as f32 + 0.7;
            assert_eq!(course.checkpoint_at([x + edge, y + 1.2, z]), Some(index));
            assert_eq!(course.checkpoint_at([x + edge + 0.5, y, z]), None);
            assert_eq!(course.checkpoint_at([x, y + 4.0, z]), None);
            // a fall under its section takes back to it; the section's blocks are over the fall
            let fall = course.fall_y(index);
            assert!(course.fallen([x, fall - 0.1, z], index));
            let module = &course.modules[index.min(SECTIONS - 1)];
            assert!(module.corner[1] as f32 - fall >= FALL_MARGIN as f32);
            assert!(pad.centre[1] as f32 + 1.0 - fall >= FALL_MARGIN as f32);
            // the marks of the section stand over its fall
            for at in module.marks.values() {
                assert!(at[1] as f32 > fall, "{at:?}");
            }
        }
        // the marks between two checkpoints are in no zone
        for module in &course.modules {
            for (name, at) in &module.marks {
                if name == "checkpoint" || name == "start" {
                    continue;
                }
                let feet = [at[0] as f32 + 0.5, at[1] as f32, at[2] as f32 + 0.5];
                assert_eq!(course.checkpoint_at(feet), None, "{name}");
            }
        }
    }

    #[test]
    fn the_players_start_on_the_start_in_the_box_first() {
        let course = Course::default();
        for count in 1..=16 {
            let starts = course.start_positions(count);
            assert_eq!(starts.len(), count);
            for at in starts {
                assert_eq!(course.checkpoint_at(at), Some(0), "{count}: {at:?}");
                let [x, y, z] = at;
                assert_eq!(
                    cell(x.floor() as i32, y as i32 - 1, z.floor() as i32),
                    Some(GOLD)
                );
            }
        }
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Some(GLASS));
        assert_eq!(cell(0, BOX_Y + 1, 0), None);
        assert_eq!(cell(BOX_HALF, BOX_Y + 1, 0), Some(GLASS), "a wall");
        assert_eq!(surface(0, 0), Some(BOX_Y));
        assert_eq!(surface(BOX_HALF, 0), Some(BOX_Y + BOX_WALL));
        assert_eq!(surface(START[0], START[2]), Some(START[1]));
        assert_eq!(surface(30, 0), None);
        let (min, max) = course.start_region();
        assert_eq!(cell(min[0], min[1], min[2]), Some(GOLD));
        assert_eq!(cell(max[0] + 1, max[1], max[2]), None);
    }

    #[test]
    fn the_kit_grows_at_each_checkpoint() {
        assert_eq!(kit(0), []);
        assert_eq!(kit(1), [Gear::IceAxes]);
        assert_eq!(kit(2), [Gear::IceAxes, Gear::Grapple]);
        assert_eq!(kit(3), Gear::ALL);
        assert_eq!(kit(FINISH), Gear::ALL, "kept to the finish");
        assert_eq!(given_at(0), None);
        assert_eq!(given_at(2), Some(Gear::Grapple));
        assert_eq!(given_at(FINISH), None);
        assert_eq!(held_slot(1), AXE_SLOT);
        assert_eq!(held_slot(2), GRAPPLE_SLOT);
        assert_eq!(held_slot(3), AXE_SLOT, "the spire is climbed");
        assert_eq!(section_key(1), "skyway.section.cheminee");
        assert_eq!(section_key(FINISH), "skyway.section.vol");
        // the medals ask more and more
        let times = PROVISIONAL_MEDALS.0;
        assert!(times.windows(2).all(|t| t[0] < t[1]));
        assert!(times[3] < TIME_LIMIT_SECS * 1000);
    }
}
