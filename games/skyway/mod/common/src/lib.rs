//! The course of The Skyway and its rules of play, shared by its worldgen and its gameplay: a race
//! from a gold start to a gold finish through three light blue checkpoints, as in The Maze, each
//! of its four sections asking for a move of the mobility overhaul (`docs/rfcs/skyway.md`):
//!
//! 1. **La Piste** (lime): the body. Gaps only a slide's long jump clears, walls of two only a
//!    mantle climbs, a high step where a roll saves time.
//! 2. **La Cheminée** (yellow): about thirty blocks up, chimneys climbed by wall kicks and ice
//!    walls for the ice axes, with ledges to rest on.
//! 3. **Les Îles crochets** (orange): islets, iron anchors lit by lanterns to swing from with the
//!    chain grapple, bounce mushrooms, and a zipline down to the checkpoint.
//! 4. **Le Grand Vol** (red): a launch, a glide over braziers whose thermals give the flaps back,
//!    rings of ember blocks on the best line, and the gold finish.
//!
//! Each section has three handmade **modules** (`modules`), each a saved map of the pack
//! (`maps/<section>-<variant>.ron`) that [`module`] builds and its tests write (`UPDATE_MAPS=1`),
//! with a normal line in the section's colour and a shorter, harder expert line in purple. A
//! module holds what lies between two checkpoints and the checkpoint at its end, and names two
//! cells: `start`, the cell just past the checkpoint before it, at the height of its feet, and
//! `checkpoint`, the feet over the centre of its own. [`Course::new`] lays the chosen variant of
//! each section one after the other from the start, each `start` against the checkpoint before.
//! The month's seed picks the variants ([`variants_of_month`]): 81 courses, each with its records
//! and ghosts ([`Course::layout`], `skyway-00` to `skyway-80`).
//!
//! The runner's kit grows at each checkpoint ([`kit`]): nothing at the start, the ice axes at the
//! first, the chain grapple at the second, the Ember Wings at the third, kept to the finish. Each
//! is an accessory, lent with those of the body ([`body`]) as one locked loadout ([`loadout`]).
//!
//! The waiting room offers a second route, **Advanced** ([`Route`], `advanced`): thirteen
//! sections in a lane of their own beside the classic course, one module each, twelve
//! checkpoints and the finish, each section lending its own gear ([`advanced::STAGES`]): the
//! body, the spring soles, the gust anklet, the dash bracer, the chain grapple, the ice axes,
//! the rocket boots, the gust bellows, the down cape and the anvil heels, the light tether, the
//! ziplines, then the wings. It stays laid for good; its records and ghosts are
//! `skyway-advanced`.
//!
//! A plain library with no import of the game, tested natively.

pub mod advanced;
pub mod modules;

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
/// The start of the advanced route, in its own lane north of the classic course's.
pub const ADVANCED_START: [i32; 3] = [10, 64, -24];
const START_HALF: i32 = 2;
/// The half side of the checkpoints between the start and the finish, and of the finish.
const CHECKPOINT_HALF: i32 = 1;
const FINISH_HALF: i32 = 2;

/// The longest a round lasts, in seconds: then the players still on the course are ranked by
/// how far they went. Over twice the bronze time of every course (the tests check it).
pub const TIME_LIMIT_SECS: u64 = 10 * 60;
/// The same, on the advanced route.
pub const ADVANCED_TIME_LIMIT_SECS: u64 = 40 * 60;

/// The two routes of the Skyway, which the players of the waiting room choose (the option
/// [`Route::OPTION`]): the classic course of the month, four sections, or the advanced route,
/// thirteen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Classic,
    Advanced,
}

impl Route {
    pub const ALL: [Route; 2] = [Route::Classic, Route::Advanced];
    /// The id of the option of the waiting room.
    pub const OPTION: &'static str = "route";

