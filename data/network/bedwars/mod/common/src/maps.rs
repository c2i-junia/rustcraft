//! The maps of Bed Wars ([`MAPS`]): The Forge (basalt, slate, copper roofs and braziers), The
//! Orchard (grass, oak and thatch, flowers and apple trees) and The Glacier (snow, ice, white
//! limestone, spruce and blue lights). Each is a [`MapDef`]: its name and the keys of its name
//! and of its goal on the intro card, its layout (how far its bases are from the middle, the
//! shape of the middle, where its islands of diamonds are) and its theme (the blocks of each
//! part); [`build`] lays it out cell by cell and [`saved_map`] writes it as the saved map of the
//! pack, `maps/<name>.ron`, which the tests check is the code's (`UPDATE_MAP=1` writes them
//! again).
//!
//! Every map has the same eight slots of bases, two on each side of the middle (`side` blocks
//! either way of its axis), each facing the middle; slot `t` is turned from slot `t - 2` by a
//! quarter turn about the middle, so that the slots 0 and 1 face each other across it (a duel)
//! and the slots 0 to 3 make a square (four teams), and the map turns into itself by a quarter
//! turn but for the colours of its teams.
//!
//! A base, in its frame (`a` out from the middle, `b` to its side): the spawn at its middle under
//! an arch of its colour, the bed behind it under a roofed nook (low walls, four posts, a roof
//! banded with its colour, banners and lanterns of its colour), the forge at the back between
//! four pillars with a chimney behind it, the shopkeeper's stall (the item shop) at one side of the
//! spawn and the stall of the keeper of the team upgrades at the other (little shops: a window of
//! its colour), the team's chest before the first and the ender chest before the other,
//! something of the theme beside the bed's nook, the floor rimmed with its concrete. The middle: a plaza on a hanging island, a dais of two steps with the crystal pad on
//! top under a tower of four pillars and a stepped roof, and four landmarks on its diagonals.
//! An island of diamonds: a disk of radius 5 with its pad in a ring of trim and four pillars of
//! light around it.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use crate::{
    Base, Team, BASE_BACK, BASE_FRONT, BASE_HALF, BED_AT, CRYSTAL_PAD, DEPTH, DIAMOND_PAD, FEET_Y,
    FORGE_AT, FORGE_PAD, GALLERY_HALF, GALLERY_Y, MAP_AT, MAP_SIZE, SHOP_AT, SURFACE_Y, TEAMS,
    UPGRADES_AT, WAITING_SPAWN,
};

/// The way a block is turned, as a saved map writes it (`BlockDirection`): the side of the cell
/// it faces, the front north (-z).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facing {
    Front,
    Right,
    Back,
    Left,
}

impl Facing {
    pub fn name(self) -> &'static str {
        match self {
            Facing::Front => "Front",
            Facing::Right => "Right",
            Facing::Back => "Back",
            Facing::Left => "Left",
        }
    }

    /// The facing toward the step `(dx, dz)` along an axis: the front is -z, the right +x.
    pub fn toward([dx, dz]: [i32; 2]) -> Self {
        match (dx.signum(), dz.signum()) {
            (0, -1) => Facing::Front,
            (1, 0) => Facing::Right,
            (0, 1) => Facing::Back,
            _ => Facing::Left,
        }
    }
}

/// A block of a map: its name, its facing and its level (1 for the head of a bed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Block {
    pub name: &'static str,
    pub facing: Facing,
    pub level: u8,
}

impl Block {
    pub const fn new(name: &'static str) -> Self {
        Block {
            name,
            facing: Facing::Front,
            level: 0,
        }
    }

    pub const fn turned(name: &'static str, facing: Facing) -> Self {
        Block {
            name,
            facing,
            level: 0,
        }
    }
}

/// What gives a map its look beyond its blocks: its landmarks and its props.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Forge,
    Orchard,
    Glacier,
}

/// The shape of the middle island: an octagon (a square `half` from the middle each way, its
/// corners cut where `|x| + |z|` passes `2 * half - cut`), or a rounded square (`|x|⁴ + |z|⁴`
/// within `radius⁴`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Octagon { half: i32, cut: i32 },
    Round { radius: f32 },
}

/// The blocks of each part of a map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The rock the islands hang from, streaked with `rock2`, under `sub_depth` layers of `sub`;
    /// `drip`, what hangs under them here and there.
    pub rock: &'static str,
    pub rock2: &'static str,
    pub sub: &'static str,
    pub sub_depth: i32,
    pub drip: Option<&'static str>,
    /// The floors: the ground and its patches, the paths, the trim of edges and rings, the floor
    /// of a bed's nook and of a forge.
    pub top: &'static str,
    pub top2: &'static str,
    pub path: &'static str,
    pub trim: &'static str,
    pub nook: &'static str,
    pub forge_floor: &'static str,
    /// What is built: pillars and their caps, low walls, stairs and slabs, roofs.
    pub pillar: &'static str,
    pub cap: &'static str,
    pub wall: &'static str,
    pub stairs: &'static str,
    pub slab: &'static str,
    pub roof: &'static str,
    pub roof_slab: &'static str,
    /// The lights: a lantern standing, one hanging, a brazier on a post; a forge's chimney.
    pub lantern: &'static str,
    pub hanging: &'static str,
    pub brazier: &'static str,
    pub chimney: &'static str,
    /// The shopkeeper's stall: its walls and counter, its posts, its roof.
    pub stall: &'static str,
    pub stall_post: &'static str,
    pub stall_roof: &'static str,
    /// The dais of the middle and its steps; the glass of the gallery.
    pub dais: &'static str,
    pub dais_stairs: &'static str,
    pub glass: &'static str,
    /// The flowers sown in beds and on the grass, none on a map without.
    pub flora: &'static [&'static str],
}

