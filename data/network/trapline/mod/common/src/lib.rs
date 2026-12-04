//! The map and the rules of Trapline, shared by the pack's two mods. A corridor over the void
//! runs east along +x from a glass pen to a chequered finish, through four themed sections (the
//! Forge, the Frost, the Gardens, the Sanctum), each opened by a checkpoint under an arch. Its
//! floor holds trap plates of carved stone: the trapper, on a catwalk above the corridor behind
//! glass, aims at a plate and fires a trap of its deck on it (a right click with the trap's item),
//! paying embers that come back with time. Any trap fits any plate: it flashes its colours for a
//! moment, so that a runner reads which trap comes, then strikes. A runner has a dash and a ward
//! to beat them, two lanes to choose from in the Frost, and crystals off the way that take time
//! off its run. `worldgen` lays the map, `gameplay` plays the heats: both read these constants.
//! Pure, with no dependency: tested natively.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The height of the corridor's floor blocks: the runners' feet are on `FLOOR_TOP`.
pub const FLOOR_Y: i32 = 64;
pub const FLOOR_TOP: f32 = (FLOOR_Y + 1) as f32;
/// The corridor's length: x `0..LENGTH`, then the finish.
pub const LENGTH: i32 = 136;
/// The main corridor, z `-HALF_WIDTH..=HALF_WIDTH`.
pub const HALF_WIDTH: i32 = 1;
/// The start pen, x `PEN_X[0]..=PEN_X[1]`, closed toward the corridor by a glass gate until the
/// go.
pub const PEN_X: [i32; 2] = [-5, -1];
/// The finish: the line at `FINISH_X`, then a platform to `FINISH_END`.
pub const FINISH_X: i32 = LENGTH;
pub const FINISH_END: i32 = LENGTH + 5;
/// The checkpoints of a run, west edges on x: the pen, then the start of each section after the
/// first, a stripe of two blocks under an arch. A caught runner goes back to the last one it
/// passed.
pub const CHECKPOINTS: [i32; 4] = [PEN_X[0], 40, 80, 120];
/// The fork of the Frost: a junction, two lanes of three over the void on either side of the
/// main corridor's line, and a junction again.
pub const FORK_X: [i32; 2] = [44, 73];
pub const LANES_X: [i32; 2] = [46, 71];
pub const LANE_LEFT: [i32; 2] = [-4, -2];
pub const LANE_RIGHT: [i32; 2] = [2, 4];
/// The ford of the Gardens: stepping stones over the void, a jump from one to the next.
pub const FORD_STONES: [i32; 3] = [95, 97, 99];
pub const FORD_X: [i32; 2] = [94, 100];
/// The trapper's catwalk: its floor's blocks at `GALLERY_Y`, x `GALLERY_X[0]..=GALLERY_X[1]`,
/// z `GALLERY_Z[0]..=GALLERY_Z[1]`, its glass railing toward the corridor at `RAILING_Z`, two
/// blocks high, its back wall at `GALLERY_Z[1] + 1`, three blocks high.
pub const GALLERY_Y: i32 = FLOOR_Y + 6;
pub const GALLERY_X: [i32; 2] = [-7, FINISH_END + 1];
pub const GALLERY_Z: [i32; 2] = [8, 9];
pub const RAILING_Z: i32 = GALLERY_Z[0] - 1;
pub const WALL_HEIGHT: i32 = 3;
/// Feet under this height fell off the corridor.
pub const FALL_Y: f32 = (FLOOR_Y - 6) as f32;
/// Where the players wait for the round, on the start pen near the origin, facing the corridor.
pub const WAITING_SPAWN: [f32; 3] = [-2.5, FLOOR_TOP, 0.5];
/// Where the trapper starts, at the west end of the catwalk.
pub const TRAPPER_SPAWN: [f32; 3] = [-4.5, (GALLERY_Y + 1) as f32, 8.5];
/// The yaw facing east, along the corridor, as `players.teleport-facing` takes it.
pub const EAST_YAW: f32 = 270.0;
/// The yaw and pitch of the trapper as it starts: down the corridor at its first plates.
pub const TRAPPER_LOOK: [f32; 2] = [292.0, 20.0];
/// The height of a player's eyes over its feet, and the most a trapper aims at, in blocks.
pub const EYE_OVER_FEET: f32 = 1.7;
pub const AIM_RANGE: f32 = 48.0;
/// How far beside a plate an aim still takes it, in blocks.
pub const AIM_SLACK: f32 = 0.75;

pub const TICKS_PER_SECOND: u64 = 20;
/// How long a trap shows which it is before it strikes: a runner who reads it in time can stop,
/// jump, dash or ward.
pub const TELEGRAPH_TICKS: u64 = 16;
/// The ticks of a flash of the telegraph: its colours, then the plate, in turn.
pub const FLASH_TICKS: u64 = 4;
/// A fall within so long of a pit or a gust striking the plate the runner was on is the trap's
/// catch.
pub const CREDIT_TICKS: u64 = 60;
/// A catch within so long of another trap slowing or holding the same runner is a combo.
pub const COMBO_TICKS: u64 = 60;
/// What a combo gives back to the trapper.
pub const COMBO_EMBERS: u32 = 2;
/// How long a run may last; after it, the runner stops where it is.
pub const RUN_LIMIT_SECS: u64 = 60;
/// What a block short of the finish adds to a run that did not finish, past the limit.
pub const MISSING_MS_PER_BLOCK: u64 = 100;
/// What a crystal taken off the way takes off the run.
pub const SHARD_MS: u64 = 2000;
/// The countdown before the go, and the pause between two heats.
pub const COUNTDOWN_SECS: u64 = 3;
pub const PAUSE_SECS: u64 = 5;
/// The heats of a duel (each player runs twice, then traps twice); a sudden death of two more
/// heats when the totals are this close.
pub const DUEL_HEATS: usize = 4;
pub const SUDDEN_DEATH_MS: u64 = 1500;
/// The embers of the trapper: what it starts a heat with and holds at most, by leg (the first,
/// the second, the sudden death), and the ticks each one takes to come back.
pub const EMBERS_START: u32 = 4;
pub const EMBERS_MAX: [u32; 3] = [10, 12, 12];
pub const REGEN_TICKS: [u64; 3] = [30, 24, 20];
/// A hunt's trapper gets its embers back faster with more runners: this share of the ticks
/// less per runner past the first, down to `REGEN_MIN_TICKS`.
pub const REGEN_PER_RUNNER: f32 = 0.12;
pub const REGEN_MIN_TICKS: u64 = 14;
/// The grudge of a duel: the trapper slower on average than its runner gets an ember more
/// (start and most) for each `GRUDGE_MS_PER_EMBER` it trails by, `GRUDGE_MAX` at most.
pub const GRUDGE_MS_PER_EMBER: u64 = 2000;
pub const GRUDGE_MAX: u32 = 4;
/// The runner's dash: its speed along the look, its lift, and its recharge.
pub const DASH_SPEED: f32 = 11.0;
pub const DASH_LIFT: f32 = 6.5;
pub const DASH_COOLDOWN_TICKS: u32 = 70;
/// The runner's ward, one in each section: for this long, a trap that strikes the runner carries
/// it past its plate instead.
pub const WARD_TICKS: u64 = 30;
/// How long the frost slows a runner on it, refreshed while it stays, and how much.
pub const FROST_SLOW_TICKS: u32 = 30;
pub const FROST_SLOW_LEVEL: u8 = 3;
/// How fast a gust throws a runner, up and out of its lane, in blocks per second.
pub const GUST_UP: f32 = 9.0;
pub const GUST_OUT: f32 = 13.0;
/// A hunt's points: the finishers by their place, then one each, one more for a run nothing
/// caught; the trapper one a catch, one more a combo, and `CLEAN_SWEEP_POINTS` more when nobody
/// finishes.
pub const FINISH_POINTS: [u32; 5] = [5, 4, 3, 2, 1];
pub const LATE_FINISH_POINTS: u32 = 1;
pub const CLEAN_POINTS: u32 = 1;
pub const CATCH_POINTS: u32 = 1;
pub const COMBO_POINTS: u32 = 1;
pub const CLEAN_SWEEP_POINTS: u32 = 3;
/// The colours of Trapline: its runners' (Braise) and its trapper's (Givre).
pub const RUNNER_COLOUR: u32 = 0xFF6A1A;
pub const TRAPPER_COLOUR: u32 = 0x5FE1FF;
pub const EMBER_COLOUR: u32 = 0xFFC14D;