    /// The id of its choice in the option.
    pub fn id(self) -> &'static str {
        match self {
            Route::Classic => "classic",
            Route::Advanced => "advanced",
        }
    }

    /// The route of the choice `choice`: the classic one but for `advanced`.
    pub fn of(choice: &str) -> Self {
        if choice == Route::Advanced.id() {
            Route::Advanced
        } else {
            Route::Classic
        }
    }

    /// The centre block of its gold start.
    pub fn start(self) -> [i32; 3] {
        match self {
            Route::Classic => START,
            Route::Advanced => ADVANCED_START,
        }
    }

    /// Its start, as a pad.
    pub fn start_pad(self) -> Pad {
        Pad {
            centre: self.start(),
            half: START_HALF,
        }
    }

    /// The longest its round lasts, in seconds.
    pub fn time_limit_secs(self) -> u64 {
        match self {
            Route::Classic => TIME_LIMIT_SECS,
            Route::Advanced => ADVANCED_TIME_LIMIT_SECS,
        }
    }
}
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
/// The block of the rests, the places between two checkpoints a fall takes back to: the
/// checkpoints' blue, in concrete.
pub const REST: &str = "light_blue_concrete";
pub const GLASS: &str = "glass";
/// The colours of the sections, easy to hard: lime, yellow, orange, red.
pub const COLOURS: [&str; SECTIONS] = ["lime_wool", "yellow_wool", "orange_wool", "red_wool"];

/// The sections, by the name of their modules' maps.
pub const SECTION_NAMES: [&str; SECTIONS] = ["piste", "cheminee", "iles", "vol"];
pub use modules::{Feat, Jump, Line, Module, MID, VARIANTS, WIDTH};

/// How many courses the modules make: one variant of each section.
pub const LAYOUTS: usize = VARIANTS[0] * VARIANTS[1] * VARIANTS[2] * VARIANTS[3];

/// The key of the title of the section after the checkpoint `index` (`skyway.section.<name>`,
/// "Section 2 · La Cheminée").
pub fn section_key(index: usize) -> String {
    format!("skyway.section.{}", SECTION_NAMES[index.min(SECTIONS - 1)])
}

/// What a runner is given on its way, one piece at a checkpoint, each worn as an accessory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gear {
    /// The ice axes, in a passive slot.
    IceAxes,
    /// The chain grapple, in the active slot.
    Grapple,
    /// The Ember Wings, on the back.
    Wings,
}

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

/// The accessories of the body a runner wears from `checkpoint` (`docs/rfcs/accessories.md`),
/// beside its kit: the mantle, the slide and the wall-kick all the way, the roll until the ice
/// axes take its passive slot. The reference runs (`runs/`) are run with them.
pub fn body(checkpoint: usize) -> &'static [&'static str] {
    const BODY: [&str; 4] = ["grip_gloves", "slide_greaves", "crampon_soles", "knee_pads"];
    if checkpoint >= Gear::IceAxes.checkpoint() {
        &BODY[..3]
    } else {
        &BODY
    }
}

/// What a runner whose last checkpoint is `checkpoint` is lent, its accessory slots locked: its
/// kit, then the accessories of its body, by their names in the content. Four passive ones at
/// most.
pub fn loadout(checkpoint: usize) -> Vec<&'static str> {
    kit(checkpoint)
        .into_iter()
        .map(Gear::item)
        .chain(body(checkpoint).iter().copied())
        .collect()
}

/// The piece given at `checkpoint`, if any.
pub fn given_at(checkpoint: usize) -> Option<Gear> {
    Gear::ALL
        .into_iter()
        .find(|gear| gear.checkpoint() == checkpoint)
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

    /// The map cut to its first `length` columns along x and to the height its blocks and marks
    /// reach, with three cells of room over them.
    fn cut(&self, length: i32) -> Map {
        let [_, sy, sz] = self.size;
        let mut top = self.marks.values().map(|at| at[1]).max().unwrap_or(0);
        for y in 0..sy {
            for x in 0..length {
                for z in 0..sz {
                    if self.get([x, y, z]).is_some() {
                        top = top.max(y);
                    }
                }
            }
        }
        let mut cut = Map::new([length, (top + 4).min(sy), sz]);
        for y in 0..cut.size[1] {
            for z in 0..sz {
                for x in 0..length {
                    cut.set([x, y, z], self.get([x, y, z]));
                }
            }
        }
        cut.marks = self.marks.clone();
        cut
    }
}