/// A map of Bed Wars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapDef {
    /// Its name: the saved map `maps/<name>.ron`, and its choice of the option `map`.
    pub name: &'static str,
    /// The keys of its name, and of the goal its intro card shows.
    pub key: &'static str,
    pub goal: &'static str,
    pub style: Style,
    pub theme: Theme,
    /// How far the middle of each base is from the middle of the map along its axis, and how
    /// far to the side of the axis the two bases of a side are.
    pub base_distance: i32,
    pub side: i32,
    pub middle: Shape,
    /// The islands of diamonds: on the diagonals, `diamond_at` out each way, `diamond_radius`
    /// wide.
    pub diamond_at: i32,
    pub diamond_radius: f32,
}

/// The height of the dais of the middle, whose top holds the crystal pad.
pub const DAIS: i32 = 2;

const FORGE: MapDef = MapDef {
    name: "forge",
    key: "bedwars.map.forge",
    goal: "bedwars.intro.goal.forge",
    style: Style::Forge,
    theme: Theme {
        rock: "basalt",
        rock2: "slate",
        sub: "basalt",
        sub_depth: 1,
        drip: None,
        top: "polished_basalt",
        top2: "basalt",
        path: "polished_slate",
        trim: "chiseled_slate",
        nook: "polished_gloomrock",
        forge_floor: "polished_slate",
        pillar: "basalt",
        cap: "copper_block",
        wall: "slate_low_wall",
        stairs: "slate_stairs",
        slab: "slate_slab",
        roof: "copper_block",
        roof_slab: "slate_slab",
        lantern: "lantern",
        hanging: "hanging_lantern",
        brazier: "campfire",
        chimney: "brick_wall",
        stall: "spruce_planks",
        stall_post: "spruce_log",
        stall_roof: "acacia_planks",
        dais: "polished_basalt",
        dais_stairs: "slate_stairs",
        glass: "glass",
        flora: &[],
    },
    base_distance: 44,
    side: 12,
    middle: Shape::Octagon { half: 14, cut: 4 },
    diamond_at: 33,
    diamond_radius: 5.2,
};

const ORCHARD: MapDef = MapDef {
    name: "orchard",
    key: "bedwars.map.orchard",
    goal: "bedwars.intro.goal.orchard",
    style: Style::Orchard,
    theme: Theme {
        rock: "stone",
        rock2: "cobblestone",
        sub: "dirt",
        sub_depth: 2,
        drip: None,
        top: "grass",
        top2: "moss",
        path: "rammed_earth",
        trim: "hewn_stone",
        nook: "oak_planks",
        forge_floor: "cobblestone",
        pillar: "oak_log",
        cap: "oak_planks",
        wall: "fence",
        stairs: "spruce_stairs",
        slab: "spruce_slab",
        roof: "thatch",
        roof_slab: "spruce_slab",
        lantern: "lantern",
        hanging: "hanging_lantern",
        brazier: "lantern",
        chimney: "cobblestone",
        stall: "oak_planks",
        stall_post: "oak_log",
        stall_roof: "thatch",
        dais: "hewn_stone",
        dais_stairs: "hewn_stone_stairs",
        glass: "glass",
        flora: &["dandelion", "poppy", "heather", "fern", "tall_grass"],
    },
    base_distance: 44,
    side: 12,
    middle: Shape::Round { radius: 15.5 },
    diamond_at: 33,
    diamond_radius: 5.2,
};

const GLACIER: MapDef = MapDef {
    name: "glacier",
    key: "bedwars.map.glacier",
    goal: "bedwars.intro.goal.glacier",
    style: Style::Glacier,
    theme: Theme {
        rock: "stone",
        rock2: "ice",
        sub: "snow",
        sub_depth: 2,
        drip: Some("frost_spike"),
        top: "snow",
        top2: "ice",
        path: "polished_limestone",
        trim: "chiseled_limestone",
        nook: "ice",
        forge_floor: "polished_limestone",
        pillar: "spruce_log",
        cap: "chiseled_limestone",
        wall: "limestone_low_wall",
        stairs: "spruce_stairs",
        slab: "limestone_slab",
        roof: "snow",
        roof_slab: "limestone_slab",
        lantern: "light_blue_lantern",
        hanging: "hanging_light_blue_lantern",
        brazier: "frost_spike",
        chimney: "polished_limestone",
        stall: "spruce_planks",
        stall_post: "spruce_log",
        stall_roof: "snow",
        dais: "polished_limestone",
        dais_stairs: "limestone_stairs",
        glass: "glass",
        flora: &[],
    },
    base_distance: 43,
    side: 12,
    middle: Shape::Octagon { half: 13, cut: 2 },
    diamond_at: 32,
    diamond_radius: 5.2,
};

/// The maps, the first laid when the mod starts.
pub static MAPS: [MapDef; 3] = [FORGE, ORCHARD, GLACIER];

/// The index of the map named `name`.
pub fn index_of(name: &str) -> Option<usize> {
    MAPS.iter().position(|map| map.name == name)
}

