//! The cube of Vertigo and the rules of its rounds, shared by its worldgen and its gameplay.
//!
//! A closed cube of 27 cells a side whose six faces are floors: the floor pulls down as the whole
//! world does, and gravity crystals (`shared::world::crystals`) make the four walls and the
//! ceiling floors too, each crystal's field 9 by 9 cells across and 4 deep. In its middle floats
//! the Prism, a block of 11 a side whose top, four sides and bottom are floors as well. Shards of
//! light appear on every face; a player catches one by touching it, and catches the next quicker,
//! and on a face of another gravity, for a greater combo.
//!
//! The fields hold a body by its centre and keep the gravity it has while a field of that pull
//! holds it (the sticky rule of the engine, [`gravity_at`]): a body leaves a face only where no
//! field of its gravity reaches. The cube is laid so that every way out of a face leads, sooner
//! or later, back to the floor, and nowhere holds a body for good:
//!
//! - **floor to wall**: walking within about 3 cells of a wall stands the player on it;
//! - **wall to ceiling**: the walls' fields stop 2 rows under the ceiling, whose own reach
//!   lower: walking up a wall stands the player on the ceiling;
//! - **wall to floor**: the walls' fields stop 3 cells short of the corners (the dark lanes, no
//!   gravity of their own): walking into one drops the player to the floor;
//! - **ceiling to the Prism**: the middle of the ceiling is a skylight with no field, over the
//!   Prism's top: walking into it drops the player onto the Prism;
//! - **round the Prism**: its sides' fields reach a row past its top and its bottom's under it,
//!   so that walking over an edge stands the player on the next face; its vertical edges and the
//!   rim of its bottom (dark too) have no field, and drop the player to the floor.
//!
//! Coordinates are the world's: the cube's cells are `-HALF..=HALF` on x and z, `FLOOR_Y..=
//! CEILING_Y` on y, the shell around them. A plain library with no import of the game, tested
//! natively.

use serde::{Deserialize, Serialize};

/// The lowest row of air of the cube, which the players stand in on the floor: the height a new
/// player of a void world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The cube's cells: `-HALF..=HALF` on x and z, `FLOOR_Y..=CEILING_Y` on y (27 a side).
pub const HALF: i32 = 13;
pub const CEILING_Y: i32 = FLOOR_Y + 2 * HALF;
/// The walls of the shell, on the cells just past the cube.
pub const SHELL: i32 = HALF + 1;
/// How far along a wall from its middle its fields reach: past it, to the corners, the dark
/// lanes where a player on the wall drops.
pub const WALL_REACH: i32 = 10;
/// The last row the walls' fields hold: the ceiling's fields reach lower, so that a player
/// walking up a wall is taken by them.
pub const WALL_TOP: i32 = CEILING_Y - 2;
/// The skylight in the middle of the ceiling, `-SKYLIGHT..=SKYLIGHT` on x and z: no field, over
/// the Prism.
pub const SKYLIGHT: i32 = 4;
/// The Prism: `-PRISM_HALF..=PRISM_HALF` on x and z, `PRISM_BOTTOM..=PRISM_TOP` on y. Its
/// bottom hangs low enough that a jump from the floor under it reaches the field of its crystal
/// (a jump lifts a body's centre 1.25 above the floor, the field reaches 4 rows down).
pub const PRISM_HALF: i32 = 5;
pub const PRISM_BOTTOM: i32 = FLOOR_Y + 5;
pub const PRISM_TOP: i32 = FLOOR_Y + 15;
/// The field of a crystal (`shared::world::crystals`): 4 cells or fewer from it across its pull,
/// 0 to 3 cells from it against its pull.
pub const FIELD_RADIUS: i32 = 4;
pub const FIELD_DEPTH: i32 = 4;
/// The half height of a player's body (`shared::players::PLAYER_HEIGHT`, 1.8).
pub const HALF_HEIGHT: f32 = 0.9;

/// The blocks of the cube, by name: the floor, the ceiling's ring and its skylight, the walls by
/// their gravity (`WALL_DIRS`), the dark lanes and edges, the lights, the Prism and the crystals.
pub const FLOOR_BLOCK: &str = "white_concrete";
pub const CEILING_BLOCK: &str = "purple_stained_glass";
pub const SKYLIGHT_BLOCK: &str = "glass";
pub const WALL_DIRS: [Dir; 4] = [Dir::East, Dir::West, Dir::South, Dir::North];
pub const WALL_BLOCKS: [&str; 4] = [
    "red_concrete",
    "lime_concrete",
    "yellow_concrete",
    "blue_concrete",
];
pub const LANE_BLOCK: &str = "black_concrete";
pub const LIGHT_BLOCK: &str = "glowcrystal";
pub const PRISM_BLOCK: &str = "cyan_concrete";
pub const CRYSTAL_BLOCK: &str = "gravity_crystal";
/// The face under a shard, lit while it is out: a spark, a gold shard, an ember shard.
pub const SHARD_BLOCKS: [&str; 3] = ["rune_crown", "gold_block", "ember_heart"];