/// The name of the saved map of the module `variant` of the section `section`.
pub fn module_name(section: usize, variant: usize) -> String {
    format!("{}-{variant}", SECTION_NAMES[section])
}

/// The module `variant` of the section `section`, as its saved map.
pub fn module(section: usize, variant: usize) -> Map {
    modules::build(section, variant).map
}

/// A module's reference runs (`games/skyway/runs/`, replayed by
/// `server/tests/skyway_runs.rs`): the [`fingerprint`] of the map they were recorded on, and the
/// inputs of [`RUN_TICK_MS`] its normal and its expert line took from the `start` mark to the
/// checkpoint's zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reference {
    pub map: u64,
    pub normal: u32,
    pub expert: u32,
}

mod runs;
pub use runs::{ADVANCED_REFERENCES, REFERENCES, RUN_TICK_MS};

/// FNV-1a, 64 bits: what tells a module's map changed since its runs were recorded.
pub fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The inputs a sprint takes over `blocks`.
fn sprint_inputs(blocks: f32) -> u32 {
    (blocks / (physics::SPRINT * RUN_TICK_MS as f32 / 1000.0)).ceil() as u32
}

/// The inputs between the runs of a course, at a sprint: from the centre of the start to the
/// first module's `start` mark (3 blocks), and at each checkpoint from the edge of its zone to the
/// next `start` mark (3.8 blocks).
pub fn transition_inputs() -> u32 {
    transition_inputs_of(SECTIONS)
}

/// The same for a course of `sections` modules.
pub fn transition_inputs_of(sections: usize) -> u32 {
    let start = (START_HALF + 1) as f32;
    let reach = CHECKPOINT_HALF as f32 + 0.5 + PLAYER_WIDTH / 2.0 - 0.1;
    let checkpoint = reach + CHECKPOINT_HALF as f32 + 1.0;
    sprint_inputs(start) + (sections as u32 - 1) * sprint_inputs(checkpoint)
}

/// The reference times of the course of `variants`, in ms: along the normal lines, and along the
/// expert lines, each faster than its module's normal line (`server/tests/skyway_runs.rs`).
pub fn reference_ms(variants: &[usize; SECTIONS]) -> [u64; 2] {
    let mut inputs = [transition_inputs(); 2];
    for (section, &variant) in variants.iter().enumerate() {
        let run = REFERENCES[section][variant];
        inputs[0] += run.normal;
        inputs[1] += run.expert;
    }
    inputs.map(|n| u64::from(n) * RUN_TICK_MS)
}

/// The medals of the course of `variants`, as The Maze's: ember at the best reference time, gold
/// a little slower, silver and bronze for those who keep to the normal lines. The Maze's ideal
/// times are computed, ember 1.15 of them; the Skyway's are runs, ember itself: the other
/// factors are The Maze's over 1.15.
pub fn medals(variants: &[usize; SECTIONS]) -> Medals {
    medals_of(reference_ms(variants))
}

/// The medals of the advanced route, from its modules' runs as the classic course's.
pub fn advanced_medals() -> Medals {
    medals_of(advanced::reference_ms())
}

/// The medals of a course whose reference times are `[normal, best]`, in ms.
fn medals_of(times: [u64; 2]) -> Medals {
    let round = |ms: f32| (ms / 500.0).ceil() as u64 * 500;
    let [normal, best] = times.map(|ms| ms as f32);
    Medals([
        round(best),
        round(best * 1.45 / 1.15),
        round(normal * 1.4 / 1.15),
        round(normal * 2.0 / 1.15),
    ])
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

    /// Its rests, along its normal line: the marks `rest_1`, `rest_2`...
    pub fn rests(&self) -> Vec<Pad> {
        (1..)
            .map_while(|n| self.at(&format!("rest_{n}")))
            .map(|[x, y, z]| Pad {
                centre: [x, y - 1, z],
                half: CHECKPOINT_HALF,
            })
            .collect()
    }

    /// Whether the cell `at` is in its box.
    pub fn contains(&self, at: [i32; 3]) -> bool {
        (0..3).all(|axis| {
            (self.corner[axis]..self.corner[axis] + self.size[axis]).contains(&at[axis])
        })
    }
}