/// The blocks of the map, by name.
pub const PLATE_BLOCK: &str = "chiseled_stone";
pub const START_BLOCK: &str = "gold_block";
pub const CHECKPOINT_BLOCK: &str = "lime_wool";
pub const FINISH_BLOCKS: [&str; 2] = ["white_concrete", "black_concrete"];
pub const GLASS_BLOCK: &str = "glass";
pub const GALLERY_FLOOR_BLOCK: &str = "spruce_planks";
pub const LANTERN_BLOCK: &str = "lantern";
pub const SHARD_BLOCK: &str = "crystal_cluster";
pub const FIRE_BLOCK: &str = "fire";
pub const WALL_BLOCK: &str = "chiseled_slate";
/// The items of the trapper's deck, in the order of its hotbar, and the runner's.
pub const DASH_ITEM: &str = "feather";
pub const WARD_ITEM: &str = "ember_charm";

/// A section of the corridor, and its look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    /// The start of its key in the language files (`<key>` is its name).
    pub key: &'static str,
    /// Its x, `x[0]..x[1]`.
    pub x: [i32; 2],
    /// Its floor, its pillars, the cap of its pillars and the back wall of the catwalk over it.
    pub floor: &'static str,
    pub pillar: &'static str,
    pub cap: &'static str,
    pub wall: &'static str,
    /// The z of its pillars, on the far side from the catwalk.
    pub pillar_z: i32,
}

pub const SECTIONS: [Section; 4] = [
    Section {
        key: "trapline.section.forge",
        x: [0, CHECKPOINTS[1]],
        floor: "polished_basalt",
        pillar: "basalt",
        cap: "magma",
        wall: "polished_basalt",
        pillar_z: -6,
    },
    Section {
        key: "trapline.section.frost",
        x: [CHECKPOINTS[1], CHECKPOINTS[2]],
        floor: "polished_slate",
        pillar: "ice",
        cap: "light_blue_stained_glass",
        wall: "polished_slate",
        pillar_z: -8,
    },
    Section {
        key: "trapline.section.gardens",
        x: [CHECKPOINTS[2], CHECKPOINTS[3]],
        floor: "moss",
        pillar: "oak_log",
        cap: "oak_leaves",
        wall: "oak_planks",
        pillar_z: -6,
    },
    Section {
        key: "trapline.section.sanctum",
        x: [CHECKPOINTS[3], FINISH_X],
        floor: "polished_limestone",
        pillar: "chiseled_limestone",
        cap: "gold_block",
        wall: "polished_limestone",
        pillar_z: -6,
    },
];

/// The section of the corridor at `x` (the first before it, the last past it).
pub fn section_at(x: f32) -> usize {
    SECTIONS
        .iter()
        .rposition(|s| x >= s.x[0] as f32)
        .unwrap_or(0)
}

/// A trap of the trapper's deck.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// The plate opens under the runners.
    Pit,
    /// The plate burns: a runner standing on it is caught, one in the air is not.
    Flames,
    /// It throws the runners on it out of their lane, over the void.
    Gust,
    /// A wall rises across the plate for a while, and pushes back whoever stands in it.
    Gate,
    /// The plate freezes: it slows whoever walks on it, the time for another trap.
    Frost,
}

/// The deck, in the order of the trapper's hotbar.
pub const DECK: [Kind; 5] = [Kind::Pit, Kind::Flames, Kind::Gust, Kind::Gate, Kind::Frost];

impl Kind {
    /// Its place in `DECK`.
    pub fn index(self) -> usize {
        DECK.iter().position(|&k| k == self).unwrap_or(0)
    }

    /// The embers it costs.
    pub fn cost(self) -> u32 {
        match self {
            Kind::Pit | Kind::Gust => 4,
            Kind::Flames | Kind::Gate => 3,
            Kind::Frost => 2,
        }
    }

    /// The ticks from a firing to the next one of its kind.
    pub fn cooldown_ticks(self) -> u64 {
        match self {
            Kind::Frost => 60,
            Kind::Flames => 80,
            Kind::Pit => 100,
            Kind::Gust | Kind::Gate => 120,
        }
    }

    /// The ticks it strikes for, after its telegraph.
    pub fn active_ticks(self) -> u64 {
        match self {
            Kind::Pit => 30,
            Kind::Flames => 24,
            Kind::Gust => 8,
            Kind::Gate => 50,
            Kind::Frost => 40,
        }
    }

    /// The item of the trapper's hotbar that fires it.
    pub fn item(self) -> &'static str {
        match self {
            Kind::Pit => "spruce_trapdoor",
            Kind::Flames => "flint_and_steel",
            Kind::Gust => "ejector",
            Kind::Gate => WALL_BLOCK,
            Kind::Frost => "snowball",
        }
    }

    /// The two blocks its telegraph flashes, in a chequer on the plate: its colours, which tell
    /// the runners which trap comes.
    pub fn telegraph(self) -> [&'static str; 2] {
        match self {
            Kind::Pit => ["black_concrete", "orange_concrete"],
            Kind::Flames => ["red_concrete", "orange_concrete"],
            Kind::Gust => ["white_wool", "light_gray_wool"],
            Kind::Gate => ["yellow_concrete", "black_concrete"],
            Kind::Frost => ["light_blue_concrete", "white_concrete"],
        }
    }

    /// The block of the plate while it strikes (none: open); the gate's wall rises over it.
    pub fn struck_floor(self) -> Option<&'static str> {
        match self {
            Kind::Pit => None,
            Kind::Flames => Some("magma"),
            Kind::Gust => Some("white_wool"),
            Kind::Gate => Some(PLATE_BLOCK),
            Kind::Frost => Some("ice"),
        }
    }

    /// The sounds of its telegraph and of its strike.
    pub fn sounds(self) -> [&'static str; 2] {
        match self {
            Kind::Pit => ["combat/crossbow_load", "break/stone"],
            Kind::Flames => ["mob/cinderling/approach", "mob/ember_mother/attack"],
            Kind::Gust => ["mob/gust_owl/approach", "signal/ejector"],
            Kind::Gate => ["combat/crossbow_load", "signal/ram"],
            Kind::Frost => ["mob/frost_shard/cry1", "break/glass"],
        }
    }

    /// The start of the keys of its texts in the language files: `<key>` its name,
    /// `<key>.caught` what its catch tells the runner.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Pit => "trapline.trap.pit",
            Kind::Flames => "trapline.trap.flames",
            Kind::Gust => "trapline.trap.gust",
            Kind::Gate => "trapline.trap.gate",
            Kind::Frost => "trapline.trap.frost",
        }
    }

    /// Its short name in the side panel, which is in English.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Pit => "Pit",
            Kind::Flames => "Flames",
            Kind::Gust => "Gust",
            Kind::Gate => "Gate",
            Kind::Frost => "Frost",
        }
    }

    /// Whether a fall after it struck is its catch.
    pub fn throws(self) -> bool {
        matches!(self, Kind::Pit | Kind::Gust)
    }
}