/// The map of a round for the choice `choice` of the option `map`: the map it names, else (for
/// `random`) one drawn from `seed` among those but `last`, the map of the round before, so that
/// a random map changes from round to round.
pub fn pick(choice: &str, seed: u64, last: usize) -> usize {
    index_of(choice).unwrap_or_else(|| {
        let others = MAPS.len() as u64 - 1;
        (last + 1 + (mix(seed) % others) as usize) % MAPS.len()
    })
}

/// A number from `seed`, the same for the same seed (splitmix64).
fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl MapDef {
    /// The eight slots of the bases: slot `t + 2` is slot `t` a quarter turn on ((x, z) to
    /// (-z, x)), the slots 0 and 1 face each other, 0 to 3 make a square, 4 to 7 the other base
    /// of each side.
    pub fn bases(&self) -> [Base; 8] {
        let (d, s) = (self.base_distance, self.side);
        let base = |centre, out| Base { centre, out };
        [
            base([-d, -s], [-1, 0]),
            base([d, s], [1, 0]),
            base([s, -d], [0, -1]),
            base([-s, d], [0, 1]),
            base([-d, s], [-1, 0]),
            base([d, -s], [1, 0]),
            base([-s, -d], [0, -1]),
            base([s, d], [0, 1]),
        ]
    }

    /// The base of the slot `t`.
    pub fn base(&self, t: usize) -> Base {
        self.bases()[t.min(7)]
    }

    /// The middles of the islands of diamonds, on the diagonals between the bases.
    pub fn diamond_islands(&self) -> [[i32; 2]; 4] {
        let d = self.diamond_at;
        [[-d, -d], [d, -d], [d, d], [-d, d]]
    }

    /// Where a generator of diamonds drops them, and the one of crystals at the middle, on its
    /// dais.
    pub fn diamond_drops(&self) -> [[f32; 3]; 4] {
        self.diamond_islands()
            .map(|[x, z]| [x as f32 + 0.5, FEET_Y + 0.1, z as f32 + 0.5])
    }

    pub fn crystal_drop(&self) -> [f32; 3] {
        [0.5, FEET_Y + DAIS as f32 + 0.1, 0.5]
    }

    /// How far the camera of the intro turns about the middle.
    pub fn stage_radius(&self) -> f32 {
        (self.base_distance + 6) as f32
    }

    /// Whether the column `(x, z)` is on the middle island, and how far in from its edge.
    fn middle_inside(&self, x: i32, z: i32) -> Option<f32> {
        let (ax, az) = (x.abs(), z.abs());
        let inside = match self.middle {
            Shape::Octagon { half, cut } => {
                let diagonal = 2 * half - cut - ax - az;
                if ax > half || az > half || diagonal < 0 {
                    return None;
                }
                ((half - ax).min(half - az) as f32).min(diagonal as f32 * 0.7)
            }
            Shape::Round { radius } => {
                let r = ((ax as f32).powi(4) + (az as f32).powi(4)).powf(0.25);
                if r > radius {
                    return None;
                }
                radius - r
            }
        };
        Some(inside)
    }

    /// The island of diamonds the column `(x, z)` is on, as the offset from its middle, and how
    /// far in from its edge.
    fn diamond_inside(&self, x: i32, z: i32) -> Option<([i32; 2], f32)> {
        self.diamond_islands().into_iter().find_map(|[cx, cz]| {
            let (dx, dz) = (x - cx, z - cz);
            let d = ((dx * dx + dz * dz) as f32).sqrt();
            (d <= self.diamond_radius).then_some(([dx, dz], self.diamond_radius - d))
        })
    }

    /// Whether the column `(x, z)` has the top of an island: a base, the middle or an island of
    /// diamonds. What a bridge goes to.
    pub fn ground(&self, x: i32, z: i32) -> bool {
        self.bases().iter().any(|base| base.holds(x, z))
            || self.middle_inside(x, z).is_some()
            || self.diamond_inside(x, z).is_some()
    }
}

/// A map laid out: every block by its cell in the world.
pub struct Built {
    cells: HashMap<[i32; 3], Block>,
}

impl Built {
    /// The block in the cell `at`, none for air.
    pub fn get(&self, at: [i32; 3]) -> Option<Block> {
        self.cells.get(&at).copied()
    }

    /// The name of the block in the cell `at`, none for air.
    pub fn name(&self, at: [i32; 3]) -> Option<&'static str> {
        self.get(at).map(|block| block.name)
    }

    fn set(&mut self, at: [i32; 3], block: Block) {
        self.cells.insert(at, block);
    }

    fn put(&mut self, at: [i32; 3], name: &'static str) {
        self.set(at, Block::new(name));
    }
}

/// The map `map` laid out, once: each map of [`MAPS`] is built at its first call and kept.
pub fn build(map: &MapDef) -> &'static Built {
    static BUILT: [OnceLock<Built>; 3] = [const { OnceLock::new() }; 3];
    let index = MAPS
        .iter()
        .position(|known| known == map)
        .expect("a map of MAPS");
    BUILT[index].get_or_init(|| lay(map))
}

/// The block of `map` in the cell `(x, y, z)` of the world, none for air.
pub fn cell(map: &MapDef, x: i32, y: i32, z: i32) -> Option<&'static str> {
    build(map).name([x, y, z])
}