/// A course: the start, then the module of each section, laid one after the other. The classic
/// route's is the course of a month; the advanced route's is always the same.
#[derive(Clone, Debug)]
pub struct Course {
    pub route: Route,
    /// The variant of each section's module, on the classic route.
    pub variants: [usize; SECTIONS],
    /// The modules, the first section's first.
    pub modules: Vec<Placed>,
    /// The start, the checkpoints and the finish.
    pub pads: Vec<Pad>,
    pub medals: Medals,
}

impl Default for Course {
    fn default() -> Self {
        Self::new([0; SECTIONS])
    }
}

/// Lays `maps`, each a module's name and map, from `start`: each `start` mark against the east
/// edge of the pad before, at the height of its feet, on its centre row. The modules laid and
/// the pads: the start, each module's checkpoint, the last one the finish.
fn lay(start: Pad, maps: Vec<(String, Map)>) -> (Vec<Placed>, Vec<Pad>) {
    let count = maps.len();
    let mut pads = vec![start];
    let mut modules = Vec::with_capacity(count);
    for (section, (name, map)) in maps.into_iter().enumerate() {
        let before = pads[section];
        let [sx, sy, sz] = map.at("start");
        let corner = [
            before.centre[0] + before.half + 1 - sx,
            before.centre[1] + 1 - sy,
            before.centre[2] - sz,
        ];
        let world = |[x, y, z]: [i32; 3]| [corner[0] + x, corner[1] + y, corner[2] + z];
        let [x, y, z] = world(map.at("checkpoint"));
        pads.push(Pad {
            centre: [x, y - 1, z],
            half: if section + 1 == count {
                FINISH_HALF
            } else {
                CHECKPOINT_HALF
            },
        });
        modules.push(Placed {
            name,
            corner,
            size: map.size,
            marks: map
                .marks
                .iter()
                .map(|(name, &at)| (name.clone(), world(at)))
                .collect(),
        });
    }
    (modules, pads)
}

impl Course {
    /// The classic course of `variants`: the module `variants[k]` of each section `k`.
    pub fn new(variants: [usize; SECTIONS]) -> Self {
        let maps = variants
            .iter()
            .enumerate()
            .map(|(section, &variant)| (module_name(section, variant), module(section, variant)))
            .collect();
        let (modules, pads) = lay(Route::Classic.start_pad(), maps);
        Self {
            route: Route::Classic,
            variants,
            modules,
            pads,
            medals: medals(&variants),
        }
    }

    /// The advanced route: the module of each of its stages.
    pub fn advanced() -> Self {
        let maps = (0..advanced::STAGES.len())
            .map(|stage| (advanced::module_name(stage), advanced::build(stage).map))
            .collect();
        let (modules, pads) = lay(Route::Advanced.start_pad(), maps);
        Self {
            route: Route::Advanced,
            variants: [0; SECTIONS],
            modules,
            pads,
            medals: advanced_medals(),
        }
    }

    /// The course of `route`: the classic one numbered `layout`, or the advanced one.
    pub fn of(route: Route, layout: usize) -> Self {
        match route {
            Route::Classic => Self::of_layout(layout),
            Route::Advanced => Self::advanced(),
        }
    }

    /// The classic course numbered `layout` ([`Course::layout`]), the last one past them.
    pub fn of_layout(layout: usize) -> Self {
        let mut rest = layout.min(LAYOUTS - 1);
        let mut variants = [0; SECTIONS];
        for (section, variant) in variants.iter_mut().enumerate() {
            *variant = rest % VARIANTS[section];
            rest /= VARIANTS[section];
        }
        Self::new(variants)
    }