/// The ticks of a second.
pub const TICKS_PER_SECOND: u64 = 20;
/// The lengths of a round the option Time offers, in minutes, and the default.
pub const MINUTES_CHOICES: [u32; 3] = [2, 3, 5];
pub const MINUTES_DEFAULT: u32 = 3;
/// The seconds from which the clock of the bar shows red.
pub const URGENT_SECS: u64 = 15;
/// How near a shard's centre a player's centre catches it, anywhere along the way it went
/// within a tick: a body flung past a shard catches it too.
pub const CATCH_RADIUS: f32 = 1.5;
/// The farthest a body goes in a tick on its own (the engine's launches end at 50 blocks a
/// second): one that went farther was put there, and catches only where it is.
pub const MAX_STEP: f32 = 3.0;
/// The window of the combo: a catch within it of the last steps the combo up on a face of
/// another gravity and holds it on the same; past it, the combo drops a step, and again each
/// window after.
pub const COMBO_SECS: u64 = 6;
/// How far from the shard just caught the next one appears, as the crow flies: a few seconds
/// away on another face, so that a chain can hold its combo.
pub const FLOW_NEAR: f32 = 8.0;
pub const FLOW_FAR: f32 = 20.0;
/// The multiplier of each step of the combo.
pub const MULTIPLIERS: [u32; 4] = [1, 2, 3, 5];
/// With the option Surges: a surge every `SURGE_SECS`, its gravity overcharged for
/// `OVERCHARGE_SECS` (its shards worth double).
pub const SURGE_SECS: u64 = 20;
pub const OVERCHARGE_SECS: u64 = 10;
/// A new shard does not appear closer than this to a player.
pub const SPAWN_CLEARANCE: f32 = 5.0;
/// One spark in this many comes out gold, while no gold one is out.
pub const GOLD_ODDS: u64 = 5;
/// The points per minute of the round each medal of a player alone needs, from bronze to
/// Braise.
pub const MEDAL_PER_MINUTE: [u32; 4] = [150, 300, 500, 750];
/// The leap feather, the pulser of each player: a right click flings it where it looks, at
/// `PULSE_SPEED` blocks per second and `PULSE_LIFT` off the face it stands on; it recharges
/// in `PULSE_COOLDOWN_TICKS`, at once on a catch.
pub const PULSE_ITEM: &str = "leap_feather";
pub const PULSE_SPEED: f32 = 36.0;
pub const PULSE_LIFT: f32 = 4.0;
pub const PULSE_COOLDOWN_TICKS: u32 = 44;
/// How far a pulse is aimed at most (`aimed_pulse`): past it, it goes along the look as it is.
pub const AIM_REACH: f32 = 48.0;
/// The pull of a gravity, in blocks per second squared (the engine's `GRAVITY`).
pub const FALL: f32 = 30.0;
/// The eyes of a player over the centre of its body, along its up (the engine's
/// `EYE_HEIGHT`).
pub const EYES: f32 = 0.8;

/// Where a gravity pulls, named after the world's axes as `shared::gravity::Gravity`: north is
/// -z, east is +x.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Dir {
    Down,
    Up,
    North,
    South,
    East,
    West,
}

impl Dir {
    pub const ALL: [Dir; 6] = [
        Dir::Down,
        Dir::Up,
        Dir::North,
        Dir::South,
        Dir::East,
        Dir::West,
    ];

    /// The unit step toward where it pulls.
    pub fn pull(self) -> [i32; 3] {
        match self {
            Dir::Down => [0, -1, 0],
            Dir::Up => [0, 1, 0],
            Dir::North => [0, 0, -1],
            Dir::South => [0, 0, 1],
            Dir::East => [1, 0, 0],
            Dir::West => [-1, 0, 0],
        }
    }

    /// The step against its pull: up for a body it holds.
    pub fn up(self) -> [i32; 3] {
        self.pull().map(|c| -c)
    }

    /// The key of its name in the language files.
    pub fn key(self) -> &'static str {
        match self {
            Dir::Down => "vertigo.gravity.down",
            Dir::Up => "vertigo.gravity.up",
            Dir::North => "vertigo.gravity.north",
            Dir::South => "vertigo.gravity.south",
            Dir::East => "vertigo.gravity.east",
            Dir::West => "vertigo.gravity.west",
        }
    }
}

/// A gravity crystal of the cube: in `cell`, held by the block a `pull` away from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crystal {
    pub cell: [i32; 3],
    pub pull: Dir,
}

impl Crystal {
    /// Whether `point` is in its field, by the cell it is in (`shared::world::crystals::in_field`).
    pub fn holds(&self, point: [f32; 3]) -> bool {
        let at = point.map(|c| c.floor() as i32);
        let offset = [0, 1, 2].map(|i| self.cell[i] - at[i]);
        let step = self.pull.pull();
        let depth: i32 = (0..3).map(|i| offset[i] * step[i]).sum();
        let across = (0..3)
            .map(|i| (offset[i] - step[i] * depth).abs())
            .max()
            .unwrap_or(0);
        (0..FIELD_DEPTH).contains(&depth) && across <= FIELD_RADIUS
    }
}

/// The rows of the crystals of the walls, from the floor: their fields hold `FLOOR_Y..=WALL_TOP`.
const WALL_ROWS: [i32; 3] = [FLOOR_Y + 4, FLOOR_Y + 12, FLOOR_Y + 20];
/// Where along a wall, from its middle, its crystals are: their fields reach `WALL_REACH`.
const WALL_ALONG: [i32; 3] = [-6, 0, 6];
/// Where the crystals of the ceiling are on x and on z, but in its middle: a ring round the
/// skylight.
const CEILING_AT: [i32; 3] = [-9, 0, 9];
/// The rows of the crystals of the Prism's sides: their fields hold `PRISM_BOTTOM..=PRISM_TOP +
/// 1`, a row past its top.
const PRISM_ROWS: [i32; 2] = [PRISM_BOTTOM + 4, PRISM_TOP - 3];