/// The quarter of the column `(x, z)` turned into the quarter of positive x: the same column
/// for the four columns a quarter turn about the middle takes into each other, so that what is
/// drawn from it keeps the map's symmetry.
fn canon(mut x: i32, mut z: i32) -> (i32, i32) {
    for _ in 0..4 {
        if x > 0 && z >= 0 {
            break;
        }
        (x, z) = (-z, x);
    }
    (x, z)
}

/// A number of the column `(x, z)` and of `salt`, the same each time, and for the four columns
/// of a quarter turn.
fn hash(x: i32, z: i32, salt: u32) -> u32 {
    let (x, z) = canon(x, z);
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h
}

/// The underside of the column `(x, z)` of an island, `inside` blocks in from its edge: deeper
/// the farther in, ragged, its top layers of `sub`, its rock streaked, and here and there
/// something hanging from it.
fn underside(built: &mut Built, theme: &Theme, x: i32, z: i32, inside: f32) {
    let h = hash(x, z, 1);
    let depth = ((2.0 + inside * 1.3) as i32 + (h % 3) as i32).min(DEPTH);
    for d in 1..=depth {
        let streak = hash(x, z, 2 + (d / 3) as u32).is_multiple_of(5);
        let block = if d <= theme.sub_depth {
            theme.sub
        } else if streak {
            theme.rock2
        } else {
            theme.rock
        };
        built.put([x, SURFACE_Y - d, z], block);
    }
    if let Some(drip) = theme.drip {
        if h.is_multiple_of(7) && depth >= 3 {
            for k in 1..=1 + (h / 7 % 2) as i32 {
                built.put([x, SURFACE_Y - depth - k, z], drip);
            }
        }
    }
}

/// The top of a floor, `top` or `top2` here and there.
fn ground_block(theme: &Theme, x: i32, z: i32) -> &'static str {
    if hash(x, z, 3).is_multiple_of(5) {
        theme.top2
    } else {
        theme.top
    }
}

/// A flower of the theme for the column `(x, z)`, one in `one_in`, none on a map without.
fn flower(theme: &Theme, x: i32, z: i32, one_in: u32) -> Option<&'static str> {
    let h = hash(x, z, 4);
    (!theme.flora.is_empty() && h.is_multiple_of(one_in))
        .then(|| theme.flora[(h / one_in) as usize % theme.flora.len()])
}

/// Lays out `map`.
fn lay(map: &MapDef) -> Built {
    let mut built = Built {
        cells: HashMap::new(),
    };
    for (t, base) in map.bases().iter().enumerate() {
        lay_base(&mut built, map, base, &TEAMS[t]);
    }
    lay_middle(&mut built, map);
    for centre in map.diamond_islands() {
        lay_diamonds(&mut built, map, centre);
    }
    lay_gallery(&mut built, &map.theme);
    // the beds last, and their copies in the rock
    for (t, base) in map.bases().iter().enumerate() {
        let facing = base.bed_facing();
        for cells in [base.bed(), base.vault()] {
            for (half, at) in cells.into_iter().enumerate() {
                built.set(
                    at,
                    Block {
                        name: TEAMS[t].bed,
                        facing,
                        level: half as u8,
                    },
                );
            }
        }
    }
    for facing in [Facing::Front, Facing::Right, Facing::Back, Facing::Left] {
        built.set(ladder_vault(facing), Block::turned("ladder", facing));
    }
    built
}

/// Where a ladder turned `facing` (toward the wall it leans on) is kept, in the rock under the
/// middle: `world.set-block` lays a block unturned, so the gameplay lays a compact tower's
/// ladder by copying the one turned toward its wall (`world.copy`).
/// The four are a quarter turn apart, as the map turns into itself.
pub fn ladder_vault(facing: Facing) -> [i32; 3] {
    let [x, z] = match facing {
        Facing::Front => [2, 3],
        Facing::Right => [-3, 2],
        Facing::Back => [-2, -3],
        Facing::Left => [3, -2],
    };
    [x, SURFACE_Y - 8, z]
}

/// What lays a base: the cells of its frame, `level` over the top of the islands.
struct Stamp<'a> {
    built: &'a mut Built,
    base: Base,
}

impl Stamp<'_> {
    fn at(&self, a: i32, b: i32, level: i32) -> [i32; 3] {
        let [x, z] = self.base.at(a, b);
        [x, SURFACE_Y + level, z]
    }

    fn put(&mut self, a: i32, b: i32, level: i32, name: &'static str) {
        let at = self.at(a, b, level);
        self.built.put(at, name);
    }

    /// `name` turned toward the step `(da, db)` of the frame.
    fn turned(&mut self, a: i32, b: i32, level: i32, name: &'static str, da: i32, db: i32) {
        let at = self.at(a, b, level);
        let facing = Facing::toward(self.base.step(da, db));
        self.built.set(at, Block::turned(name, facing));
    }

    fn column(
        &mut self,
        a: i32,
        b: i32,
        levels: std::ops::RangeInclusive<i32>,
        name: &'static str,
    ) {
        for level in levels {
            self.put(a, b, level, name);
        }
    }
}