/// A trap plate of the corridor: its floor, x `x[0]..=x[1]` and z `z[0]..=z[1]`, four blocks
/// long and as wide as its lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plate {
    pub x: [i32; 2],
    pub z: [i32; 2],
}

const MAIN: [i32; 2] = [-HALF_WIDTH, HALF_WIDTH];

const fn plate(x0: i32, z: [i32; 2]) -> Plate {
    Plate { x: [x0, x0 + 3], z }
}

/// The plates, west to east: four in the Forge, two in each lane of the Frost (not side by side,
/// so that the lanes differ), three in the Gardens around the ford, two in the Sanctum.
pub const PLATES: [Plate; 13] = [
    plate(6, MAIN),
    plate(14, MAIN),
    plate(22, MAIN),
    plate(30, MAIN),
    plate(49, LANE_LEFT),
    plate(54, LANE_RIGHT),
    plate(61, LANE_LEFT),
    plate(66, LANE_RIGHT),
    plate(86, MAIN),
    plate(104, MAIN),
    plate(112, MAIN),
    plate(124, MAIN),
    plate(130, MAIN),
];

impl Plate {
    /// The middle of its floor's top.
    pub fn centre(&self) -> [f32; 3] {
        [
            (self.x[0] + self.x[1] + 1) as f32 / 2.0,
            FLOOR_TOP,
            (self.z[0] + self.z[1] + 1) as f32 / 2.0,
        ]
    }

    /// Whether feet at `feet` are on its floor, or over it within a jump.
    pub fn holds(&self, [x, y, z]: [f32; 3]) -> bool {
        x >= self.x[0] as f32
            && x < (self.x[1] + 1) as f32
            && z >= self.z[0] as f32
            && z < (self.z[1] + 1) as f32
            && (FLOOR_TOP - 0.5..FLOOR_TOP + 2.5).contains(&y)
    }

    /// Whether feet at `feet` stand on its floor, not in the air over it: what flames burn.
    pub fn stands(&self, feet: [f32; 3]) -> bool {
        self.holds(feet) && feet[1] < FLOOR_TOP + 0.3
    }

    /// The cells of its floor.
    pub fn cells(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        (self.x[0]..=self.x[1])
            .flat_map(move |x| (self.z[0]..=self.z[1]).map(move |z| [x, FLOOR_Y, z]))
    }

    /// The cells over its floor that flames fill.
    pub fn fire_cells(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.cells().map(|[x, y, z]| [x, y + 1, z])
    }

    /// The x of its gate's wall: its two middle rows.
    pub fn wall_x(&self) -> [i32; 2] {
        [self.x[0] + 1, self.x[0] + 2]
    }

    /// The cells of its gate's wall, three high across its lane.
    pub fn wall_cells(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        let [x0, x1] = self.wall_x();
        (x0..=x1).flat_map(move |x| {
            (FLOOR_Y + 1..=FLOOR_Y + WALL_HEIGHT)
                .flat_map(move |y| (self.z[0]..=self.z[1]).map(move |z| [x, y, z]))
        })
    }

    /// Where its gate puts feet at `feet` that stand where its wall rises or before it: back
    /// before the plate. Feet past the wall stay.
    pub fn pushed_back(&self, [x, y, z]: [f32; 3]) -> Option<[f32; 3]> {
        (x < (self.wall_x()[1] + 1) as f32).then_some([self.x[0] as f32 - 0.7, y.max(FLOOR_TOP), z])
    }

    /// Where a ward carries a runner it strikes: past the plate, in the middle of its lane.
    pub fn exit(&self) -> [f32; 3] {
        let [_, _, z] = self.centre();
        [self.x[1] as f32 + 1.8, FLOOR_TOP, z]
    }

    /// The way its gust throws: up, and out of its lane, away from the main corridor's middle
    /// (the main corridor's toward -z).
    pub fn gust(&self) -> [f32; 3] {
        let side = if self.z[0] > 0 { 1.0 } else { -1.0 };
        [0.0, GUST_UP, side * GUST_OUT]
    }
}

/// The plate at which a trapper's eyes at `eye` looking along `look` (of length 1) aim: where
/// the look meets the floor's top, within `AIM_RANGE` and within `AIM_SLACK` of a plate, the
/// nearest plate to that point.
pub fn aim(eye: [f32; 3], look: [f32; 3]) -> Option<usize> {
    if look[1] >= -0.02 {
        return None;
    }
    let t = (FLOOR_TOP - eye[1]) / look[1];
    if !(0.0..=AIM_RANGE).contains(&t) {
        return None;
    }
    let hit = [eye[0] + look[0] * t, eye[2] + look[2] * t];
    PLATES
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let dx = (p.x[0] as f32 - hit[0])
                .max(hit[0] - (p.x[1] + 1) as f32)
                .max(0.0);
            let dz = (p.z[0] as f32 - hit[1])
                .max(hit[1] - (p.z[1] + 1) as f32)
                .max(0.0);
            (dx <= AIM_SLACK && dz <= AIM_SLACK).then_some((i, dx * dx + dz * dz))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Where a plate fired with `kind` at the tick `fired` is at the tick `now`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// At rest: it may be fired.
    Rest,
    /// It shows which trap comes: `lit`, its colours, else the plate, in turn.
    Telegraph { lit: bool },
    /// It strikes.
    Active,
}

pub fn phase(kind: Kind, fired: u64, now: u64) -> Phase {
    let since = now.saturating_sub(fired);
    if since < TELEGRAPH_TICKS {
        Phase::Telegraph {
            lit: (since / FLASH_TICKS).is_multiple_of(2),
        }
    } else if since < TELEGRAPH_TICKS + kind.active_ticks() {
        Phase::Active
    } else {
        Phase::Rest
    }
}

/// The block of the cell `[x, _, z]` of a plate telegraphing `kind`, `lit`: its colours in a
/// chequer, or the plate.
pub fn telegraph_block(kind: Kind, [x, _, z]: [i32; 3], lit: bool) -> &'static str {
    if lit {
        kind.telegraph()[(x + z).rem_euclid(2) as usize]
    } else {
        PLATE_BLOCK
    }
}

/// Whether a fall at the tick `fell` is the catch of a trap of `kind` that struck at `struck`.
pub fn credits(kind: Kind, struck: u64, fell: u64) -> bool {
    kind.throws() && fell >= struck && fell - struck <= CREDIT_TICKS
}

/// Whether a catch at `now` of a runner slowed or held last at `hit` is a combo.
pub fn combo(hit: Option<u64>, now: u64) -> bool {
    hit.is_some_and(|hit| now >= hit && now - hit <= COMBO_TICKS)
}

/// Whether `feet` fell off the corridor.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// The checkpoint a runner at `feet` passed last, an index of `CHECKPOINTS`.
pub fn checkpoint_at(feet: [f32; 3]) -> usize {
    CHECKPOINTS
        .iter()
        .rposition(|&x| feet[0] >= x as f32)
        .unwrap_or(0)
}