/// The gravity crystals of the cube, each lit (nothing powers them).
pub fn crystals() -> Vec<Crystal> {
    let mut all = Vec::new();
    // the walls, in rows of three
    for y in WALL_ROWS {
        for a in WALL_ALONG {
            all.push(Crystal {
                cell: [HALF, y, a],
                pull: Dir::East,
            });
            all.push(Crystal {
                cell: [-HALF, y, a],
                pull: Dir::West,
            });
            all.push(Crystal {
                cell: [a, y, HALF],
                pull: Dir::South,
            });
            all.push(Crystal {
                cell: [a, y, -HALF],
                pull: Dir::North,
            });
        }
    }
    // the ring of the ceiling
    for x in CEILING_AT {
        for z in CEILING_AT {
            if (x, z) != (0, 0) {
                all.push(Crystal {
                    cell: [x, CEILING_Y, z],
                    pull: Dir::Up,
                });
            }
        }
    }
    // the Prism's sides, each pulling toward it, and its bottom
    let p = PRISM_HALF + 1;
    for y in PRISM_ROWS {
        all.push(Crystal {
            cell: [-p, y, 0],
            pull: Dir::East,
        });
        all.push(Crystal {
            cell: [p, y, 0],
            pull: Dir::West,
        });
        all.push(Crystal {
            cell: [0, y, -p],
            pull: Dir::South,
        });
        all.push(Crystal {
            cell: [0, y, p],
            pull: Dir::North,
        });
    }
    all.push(Crystal {
        cell: [0, PRISM_BOTTOM - 1, 0],
        pull: Dir::Up,
    });
    all
}

/// The gravity of a body centred at `point` whose gravity is `current`, as the engine chooses
/// it (`shared::world::crystals::select_gravity`): `current` while a field pulling that way
/// holds it, else that of the nearest field holding it (by the distance to its crystal's
/// centre, then the lowest cell by x, y, z), else down.
pub fn gravity_at(crystals: &[Crystal], point: [f32; 3], current: Dir) -> Dir {
    let mut nearest: Option<(f32, [i32; 3], Dir)> = None;
    for crystal in crystals.iter().filter(|c| c.holds(point)) {
        if crystal.pull == current {
            return current;
        }
        let distance: f32 = (0..3)
            .map(|i| (point[i] - (crystal.cell[i] as f32 + 0.5)).powi(2))
            .sum();
        let nearer = nearest.is_none_or(|(best, cell, _)| {
            distance
                .total_cmp(&best)
                .then_with(|| crystal.cell.cmp(&cell))
                .is_lt()
        });
        if nearer {
            nearest = Some((distance, crystal.cell, crystal.pull));
        }
    }
    nearest.map_or(Dir::Down, |(_, _, pull)| pull)
}

/// What a cell of the cube holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The floor, white.
    Floor,
    /// The ring of the ceiling, of stained glass, and its skylight of clear glass.
    Ceiling,
    Skylight,
    /// A wall, of the colour of its gravity (the gravity of a player standing on it).
    Wall(Dir),
    /// The dark lanes: the corners of the walls, where no field reaches.
    Lane,
    /// A light set in the floor or a wall.
    Light,
    /// The Prism, and its dark edges where no field reaches.
    Prism,
    PrismEdge,
    /// A gravity crystal pulling that way.
    Crystal(Dir),
}

impl Cell {
    /// Whether a body stands on it, or is stopped by it.
    pub fn is_solid(self) -> bool {
        !matches!(self, Cell::Air | Cell::Crystal(_))
    }
}

/// Whether `a` is a cell of the grid of lights: every 6 cells, the first 3 from the middle.
fn lit(a: i32) -> bool {
    a.rem_euclid(6) == 3
}

/// Whether the cell is in the Prism.
pub fn in_prism(x: i32, y: i32, z: i32) -> bool {
    x.abs() <= PRISM_HALF && z.abs() <= PRISM_HALF && (PRISM_BOTTOM..=PRISM_TOP).contains(&y)
}

/// What the cell `(x, y, z)` holds; `Air` outside the cube and its shell.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let inside = x.abs() <= HALF && z.abs() <= HALF && (FLOOR_Y..=CEILING_Y).contains(&y);
    if inside {
        if in_prism(x, y, z) {
            let corner = x.abs() == PRISM_HALF && z.abs() == PRISM_HALF;
            let rim = y == PRISM_BOTTOM && (x.abs() == PRISM_HALF || z.abs() == PRISM_HALF);
            return if corner || rim {
                Cell::PrismEdge
            } else {
                Cell::Prism
            };
        }
        return crystal_at([x, y, z]).map_or(Cell::Air, Cell::Crystal);
    }
    let shell = x.abs() <= SHELL && z.abs() <= SHELL && (FLOOR_Y - 1..=CEILING_Y + 1).contains(&y);
    if !shell {
        return Cell::Air;
    }
    if y == FLOOR_Y - 1 {
        return if lit(x) && lit(z) && x.abs() <= HALF && z.abs() <= HALF {
            Cell::Light
        } else {
            Cell::Floor
        };
    }
    if y == CEILING_Y + 1 {
        return if x.abs() <= SKYLIGHT && z.abs() <= SKYLIGHT {
            Cell::Skylight
        } else {
            Cell::Ceiling
        };
    }
    // a wall: along it, the coordinate across the other one
    let (dir, along) = if x.abs() == SHELL && z.abs() == SHELL {
        return Cell::Lane;
    } else if x == SHELL {
        (Dir::East, z)
    } else if x == -SHELL {
        (Dir::West, z)
    } else if z == SHELL {
        (Dir::South, x)
    } else {
        (Dir::North, x)
    };
    if along.abs() > WALL_REACH {
        Cell::Lane
    } else if lit(along) && lit(y - FLOOR_Y) {
        Cell::Light
    } else {
        Cell::Wall(dir)
    }
}

