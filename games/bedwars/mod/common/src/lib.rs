//! The maps and the rules of Bed Wars, shared by the pack's mod and its tests. Each map
//! ([`maps::MapDef`], [`maps::MAPS`]) has eight bases over the void around a middle island, two
//! on each side, each with its bed (two bedrolls of its team's colour) under a roofed nook, its
//! forge (iron and gold dropped on its pad) between pillars, and its shopkeeper in his stall;
//! four islands of diamonds on the diagonals, each with its shrine, and the crystals on a raised
//! dais under the tower of the middle. No bridge joins them: the players build their own. A glass
//! gallery high over the middle, the same on every map, where the players wait and come back
//! from a death. Each map is a saved map of the pack (`maps/<name>.ron`), which
//! [`maps::saved_map`] writes from [`maps::build`] and the tests check; the gameplay lays the
//! map of the round with the kit's `Arena` and puts it back before each round. Pure, with no
//! dependency but serde: tested natively.
//!
//! A round lays only the bases of the teams playing: team `t` holds the slot `t` of the map
//! ([`maps::MapDef::bases`]), whose first two face each other across the middle (a duel) and
//! whose first four make a square, whose first six turn into themselves by a half turn (six
//! teams of three); the gameplay takes the bases nobody holds away for the round.

use serde::{Deserialize, Serialize};

pub mod bots;
pub mod items;
pub mod maps;
pub mod presentation;

pub use maps::{Facing, MapDef, MAPS};

pub const TICKS_PER_SECOND: u64 = 20;

/// The top blocks of the islands: the players' feet are on `FEET_Y`.
pub const SURFACE_Y: i32 = 64;
pub const FEET_Y: f32 = (SURFACE_Y + 1) as f32;
/// A base, in its own frame (`a` out from the middle, `b` to its side): from `BASE_FRONT` (the
/// edge toward the middle) to `BASE_BACK`, and `BASE_HALF` to each side. The same on every map.
pub const BASE_FRONT: i32 = -7;
pub const BASE_BACK: i32 = 10;
pub const BASE_HALF: i32 = 8;
/// The deepest the islands hang under their top (the icicles of a map of ice a little deeper).
pub const DEPTH: i32 = 12;
/// Feet under this height fell into the void: a few blocks under the lowest bridge, so that a
/// fall kills within a second.
pub const FALL_Y: f32 = (SURFACE_Y - 16) as f32;
/// The lowest and the highest cells the players build in: no towers to the sky, no bridges
/// far under the islands.
pub const BUILD_LOW: i32 = SURFACE_Y - 10;
pub const BUILD_HIGH: i32 = SURFACE_Y + 16;

/// The box of every saved map: its lowest corner in the world and its size. The gameplay lays
/// the map of the round there, unturned; a map laid over another writes every cell of the box,
/// so it takes the other's place whole.
pub const MAP_AT: [i32; 3] = [-57, SURFACE_Y - 16, -57];
pub const MAP_SIZE: [i32; 3] = [115, 58, 115];

/// The gallery: a glass box over the middle, its floor at `GALLERY_Y`, `GALLERY_HALF` from the
/// origin each way, where the players wait and come back from a death, out of reach of the
/// fight. Near the origin, so that a client joining loads it at once; the same on every map, so
/// that the players waiting stay on it while the map changes.
pub const GALLERY_Y: i32 = 100;
pub const GALLERY_HALF: i32 = 5;
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, 0.5];

/// The blocks of the map that matter to the rules.
pub(crate) const FORGE_PAD: &str = "iron_block";
pub(crate) const DIAMOND_PAD: &str = "diamond_block";
pub(crate) const CRYSTAL_PAD: &str = "glowcrystal";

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

/// A team: its name (a key of the language files), its colour, its tag of the side panel (a
/// colour of the markup: there are seven, so two teams share one), and the blocks of its colour.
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
    pub hanging: &'static str,
    pub banner: &'static str,
}