/// Where a runner starts again from the checkpoint `index`, facing east.
pub fn checkpoint_feet(index: usize) -> [f32; 3] {
    match index {
        0 => WAITING_SPAWN,
        _ => [CHECKPOINTS[index] as f32 + 1.0, FLOOR_TOP, 0.5],
    }
}

/// Whether `feet` crossed the finish line.
pub fn finished(feet: [f32; 3]) -> bool {
    feet[0] >= FINISH_X as f32 && feet[1] >= FLOOR_TOP - 0.5
}

/// The crystals off the way, each on a ledge across a gap from the corridor (the third a block
/// higher): the cell of the crystal.
pub const SHARDS: [[i32; 3]; 3] = [
    [19, FLOOR_Y + 1, -3],
    [57, FLOOR_Y + 1, -6],
    [109, FLOOR_Y + 2, -3],
];

/// Whether feet at `feet` take the crystal at `cell`.
pub fn takes_shard(cell: [i32; 3], feet: [f32; 3]) -> bool {
    let dx = feet[0] - (cell[0] as f32 + 0.5);
    let dz = feet[2] - (cell[2] as f32 + 0.5);
    dx * dx + dz * dz <= 1.0 && (feet[1] - cell[1] as f32).abs() < 1.2
}

/// The velocity of a dash along `look`: its level part at `DASH_SPEED`, east when the look is
/// straight up or down, and `DASH_LIFT` up.
pub fn dash(look: [f32; 3]) -> [f32; 3] {
    let length = (look[0] * look[0] + look[2] * look[2]).sqrt();
    let (x, z) = if length < 0.2 {
        (1.0, 0.0)
    } else {
        (look[0] / length, look[2] / length)
    };
    [x * DASH_SPEED, DASH_LIFT, z * DASH_SPEED]
}

/// Whether a cell is the corridor's walkable floor at x `x`, z `z`: the main corridor, the
/// junctions and lanes of the fork, the stones of the ford.
pub fn is_floor(x: i32, z: i32) -> bool {
    if !(0..LENGTH).contains(&x) {
        return false;
    }
    let main = (-HALF_WIDTH..=HALF_WIDTH).contains(&z);
    if (LANES_X[0]..=LANES_X[1]).contains(&x) {
        return (LANE_LEFT[0]..=LANE_LEFT[1]).contains(&z)
            || (LANE_RIGHT[0]..=LANE_RIGHT[1]).contains(&z);
    }
    if (FORK_X[0]..=FORK_X[1]).contains(&x) {
        return (LANE_LEFT[0]..=LANE_RIGHT[1]).contains(&z);
    }
    if (FORD_X[0]..=FORD_X[1]).contains(&x) {
        return main && FORD_STONES.contains(&x);
    }
    main
}

/// The x of the pillars of the sections: on the safe floor between the plates, out of the way
/// of a runner thrown from one, six blocks apart at least.
pub fn pillar_xs() -> Vec<i32> {
    let mut xs: Vec<i32> = Vec::new();
    for x in 2..LENGTH {
        let free = PLATES.iter().all(|p| x < p.x[0] - 1 || x > p.x[1] + 1)
            && SHARDS.iter().all(|s| (x - s[0]).abs() > 2)
            && CHECKPOINTS.iter().all(|&c| (x - c).abs() > 2);
        if free && xs.last().is_none_or(|&last| x - last >= 6) {
            xs.push(x);
        }
    }
    xs
}

/// The map: the pen and its gate, the corridor (its sections' floors, the plates, the
/// checkpoints and their arches, the fork, the ford), the crystals on their ledges, the pillars
/// with their lights, the finish and its arch, and the catwalk; by cell, its block's name.
pub fn map() -> BTreeMap<[i32; 3], &'static str> {
    let mut map = BTreeMap::new();
    let mut put = |at: [i32; 3], block: &'static str| {
        map.insert(at, block);
    };
    let wide = -HALF_WIDTH..=HALF_WIDTH;
    // the pen, its walls and its gate
    for x in PEN_X[0]..=PEN_X[1] {
        for z in wide.clone() {
            put([x, FLOOR_Y, z], START_BLOCK);
        }
        for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
            put([x, y, -HALF_WIDTH - 1], GLASS_BLOCK);
            put([x, y, HALF_WIDTH + 1], GLASS_BLOCK);
        }
    }
    for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
        for z in wide.clone() {
            put([PEN_X[0] - 1, y, z], GLASS_BLOCK);
        }
    }
    for at in start_gate() {
        put(at, GLASS_BLOCK);
    }
    // the corridor, by section
    for x in 0..LENGTH {
        let section = &SECTIONS[section_at(x as f32)];
        for z in LANE_LEFT[0]..=LANE_RIGHT[1] {
            if is_floor(x, z) {
                put([x, FLOOR_Y, z], section.floor);
            }
        }
    }
    for plate in &PLATES {
        for at in plate.cells() {
            put(at, PLATE_BLOCK);
        }
    }
    // the checkpoints, each under an arch of its section's pillars, a light under it
    for &x in &CHECKPOINTS[1..] {
        let section = &SECTIONS[section_at(x as f32)];
        for x in x..=x + 1 {
            for z in wide.clone() {
                put([x, FLOOR_Y, z], CHECKPOINT_BLOCK);
            }
        }
        for y in FLOOR_Y..=FLOOR_Y + 4 {
            put([x, y, -HALF_WIDTH - 1], section.pillar);
            put([x, y, HALF_WIDTH + 1], section.pillar);
        }
        for z in -HALF_WIDTH - 1..=HALF_WIDTH + 1 {
            put([x, FLOOR_Y + 5, z], section.cap);
        }
        put([x, FLOOR_Y + 6, 0], LANTERN_BLOCK);
    }
    // the crystals, each on its ledge across a gap
    for &[x, y, z] in &SHARDS {
        let section = &SECTIONS[section_at(x as f32)];
        for ledge in FLOOR_Y..y {
            put([x, ledge, z], section.pillar);
        }
        put([x, y, z], SHARD_BLOCK);
    }
    // the pillars on the far side, their caps and lights
    for x in pillar_xs() {
        let section = &SECTIONS[section_at(x as f32)];
        let z = section.pillar_z;
        for y in FLOOR_Y - 6..=FLOOR_Y + 3 {
            put([x, y, z], section.pillar);
        }
        put([x, FLOOR_Y + 4, z], section.cap);
        put([x, FLOOR_Y + 5, z], LANTERN_BLOCK);
    }
    // the finish, chequered, its rails of glass and its arch of gold
    for x in FINISH_X..=FINISH_END {
        for z in -HALF_WIDTH - 1..=HALF_WIDTH + 1 {
            put(
                [x, FLOOR_Y, z],
                FINISH_BLOCKS[(x + z).rem_euclid(2) as usize],
            );
        }
        for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
            put([x, y, -HALF_WIDTH - 2], GLASS_BLOCK);
            put([x, y, HALF_WIDTH + 2], GLASS_BLOCK);
        }
    }
    for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
        for z in -HALF_WIDTH - 1..=HALF_WIDTH + 1 {
            put([FINISH_END + 1, y, z], GLASS_BLOCK);
        }
    }
    for y in FLOOR_Y..=FLOOR_Y + 5 {
        put([FINISH_X, y, -HALF_WIDTH - 2], START_BLOCK);
        put([FINISH_X, y, HALF_WIDTH + 2], START_BLOCK);
    }
    for z in -HALF_WIDTH - 2..=HALF_WIDTH + 2 {
        put([FINISH_X, FLOOR_Y + 6, z], START_BLOCK);
    }
    put([FINISH_X, FLOOR_Y + 7, 0], LANTERN_BLOCK);
    // the catwalk: its floor, its railing, its back wall with lights, its ends
    for x in GALLERY_X[0]..=GALLERY_X[1] {
        let wall = SECTIONS[section_at(x as f32)].wall;
        for z in GALLERY_Z[0]..=GALLERY_Z[1] {
            put([x, GALLERY_Y, z], GALLERY_FLOOR_BLOCK);
        }
        for y in GALLERY_Y + 1..=GALLERY_Y + 2 {
            put([x, y, RAILING_Z], GLASS_BLOCK);
        }
        for y in GALLERY_Y + 1..=GALLERY_Y + WALL_HEIGHT {
            put([x, y, GALLERY_Z[1] + 1], wall);
        }
        if x.rem_euclid(8) == 0 {
            put(
                [x, GALLERY_Y + WALL_HEIGHT + 1, GALLERY_Z[1] + 1],
                LANTERN_BLOCK,
            );
        }
    }
    for y in GALLERY_Y + 1..=GALLERY_Y + WALL_HEIGHT {
        for z in GALLERY_Z[0]..=GALLERY_Z[1] {
            put([GALLERY_X[0] - 1, y, z], SECTIONS[0].wall);
            put([GALLERY_X[1] + 1, y, z], SECTIONS[3].wall);
        }
    }
    map
}