/// The crystals of the cube, made once.
fn all_crystals() -> &'static [Crystal] {
    static ALL: std::sync::OnceLock<Vec<Crystal>> = std::sync::OnceLock::new();
    ALL.get_or_init(crystals)
}

/// The crystal in `at`, if one is.
fn crystal_at(at: [i32; 3]) -> Option<Dir> {
    // few enough to walk: 36 on the walls, 8 on the ceiling, 9 on the Prism
    all_crystals()
        .iter()
        .find(|crystal| crystal.cell == at)
        .map(|crystal| crystal.pull)
}

/// The box of the chunks the worldgen changes: the cube and its shell.
pub fn region() -> ([i32; 3], [i32; 3]) {
    ([-SHELL, FLOOR_Y - 1, -SHELL], [SHELL, CEILING_Y + 1, SHELL])
}

/// The height of the surface the column `(x, z)` stands on once the cube is laid, for the light
/// of the sky: the skylight's glass and the ceiling over the cube.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (x.abs() <= SHELL && z.abs() <= SHELL).then_some(CEILING_Y + 1)
}

/// A face a shard may be on, and the gravity of a player standing there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Surface {
    Floor,
    Ceiling,
    /// A wall, by its gravity.
    Wall(Dir),
    PrismTop,
    /// A side of the Prism, by its gravity (the west side pulls east).
    PrismSide(Dir),
    PrismBottom,
}

impl Surface {
    pub fn gravity(self) -> Dir {
        match self {
            Surface::Floor | Surface::PrismTop => Dir::Down,
            Surface::Ceiling | Surface::PrismBottom => Dir::Up,
            Surface::Wall(dir) | Surface::PrismSide(dir) => dir,
        }
    }

    pub fn on_prism(self) -> bool {
        matches!(
            self,
            Surface::PrismTop | Surface::PrismSide(_) | Surface::PrismBottom
        )
    }

    /// The key of the line of the round's bar that points a player to a shard on it.
    pub fn hud_key(self) -> &'static str {
        match self {
            Surface::Floor => "vertigo.hud.target.floor",
            Surface::Ceiling => "vertigo.hud.target.ceiling",
            Surface::Wall(Dir::East) => "vertigo.hud.target.east",
            Surface::Wall(Dir::West) => "vertigo.hud.target.west",
            Surface::Wall(Dir::South) => "vertigo.hud.target.south",
            Surface::Wall(_) => "vertigo.hud.target.north",
            Surface::PrismTop => "vertigo.hud.target.prism_top",
            Surface::PrismSide(_) => "vertigo.hud.target.prism_side",
            Surface::PrismBottom => "vertigo.hud.target.prism_bottom",
        }
    }
}

/// A place of a shard: a cell of air against a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub cell: [i32; 3],
    pub surface: Surface,
}

impl Spot {
    /// The centre of its cell.
    pub fn centre(&self) -> [f32; 3] {
        self.cell.map(|c| c as f32 + 0.5)
    }

    /// The cell of the face it lies against, which shows it lit.
    pub fn face(&self) -> [i32; 3] {
        let pull = self.surface.gravity().pull();
        [0, 1, 2].map(|i| self.cell[i] + pull[i])
    }

    /// The centre of a player standing on it.
    pub fn stand(&self) -> [f32; 3] {
        let up = self.surface.gravity().up();
        let centre = self.centre();
        [0, 1, 2].map(|i| centre[i] + up[i] as f32 * (HALF_HEIGHT - 0.5))
    }
}

/// Every place of a shard: the cells of air against each face, where a player standing has the
/// face's gravity (the floor away from the walls' fields, the walls between their lanes and
/// under the ceiling's field, the ring of the ceiling, the Prism's faces), but those of the
/// crystals.
pub fn spots() -> Vec<Spot> {
    let mut all = Vec::new();
    let mut add = |cell: [i32; 3], surface: Surface| {
        if cell_at(cell) == Cell::Air {
            all.push(Spot { cell, surface });
        }
    };
    let inner = HALF - FIELD_DEPTH;
    for x in -inner..=inner {
        for z in -inner..=inner {
            add([x, FLOOR_Y, z], Surface::Floor);
        }
    }
    for x in -HALF..=HALF {
        for z in -HALF..=HALF {
            if x.abs() > SKYLIGHT || z.abs() > SKYLIGHT {
                add([x, CEILING_Y, z], Surface::Ceiling);
            }
        }
    }
    for y in FLOOR_Y + 1..=WALL_TOP - 2 {
        for a in -WALL_REACH..=WALL_REACH {
            add([HALF, y, a], Surface::Wall(Dir::East));
            add([-HALF, y, a], Surface::Wall(Dir::West));
            add([a, y, HALF], Surface::Wall(Dir::South));
            add([a, y, -HALF], Surface::Wall(Dir::North));
        }
    }
    for x in -PRISM_HALF..=PRISM_HALF {
        for z in -PRISM_HALF..=PRISM_HALF {
            add([x, PRISM_TOP + 1, z], Surface::PrismTop);
        }
    }
    let p = PRISM_HALF + 1;
    let reach = PRISM_HALF - 1;
    for y in PRISM_BOTTOM..=PRISM_TOP {
        for a in -reach..=reach {
            add([-p, y, a], Surface::PrismSide(Dir::East));
            add([p, y, a], Surface::PrismSide(Dir::West));
            add([a, y, -p], Surface::PrismSide(Dir::South));
            add([a, y, p], Surface::PrismSide(Dir::North));
        }
    }
    for x in -reach..=reach {
        for z in -reach..=reach {
            add([x, PRISM_BOTTOM - 1, z], Surface::PrismBottom);
        }
    }
    all
}