/// A base of `team` on its slot `base`: its island and all that stands on it.
fn lay_base(built: &mut Built, map: &MapDef, base: &Base, team: &Team) {
    let theme = &map.theme;
    for a in BASE_FRONT..=BASE_BACK {
        for b in -BASE_HALF..=BASE_HALF {
            if !Base::holds_local(a, b) {
                continue;
            }
            let [x, z] = base.at(a, b);
            let inside = (a - BASE_FRONT).min(BASE_BACK - a).min(BASE_HALF - b.abs());
            underside(built, theme, x, z, inside as f32);
            let forge = (a - FORGE_AT).abs() <= 1 && b.abs() <= 1;
            let nook = (BED_AT - 1..=BED_AT + 2).contains(&a) && b.abs() <= 3;
            let path = b.abs() <= 1 && (BASE_FRONT + 1..=-1).contains(&a) || a == 0 && b.abs() == 1;
            let top = if [a, b] == [FORGE_AT, 0] {
                FORGE_PAD
            } else if forge {
                theme.forge_floor
            } else if inside == 0 {
                team.concrete
            } else if [a, b] == [0, 0] {
                theme.trim
            } else if nook {
                theme.nook
            } else if path {
                theme.path
            } else {
                ground_block(theme, x, z)
            };
            built.put([x, SURFACE_Y, z], top);
        }
    }
    let mut s = Stamp { built, base: *base };
    spawn_arch(&mut s, theme, team);
    bed_nook(&mut s, theme, team);
    forge(&mut s, theme, team);
    stall(&mut s, theme, team, SHOP_AT);
    stall(&mut s, theme, team, UPGRADES_AT);
    kiosk(&mut s, map.style, theme);
    corners(&mut s, map.style, theme);
    // the team's chest and the ender chest, facing the way from the spawn to the stalls
    let [a, b] = crate::TEAM_CHEST_AT;
    s.turned(a, b, 1, crate::TEAM_CHEST, 0, -b.signum());
    let [a, b] = crate::ENDER_CHEST_AT;
    s.turned(a, b, 1, crate::ENDER_CHEST, 0, -b.signum());
}

/// Over the way from the spawn to the front: two pillars and a lintel of the team's colour,
/// its lanterns hanging and two banners on its front.
fn spawn_arch(s: &mut Stamp, theme: &Theme, team: &Team) {
    let a = -4;
    for b in [-3, 3] {
        s.column(a, b, 1..=3, theme.pillar);
        s.put(a, b, 4, theme.cap);
    }
    for b in -2..=2 {
        let block = if b == 0 { theme.trim } else { team.concrete };
        s.put(a, b, 4, block);
    }
    for b in [-2, 2] {
        s.put(a, b, 3, team.hanging);
    }
    for b in [-1, 1] {
        s.turned(a - 1, b, 4, team.banner, 1, 0);
    }
}

/// The nook of the bed: its floor (laid with the top), low walls at its sides between four
/// posts, a roof with eaves, banded with the team's colour, banners on its front posts and its
/// lanterns hanging under the eaves. The bed lies open from the spawn's side and the forge's,
/// and the cells around it and over it stay free for the wool that covers it.
fn bed_nook(s: &mut Stamp, theme: &Theme, team: &Team) {
    let (front, back) = (BED_AT - 1, BED_AT + 3);
    for a in [front, back] {
        for b in [-4, 4] {
            s.column(a, b, 1..=4, theme.pillar);
        }
    }
    for a in front + 1..back {
        for b in [-4, 4] {
            s.put(a, b, 1, theme.wall);
        }
    }
    // the roof: eaves of stairs around a roof, a band of the team's colour, a ridge
    for a in front..=back {
        for b in -4i32..=4 {
            let edge_a = a == front || a == back;
            let edge_b = b.abs() == 4;
            if edge_a && edge_b {
                s.put(a, b, 5, theme.cap);
            } else if edge_b {
                s.turned(a, b, 5, theme.stairs, 0, b.signum());
            } else if edge_a {
                s.turned(a, b, 5, theme.stairs, if a == front { -1 } else { 1 }, 0);
            } else {
                s.put(a, b, 5, theme.roof);
            }
        }
    }
    for a in front + 1..back {
        for b in -3i32..=3 {
            let band = a == front + 1 || a == back - 1 || b.abs() == 3;
            if band {
                s.put(a, b, 6, team.concrete);
            } else {
                s.put(a, b, 6, theme.roof_slab);
            }
        }
    }
    for b in [-3, 3] {
        s.put(front, b, 4, team.hanging);
    }
    for b in [-4, 4] {
        s.turned(front - 1, b, 3, team.banner, 1, 0);
    }
}

/// The forge: its floor and pad (laid with the top), four pillars around it, lanterns of the
/// team's colour on the front two and braziers on the back two, a slab between each pair, and a
/// chimney at the back edge.
fn forge(s: &mut Stamp, theme: &Theme, team: &Team) {
    for a in [FORGE_AT - 1, FORGE_AT + 1] {
        for b in [-2, 2] {
            s.column(a, b, 1..=3, theme.pillar);
        }
    }
    for b in [-2, 2] {
        s.put(FORGE_AT - 1, b, 4, team.lantern);
        s.put(FORGE_AT + 1, b, 4, theme.brazier);
        s.put(FORGE_AT, b, 4, theme.slab);
    }
    let back = FORGE_AT + 2;
    s.column(back, 0, 1..=4, theme.chimney);
    s.put(back, 0, 5, theme.brazier);
    for b in [-1, 1] {
        s.column(back, b, 1..=2, theme.chimney);
    }
}