/// The glass of the pen's gate, across the corridor's start, gone from the go to the heat's
/// end.
pub fn start_gate() -> impl Iterator<Item = [i32; 3]> {
    (FLOOR_Y + 1..=FLOOR_Y + 2)
        .flat_map(|y| (-HALF_WIDTH..=HALF_WIDTH).map(move |z| [PEN_X[1] + 1, y, z]))
}

/// The box that holds the map, its corners, and room over it for the flames and the walls.
pub fn region() -> ([i32; 3], [i32; 3]) {
    let map = map();
    let mut min = [i32::MAX; 3];
    let mut max = [i32::MIN; 3];
    for at in map.keys() {
        for i in 0..3 {
            min[i] = min[i].min(at[i]);
            max[i] = max[i].max(at[i]);
        }
    }
    (min, max)
}

/// The kind of game a number of players plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mode {
    /// Two: one runs, the other traps, the roles swapping each heat; the lower total of the runs
    /// wins, a sudden death when they are close.
    #[default]
    Duel,
    /// Three to eight: one traps, the others race; each player traps one heat.
    Hunt,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        if players <= 2 {
            Mode::Duel
        } else {
            Mode::Hunt
        }
    }

    /// The heats of a game of `players`, before any sudden death.
    pub fn heats(self, players: usize) -> usize {
        match self {
            Mode::Duel => DUEL_HEATS,
            Mode::Hunt => players,
        }
    }
}

/// The trapper of the heat `heat` of a game of `players`, by the players' order: in a duel the
/// second first, then in turn; in a hunt each in its order.
pub fn trapper_of(mode: Mode, heat: usize, players: usize) -> usize {
    match mode {
        Mode::Duel => (heat + 1) % 2,
        Mode::Hunt => heat % players.max(1),
    }
}

/// The leg of the heat `heat` of `heats`: 0 the first half, 1 the second, 2 the sudden death.
pub fn leg(heat: usize, heats: usize) -> usize {
    if heat >= heats {
        2
    } else if heat * 2 >= heats {
        1
    } else {
        0
    }
}

/// The ticks an ember takes to come back in the leg `leg`, with `runners` racing.
pub fn regen_ticks(leg: usize, runners: usize) -> u64 {
    let base = REGEN_TICKS[leg.min(2)] as f32;
    let faster = 1.0 + REGEN_PER_RUNNER * runners.saturating_sub(1) as f32;
    ((base / faster).round() as u64).max(REGEN_MIN_TICKS)
}

/// The embers a duel's trapper gets more for its grudge: its runs' average `trapper_ms` against
/// its runner's `runner_ms`, when both ran.
pub fn grudge(trapper_ms: Option<u64>, runner_ms: Option<u64>) -> u32 {
    match (trapper_ms, runner_ms) {
        (Some(t), Some(r)) if t > r => {
            ((t - r) / GRUDGE_MS_PER_EMBER).min(GRUDGE_MAX as u64) as u32
        }
        _ => 0,
    }
}

/// The average of `runs`, none when there is none.
pub fn average(runs: &[u64]) -> Option<u64> {
    (!runs.is_empty()).then(|| runs.iter().sum::<u64>() / runs.len() as u64)
}

/// Whether a duel whose runs total `totals` goes to a sudden death.
pub fn sudden_death(totals: [u64; 2]) -> bool {
    totals[0].abs_diff(totals[1]) <= SUDDEN_DEATH_MS
}

/// The time a run counts for: its own, or the limit and what it was short of the finish; less
/// what its crystals took off.
pub fn run_ms(time: Option<u64>, progress: f32, shards: u32) -> u64 {
    let ms = match time {
        Some(ms) => ms,
        None => {
            let missing = (FINISH_X as f32 - progress).max(0.0).ceil() as u64;
            RUN_LIMIT_SECS * 1000 + missing * MISSING_MS_PER_BLOCK
        }
    };
    ms.saturating_sub(u64::from(shards) * SHARD_MS)
}

/// The winner of a duel: by the sudden death's runs when there was one, else by the totals; the
/// lower; none at a tie.
pub fn duel_winner(totals: [u64; 2], finals: Option<[u64; 2]>) -> Option<usize> {
    let [a, b] = finals.unwrap_or(totals);
    match a.cmp(&b) {
        std::cmp::Ordering::Less => Some(0),
        std::cmp::Ordering::Greater => Some(1),
        std::cmp::Ordering::Equal => None,
    }
}

/// The points of a hunt's finisher, by its place from 0, and whether nothing caught it.
pub fn finish_points(place: usize, clean: bool) -> u32 {
    FINISH_POINTS
        .get(place)
        .copied()
        .unwrap_or(LATE_FINISH_POINTS)
        + if clean { CLEAN_POINTS } else { 0 }
}

/// The points of a hunt's trapper for a heat of `catches` and `combos` where `finishers`
/// finished.
pub fn trapper_points(catches: u32, combos: u32, finishers: usize) -> u32 {
    catches * CATCH_POINTS
        + combos * COMBO_POINTS
        + if finishers == 0 {
            CLEAN_SWEEP_POINTS
        } else {
            0
        }
}

/// The placements by `keys`, the greatest first, ties sharing their place.
pub fn placements(keys: &[(u32, i64)]) -> Vec<u32> {
    keys.iter()
        .map(|key| 1 + keys.iter().filter(|other| *other > key).count() as u32)
        .collect()
}

/// A time of `ms` as the side panel and the chat show it: `0:41.2`.
pub fn time(ms: u64) -> String {
    let tenths = ms / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// A player's line of the side panel: its name, the total of its runs (a duel) or its points
/// (a hunt), and its role this heat.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub total_ms: u64,
    pub points: u32,
    pub trapper: bool,
}

/// What the side panel tells of the trapper's deck: its embers, and each trap ready, too dear
/// or recharging (the ticks left).
#[derive(Clone, Debug)]
pub struct Deck {
    pub embers: u32,
    pub max: u32,
    pub recharging: [u64; DECK.len()],
}