fn cell_at(at: [i32; 3]) -> Cell {
    cell(at[0], at[1], at[2])
}

/// Where the players wait and watch: on the floor, beside the Prism's shadow, facing north.
pub const WAITING_SPAWN: [f32; 3] = [0.5, FLOOR_Y as f32, 8.5];
/// The middle of the cube, which the intro's shot turns about.
pub const MIDDLE: [f32; 3] = [0.5, (FLOOR_Y + HALF) as f32 + 0.5, 0.5];

/// The feet of the player `index` of `of` at the start, on a ring of the floor round the middle,
/// and its yaw, facing the middle (yaw 270 faces +x, 90 faces -x).
pub fn start(index: usize, of: usize) -> ([f32; 3], f32) {
    let turn = index as f32 / of.max(1) as f32 * std::f32::consts::TAU;
    let (dx, dz) = (turn.sin() * 6.0, turn.cos() * 6.0);
    let x = dx.round() + 0.5;
    let z = dz.round() + 0.5;
    let yaw = dx.atan2(dz).to_degrees().rem_euclid(360.0);
    ([x, FLOOR_Y as f32, z], yaw)
}

/// Whether a body centred at `point` is still in the cube: past its shell it is put back.
pub fn inside(point: [f32; 3]) -> bool {
    let reach = SHELL as f32 + 1.0;
    point[0].abs() < reach
        && point[2].abs() < reach
        && point[1] > (FLOOR_Y - 2) as f32
        && point[1] < (CEILING_Y + 3) as f32
}

/// A shard: what it is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// The common spark.
    Spark,
    /// A gold shard, now and then.
    Gold,
    /// The ember shard of a surge, on the Prism.
    Ember,
}

impl Kind {
    pub fn value(self) -> u32 {
        match self {
            Kind::Spark => 10,
            Kind::Gold => 30,
            Kind::Ember => 75,
        }
    }

    /// The colour of its label, as `0xRRGGBB`.
    pub fn colour(self) -> u32 {
        match self {
            Kind::Spark => 0x6FE8FF,
            Kind::Gold => 0xFFD34A,
            Kind::Ember => 0xFF6A1A,
        }
    }
}

/// The colour of the glimpse of the shard that follows, dim.
pub const NEXT_COLOUR: u32 = 0xB8C4D6;

/// The points of a catch of `kind` at `multiplier`, double when its gravity is overcharged.
pub fn points(kind: Kind, multiplier: u32, overcharged: bool) -> u32 {
    kind.value() * multiplier * if overcharged { 2 } else { 1 }
}

/// A player's combo: the step of its multiplier, and its last catch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Combo {
    step: usize,
    /// The gravity of the last catch, and its tick.
    last: Option<(Dir, u64)>,
    /// The highest step it reached.
    best: usize,
}

impl Combo {
    /// The multiplier now.
    pub fn multiplier(&self) -> u32 {
        MULTIPLIERS[self.step]
    }

    /// The step of its multiplier, from 0.
    pub fn step(&self) -> usize {
        self.step
    }

    /// The highest multiplier it reached.
    pub fn best(&self) -> u32 {
        MULTIPLIERS[self.best]
    }

    /// A catch at `now` on a face of `gravity`: within `COMBO_SECS` of the last one (or of the
    /// last drop), a step up when its gravity differs, the same step when it does not; later,
    /// the step the drops left. Returns the multiplier of the catch.
    pub fn catch(&mut self, gravity: Dir, now: u64) -> u32 {
        let within = self.window_left(now).is_some();
        let other = self.last_gravity() != Some(gravity);
        if within && other {
            self.step = (self.step + 1).min(MULTIPLIERS.len() - 1);
        }
        self.best = self.best.max(self.step);
        self.last = Some((gravity, now));
        self.multiplier()
    }

    /// Whether the combo dropped a step at `now`: past `COMBO_SECS` since the last catch or the
    /// last drop, it drops one, and its window starts again. True on each drop.
    pub fn expire(&mut self, now: u64) -> bool {
        match self.last {
            Some((gravity, at))
                if self.step > 0 && now.saturating_sub(at) > COMBO_SECS * TICKS_PER_SECOND =>
            {
                self.step -= 1;
                self.last = Some((gravity, now));
                true
            }
            _ => false,
        }
    }

    /// The ticks left of the window of the last catch or drop, none past it.
    pub fn window_left(&self, now: u64) -> Option<u64> {
        let (_, at) = self.last?;
        (COMBO_SECS * TICKS_PER_SECOND).checked_sub(now.saturating_sub(at))
    }

    /// The gravity of the last catch.
    pub fn last_gravity(&self) -> Option<Dir> {
        self.last.map(|(gravity, _)| gravity)
    }
}

/// The minutes of the round of the option Time's choice.
pub fn minutes(choice: &str) -> u32 {
    choice
        .parse()
        .ok()
        .filter(|m| MINUTES_CHOICES.contains(m))
        .unwrap_or(MINUTES_DEFAULT)
}

/// The ticks of a round of `minutes`.
pub fn round_ticks(minutes: u32) -> u64 {
    u64::from(minutes) * 60 * TICKS_PER_SECOND
}

/// The ticks left of a round of `minutes`, `elapsed` ticks in.
pub fn left_ticks(elapsed: u64, minutes: u32) -> u64 {
    round_ticks(minutes).saturating_sub(elapsed)
}