/// The teams, in the order they take the slots of the bases: Braise and Givre first, as
/// everywhere, facing each other; Moss and Amethyst make the square of four; Garnet, Amber,
/// Pearl and Coral take the other base of each side.
pub const TEAMS: [Team; 8] = [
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
        hanging: "hanging_orange_lantern",
        banner: "orange_banner",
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
        hanging: "hanging_light_blue_lantern",
        banner: "light_blue_banner",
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
        hanging: "hanging_lime_lantern",
        banner: "lime_banner",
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
        hanging: "hanging_purple_lantern",
        banner: "purple_banner",
    },
    Team {
        name: "bedwars.team.garnet",
        colour: 0xE8344A,
        tag: "red",
        wool: "red_wool",
        clay: "red_terracotta",
        glass: "red_stained_glass",
        concrete: "red_concrete",
        // the red bedroll of the game is the bedroll itself
        bed: "bedroll",
        lantern: "red_lantern",
        hanging: "hanging_red_lantern",
        banner: "red_banner",
    },
    Team {
        name: "bedwars.team.amber",
        colour: 0xFFD23F,
        tag: "gold",
        wool: "yellow_wool",
        clay: "yellow_terracotta",
        glass: "yellow_stained_glass",
        concrete: "yellow_concrete",
        bed: "yellow_bedroll",
        lantern: "yellow_lantern",
        hanging: "hanging_yellow_lantern",
        banner: "yellow_banner",
    },
    Team {
        name: "bedwars.team.pearl",
        colour: 0xF2F2F2,
        tag: "white",
        // the white wool of the game is the wool itself
        wool: "wool",
        clay: "white_terracotta",
        glass: "white_stained_glass",
        concrete: "white_concrete",
        bed: "white_bedroll",
        lantern: "white_lantern",
        hanging: "hanging_white_lantern",
        banner: "white_banner",
    },
    Team {
        name: "bedwars.team.coral",
        colour: 0xFF7FB2,
        tag: "red",
        wool: "pink_wool",
        clay: "pink_terracotta",
        glass: "pink_stained_glass",
        concrete: "pink_concrete",
        bed: "pink_bedroll",
        lantern: "pink_lantern",
        hanging: "hanging_pink_lantern",
        banner: "pink_banner",
    },
];

/// A base: its middle, and the way out from the middle of the map (a unit along x or z).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Base {
    pub centre: [i32; 2],
    pub out: [i32; 2],
}