/// The side panel: the heat and its leg, each player (the viewer marked, the trapper's role),
/// then the trapper's embers and deck, two traps a line, which both sides read.
pub fn sidebar(
    mode: Mode,
    heat: usize,
    heats: usize,
    rows: &[Row],
    viewer: Option<usize>,
    deck: &Deck,
) -> Vec<String> {
    let title = match leg(heat, heats) {
        2 => "Sudden death".to_string(),
        leg => format!("Heat {}/{} - leg {}", heat + 1, heats, leg + 1),
    };
    let mut lines = vec![title, String::new()];
    for (i, row) in rows.iter().enumerate() {
        let mark = if Some(i) == viewer { "> " } else { "" };
        let (colour, role) = if row.trapper {
            ("{frost}", " (traps)")
        } else {
            ("{ember}", "")
        };
        let value = match mode {
            Mode::Duel => time(row.total_ms),
            Mode::Hunt => row.points.to_string(),
        };
        lines.push(format!("{mark}{colour}{}{{/}}{role}: {value}", row.name));
    }
    lines.push(String::new());
    lines.push(format!("{{gold}}Embers {}/{}{{/}}", deck.embers, deck.max));
    let traps: Vec<String> = DECK
        .iter()
        .map(|&kind| {
            let left = deck.recharging[kind.index()];
            if left > 0 {
                let secs = left.div_ceil(TICKS_PER_SECOND);
                format!("{{grey}}{} {}s{{/}}", kind.label(), secs)
            } else if kind.cost() > deck.embers {
                format!("{{red}}{} {}{{/}}", kind.label(), kind.cost())
            } else {
                format!("{{green}}{} {}{{/}}", kind.label(), kind.cost())
            }
        })
        .collect();
    for pair in traps.chunks(2) {
        lines.push(pair.join("  "));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sprinting jump's reach, in blocks: 6.5 blocks a second for the 0.58 s of a jump.
    const SPRINT_JUMP: f32 = 3.7;

    #[test]
    fn the_plates_lie_on_the_floor_apart_from_each_other_the_checkpoints_and_the_ford() {
        for plate in &PLATES {
            assert_eq!(plate.x[1] - plate.x[0], 3, "{plate:?}");
            for at in plate.cells() {
                assert!(is_floor(at[0], at[2]), "{plate:?} at {at:?}");
            }
            for &x in &CHECKPOINTS[1..] {
                assert!(plate.x[1] < x - 2 || plate.x[0] > x + 3, "{plate:?} by {x}");
            }
            assert!(plate.x[1] < FORD_X[0] - 2 || plate.x[0] > FORD_X[1] + 2);
            assert!(plate.x[0] >= 4 && plate.x[1] < LENGTH - 2);
        }
        for (i, a) in PLATES.iter().enumerate() {
            for b in &PLATES[i + 1..] {
                let apart_x = a.x[1] + 2 <= b.x[0] || b.x[1] + 2 <= a.x[0];
                let apart_z = a.z[1] < b.z[0] || b.z[1] < a.z[0];
                assert!(apart_x || apart_z, "{a:?} {b:?}");
            }
        }
        // each lane of the fork has two plates, not side by side with the other's
        for lane in [LANE_LEFT, LANE_RIGHT] {
            assert_eq!(PLATES.iter().filter(|p| p.z == lane).count(), 2);
        }
        let (left, right): (Vec<&Plate>, Vec<&Plate>) = PLATES
            .iter()
            .filter(|p| p.z != MAIN)
            .partition(|p| p.z == LANE_LEFT);
        for l in &left {
            for r in &right {
                assert!(l.x[1] < r.x[0] || r.x[1] < l.x[0], "{l:?} {r:?}");
            }
        }
    }

    #[test]
    fn the_corridor_is_whole_from_the_pen_to_the_finish_and_open_over_the_void() {
        let map = map();
        for x in 0..LENGTH {
            let floor: Vec<i32> = (LANE_LEFT[0]..=LANE_RIGHT[1])
                .filter(|&z| is_floor(x, z))
                .collect();
            if (FORD_X[0]..=FORD_X[1]).contains(&x) && !FORD_STONES.contains(&x) {
                // a gap of the ford is one block, a sprint jumps it
                continue;
            }
            assert!(!floor.is_empty(), "floor at {x}");
            for z in floor {
                assert!(map.contains_key(&[x, FLOOR_Y, z]), "floor at {x} {z}");
                for y in FLOOR_Y + 1..=FLOOR_Y + 3 {
                    let gate = x == PEN_X[1] + 1 && y <= FLOOR_Y + 2;
                    assert!(gate || !map.contains_key(&[x, y, z]), "open at {x} {y} {z}");
                }
                assert!(
                    !map.contains_key(&[x, FLOOR_Y - 1, z]),
                    "void under {x} {z}"
                );
            }
        }
        // the ford: one-block gaps between its stones, each crossed by a sprinting jump
        let mut last = FORD_X[0] - 1;
        for &stone in FORD_STONES.iter().chain([FORD_X[1] + 1].iter()) {
            assert!(
                ((stone - last - 1) as f32) < SPRINT_JUMP,
                "{last} to {stone}"
            );
            assert!(map.contains_key(&[stone, FLOOR_Y, 0]));
            last = stone;
        }
        // the fork: both lanes reach both junctions
        for lane in [LANE_LEFT, LANE_RIGHT] {
            for x in FORK_X[0]..=FORK_X[1] {
                assert!(is_floor(x, lane[0]) && is_floor(x, lane[1]), "{x} {lane:?}");
            }
        }
        assert!(!is_floor(LANES_X[0] + 3, 0), "the void between the lanes");
    }

    #[test]
    fn the_catwalk_overlooks_the_corridor_out_of_the_runners_reach() {
        let map = map();
        // a jump of a block and a quarter reaches nothing of it from the corridor
        assert!(GALLERY_Y - FLOOR_Y >= 5);
        assert!(RAILING_Z - LANE_RIGHT[1] >= 3);
        for x in GALLERY_X[0]..=GALLERY_X[1] {
            for z in GALLERY_Z[0]..=GALLERY_Z[1] {
                assert_eq!(map.get(&[x, GALLERY_Y, z]), Some(&GALLERY_FLOOR_BLOCK));
                // nothing under it: a gust out of the right lane passes under it
                for y in FLOOR_Y - 8..GALLERY_Y {
                    assert!(
                        !map.contains_key(&[x, y, z]),
                        "under the catwalk {x} {y} {z}"
                    );
                }
            }
            assert_eq!(map.get(&[x, GALLERY_Y + 2, RAILING_Z]), Some(&GLASS_BLOCK));
        }
        let [tx, ty, tz] = TRAPPER_SPAWN;
        assert_eq!(
            map.get(&[tx.floor() as i32, ty as i32 - 1, tz.floor() as i32]),
            Some(&GALLERY_FLOOR_BLOCK)
        );
    }

    #[test]
    fn the_trapper_aims_at_each_plate_from_the_catwalk_above_it_or_ahead() {
        for (i, plate) in PLATES.iter().enumerate() {
            let [cx, cy, cz] = plate.centre();
            for back in [0.0, 6.0, 14.0] {
                let eye = [cx - back, GALLERY_Y as f32 + 1.0 + EYE_OVER_FEET, 8.5];
                let d = [cx - eye[0], cy - eye[1], cz - eye[2]];
                let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let look = [d[0] / n, d[1] / n, d[2] / n];
                assert_eq!(aim(eye, look), Some(i), "plate {i} from {back} back");
            }
        }
        // the sky, the catwalk's floor and the void far off are no plate
        let eye = [10.0, 72.7, 8.5];
        assert_eq!(aim(eye, [1.0, 0.0, 0.0]), None);
        assert_eq!(aim(eye, [0.0, 1.0, 0.0]), None);
        assert_eq!(aim(eye, [0.0, -0.6, 0.8]), None);
        assert_eq!(aim(eye, [0.0, -0.1, -0.995]), None, "past the range");
        // a near miss still takes the plate
        let [cx, _, _] = PLATES[0].centre();
        let at = [PLATES[0].x[1] as f32 + 1.5, FLOOR_TOP, 0.5];
        let eye = [cx, 72.7, 8.5];
        let d = [at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]];
        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert_eq!(aim(eye, [d[0] / n, d[1] / n, d[2] / n]), Some(0));
        // as it starts, the trapper looks at its first plates
        let [yaw, pitch] = TRAPPER_LOOK.map(f32::to_radians);
        let look = [
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            -yaw.cos() * pitch.cos(),
        ];
        let [tx, ty, tz] = TRAPPER_SPAWN;
        assert!(matches!(
            aim([tx, ty + EYE_OVER_FEET, tz], look),
            Some(0..=2)
        ));
    }

    #[test]
    fn a_trap_telegraphs_in_its_colours_then_strikes_then_rests() {
        for kind in DECK {
            assert_eq!(phase(kind, 100, 100), Phase::Telegraph { lit: true });
            assert_eq!(
                phase(kind, 100, 100 + FLASH_TICKS),
                Phase::Telegraph { lit: false }
            );
            assert_eq!(phase(kind, 100, 100 + TELEGRAPH_TICKS), Phase::Active);
            let rest = 100 + TELEGRAPH_TICKS + kind.active_ticks();
            assert_eq!(phase(kind, 100, rest - 1), Phase::Active);
            assert_eq!(phase(kind, 100, rest), Phase::Rest);
            // it recharges at least as long as it is busy: a plate is free when its kind is
            assert!(kind.cooldown_ticks() >= TELEGRAPH_TICKS + kind.active_ticks());
            assert!(kind.cost() >= 2 && kind.cost() <= EMBERS_MAX[0] / 2);
            // the colours of each trap differ from every other's
            for other in DECK {
                if other != kind {
                    assert_ne!(kind.telegraph(), other.telegraph());
                }
            }
            assert_eq!(telegraph_block(kind, [0, FLOOR_Y, 0], false), PLATE_BLOCK);
            assert_eq!(
                telegraph_block(kind, [0, FLOOR_Y, 0], true),
                kind.telegraph()[0]
            );
            assert_eq!(
                telegraph_block(kind, [1, FLOOR_Y, 0], true),
                kind.telegraph()[1]
            );
            assert_eq!(DECK[kind.index()], kind);
        }
        // a runner who sees it fire a step before it can stop: the telegraph lasts longer than
        // a sprint takes to cross a plate
        assert!(TELEGRAPH_TICKS as f32 / TICKS_PER_SECOND as f32 * 6.5 > 4.0);
    }

    #[test]
    fn flames_burn_the_floor_a_gate_pushes_back_gusts_throw_out_and_falls_are_credited() {
        let flames = PLATES[3];
        assert!(flames.stands([31.5, FLOOR_TOP, 0.5]));
        assert!(!flames.stands([31.5, FLOOR_TOP + 0.8, 0.5]), "in the air");
        assert!(!flames.stands([29.9, FLOOR_TOP, 0.5]), "before it");
        let lane = PLATES[4];
        assert!(lane.holds([49.0, FLOOR_TOP, -4.0]));
        assert!(
            !lane.holds([49.0, FLOOR_TOP, -1.0]),
            "the other side of the void"
        );
        // the gate pushes back whoever stands before its wall or in it, not past it
        let gate = PLATES[1];
        let back = gate.pushed_back([15.5, FLOOR_TOP, 0.2]).unwrap();
        assert!(back[0] < gate.x[0] as f32 && back[2] == 0.2);
        assert_eq!(
            gate.pushed_back([17.5, FLOOR_TOP, 0.2]),
            None,
            "past the wall"
        );
        assert_eq!(gate.wall_cells().count(), 2 * 3 * 3);
        // the gusts throw out of the lane, away from the middle
        assert!(PLATES[0].gust()[2] < 0.0);
        assert!(PLATES[4].gust()[2] < 0.0, "the left lane, to the left");
        assert!(PLATES[5].gust()[2] > 0.0, "the right lane, to the right");
        // a ward carries past the plate, onto the floor
        for plate in &PLATES {
            let [x, _, z] = plate.exit();
            assert!(is_floor(x.floor() as i32, z.floor() as i32), "{plate:?}");
            assert!(!plate.holds(plate.exit()));
        }
        assert!(credits(Kind::Pit, 100, 100 + CREDIT_TICKS));
        assert!(!credits(Kind::Pit, 100, 101 + CREDIT_TICKS));
        assert!(!credits(Kind::Gate, 100, 110));
        assert!(combo(Some(100), 100 + COMBO_TICKS));
        assert!(!combo(Some(100), 101 + COMBO_TICKS));
        assert!(!combo(None, 100));
        assert!(fallen([5.0, FALL_Y - 0.1, 0.0]));
        assert!(!fallen([5.0, FLOOR_TOP, 0.0]));
        assert!(finished([FINISH_X as f32 + 0.1, FLOOR_TOP, 0.0]));
        assert!(!finished([FINISH_X as f32 - 0.1, FLOOR_TOP, 0.0]));
    }

    #[test]
    fn the_players_wait_in_the_pen_near_the_origin_and_start_again_at_the_checkpoints() {
        let map = map();
        let [x, y, z] = WAITING_SPAWN;
        assert!(x.abs() < 8.0 && z.abs() < 8.0);
        assert_eq!(
            map.get(&[x.floor() as i32, y as i32 - 1, z.floor() as i32]),
            Some(&START_BLOCK)
        );
        for at in start_gate() {
            assert_eq!(map.get(&at), Some(&GLASS_BLOCK));
        }
        assert_eq!(checkpoint_at(WAITING_SPAWN), 0);
        for (i, &x) in CHECKPOINTS.iter().enumerate().skip(1) {
            let feet = checkpoint_feet(i);
            assert_eq!(checkpoint_at(feet), i);
            assert_eq!(
                map.get(&[feet[0].floor() as i32, FLOOR_Y, 0]),
                Some(&CHECKPOINT_BLOCK)
            );
            assert!(feet[0] >= x as f32);
            // the arch over it leaves room for a jump
            assert!(map.contains_key(&[x, FLOOR_Y + 5, 0]));
            assert!(!map.contains_key(&[x, FLOOR_Y + 3, 0]));
            assert_eq!(section_at(x as f32), i);
        }
    }

    #[test]
    fn the_crystals_sit_on_ledges_across_a_gap_and_out_of_the_gusts_way() {
        let map = map();
        for &[x, y, z] in &SHARDS {
            assert_eq!(map.get(&[x, y, z]), Some(&SHARD_BLOCK));
            assert!(map.contains_key(&[x, y - 1, z]), "its ledge");
            // a gap of one block between the way and the ledge
            let toward = if z < 0 { z + 1 } else { z - 1 };
            assert!(!is_floor(x, toward) && !map.contains_key(&[x, FLOOR_Y, toward]));
            assert!(is_floor(x, toward + (toward - z)), "the way beside it");
            assert!(takes_shard(
                [x, y, z],
                [x as f32 + 0.5, y as f32, z as f32 + 0.5]
            ));
            assert!(!takes_shard(
                [x, y, z],
                [x as f32 + 0.5, y as f32, z as f32 + 2.5]
            ));
            // no gust throws a runner onto it
            for plate in PLATES
                .iter()
                .filter(|p| p.gust()[2].signum() == (z as f32).signum())
            {
                assert!(x < plate.x[0] - 1 || x > plate.x[1] + 1, "{plate:?}");
            }
        }
        // no pillar stands where a gust throws a runner
        for x in pillar_xs() {
            for plate in &PLATES {
                assert!(x < plate.x[0] - 1 || x > plate.x[1] + 1);
            }
        }
        assert!(pillar_xs().len() >= 12, "{:?}", pillar_xs());
    }

    #[test]
    fn a_dash_goes_along_the_look_and_up() {
        let [x, y, z] = dash([0.0, -0.3, -0.95]);
        assert!(x.abs() < 0.01 && (z + DASH_SPEED).abs() < 0.01 && y == DASH_LIFT);
        assert_eq!(dash([0.0, 1.0, 0.0]), [DASH_SPEED, DASH_LIFT, 0.0]);
        // its jump crosses a plate: up and down in 2 lift / g seconds, at its speed
        let airtime = 2.0 * DASH_LIFT / 30.0;
        assert!(airtime * DASH_SPEED > 4.0);
    }

    #[test]
    fn the_heats_the_roles_the_legs_and_the_embers() {
        let duel: Vec<usize> = (0..DUEL_HEATS + 2)
            .map(|h| trapper_of(Mode::Duel, h, 2))
            .collect();
        assert_eq!(duel, [1, 0, 1, 0, 1, 0]);
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(3), Mode::Hunt);
        assert_eq!(Mode::Hunt.heats(5), 5);
        let hunt: Vec<usize> = (0..4).map(|h| trapper_of(Mode::Hunt, h, 4)).collect();
        assert_eq!(hunt, [0, 1, 2, 3], "each traps once");
        assert_eq!([0, 1, 2, 3, 4].map(|h| leg(h, 4)), [0, 0, 1, 1, 2]);
        assert_eq!([0, 1, 2].map(|h| leg(h, 3)), [0, 0, 1]);
        assert_eq!(regen_ticks(0, 1), REGEN_TICKS[0]);
        assert!(regen_ticks(1, 1) < regen_ticks(0, 1));
        assert!(regen_ticks(0, 5) < regen_ticks(0, 1));
        assert!(regen_ticks(2, 7) >= REGEN_MIN_TICKS);
        // the grudge: an ember per 2 s the trapper trails by, at most four
        assert_eq!(grudge(Some(30_000), Some(25_500)), 2);
        assert_eq!(grudge(Some(25_000), Some(30_000)), 0);
        assert_eq!(grudge(Some(60_000), Some(20_000)), GRUDGE_MAX);
        assert_eq!(grudge(None, Some(20_000)), 0);
        assert_eq!(average(&[20_000, 30_000]), Some(25_000));
        assert_eq!(average(&[]), None);
    }

    #[test]
    fn the_scores_of_a_duel_and_of_a_hunt() {
        assert_eq!(run_ms(Some(31_200), 136.0, 0), 31_200);
        assert_eq!(run_ms(Some(31_200), 136.0, 2), 31_200 - 2 * SHARD_MS);
        assert_eq!(run_ms(None, 126.0, 0), 60_000 + 10 * MISSING_MS_PER_BLOCK);
        assert_eq!(run_ms(None, 200.0, 0), 60_000);
        assert!(sudden_death([50_000, 51_000]));
        assert!(!sudden_death([50_000, 52_000]));
        assert_eq!(duel_winner([50_000, 61_000], None), Some(0));
        assert_eq!(duel_winner([61_000, 50_000], None), Some(1));
        assert_eq!(duel_winner([50_000, 50_000], None), None);
        assert_eq!(
            duel_winner([50_000, 50_500], Some([30_000, 29_000])),
            Some(1)
        );
        assert_eq!(finish_points(0, false), 5);
        assert_eq!(finish_points(0, true), 6);
        assert_eq!(finish_points(6, false), LATE_FINISH_POINTS);
        assert_eq!(trapper_points(3, 1, 2), 4);
        assert_eq!(trapper_points(2, 0, 0), 2 + CLEAN_SWEEP_POINTS);
        assert_eq!(placements(&[(7, 0), (9, 0), (7, 0)]), [2, 1, 2]);
        assert_eq!(time(61_250), "1:01.2");
    }

    #[test]
    fn the_side_panel_tells_the_heat_the_players_and_the_deck() {
        let rows = [
            Row {
                name: "Ann".into(),
                total_ms: 31_200,
                points: 0,
                trapper: false,
            },
            Row {
                name: "Bob".into(),
                total_ms: 0,
                points: 0,
                trapper: true,
            },
        ];
        let mut recharging = [0; DECK.len()];
        recharging[Kind::Gust.index()] = 41;
        let deck = Deck {
            embers: 3,
            max: 10,
            recharging,
        };
        let lines = sidebar(Mode::Duel, 0, 4, &rows, Some(1), &deck);
        assert_eq!(lines[0], "Heat 1/4 - leg 1");
        assert_eq!(lines[2], "{ember}Ann{/}: 0:31.2");
        assert_eq!(lines[3], "> {frost}Bob{/} (traps): 0:00.0");
        assert_eq!(lines[5], "{gold}Embers 3/10{/}");
        assert_eq!(lines[6], "{red}Pit 4{/}  {green}Flames 3{/}");
        assert_eq!(lines[7], "{grey}Gust 3s{/}  {green}Gate 3{/}");
        assert_eq!(lines[8], "{green}Frost 2{/}");
        assert_eq!(
            sidebar(Mode::Duel, 4, 4, &rows, None, &deck)[0],
            "Sudden death"
        );
        for line in &lines {
            let plain = line
                .replace("{ember}", "")
                .replace("{frost}", "")
                .replace("{gold}", "")
                .replace("{red}", "")
                .replace("{green}", "")
                .replace("{grey}", "")
                .replace("{/}", "");
            assert!(plain.chars().count() <= 40, "{line}");
        }
        // eight players and the deck fit the panel's 15 lines
        let eight: Vec<Row> = (0..8).map(|_| rows[0].clone()).collect();
        assert!(sidebar(Mode::Hunt, 0, 8, &eight, None, &deck).len() <= 15);
    }

    #[test]
    fn the_map_is_whole_and_in_its_region() {
        let map = map();
        let (min, max) = region();
        for at in map.keys() {
            for i in 0..3 {
                assert!(min[i] <= at[i] && at[i] <= max[i]);
            }
        }
        assert!(min[0] >= -16 && max[0] < 160 && min[2] >= -16 && max[2] < 16);
        assert!(min[1] >= 48 && max[1] < 80, "two chunks high");
        for plate in &PLATES {
            for at in plate.cells() {
                assert_eq!(map.get(&at), Some(&PLATE_BLOCK));
            }
        }
        // the finish's arch leaves the way open under it
        assert!(!map.contains_key(&[FINISH_X, FLOOR_Y + 1, 0]));
        assert_eq!(map.get(&[FINISH_X, FLOOR_Y + 6, 0]), Some(&START_BLOCK));
    }
}