/// Whether a round of `minutes` is over, `elapsed` ticks in: alone or many, at the end of its
/// time.
pub fn over(elapsed: u64, minutes: u32) -> bool {
    elapsed >= round_ticks(minutes)
}

/// Whether a surge comes at `elapsed`: every `SURGE_SECS`, but at the start and at the end.
pub fn surge_due(elapsed: u64, minutes: u32) -> bool {
    let every = SURGE_SECS * TICKS_PER_SECOND;
    elapsed > 0 && elapsed.is_multiple_of(every) && elapsed < round_ticks(minutes)
}

/// `ticks` as `m:ss`.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The medals of a player alone, from the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Medal {
    Bronze,
    Silver,
    Gold,
    Braise,
}

impl Medal {
    pub const ALL: [Medal; 4] = [Medal::Bronze, Medal::Silver, Medal::Gold, Medal::Braise];

    pub fn key(self) -> &'static str {
        match self {
            Medal::Bronze => "vertigo.medal.bronze",
            Medal::Silver => "vertigo.medal.silver",
            Medal::Gold => "vertigo.medal.gold",
            Medal::Braise => "vertigo.medal.braise",
        }
    }

    /// The points it needs in a round of `minutes`.
    pub fn needs(self, minutes: u32) -> u32 {
        MEDAL_PER_MINUTE[self as usize] * minutes
    }
}

/// The best medal `score` earns in a round of `minutes`.
pub fn medal(score: u32, minutes: u32) -> Option<Medal> {
    Medal::ALL
        .into_iter()
        .rev()
        .find(|medal| score >= medal.needs(minutes))
}

/// The next medal `score` has not yet, and the points it needs.
pub fn next_medal(score: u32, minutes: u32) -> Option<(Medal, u32)> {
    Medal::ALL
        .into_iter()
        .find(|medal| score < medal.needs(minutes))
        .map(|medal| (medal, medal.needs(minutes)))
}

/// The places of `scores`, the highest first, those level sharing a place (1, 1, 3).
pub fn placements(scores: &[u32]) -> Vec<u32> {
    scores
        .iter()
        .map(|score| 1 + scores.iter().filter(|other| *other > score).count() as u32)
        .collect()
}

/// Whether a player won: alone, by earning a medal; among others, by the first place with
/// points.
pub fn won(placement: u32, score: u32, alone: bool, minutes: u32) -> bool {
    if alone {
        medal(score, minutes).is_some()
    } else {
        placement == 1 && score > 0
    }
}

/// How many shards are out at once for `players`: one for a player alone, who sees where the
/// next comes; a few more with others, so that a chain is not only the first's.
pub fn shard_count(players: usize) -> usize {
    if players <= 1 {
        1
    } else {
        (1 + players / 2).clamp(2, 5)
    }
}

/// A number generator of the round, the same for the same seed (splitmix64).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (0 for none).
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

/// How far apart `a` and `b` are.
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    distance_squared(a, b).sqrt()
}

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// Where the next shard appears, among `spots`: on a face no shard out (`taken`) is on and of
/// another gravity than `avoid` (that of the shard just caught) when there is one, else
/// loosening the second then the first; on that face, away from the `players`' centres by
/// `SPAWN_CLEARANCE` when it can; never on a spot taken. The face first, each alike, then the
/// spot: the floor, the largest, comes no more often than the Prism's bottom.
pub fn pick_spot(
    rng: &mut Rng,
    spots: &[Spot],
    taken: &[Spot],
    avoid: Option<Dir>,
    players: &[[f32; 3]],
) -> Option<Spot> {
    let free: Vec<&Spot> = spots
        .iter()
        .filter(|spot| taken.iter().all(|t| t.cell != spot.cell))
        .collect();
    let mut faces: Vec<Surface> = free.iter().map(|spot| spot.surface).collect();
    faces.sort();
    faces.dedup();
    let busy = |face: &Surface| taken.iter().any(|t| t.surface == *face);
    let other = |face: &Surface| Some(face.gravity()) != avoid;
    let choices: [Vec<Surface>; 3] = [
        faces
            .iter()
            .copied()
            .filter(|f| !busy(f) && other(f))
            .collect(),
        faces.iter().copied().filter(|f| other(f)).collect(),
        faces.clone(),
    ];
    let faces = choices.into_iter().find(|faces| !faces.is_empty())?;
    let face = faces[rng.below(faces.len())];
    let on_face: Vec<&Spot> = free.iter().copied().filter(|s| s.surface == face).collect();
    let clear: Vec<&Spot> = on_face
        .iter()
        .copied()
        .filter(|spot| {
            players
                .iter()
                .all(|&p| distance_squared(spot.centre(), p) >= SPAWN_CLEARANCE.powi(2))
        })
        .collect();
    let pool = if clear.is_empty() { on_face } else { clear };
    Some(*pool[rng.below(pool.len())])
}