/// A keeper's stall around `at` (the shopkeeper's `SHOP_AT`, the keeper of the upgrades'
/// `UPGRADES_AT`, across the spawn): a wall behind him two high with a window of the team's
/// colour, low walls beside him, open over them, posts at its corners (thin ones of the theme's
/// low wall at the front), a counter in front toward the base's middle, a roof over it all with
/// a ridge, so that he stays in it, is seen from the spawn and is traded with over the counter.
fn stall(s: &mut Stamp, theme: &Theme, team: &Team, at: [i32; 2]) {
    let [sa, sb] = at;
    // `db` toward the base's middle
    let toward = -sb.signum();
    for da in -1..=1 {
        for db in -1..=1 {
            let (a, b) = (sa + da, sb + db * toward);
            let post = da != 0 && db != 0;
            for level in 1..=2 {
                let block = match (da, db) {
                    // thin posts at the front, which hide him less
                    _ if post && db == 1 => Some(theme.wall),
                    _ if post => Some(theme.stall_post),
                    (0, -1) if level == 2 => Some(team.glass),
                    (0, 0) => None,
                    (0, 1) if level == 1 => Some(theme.stall),
                    (0, 1) => None,
                    // open at his sides over a low wall: he is seen from the spawn and lit
                    (_, 0) if level == 2 => None,
                    _ => Some(theme.stall),
                };
                if let Some(block) = block {
                    s.put(a, b, level, block);
                }
            }
            let edge = da != 0 || db != 0;
            let roof = if edge && db == 1 {
                team.concrete
            } else {
                theme.stall_roof
            };
            s.put(a, b, 3, roof);
        }
    }
    s.put(sa, sb, 4, theme.roof_slab);
    s.put(sa, sb - toward, 4, theme.roof_slab);
}

/// Where something of the theme stands: beside the bed's nook, on the side of the keeper of the
/// upgrades, a step in from the edge.
const KIOSK_AT: [i32; 2] = [BED_AT + 1, UPGRADES_AT[1] + 1];

/// Beside the bed's nook, something of the theme: a smith's hearth, a young apple tree, an ice
/// sculpture.
fn kiosk(s: &mut Stamp, style: Style, theme: &Theme) {
    let [a, b] = KIOSK_AT;
    match style {
        Style::Forge => {
            s.put(a, b, 1, "coal_block");
            s.put(a, b, 2, theme.brazier);
            for da in [-1, 1] {
                s.put(a + da, b, 1, "copper_block");
                s.put(a + da, b + 1, 1, theme.slab);
            }
        }
        // small: its crown keeps clear of the nook's walls
        Style::Orchard => {
            s.put(a, b, 1, "oak_log");
            s.put(a, b, 2, "oak_log");
            s.put(a, b, 3, "apple_leaves");
            for (da, db) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                s.put(a + da, b + db, 2, "apple_leaves");
            }
        }
        Style::Glacier => {
            s.column(a, b, 1..=2, "ice");
            s.put(a, b, 3, "frost_spike");
            for da in [-1, 1] {
                s.put(a + da, b, 1, "ice");
            }
            s.put(a, b + 1, 1, "snow");
        }
    }
}

/// The corners of a base: props of the theme at the back, a light on a post at the front, and
/// on the grass, flowers.
fn corners(s: &mut Stamp, style: Style, theme: &Theme) {
    for side in [-1, 1] {
        let b = 6 * side;
        // a light on a post at the front corner
        s.put(-5, b, 1, theme.pillar);
        s.put(-5, b, 2, theme.brazier);
        match style {
            Style::Forge => {
                s.put(BASE_BACK - 3, b, 1, "copper_block");
                s.put(BASE_BACK - 2, b, 1, "coal_block");
                s.put(BASE_BACK - 3, b - side, 1, theme.slab);
                s.put(BASE_BACK - 3, b, 2, theme.lantern);
            }
            Style::Orchard => {
                s.put(BASE_BACK - 2, b, 1, "apple_leaves");
                for (a, db) in [(BASE_BACK - 3, 0), (BASE_BACK - 3, -side), (-4, -side)] {
                    if let Some(flora) =
                        flower(theme, s.at(a, b + db, 1)[0], s.at(a, b + db, 1)[2], 1)
                    {
                        s.put(a, b + db, 1, flora);
                    }
                }
            }
            Style::Glacier => {
                s.put(BASE_BACK - 2, b, 1, "snow");
                s.put(BASE_BACK - 3, b, 1, "snow");
                s.put(BASE_BACK - 2, b, 2, "frost_spike");
            }
        }
    }
}

/// A small tree with its trunk from `at` up: three logs and a round crown of `leaves`.
fn tree(built: &mut Built, [x, y, z]: [i32; 3], leaves: &'static str) {
    for dy in 0..3 {
        built.put([x, y + dy, z], "oak_log");
    }
    for dy in 2..=4 {
        let reach: i32 = if dy == 4 { 1 } else { 2 };
        for dx in -reach..=reach {
            for dz in -reach..=reach {
                let corner = dx.abs() == reach && dz.abs() == reach;
                if corner || (dx, dz) == (0, 0) && dy < 3 {
                    continue;
                }
                built.put([x + dx, y + dy, z + dz], leaves);
            }
        }
    }
}