/// Where things stand in a base's frame: the bed (its foot, then its head, out from it), the
/// forge's pad, the shopkeeper (the item shop) and, across the spawn from him, the keeper of the
/// team upgrades. The spawn is the base's middle.
pub(crate) const BED_AT: i32 = 3;
pub(crate) const FORGE_AT: i32 = 8;
pub(crate) const SHOP_AT: [i32; 2] = [0, -6];
pub(crate) const UPGRADES_AT: [i32; 2] = [0, 6];
/// The team's chest and the ender chest, each at the end of the row of the buyers of a stall
/// on the side of the bed (`Base::in_booth`): beside the spawn, kept free of blocks and never
/// broken, out of the way to the counter.
pub(crate) const TEAM_CHEST_AT: [i32; 2] = [SHOP_AT[0] + 1, SHOP_AT[1] + 2];
pub(crate) const ENDER_CHEST_AT: [i32; 2] = [UPGRADES_AT[0] + 1, UPGRADES_AT[1] - 2];
/// The block of the team's chest, which its team shares (`world.set-chest-team`), and of the
/// ender chest, which opens each player's own.
pub const TEAM_CHEST: &str = "chest";
pub const ENDER_CHEST: &str = "ender_chest";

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

    /// The step in the world of the step `(da, db)` of its frame.
    pub fn step(&self, da: i32, db: i32) -> [i32; 2] {
        let side = [-self.out[1], self.out[0]];
        [
            da * self.out[0] + db * side[0],
            da * self.out[1] + db * side[1],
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
    /// toward (the middle), the head one step the other way.
    pub fn bed_facing(&self) -> Facing {
        Facing::toward(self.step(-1, 0))
    }

    /// The copy of its bed, its foot then its head, kept in the rock under it: `world.set-block`
    /// lays a block unturned, so the gameplay puts a bed back by copying it (`world.copy`),
    /// turned and whole.
    pub fn vault(&self) -> [[i32; 3]; 2] {
        self.bed().map(|[x, y, z]| [x, y - 5, z])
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

    /// The column of its forge's pad.
    pub fn forge_pad(&self) -> [i32; 2] {
        self.at(FORGE_AT, 0)
    }

    /// Where its forge drops the iron and the gold: over its pad.
    pub fn forge(&self) -> [f32; 3] {
        let [x, z] = self.forge_pad();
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
    pub fn in_stall(&self, cell: [i32; 3]) -> bool {
        self.in_booth(SHOP_AT, cell)
    }

    /// The cell the keeper of the team upgrades stands in, in his stall across the spawn from
    /// the shopkeeper's, and his feet.
    pub fn upgrades(&self) -> [i32; 3] {
        let [x, z] = self.at(UPGRADES_AT[0], UPGRADES_AT[1]);
        [x, SURFACE_Y + 1, z]
    }

    /// The cell of the team's chest, beside the spawn on the shopkeeper's side.
    pub fn team_chest(&self) -> [i32; 3] {
        let [x, z] = self.at(TEAM_CHEST_AT[0], TEAM_CHEST_AT[1]);
        [x, SURFACE_Y + 1, z]
    }

    /// The cell of the ender chest, beside the spawn on the side of the keeper of the upgrades.
    pub fn ender_chest(&self) -> [i32; 3] {
        let [x, z] = self.at(ENDER_CHEST_AT[0], ENDER_CHEST_AT[1]);
        [x, SURFACE_Y + 1, z]
    }

    pub fn upgrades_feet(&self) -> [f32; 3] {
        let [x, y, z] = self.upgrades();
        [x as f32 + 0.5, y as f32, z as f32 + 0.5]
    }

    /// Whether `cell` is in the stall of the keeper of the upgrades or in front of its counter,
    /// as [`Base::in_stall`].
    pub fn in_upgrades_stall(&self, cell: [i32; 3]) -> bool {
        self.in_booth(UPGRADES_AT, cell)
    }

    /// Whether `cell` is in the stall at `at` of the frame (its counter toward the spawn's row)
    /// or in the row of its buyers.
    fn in_booth(&self, at: [i32; 2], [x, y, z]: [i32; 3]) -> bool {
        let [a, b] = self.local(x, z);
        // toward the middle of the base: +b for a stall on its -b side
        let (da, db) = (a - at[0], (b - at[1]) * -at[1].signum());
        let level = y - SURFACE_Y;
        da.abs() <= 1
            && ((-1..=1).contains(&db) && (1..=3).contains(&level)
                || db == 2 && (1..=2).contains(&level))
    }

    /// Whether the cell `(a, b)` of its frame is on its island: its rectangle, the corners cut.
    pub fn holds_local(a: i32, b: i32) -> bool {
        let inside = (BASE_FRONT..=BASE_BACK).contains(&a) && b.abs() <= BASE_HALF;
        let corner = b.abs() >= BASE_HALF - 1 && (a <= BASE_FRONT + 1 || a >= BASE_BACK - 1);
        inside && !corner
    }

    /// Whether the column `(x, z)` is on the base.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        let [a, b] = self.local(x, z);
        Self::holds_local(a, b)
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
    /// holds the base: at most `REGION_CELLS`, as one `world.fill` writes.
    pub fn region(&self) -> ([i32; 3], [i32; 3]) {
        let corners = [
            self.at(BASE_FRONT, -BASE_HALF),
            self.at(BASE_BACK, BASE_HALF),
        ];
        let low = [
            corners[0][0].min(corners[1][0]),
            SURFACE_Y - DEPTH - 3,
            corners[0][1].min(corners[1][1]),
        ];
        let high = [
            corners[0][0].max(corners[1][0]),
            SURFACE_Y + 8,
            corners[0][1].max(corners[1][1]),
        ];
        (low, high)
    }
}

/// The most cells of a base's region: one `world.fill`.
pub const REGION_CELLS: i32 = 32_768;

/// How far in front of a base's edge its traps and its heal pool reach.
const BASE_REACH: i32 = 4;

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

/// Whether a block may not be placed in `cell` on the map `map`. Only what must stay free is:
/// the cell a player of a base comes back in and the one over it (so that nobody walls a spawn
/// in), the two cells over the pad of each generator (so that its drops stay reachable), and the
/// two stalls, the shopkeeper's and the keeper of the upgrades', from his cell to the counter and
/// the cells in front of it (so that he stays traded with and nobody builds in his place). The rest of the islands, the forge's sides
/// and the bed's included, is the players' to build on.
pub fn protected(map: &MapDef, [x, y, z]: [i32; 3]) -> bool {
    let column =
        |[cx, cz]: [i32; 2], feet: i32| [x, z] == [cx, cz] && (feet..=feet + 1).contains(&y);
    let ground = SURFACE_Y + 1;
    let crystal = map.crystal_drop()[1].floor() as i32;
    map.bases().iter().any(|base| {
        column(base.centre, ground)
            || column(base.forge_pad(), ground)
            || base.in_stall([x, y, z])
            || base.in_upgrades_stall([x, y, z])
    }) || map
        .diamond_islands()
        .into_iter()
        .any(|island| column(island, ground))
        || column([0, 0], crystal)
}

/// A box of cells, both corners included.
pub type CellBox = ([i32; 3], [i32; 3]);

/// The boxes of the cells [`protected`] holds on the map `map`: the two cells over the middle
/// of each base, over its forge's pad, over each pad of the islands and over the crystals' on
/// the dais, and each of the two stalls of a base (its 3 by 3 by 3 and the row of 3 by 2 before
/// its counter).
pub fn protected_boxes(map: &MapDef) -> Vec<CellBox> {
    let column = |[x, z]: [i32; 2], feet: i32| ([x, feet, z], [x, feet + 1, z]);
    let ground = SURFACE_Y + 1;
    let crystal = map.crystal_drop()[1].floor() as i32;
    // the box between the columns `from` and `to` of a base, from the ground `high` levels up
    let between = |base: &Base, from: [i32; 2], to: [i32; 2], high: i32| {
        let [ax, az] = base.at(from[0], from[1]);
        let [bx, bz] = base.at(to[0], to[1]);
        (
            [ax.min(bx), SURFACE_Y + 1, az.min(bz)],
            [ax.max(bx), SURFACE_Y + high, az.max(bz)],
        )
    };
    let mut boxes = Vec::new();
    for base in &map.bases() {
        boxes.push(column(base.centre, ground));
        boxes.push(column(base.forge_pad(), ground));
        for [a, b] in [SHOP_AT, UPGRADES_AT] {
            // the row of its buyers, toward the middle of the base
            let row = b - 2 * b.signum();
            boxes.push(between(base, [a - 1, b - 1], [a + 1, b + 1], 3));
            boxes.push(between(base, [a - 1, row], [a + 1, row], 2));
        }
    }
    boxes.extend(
        map.diamond_islands()
            .into_iter()
            .map(|island| column(island, ground)),
    );
    boxes.push(column([0, 0], crystal));
    boxes
}

/// The boxes a player of a round on the map `map` may build in (`players.set-build-zones`): the
/// [`build_zone`] but the [`protected`] cells. Its client then predicts a block placed there
/// refused, as the server refuses it, instead of drawing it until the server takes it back.
pub fn allowed_zones(map: &MapDef) -> Vec<CellBox> {
    // the tallest holes first: the zone splits into fewer pieces (101 on each map of eight
    // bases, against 131 in the order of `protected_boxes`)
    let mut holes = protected_boxes(map);
    holes.sort_by_key(|(low, high)| low[1] - high[1]);
    let mut zones = vec![build_zone()];
    for hole in holes {
        zones = zones
            .into_iter()
            .flat_map(|zone| subtract(zone, hole))
            .collect();
    }
    zones
}

/// `zone` but the cells of `hole`: the slabs of it below and above `hole`, then beside it along
/// x, then along z.
fn subtract(zone: CellBox, hole: CellBox) -> Vec<CellBox> {
    let (low, high) = zone;
    if (0..3).any(|axis| hole.1[axis] < low[axis] || hole.0[axis] > high[axis]) {
        return vec![zone];
    }
    let mut pieces = Vec::new();
    let mut rest = zone;
    for axis in [1, 0, 2] {
        if rest.0[axis] < hole.0[axis] {
            let mut piece = rest;
            piece.1[axis] = hole.0[axis] - 1;
            pieces.push(piece);
            rest.0[axis] = hole.0[axis];
        }
        if rest.1[axis] > hole.1[axis] {
            let mut piece = rest;
            piece.0[axis] = hole.1[axis] + 1;
            pieces.push(piece);
            rest.1[axis] = hole.1[axis];
        }
    }
    pieces
}

/// The blocks a blast (a fireball's) breaks, of those the players placed: wool, clay, wood and
/// ladders; never glass (blast-proof), copper plating, obsidian, nor a bed.
pub fn blast_breaks(block: &str) -> bool {
    block == "wool"
        || block.ends_with("_wool")
        || block.ends_with("_terracotta")
        || block == "oak_planks"
        || block == "ladder"
}

/// The id of the option of the waiting room that sets the players of a team: one (`solo`), two
/// (`duo`, the default), three (`trio`) or four (`squad`, the quatuor).
pub const TEAM_SIZE: &str = "team_size";
/// The id of the option of the waiting room that sets the map: `random` (the default) or the
/// name of a map ([`MapDef::name`]).
pub const MAP_OPTION: &str = "map";
pub const RANDOM_MAP: &str = "random";

/// The players of a team of the choice `choice` of [`TEAM_SIZE`]: one for `solo`, three for
/// `trio`, four for `squad`, else two.
pub fn per_team(choice: &str) -> usize {
    match choice {
        "solo" => 1,
        "trio" => 3,
        "squad" => 4,
        _ => 2,
    }
}

/// The teams a round takes at most with `per_team` players a team, each its island (its base):
/// the eight bases one or two a team, six three a team, four (a square) four a team.
pub fn max_teams(per_team: usize) -> usize {
    match per_team {
        0..=2 => TEAMS.len(),
        3 => 6,
        _ => 4,
    }
}

/// The players a round takes at most with `per_team` players a team: 8 solo, 16 duo, 18 trio,
/// 16 squad.
pub fn max_players(per_team: usize) -> usize {
    max_teams(per_team) * per_team.max(1)
}

/// The players a round waits for before its countdown runs, with `per_team` players a team: two
/// full teams (2 solo, 4 duo, 6 trio, 8 squad). The bots fill a round by default, and a room
/// whose players are all ready starts with fewer.
pub fn min_players(per_team: usize) -> usize {
    2 * per_team.max(1)
}

/// How a game is played, by the players at its start: how many teams, the duel's two first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub teams: usize,
    pub players: usize,
}

impl Mode {
    /// `players` in teams of `per_team` ([`per_team`]): as many teams as it takes to hold them,
    /// two at least (two players are a duel) and [`max_teams`] at most. One a team: two to eight
    /// alone. Two a team: 2 a duel, 3 two against one, then a team for each two (one alone when
    /// the count is odd), 15 and 16 eight teams. Three or four a team: two teams up to twice the
    /// size, then a team more for each three or four, up to six of three or four of four (a team
    /// short when the count is not a multiple).
    pub fn of(players: usize, per_team: usize) -> Self {
        let teams = players
            .div_ceil(per_team.max(1))
            .clamp(2, max_teams(per_team));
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

    /// The team of each player, in the order of arrival ([`Mode::team_of`]), which the kit
    /// changes to put the members of a group of the network together (`Ctx::party_teams`).
    pub fn usual(self) -> Vec<usize> {
        (0..self.players).map(|index| self.team_of(index)).collect()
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
    /// The dragons come (`items::dragons`), and `VOID_DELAY_SECS` later the void rises, a block
    /// every `VOID_RISE_SECS`, up the islands and over them: the last standing on the highest
    /// ground wins.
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
/// 9, the dragons come at 10:30, the void rises from 11:15 and has swallowed the islands by about
/// 12:06 and every tower by 12:57; the round ends at 13 at the latest.
pub const TIMELINE: [(u64, Event); 7] = [
    (150, Event::DiamondsII),
    (240, Event::CrystalsII),
    (330, Event::DiamondsIII),
    (420, Event::CrystalsIII),
    (540, Event::BedsGone),
    (630, Event::SuddenDeath),
    (780, Event::End),
];

/// The sudden death: `VOID_DELAY_SECS` after the dragons come, the void rises a block every
/// `VOID_RISE_SECS`, from `FALL_Y` up to `VOID_TOP`, over the highest block a player may place.
pub const VOID_DELAY_SECS: u64 = 45;
pub const VOID_RISE_SECS: u64 = 3;
pub const VOID_TOP: f32 = (BUILD_HIGH + 2) as f32;

/// The height under which feet fell into the void, `secs` into the round.
pub fn void_y(secs: u64) -> f32 {
    let start = TIMELINE
        .iter()
        .find(|&&(_, e)| e == Event::SuddenDeath)
        .map_or(u64::MAX, |&(at, _)| at + VOID_DELAY_SECS);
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

/// The tabs of the two shops: the item shop's, the quick buy first, then the team upgrades'
/// (`presentation::Counter`).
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
    Traps,
}

impl Tab {
    pub const ALL: [Tab; 9] = [
        Tab::Quick,
        Tab::Blocks,
        Tab::Melee,
        Tab::Armour,
        Tab::Tools,
        Tab::Ranged,
        Tab::Utility,
        Tab::Upgrades,
        Tab::Traps,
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
            Tab::Traps => "bedwars.tab.traps",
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
            Tab::Traps => "signal_lamp",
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
    // the wares of `items`
    DreamDefender,
    BedBug,
    MagicMilk,
    CompactTower,
    DragonBuff,
}

/// Every ware, in the order of their tabs.
pub const WARES: [Ware; 41] = [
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
    Ware::CompactTower,
    Ware::MagicMilk,
    Ware::BedBug,
    Ware::DreamDefender,
    Ware::Sharpness,
    Ware::Protection,
    Ware::Haste,
    Ware::Forge,
    Ware::HealPool,
    Ware::Alarm,
    Ware::Snare,
    Ware::Rally,
    Ware::DragonBuff,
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
    /// One more dragon of the team at the sudden death (`items::dragons`).
    #[serde(default)]
    pub dragon_buff: bool,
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
            DreamDefender | BedBug | MagicMilk | CompactTower => Tab::Utility,
            Sharpness | Protection | Haste | Forge | HealPool | DragonBuff => Tab::Upgrades,
            Alarm | Snare | Rally => Tab::Traps,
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
            DreamDefender => "bedwars.ware.dream_defender",
            BedBug => "bedwars.ware.bed_bug",
            MagicMilk => "bedwars.ware.magic_milk",
            CompactTower => "bedwars.ware.compact_tower",
            DragonBuff => "bedwars.ware.dragon_buff",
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
            DreamDefender | BedBug | MagicMilk | CompactTower | DragonBuff => {
                items::offer(self, holding, plain)
            }
        }
    }
}

/// The items of the throws: a fireball, a bridge egg (items of their own,
/// `assets/content/rustcraft/minigames.ron`), a rift pearl (the game's tide pearl: the game's rift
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
/// players placed (`blast_breaks`) within about 4 blocks, never a bed, and throws the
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

/// The side panel: the next event (its key, and the clock), the map (the key of its name), or
/// the void's height in its place once it rises, each team's bed and players, as Hypixel's (a
/// green tick while its bed stands, its players left in gold once it is broken, a red cross once
/// out; the viewer's team marked), and the viewer's kills, final kills and beds broken; lines
/// of the lang files. The pixel font has no ✔ nor ✘: the tick is a √, the cross a ×. With eight teams it is 15 lines, the
/// most a panel shows.
pub fn sidebar(
    next: Option<(&str, &str)>,
    void: Option<i32>,
    map: &str,
    rows: &[Row],
    counts: Option<[u32; 3]>,
) -> Vec<String> {
    let mut lines = Vec::new();
    match next {
        Some((event, clock)) => lines.push(lang("bedwars.sidebar.next", &[event, clock])),
        None => lines.push(lang("bedwars.sidebar.last_stand", &[])),
    }
    match void {
        Some(y) => lines.push(lang("bedwars.sidebar.void", &[&y.to_string()])),
        None => lines.push(lang("bedwars.sidebar.map", &[map])),
    }
    lines.push(String::new());
    for row in rows {
        let mark = if row.mine { ">" } else { " " };
        let you = if row.mine { "bedwars.sidebar.you" } else { "" };
        let state = match (row.players, row.bed) {
            (0, _) => "bedwars.sidebar.out".to_string(),
            (_, true) => "{green}\u{221a}{/}".to_string(),
            (n, false) => format!("{{gold}}{n}{{/}}"),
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

/// The scores the bar at the top of the screen shows at most (the kit's `hud::MAX_ENTRIES`).
pub const HUD_ENTRIES: usize = 6;

/// A team as the bar at the top sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HudTeam {
    pub players: usize,
    pub bed: bool,
    pub mine: bool,
}

/// A score of the bar at the top: a team, or a count of the teams still in the round or of the
/// beds still standing, of all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    Team(usize),
    TeamsLeft { left: usize, of: usize },
    BedsLeft { left: usize, of: usize },
}

/// The scores of the bar: every team while they fit (six); past it, the viewer's team first and
/// the teams still in the round while those fit, else the viewer's team, the teams left and the
/// beds standing.
pub fn hud_chips(teams: &[HudTeam]) -> Vec<Chip> {
    if teams.len() <= HUD_ENTRIES {
        return (0..teams.len()).map(Chip::Team).collect();
    }
    let mine = teams.iter().position(|team| team.mine);
    let mut chips: Vec<Chip> = mine.into_iter().map(Chip::Team).collect();
    let standing: Vec<usize> = (0..teams.len())
        .filter(|&t| Some(t) != mine && teams[t].players > 0)
        .collect();
    if chips.len() + standing.len() <= HUD_ENTRIES {
        chips.extend(standing.into_iter().map(Chip::Team));
        return chips;
    }
    chips.push(Chip::TeamsLeft {
        left: teams.iter().filter(|team| team.players > 0).count(),
        of: teams.len(),
    });
    chips.push(Chip::BedsLeft {
        left: teams.iter().filter(|team| team.bed).count(),
        of: teams.len(),
    });
    chips
}

#[cfg(test)]
mod tests;