/// Where the shard after one at `from` appears, among `spots`: on a face of another gravity
/// than `avoid` and with no shard on it (`taken`), `FLOW_NEAR` to `FLOW_FAR` from `from`, else
/// nearer or farther, else anywhere of another gravity, else anywhere free. The face first,
/// each alike, then the spot.
pub fn pick_next(
    rng: &mut Rng,
    spots: &[Spot],
    from: [f32; 3],
    avoid: Option<Dir>,
    taken: &[Spot],
) -> Option<Spot> {
    let free: Vec<&Spot> = spots
        .iter()
        .filter(|spot| taken.iter().all(|t| t.cell != spot.cell))
        .collect();
    let busy = |spot: &Spot| taken.iter().any(|t| t.surface == spot.surface);
    let other = |spot: &Spot| Some(spot.surface.gravity()) != avoid;
    let within = |spot: &Spot, near: f32, far: f32| {
        let d = distance_squared(spot.centre(), from);
        (near * near..=far * far).contains(&d)
    };
    let stages: [&dyn Fn(&Spot) -> bool; 4] = [
        &|s| other(s) && !busy(s) && within(s, FLOW_NEAR, FLOW_FAR),
        &|s| other(s) && within(s, FLOW_NEAR / 2.0, FLOW_FAR * 1.5),
        &|s| other(s),
        &|_| true,
    ];
    let pool: Vec<&Spot> = stages
        .iter()
        .map(|keep| free.iter().copied().filter(|s| keep(s)).collect::<Vec<_>>())
        .find(|pool| !pool.is_empty())?;
    let mut faces: Vec<Surface> = pool.iter().map(|spot| spot.surface).collect();
    faces.sort();
    faces.dedup();
    let face = faces[rng.below(faces.len())];
    let on_face: Vec<&Spot> = pool.into_iter().filter(|s| s.surface == face).collect();
    Some(*on_face[rng.below(on_face.len())])
}