/// The middle island: its plaza, its dais and the crystal pad on it, the tower over it, and the
/// landmarks of its diagonals.
fn lay_middle(built: &mut Built, map: &MapDef) {
    let theme = &map.theme;
    let reach = 20;
    for x in -reach..=reach {
        for z in -reach..=reach {
            let Some(inside) = map.middle_inside(x, z) else {
                continue;
            };
            underside(built, theme, x, z, inside + 1.0);
            let ring = x.abs().max(z.abs());
            let top = if inside < 1.0 {
                theme.trim
            } else if ring == 6 || (x == 0 || z == 0) && ring > 6 {
                theme.path
            } else {
                ground_block(theme, x, z)
            };
            built.put([x, SURFACE_Y, z], top);
            // flowers on the grass, off the paths and the dais
            if top == theme.top && ring > 7 && inside >= 1.0 {
                if let Some(flora) = flower(theme, x, z, 9) {
                    built.put([x, SURFACE_Y + 1, z], flora);
                }
            }
        }
    }
    // the dais: two steps, the crystal pad on top
    for level in 1..=DAIS {
        let half = 6 - 2 * level;
        for x in -half..=half {
            for z in -half..=half {
                let at = [x, SURFACE_Y + level, z];
                let edge_x = x.abs() == half;
                let edge_z = z.abs() == half;
                let block = if edge_x && edge_z {
                    Block::new(theme.dais)
                } else if edge_x {
                    Block::turned(theme.dais_stairs, Facing::toward([x.signum(), 0]))
                } else if edge_z {
                    Block::turned(theme.dais_stairs, Facing::toward([0, z.signum()]))
                } else if level == DAIS && [x, z] == [0, 0] {
                    Block::new(CRYSTAL_PAD)
                } else {
                    Block::new(theme.dais)
                };
                built.set(at, block);
            }
        }
    }
    // the tower: four pillars on the first step, a stepped roof over the pad
    let top = 7;
    for x in [-3, 3] {
        for z in [-3, 3] {
            for level in 2..top {
                built.put([x, SURFACE_Y + level, z], theme.pillar);
            }
        }
    }
    for (step, half) in [(0, 3i32), (1, 2), (2, 1)] {
        let level = top + step;
        for x in -half..=half {
            for z in -half..=half {
                let (edge_x, edge_z) = (x.abs() == half, z.abs() == half);
                let at = [x, SURFACE_Y + level, z];
                if (edge_x && edge_z) || (step == 0 && (edge_x || edge_z)) {
                    built.put(at, theme.cap);
                } else if edge_x {
                    built.set(
                        at,
                        Block::turned(theme.stairs, Facing::toward([x.signum(), 0])),
                    );
                } else if edge_z {
                    built.set(
                        at,
                        Block::turned(theme.stairs, Facing::toward([0, z.signum()])),
                    );
                }
            }
        }
    }
    built.put([0, SURFACE_Y + top + 3, 0], theme.cap);
    built.put([0, SURFACE_Y + top + 4, 0], theme.brazier);
    for [x, z] in [[3, 0], [-3, 0], [0, 3], [0, -3]] {
        built.put([x, SURFACE_Y + top - 1, z], theme.hanging);
    }
    // the landmarks of the diagonals
    for [x, z] in [[8, 8], [-8, 8], [-8, -8], [8, -8]] {
        let y = SURFACE_Y + 1;
        match map.style {
            Style::Forge => {
                for level in 0..3 {
                    built.put([x, y + level, z], theme.pillar);
                }
                built.put([x, y + 3, z], theme.cap);
                built.put([x, y + 4, z], theme.brazier);
                for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                    built.set(
                        [x + dx, y, z + dz],
                        Block::turned(theme.stairs, Facing::toward([dx, dz])),
                    );
                }
            }
            Style::Orchard => tree(built, [x, y, z], "apple_leaves"),
            Style::Glacier => {
                for level in 0..4 {
                    built.put([x, y + level, z], "ice");
                }
                built.put([x, y + 4, z], "frost_spike");
                for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                    built.put([x + dx, y, z + dz], "ice");
                    built.put([x + dx, y + 1, z + dz], "frost_spike");
                }
            }
        }
    }
    // lamps along the paths to the sides
    for [x, z] in [[10, 0], [-10, 0], [0, 10], [0, -10]] {
        let y = SURFACE_Y + 1;
        built.put([x, y, z], theme.wall);
        built.put([x, y + 1, z], theme.lantern);
    }
}

/// An island of diamonds about `centre`: its pad in a ring of trim, four pillars of light
/// around it.
fn lay_diamonds(built: &mut Built, map: &MapDef, [cx, cz]: [i32; 2]) {
    let theme = &map.theme;
    let reach = map.diamond_radius.ceil() as i32;
    for dx in -reach..=reach {
        for dz in -reach..=reach {
            let (x, z) = (cx + dx, cz + dz);
            let Some((_, inside)) = map.diamond_inside(x, z) else {
                continue;
            };
            underside(built, theme, x, z, inside + 0.5);
            let d2 = dx * dx + dz * dz;
            let top = if d2 == 0 {
                DIAMOND_PAD
            } else if d2 <= 2 {
                theme.trim
            } else if inside < 1.0 {
                theme.path
            } else {
                ground_block(theme, x, z)
            };
            built.put([x, SURFACE_Y, z], top);
        }
    }
    for dx in [-2, 2] {
        for dz in [-2, 2] {
            let (x, z) = (cx + dx, cz + dz);
            built.put([x, SURFACE_Y + 1, z], theme.pillar);
            built.put([x, SURFACE_Y + 2, z], theme.pillar);
            built.put([x, SURFACE_Y + 3, z], theme.brazier);
        }
    }
}