    /// The index of a classic course among all of them, which names its records and ghosts on
    /// the hub (`skyway-00` to `skyway-80`): the variants as the digits of a number in base 3,
    /// the first section's lowest. 0 for the advanced route.
    pub fn layout(&self) -> usize {
        let mut index = 0;
        for section in (0..SECTIONS).rev() {
            index = index * VARIANTS[section] + self.variants[section];
        }
        index
    }

    /// The index of the finish among the pads: the number of sections.
    pub fn finish(&self) -> usize {
        self.pads.len() - 1
    }

    /// The checkpoint `index` (0 the start, [`Course::finish`] the finish).
    pub fn checkpoint(&self, index: usize) -> Pad {
        self.pads[index.min(self.finish())]
    }

    /// The rests of the section after the checkpoint `index`, none past the finish.
    pub fn rests(&self, index: usize) -> Vec<Pad> {
        self.modules.get(index).map_or(Vec::new(), Placed::rests)
    }

    /// The posts of the ziplines to string, top first, in the world: each pair of marks
    /// `zip_top`/`zip_bottom`, or `zip_top_<n>`/`zip_bottom_<n>`, of a module.
    pub fn ziplines(&self) -> Vec<([i32; 3], [i32; 3])> {
        let mut lines = Vec::new();
        for module in &self.modules {
            for (name, &top) in &module.marks {
                let Some(suffix) = name.strip_prefix("zip_top") else {
                    continue;
                };
                if let Some(bottom) = module.at(&format!("zip_bottom{suffix}")) {
                    lines.push((top, bottom));
                }
            }
        }
        lines
    }

    /// The posts of the classic course's zipline, top first: the islets'.
    pub fn zipline(&self) -> Option<([i32; 3], [i32; 3])> {
        self.ziplines().first().copied()
    }

    /// The height under which the feet of a player whose last checkpoint is `index` fell: some
    /// blocks under the bottom of its section's module and of its checkpoint.
    pub fn fall_y(&self, index: usize) -> f32 {
        let module = &self.modules[index.min(self.modules.len() - 1)];
        let lowest = module.corner[1].min(self.checkpoint(index).centre[1]);
        (lowest - FALL_MARGIN) as f32
    }

    /// The box of the start, the gold square east of the waiting box: a region of the worldgen.
    pub fn start_region(&self) -> ([i32; 3], [i32; 3]) {
        start_region_of(self.route)
    }

    /// What a runner whose last checkpoint is `checkpoint` is lent ([`loadout`]).
    pub fn loadout(&self, checkpoint: usize) -> Vec<&'static str> {
        match self.route {
            Route::Classic => loadout(checkpoint),
            Route::Advanced => advanced::loadout(checkpoint),
        }
    }

    /// Every piece the route lends to some checkpoint: what a runner may not keep beyond its
    /// own loadout.
    pub fn gear(&self) -> Vec<&'static str> {
        let mut all: Vec<&'static str> = (0..=self.finish())
            .flat_map(|checkpoint| self.loadout(checkpoint))
            .collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The key of the title of the section after the checkpoint `index`.
    pub fn section_key(&self, index: usize) -> String {
        match self.route {
            Route::Classic => section_key(index),
            Route::Advanced => advanced::section_key(index),
        }
    }

    /// The key of the line under that title: what the checkpoint `index` gave.
    pub fn gear_key(&self, index: usize) -> &'static str {
        match self.route {
            Route::Classic => given_at(index).map_or("skyway.gear.none", Gear::key),
            Route::Advanced => advanced::gear_key(index),
        }
    }

    /// The name of each module, for the operators.
    pub fn titles(&self) -> Vec<&'static str> {
        match self.route {
            Route::Classic => self
                .variants
                .iter()
                .enumerate()
                .map(|(section, &variant)| modules::TITLES[section][variant])
                .collect(),
            Route::Advanced => advanced::STAGES.iter().map(|stage| stage.name).collect(),
        }
    }
}