/// How near `point` the segment from `a` to `b` passes, squared.
fn segment_distance_squared(point: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = [0, 1, 2].map(|i| b[i] - a[i]);
    let length = ab.iter().map(|c| c * c).sum::<f32>();
    let t = if length > 0.0 {
        ((0..3).map(|i| (point[i] - a[i]) * ab[i]).sum::<f32>() / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance_squared(point, [0, 1, 2].map(|i| a[i] + ab[i] * t))
}

/// The way a body's centre went in a tick, from `last` to `now`, as it catches shards: none
/// before, or put there from afar, only where it is.
pub fn path(last: Option<[f32; 3]>, now: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    match last {
        Some(last) if distance_squared(last, now) <= MAX_STEP * MAX_STEP => (last, now),
        _ => (now, now),
    }
}

/// Which of the players catches a shard at `spot`, by the way each body's centre went in the
/// tick (`paths`, from where it was to where it is): the nearest whose way passes within
/// `CATCH_RADIUS` of its centre, the first of the list among those as near.
pub fn catcher(spot: &Spot, paths: &[([f32; 3], [f32; 3])]) -> Option<usize> {
    let centre = spot.centre();
    paths
        .iter()
        .enumerate()
        .map(|(i, &(a, b))| (i, segment_distance_squared(centre, a, b)))
        .filter(|&(_, d)| d <= CATCH_RADIUS * CATCH_RADIUS)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(i, _)| i)
}

/// The gravity of a body centred at `point`, `current` before: the engine's choice
/// (`gravity_at`) among the crystals of the cube.
pub fn gravity_of(point: [f32; 3], current: Dir) -> Dir {
    gravity_at(all_crystals(), point, current)
}

/// The velocity of a pulse of a player looking along `look` (of length 1), its gravity
/// `gravity`: along the look, and off the face it stands on.
pub fn pulse(look: [f32; 3], gravity: Dir) -> [f32; 3] {
    let up = gravity.up();
    [0, 1, 2].map(|i| look[i] * PULSE_SPEED + up[i] as f32 * PULSE_LIFT)
}

/// The point the look of a player centred at `centre`, its gravity `gravity`, meets on the
/// cube: the first solid cell along it from its eyes, within `AIM_REACH`.
pub fn sight(centre: [f32; 3], look: [f32; 3], gravity: Dir) -> Option<[f32; 3]> {
    const STEP: f32 = 0.1;
    let up = gravity.up();
    let eyes: [f32; 3] = [0, 1, 2].map(|i| centre[i] + up[i] as f32 * EYES);
    (0..(AIM_REACH / STEP) as u32)
        .map(|n| [0, 1, 2].map(|i| eyes[i] + look[i] * n as f32 * STEP))
        .find(|point| cell_at(point.map(|c| c.floor() as i32)).is_solid())
}

/// Half the width of a body (the engine's `PLAYER_WIDTH`).
pub const HALF_WIDTH: f32 = 0.4;

/// Whether the box of a body centred at `at`, its gravity `gravity` (`HALF_HEIGHT` along it,
/// `HALF_WIDTH` across), meets a solid cell.
fn blocked(at: [f32; 3], gravity: Dir) -> bool {
    let pull = gravity.pull();
    let half: [f32; 3] = [0, 1, 2].map(|i| {
        if pull[i] == 0 {
            HALF_WIDTH
        } else {
            HALF_HEIGHT
        }
    });
    let low = [0, 1, 2].map(|i| (at[i] - half[i]).floor() as i32);
    let high = [0, 1, 2].map(|i| (at[i] + half[i]).floor() as i32);
    (low[0]..=high[0])
        .any(|x| (low[1]..=high[1]).any(|y| (low[2]..=high[2]).any(|z| cell(x, y, z).is_solid())))
}

/// The way of a body centred at `from`, its gravity `gravity`, flung at `velocity`: its centres
/// a frame apart, the crystals pulling it as the engine moves it, until its box meets a solid
/// cell or it leaves the cube, for 3 seconds at most.
pub fn flight(from: [f32; 3], velocity: [f32; 3], gravity: Dir) -> Vec<[f32; 3]> {
    const FRAME: f32 = 0.016;
    let (mut at, mut velocity, mut gravity) = (from, velocity, gravity);
    let mut way = vec![at];
    for _ in 0..(3.0 / FRAME) as u32 {
        gravity = gravity_of(at, gravity);
        let pull = gravity.pull().map(|c| c as f32 * FALL * FRAME / 2.0);
        // half the pull before the move and half after it, as the engine does
        for i in 0..3 {
            velocity[i] += pull[i];
            at[i] += velocity[i] * FRAME;
            velocity[i] += pull[i];
        }
        way.push(at);
        if !inside(at) || blocked(at, gravity) {
            break;
        }
    }
    way
}

/// The velocity of a pulse of a player centred at `centre`, looking along `look` (of length
/// 1), its gravity `gravity`: as `pulse`, turned so that its flight passes nearest where the
/// look meets the cube (`sight`), the fall on the way made up for. The point it is aimed at is
/// moved across the look by steps that halve, to where the flight passes nearest. Where the
/// look meets nothing, or no turn does better, along the look.
pub fn aimed_pulse(centre: [f32; 3], look: [f32; 3], gravity: Dir) -> [f32; 3] {
    let plain = pulse(look, gravity);
    let Some(target) = sight(centre, look, gravity) else {
        return plain;
    };
    let toward = |aim: [f32; 3]| {
        let way = [0, 1, 2].map(|i| aim[i] - centre[i]);
        let far = distance(way, [0.0; 3]);
        (far > f32::EPSILON).then(|| pulse(way.map(|c| c / far), gravity))
    };
    let miss_of = |velocity: [f32; 3]| {
        flight(centre, velocity, gravity)
            .into_iter()
            .map(|at| distance_squared(at, target))
            .fold(f32::MAX, f32::min)
            .sqrt()
    };
    // two ways across the look
    let side = cross(
        look,
        if look[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        },
    );
    let side = side.map(|c| c / distance(side, [0.0; 3]));
    let lift = cross(side, look);
    let (mut aim, mut best, mut best_miss) = (target, plain, miss_of(plain));
    let mut step = 8.0;
    while step > 0.25 && best_miss > CATCH_RADIUS / 3.0 {
        let tries = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
            .map(|(a, b)| [0, 1, 2].map(|i| aim[i] + (lift[i] * a + side[i] * b) * step));
        let better = tries
            .into_iter()
            .filter_map(|tried| toward(tried).map(|velocity| (tried, velocity)))
            .map(|(tried, velocity)| (tried, velocity, miss_of(velocity)))
            .filter(|&(.., miss)| miss < best_miss)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        match better {
            Some((tried, velocity, miss)) => (aim, best, best_miss) = (tried, velocity, miss),
            None => step /= 2.0,
        }
    }
    best
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The box of the film of light that lies on the face under a shard at `spot`: 3 blocks wide,
/// a hair off the face.
pub fn halo(spot: &Spot) -> ([f32; 3], [f32; 3]) {
    let pull = spot.surface.gravity().pull();
    let mut min = [0.0; 3];
    let mut max = [0.0; 3];
    for i in 0..3 {
        let c = spot.cell[i] as f32;
        match pull[i] {
            0 => {
                min[i] = c - 1.0;
                max[i] = c + 2.0;
            }
            1 => {
                min[i] = c + 0.85;
                max[i] = c + 0.95;
            }
            _ => {
                min[i] = c + 0.05;
                max[i] = c + 0.15;
            }
        }
    }
    (min, max)
}

/// A line of the language files with its arguments, as the side panel and the chat take it
/// (`client::lang_line`).
pub fn lang(key: &str, args: &[&str]) -> String {
    let mut line = format!("\u{1F}{key}");
    for arg in args {
        line.push('\u{1F}');
        line.push_str(arg);
    }
    line
}

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub score: u32,
    pub shards: u32,
}

/// The side panel: the time left, the viewer's combo (or that it watches), the overcharged
/// gravity of a surge, the players by their points, and for a player alone its next medal. The
/// kit cuts a line at 40 characters, its colour tags not counted: each line fits.
pub fn sidebar(
    left: u64,
    rows: &[Row],
    viewer: Option<(usize, u32)>,
    overcharged: Option<Dir>,
    minutes: u32,
) -> Vec<String> {
    let mut lines = vec![lang("vertigo.sidebar.time", &[&clock(left)])];
    lines.push(match viewer {
        Some((_, multiplier)) => lang("vertigo.sidebar.combo", &[&multiplier.to_string()]),
        None => lang("minigame.spectating", &[]),
    });
    if let Some(dir) = overcharged {
        lines.push(lang("vertigo.sidebar.overcharged", &[dir.key()]));
    }
    lines.push(String::new());
    lines.push(lang("vertigo.sidebar.header", &[]));
    let mut order: Vec<(usize, &Row)> = rows.iter().enumerate().collect();
    order.sort_by(|a, b| b.1.score.cmp(&a.1.score).then(a.0.cmp(&b.0)));
    for (index, row) in order.into_iter().take(8) {
        let name: String = row.name.chars().take(16).collect();
        let line = format!("{name:<17}{:>5}{:>6}", row.shards, row.score);
        lines.push(if viewer.is_some_and(|(v, _)| v == index) {
            format!("{{ember}}{line}{{/}}")
        } else {
            line
        });
    }
    if let (1, Some((index, _))) = (rows.len(), viewer) {
        lines.push(String::new());
        lines.push(match next_medal(rows[index].score, minutes) {
            Some((medal, needs)) => lang(
                "vertigo.sidebar.next_medal",
                &[medal.key(), &needs.to_string()],
            ),
            None => lang("vertigo.sidebar.all_medals", &[]),
        });
    }
    lines
}

#[cfg(test)]
mod tests;