/// The gallery: a little island over the middle, in the theme of the map, rather than a cage of
/// glass in the sky. Its floor is paved in a ring of trim, a window of glass at its heart over the
/// middle; its rail a low wall under two rows of glass between pillars, a lantern on each corner;
/// under it rock hangs as under the islands, open below the window. No roof: from the fight it
/// is one more island.
fn lay_gallery(built: &mut Built, theme: &Theme) {
    let half = GALLERY_HALF;
    for x in -half..=half {
        for z in -half..=half {
            let ring = x.abs().max(z.abs());
            let floor = match ring {
                0 | 1 => theme.glass,
                _ if ring == half => theme.trim,
                _ => theme.path,
            };
            built.put([x, GALLERY_Y, z], floor);
            if ring >= 2 {
                // deeper toward the window, ragged
                let depth = 1 + half - ring + (hash(x, z, 5) % 2) as i32;
                for d in 1..=depth {
                    let block = if d <= theme.sub_depth {
                        theme.sub
                    } else if hash(x, z, 6 + d as u32).is_multiple_of(4) {
                        theme.rock2
                    } else {
                        theme.rock
                    };
                    built.put([x, GALLERY_Y - d, z], block);
                }
            }
            if ring < half {
                continue;
            }
            if x.abs() == z.abs() || x == 0 || z == 0 {
                for level in 1..=3 {
                    built.put([x, GALLERY_Y + level, z], theme.pillar);
                }
                if x.abs() == z.abs() {
                    built.put([x, GALLERY_Y + 4, z], theme.lantern);
                }
            } else {
                built.put([x, GALLERY_Y + 1, z], theme.wall);
                built.put([x, GALLERY_Y + 2, z], theme.glass);
                built.put([x, GALLERY_Y + 3, z], theme.glass);
            }
        }
    }
}

/// The marks of the saved map of `map`, from its lowest corner: the gallery, the middle (the
/// crystal pad's drops), each island of diamonds (`diamond<k>`), and each slot's bed, spawn,
/// shopkeeper, keeper of the upgrades and forge (`bed<t>`, `spawn<t>`, `shop<t>`,
/// `upgrades<t>`, `forge<t>`).
pub fn marks(map: &MapDef) -> BTreeMap<String, [i32; 3]> {
    let local = |[x, y, z]: [i32; 3]| [x - MAP_AT[0], y - MAP_AT[1], z - MAP_AT[2]];
    let feet = |[x, y, z]: [f32; 3]| [x.floor() as i32, y as i32, z.floor() as i32];
    let mut marks = BTreeMap::new();
    marks.insert("middle".to_string(), local(feet(map.crystal_drop())));
    marks.insert("gallery".to_string(), local(feet(WAITING_SPAWN)));
    for (k, drop) in map.diamond_drops().into_iter().enumerate() {
        marks.insert(format!("diamond{k}"), local(feet(drop)));
    }
    for (t, base) in map.bases().iter().enumerate() {
        marks.insert(format!("bed{t}"), local(base.bed()[0]));
        marks.insert(format!("spawn{t}"), local(feet(base.spawn())));
        marks.insert(format!("shop{t}"), local(base.shop()));
        marks.insert(format!("upgrades{t}"), local(base.upgrades()));
        marks.insert(format!("forge{t}"), local(feet(base.forge())));
        marks.insert(format!("chest{t}"), local(base.team_chest()));
        marks.insert(format!("ender{t}"), local(base.ender_chest()));
    }
    marks
}

/// Every block of `map`, by its cell in the world, in the order of the saved map (x, then z,
/// then y).
pub fn cells(map: &MapDef) -> Vec<([i32; 3], Block)> {
    let built = build(map);
    let mut cells = Vec::new();
    for y in MAP_AT[1]..MAP_AT[1] + MAP_SIZE[1] {
        for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
            for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
                if let Some(block) = built.get([x, y, z]) {
                    cells.push(([x, y, z], block));
                }
            }
        }
    }
    cells
}

/// `map` as the saved map of the pack, `maps/<name>.ron` (`docs/MODS.md`, "Saved maps"): its
/// palette in the order of the first cell of each block, its cells in runs over x, then z, then
/// y, and its marks.
pub fn saved_map(map: &MapDef) -> String {
    let built = build(map);
    let mut palette: Vec<Block> = Vec::new();
    let mut runs: Vec<(u32, usize)> = Vec::new();
    for y in MAP_AT[1]..MAP_AT[1] + MAP_SIZE[1] {
        for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
            for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
                let index = built.get([x, y, z]).map_or(0, |block| {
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
    let mut text = format!(
        "// The map {} of Bed Wars, written by `common::maps::saved_map` (`UPDATE_MAP=1 cargo test\n\
         // -p common` in data/network/bedwars/mod), whose tests check that it is the map of `common`.\n(\n",
        map.name
    );
    text.push_str("    version: 1,\n");
    let [sx, sy, sz] = MAP_SIZE;
    text.push_str(&format!("    size: ({sx}, {sy}, {sz}),\n    palette: [\n"));
    for block in &palette {
        let name = block.name;
        let facing = block.facing.name();
        match (block.facing, block.level) {
            (Facing::Front, 0) => text.push_str(&format!("        (block: \"{name}\"),\n")),
            (_, 0) => text.push_str(&format!("        (block: \"{name}\", facing: {facing}),\n")),
            (_, level) => text.push_str(&format!(
                "        (block: \"{name}\", facing: {facing}, level: {level}),\n"
            )),
        }
    }
    text.push_str("    ],\n    marks: {\n");
    for (name, [x, y, z]) in marks(map) {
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