/// The box of the gold start of `route`.
fn start_region_of(route: Route) -> ([i32; 3], [i32; 3]) {
    let [x, y, z] = route.start();
    (
        [x - START_HALF, y, z - START_HALF],
        [x + START_HALF, y, z + START_HALF],
    )
}

impl Track for Course {
    fn ghost_course(&self) -> String {
        match self.route {
            Route::Classic => format!("skyway-{:02}", self.layout()),
            Route::Advanced => "skyway-advanced".to_string(),
        }
    }

    fn finish(&self) -> usize {
        Course::finish(self)
    }

    fn checkpoint_at(&self, at: [f32; 3]) -> Option<usize> {
        (0..self.pads.len()).find(|&index| self.checkpoint(index).zone_holds(at))
    }

    fn fallen(&self, at: [f32; 3], checkpoint: usize) -> bool {
        at[1] < self.fall_y(checkpoint)
    }

    fn respawn(&self, checkpoint: usize) -> [f32; 3] {
        self.checkpoint(checkpoint).top()
    }

    fn rest_at(&self, at: [f32; 3], checkpoint: usize) -> Option<usize> {
        self.rests(checkpoint)
            .iter()
            .position(|rest| rest.zone_holds(at))
    }

    fn rest_respawn(&self, checkpoint: usize, rest: usize) -> [f32; 3] {
        self.rests(checkpoint)
            .get(rest)
            .unwrap_or(&self.checkpoint(checkpoint))
            .top()
    }

    /// Spread on the start, each in the middle of a block, in rows across the way.
    fn start_positions(&self, count: usize) -> Vec<[f32; 3]> {
        let side = (2 * START_HALF + 1) as usize;
        let [x0, y, z0] = self.route.start();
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

/// What the worldgen lays at `(x, y, z)`: the glass box at the spawn and the gold starts of
/// both routes. The modules are saved maps the gameplay places.
pub fn cell(x: i32, y: i32, z: i32) -> Option<&'static str> {
    let inside = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
    let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
    if inside && (y == BOX_Y || (wall && y > BOX_Y && y <= BOX_Y + BOX_WALL)) {
        return Some(GLASS);
    }
    Route::ALL
        .into_iter()
        .any(|route| y == route.start()[1] && route.start_pad().holds(x, z))
        .then_some(GOLD)
}

/// The regions of the worldgen's gold starts, one a route.
pub fn start_regions() -> Vec<([i32; 3], [i32; 3])> {
    Route::ALL.into_iter().map(start_region_of).collect()
}

/// The highest block the worldgen lays in the column `(x, z)`, if any.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (BOX_Y..=BOX_Y + BOX_WALL)
        .rev()
        .find(|&y| cell(x, y, z).is_some())
}

/// The month of `unix_secs` (seconds since 1970, UTC), counted from January 1970: 0.
pub fn month_of(unix_secs: u64) -> u64 {
    // the month of a day, after Howard Hinnant's `civil_from_days`, as The Maze's `layout_at`
    let days = (unix_secs / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let (month, carry) = if shifted < 10 {
        (shifted + 3, 0)
    } else {
        (shifted - 9, 1)
    };
    let year = year_of_era + era * 400 + carry;
    ((year - 1970) * 12 + month - 1).max(0) as u64
}

/// The course of the month `month` ([`month_of`]): its seed, the month itself, mixed (splitmix64)
/// into one of the [`LAYOUTS`].
pub fn layout_of_month(month: u64) -> usize {
    let mut z = month
        .wrapping_add(0x5C1A_7A11)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) % LAYOUTS as u64) as usize
}

/// The course a round starts on, `current` the one laid: the one an operator forced, else the
/// month's, `month`.
pub fn round_layout(current: usize, forced: bool, month: usize) -> usize {
    if forced {
        current
    } else {
        month
    }
}

/// The variants of the course of the month `month`, one a section.
pub fn variants_of_month(month: u64) -> [usize; SECTIONS] {
    Course::of_layout(layout_of_month(month)).variants
}

pub mod physics;

#[cfg(test)]
mod tests;
