//! The map of The Chambers and its rules of play, shared by its worldgen and its gameplay: five
//! test chambers in a row, crossed with the portal gun, from a gold start to a gold finish.
//!
//! The walls are a dark plating no portal opens on (`portal_proof_plating`); the white panels
//! (`white_concrete`), each exactly the size of a portal (2 by 3), are the only places a portal
//! opens. Glass shows what lies beyond and stops a shot. Between two chambers, an airlock of
//! light blue glass is the checkpoint, where a fall takes a player back and which clears its
//! portals (the gameplay's).
//!
//! 1. The crossing: a portal on the wall at hand, the other through a window across the chasm.
//! 2. The first fling: down a chute into a floor portal, out of a wall portal high above the door,
//!    across the gap.
//! 3. The cascade: a first fling onto a high ledge, then down the same well from there, much
//!    faster, for a second fling a first one falls short of.
//! 4. The vertical corridor: a wall portal at hand and a ceiling portal seen through a slot in a
//!    partition, then a floor portal at the foot of a column, seen through a slot at its base,
//!    that throws a player up it.
//! 5. The finale: a fling onto an island and a rise to the finish (the normal line), or a single
//!    long fling from the deepest chute (the expert line, purple), for the ember medal.
//!
//! Every player of a round has its own lane, a copy of the chambers beside the others, walled
//! off: nobody's portals stand in another's way. A round of one plays the first lane.
//!
//! A plain library with no import of the game, tested natively: its tests fly every move of every
//! chamber with the player's physics (`shared::players::constants`, `shared::world::portal`),
//! and check that each panel can be seen from where it is shot, that no gap is jumped across, and
//! that a portal opens on the panels alone.

use rustcraft_minigame_kit::race::Track;
pub use rustcraft_minigame_kit::race::{clock, Medal, Medals, Run};

/// The chambers of the course.
pub const CHAMBERS: usize = 5;
/// The index of the finish among the checkpoints: one at the start of each chamber, then it.
pub const FINISH: usize = CHAMBERS;
/// The longest a round lasts: a ghost keeps 5 minutes at most.
pub const TIME_LIMIT_SECS: u64 = 5 * 60;

/// The lanes, one a player: as many as the players of a round at most.
pub const LANES: usize = 8;
/// How far apart along x the lanes are.
pub const LANE_STRIDE: i32 = 16;
/// The x of the first column inside the first lane: its walls are a block outside it.
pub const LANE_X: i32 = 16;
/// The height of the entry floor of the first chamber.
pub const BASE_Y: i32 = 64;
/// The z of the first row inside the first chamber: its start airlock is just before it.
pub const COURSE_Z: i32 = 12;
/// The columns inside a chamber, `0..WIDTH` on x; its walls are at -1 and `WIDTH`.
pub const WIDTH: i32 = 11;

/// The height of the glass floor of the box the players wait in: the block a new player of a
/// void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;
/// Where the players wait for the round, their feet: on the floor of the box, at the spawn of a
/// void world, where a client first gets its ground.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where those who came late, and those out at a gate, watch from: the box too.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;

// The player's physics (`shared::players::constants`, `shared::world::portal`): the tests fly the
// moves of the chambers with it.
pub const GRAVITY: f32 = 30.0;
pub const JUMP_VELOCITY: f32 = 8.66;
pub const TERMINAL_VELOCITY: f32 = 73.5;
pub const SPEED: f32 = 5.0;
pub const SPRINT_SPEED_MULTIPLIER: f32 = 1.3;
pub const PLAYER_HEIGHT: f32 = 1.8;
pub const PLAYER_WIDTH: f32 = 0.8;
/// How far above its feet a player's eyes are: half its height, and the eye height over the
/// centre (`EYE_HEIGHT`).
pub const EYES: f32 = PLAYER_HEIGHT / 2.0 + 0.8;
/// The size of a portal: its width, and its long side.
pub const PORTAL_WIDTH: i32 = 2;
pub const PORTAL_HEIGHT: i32 = 3;
/// How far in front of a wall portal the centre of a player comes out (`MAX_EXIT_DEPTH`), and of
/// a floor or a ceiling one (one block less half its height).
pub const WALL_EXIT_DEPTH: f32 = 0.5;
pub const FLOOR_EXIT_DEPTH: f32 = 1.0 - PLAYER_HEIGHT / 2.0;
/// How far from the middle of the opening a player's centre comes out, across and along: the
/// opening less the body, as the portal keeps the box within it (`Portals::pass`).
pub const ACROSS_PLAY: f32 = PORTAL_WIDTH as f32 / 2.0 - PLAYER_WIDTH / 2.0;
pub const ALONG_PLAY_WALL: f32 = PORTAL_HEIGHT as f32 / 2.0 - PLAYER_HEIGHT / 2.0;
pub const ALONG_PLAY_FLOOR: f32 = PORTAL_HEIGHT as f32 / 2.0 - PLAYER_WIDTH / 2.0;

/// What a cell of the map holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The dark plating no portal opens on.
    Plating,
    /// A white panel, a portal's place.
    Panel,
    Glass,
    /// The light blue glass of an airlock, the checkpoint between two chambers.
    Airlock,
    /// The gold of the start and of the finish.
    Gold,
    /// The purple of the expert line.
    Expert,
}

impl Cell {
    /// Whether a player stands on it and walks into it.
    pub fn solid(self) -> bool {
        self != Cell::Air
    }

    /// Whether a portal opens on it, as `Portal::fits` sees its block: a solid full block that
    /// is neither glass nor portal-proof.
    pub fn takes_portals(self) -> bool {
        matches!(self, Cell::Panel | Cell::Gold | Cell::Expert)
    }
}

/// A box of cells, its corners included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cuboid {
    pub min: [i32; 3],
    pub max: [i32; 3],
}

impl Cuboid {
    pub const fn new(min: [i32; 3], max: [i32; 3]) -> Self {
        Self { min, max }
    }

    pub fn holds(&self, cell: [i32; 3]) -> bool {
        (0..3).all(|axis| self.min[axis] <= cell[axis] && cell[axis] <= self.max[axis])
    }

    /// Whether feet at `at` stand on the cells of the box, or are within `above` blocks over
    /// them: over its columns, from the top of its lowest cells.
    pub fn holds_feet(&self, at: [f32; 3], above: f32) -> bool {
        let [x, y, z] = at;
        x >= self.min[0] as f32
            && x < (self.max[0] + 1) as f32
            && z >= self.min[2] as f32
            && z < (self.max[2] + 1) as f32
            && y >= (self.min[1] + 1) as f32 - 0.01
            && y < (self.max[1] + 1) as f32 + above
    }

    /// The box moved by `by`.
    pub fn shifted(&self, by: [i32; 3]) -> Self {
        let add = |a: [i32; 3]| [a[0] + by[0], a[1] + by[1], a[2] + by[2]];
        Self::new(add(self.min), add(self.max))
    }

    /// The height a player stands at on it: over its top cells.
    pub fn level(&self) -> i32 {
        self.max[1] + 1
    }
}

/// A white panel, a portal's place: six cells of a wall, a floor or a ceiling, and the way they
/// face, out of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    pub cells: Cuboid,
    pub normal: [i32; 3],
}

impl Panel {
    /// The axis its face looks along: 0 x, 1 y, 2 z.
    pub fn axis(&self) -> usize {
        (0..3).find(|&axis| self.normal[axis] != 0).unwrap_or(1)
    }

    /// Whether it lies on a floor or a ceiling.
    pub fn flat(&self) -> bool {
        self.axis() == 1
    }

    /// The axis of its long side: up on a wall, the longer horizontal one on a floor.
    pub fn long_axis(&self) -> usize {
        (0..3)
            .find(|&axis| self.cells.max[axis] - self.cells.min[axis] == PORTAL_HEIGHT - 1)
            .unwrap_or(1)
    }

    /// The middle of its face, on the plane of the wall.
    pub fn face_centre(&self) -> [f32; 3] {
        std::array::from_fn(|axis| {
            (self.cells.min[axis] + self.cells.max[axis] + 1) as f32 / 2.0
                + self.normal[axis] as f32 / 2.0
        })
    }

    /// The level of a floor panel: the height of a player standing on it.
    pub fn level(&self) -> i32 {
        self.cells.level()
    }
}

/// Which line of a chamber a move is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Both,
    Normal,
    Expert,
}

impl Line {
    fn on(self, expert: bool) -> bool {
        match self {
            Line::Both => true,
            Line::Normal => !expert,
            Line::Expert => expert,
        }
    }
}

/// A move with the portals, from one panel to the other. `land` is the floor it ends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// Walk into the wall panel `into`, come out of the wall panel `out` onto the floor.
    Cross {
        into: usize,
        out: usize,
        land: Cuboid,
    },
    /// Walk into the wall panel `into`, drop out of the ceiling panel `out`.
    Drop {
        into: usize,
        out: usize,
        land: Cuboid,
    },
    /// Step off the floor at the level `from` down the chute onto the floor panel `floor`, and
    /// fly out of the wall panel `wall`.
    Fling {
        from: i32,
        floor: usize,
        wall: usize,
        land: Cuboid,
    },
    /// Step off the floor at the level `from` down the chute onto the floor panel `floor`, and
    /// rise out of the floor panel `up`, walking along `toward` onto the floor beside.
    Rise {
        from: i32,
        floor: usize,
        up: usize,
        land: Cuboid,
        toward: [i32; 3],
    },
}

impl Move {
    pub fn land(&self) -> Cuboid {
        match *self {
            Move::Cross { land, .. }
            | Move::Drop { land, .. }
            | Move::Fling { land, .. }
            | Move::Rise { land, .. } => land,
        }
    }

    /// The speed a player falls into the floor panel of a fling or a rise at: stepped off the
    /// floor at `from`, its centre goes from over its feet down to the plane of the panel.
    pub fn plunge_speed(from: i32, floor: &Panel) -> f32 {
        fall_speed((from - floor.level()) as f32 + PLAYER_HEIGHT / 2.0)
    }
}

/// The seconds of a fall of `drop` blocks from rest.
pub fn fall_secs(drop: f32) -> f32 {
    (2.0 * drop.max(0.0) / GRAVITY).sqrt()
}

/// The speed at the end of a fall of `drop` blocks from rest.
pub fn fall_speed(drop: f32) -> f32 {
    (2.0 * GRAVITY * drop.max(0.0))
        .sqrt()
        .min(TERMINAL_VELOCITY)
}

/// A chamber, in its own frame: x across (`0..WIDTH` inside), y up from its entry floor, z along
/// from its entry wall (at -1); its airlock is before it, at -4 to -2.
pub struct Chamber {
    /// Its key in the lang files, `chambers.chamber.<key>`.
    pub key: &'static str,
    /// Where its frame is in a lane, from the first chamber's.
    pub origin: [i32; 3],
    /// The z of its end wall.
    pub length: i32,
    /// The level of its exit door, the next chamber's entry.
    pub exit: Option<i32>,
    pub roof: i32,
    pub bottom: i32,
    /// The height under which a player's feet fell.
    pub fall_y: i32,
    pub panels: Vec<Panel>,
    /// The moves, in order, of each line.
    pub moves: Vec<(Line, Move)>,
    /// Where each panel is shot from: the floor the player stands on.
    pub seen_from: Vec<Cuboid>,
    /// The floor a player comes in on, past the entry door.
    pub entry: Cuboid,
    /// The floors at the bottom of the chutes and the columns: a player standing there with no
    /// portal to go on is taken back to the airlock.
    pub stuck: Vec<Cuboid>,
    /// The blocks a player walks, and the shots it fires, along the normal line and the expert
    /// one, its airlock to the next included.
    pub walk: [f32; 2],
    pub shots: [u32; 2],
    /// The cells, x by y by z over `x_range`, `bottom..=roof` and `-5..=length`.
    cells: Vec<Cell>,
}

/// The x of the cells a chamber may hold: its walls, and a column more each side.
const X_MIN: i32 = -2;
const X_MAX: i32 = WIDTH + 1;
/// The z of the first cell of a chamber: the back of its airlock.
const Z_MIN: i32 = -5;

/// The cells a chamber is made of, as boxes laid in order, each over those before.
#[derive(Default)]
struct Build {
    parts: Vec<(Cell, Cuboid)>,
    entry: Option<Cuboid>,
    panels: Vec<Panel>,
    seen_from: Vec<Cuboid>,
    stuck: Vec<Cuboid>,
}

impl Build {
    fn put(&mut self, cell: Cell, min: [i32; 3], max: [i32; 3]) {
        self.parts.push((cell, Cuboid::new(min, max)));
    }

    /// A panel on the cells `min..=max`, facing `normal`, shot from the floor `seen_from`.
    fn panel(
        &mut self,
        min: [i32; 3],
        max: [i32; 3],
        normal: [i32; 3],
        seen_from: Cuboid,
    ) -> usize {
        self.put(Cell::Panel, min, max);
        if normal[1] != 0 {
            // plating behind a panel on a floor or a ceiling: its other face takes no portal
            let behind = |c: [i32; 3]| [c[0], c[1] - normal[1], c[2]];
            self.put(Cell::Plating, behind(min), behind(max));
        }
        self.panels.push(Panel {
            cells: Cuboid::new(min, max),
            normal,
        });
        self.seen_from.push(seen_from);
        self.panels.len() - 1
    }

    /// A chute of a portal's size down from the floor at `rim`, the columns `x..x+1` and the
    /// rows `z..z+2` (stepped into along z), its walls of plating and a floor panel at `level` at
    /// its bottom, shot from the floor `seen_from`.
    fn chute(&mut self, rim: i32, x: i32, z: i32, level: i32, seen_from: Cuboid) -> usize {
        self.put(
            Cell::Plating,
            [x - 1, level - 1, z - 1],
            [x + 2, rim - 1, z + 3],
        );
        self.put(Cell::Air, [x, level, z], [x + 1, rim - 1, z + 2]);
        self.stuck
            .push(Cuboid::new([x, level - 1, z], [x + 1, level, z + 2]));
        self.panel(
            [x, level - 1, z],
            [x + 1, level - 1, z + 2],
            [0, 1, 0],
            seen_from,
        )
    }

    /// The walls, the glass roof, the airlock before the entry wall and the doors.
    fn shell(&mut self, length: i32, roof: i32, bottom: i32, exit: Option<i32>, first: bool) {
        let w = WIDTH;
        self.put(Cell::Plating, [-1, bottom, -1], [-1, roof, length]);
        self.put(Cell::Plating, [w, bottom, -1], [w, roof, length]);
        self.put(Cell::Plating, [-1, bottom, -1], [w, roof, -1]);
        self.put(Cell::Plating, [-1, bottom, length], [w, roof, length]);
        self.put(Cell::Glass, [-1, roof, -1], [w, roof, length]);
        // the airlock: its walls, its floor and roof of light blue glass (gold at the start)
        self.put(Cell::Plating, [3, -1, -4], [7, 2, -2]);
        self.put(Cell::Air, [4, 0, -4], [6, 2, -2]);
        let floor = if first { Cell::Gold } else { Cell::Airlock };
        self.put(floor, [4, -1, -4], [6, -1, -2]);
        self.put(Cell::Airlock, [3, 3, -4], [7, 3, -2]);
        if first {
            self.put(Cell::Plating, [3, -1, -5], [7, 3, -5]);
        }
        self.put(Cell::Air, [4, 0, -1], [6, 2, -1]);
        if let Some(level) = exit {
            self.put(Cell::Air, [4, level, length], [6, level + 2, length]);
        }
    }
}

/// The wall panels a player walks into face it; it shoots them from the floor of the chamber.
const PLUS_X: [i32; 3] = [1, 0, 0];
const MINUS_X: [i32; 3] = [-1, 0, 0];
const PLUS_Z: [i32; 3] = [0, 0, 1];
const DOWN: [i32; 3] = [0, -1, 0];

/// The crossing: a pit, and a glass wall beyond it with a window; a panel on the wall at hand,
/// the other across, seen through the window.
fn crossing(b: &mut Build) -> (i32, i32, i32, Option<i32>, i32) {
    let (length, roof, bottom) = (30, 7, -8);
    b.shell(length, roof, bottom, Some(0), true);
    let near = Cuboid::new([0, -1, 0], [10, -1, 9]);
    let far = Cuboid::new([0, -1, 20], [10, -1, 29]);
    b.put(Cell::Plating, near.min, near.max);
    b.put(Cell::Plating, far.min, far.max);
    b.entry = Some(near);
    b.put(Cell::Glass, [0, 0, 20], [10, 5, 20]);
    b.put(Cell::Air, [6, 1, 20], [9, 3, 20]);
    b.panel([-1, 0, 6], [-1, 2, 7], PLUS_X, near);
    b.panel([WIDTH, 0, 25], [WIDTH, 2, 26], MINUS_X, near);
    (length, roof, bottom, Some(0), -4)
}

/// The first fling: a walkway to a chute, a panel high on the entry wall, and the far floor
/// lower, past a gap no jump crosses.
fn first_fling(b: &mut Build) -> (i32, i32, i32, Option<i32>, i32) {
    let (length, roof, bottom) = (30, 9, -22);
    b.shell(length, roof, bottom, Some(-3), false);
    let walkway = Cuboid::new([4, -1, 0], [6, -1, 9]);
    b.put(Cell::Plating, walkway.min, walkway.max);
    b.entry = Some(walkway);
    b.chute(0, 4, 10, -16, walkway);
    // the walls of the chute go on two blocks over the walkway: it is stepped into along it
    b.put(Cell::Plating, [3, 0, 9], [3, 1, 13]);
    b.put(Cell::Plating, [6, 0, 9], [6, 1, 13]);
    b.put(Cell::Plating, [3, 0, 13], [6, 1, 13]);
    b.panel([1, 3, -1], [2, 5, -1], PLUS_Z, walkway);
    b.put(Cell::Plating, [0, -4, 19], [10, -4, 29]);
    (length, roof, bottom, Some(-3), -20)
}

/// The cascade: a well with a door at the floor and a ledge at its top. The first fling, from the
/// door, lands on the ledge; the second, from the ledge down the same well, flies twice as far.
fn cascade(b: &mut Build) -> (i32, i32, i32, Option<i32>, i32) {
    let (length, roof, bottom) = (33, 19, -16);
    b.shell(length, roof, bottom, Some(6), false);
    let floor = Cuboid::new([0, -1, 0], [10, -1, 6]);
    let ledge = Cuboid::new([5, 9, 7], [10, 9, 14]);
    b.put(Cell::Plating, floor.min, floor.max);
    b.put(Cell::Plating, ledge.min, ledge.max);
    b.entry = Some(floor);
    b.put(Cell::Plating, [5, 10, 15], [10, 11, 15]);
    // the well, its door on the floor and its mouth in the ledge
    b.put(Cell::Plating, [5, -11, 7], [8, 9, 11]);
    b.put(Cell::Air, [6, -10, 8], [7, 9, 10]);
    b.put(Cell::Air, [6, 0, 7], [7, 1, 7]);
    b.stuck.push(Cuboid::new([6, -11, 8], [7, -10, 10]));
    let doorway = Cuboid::new([6, -1, 7], [7, -1, 7]);
    b.panel([6, -11, 8], [7, -11, 10], [0, 1, 0], doorway);
    b.panel([9, 12, -1], [10, 14, -1], PLUS_Z, floor);
    b.panel([1, 13, -1], [2, 15, -1], PLUS_Z, ledge);
    b.put(Cell::Plating, [0, 5, 23], [4, 5, 32]);
    b.put(Cell::Plating, [0, 5, 30], [6, 5, 32]);
    (length, roof, bottom, Some(6), -14)
}

/// The vertical corridor: a partition with a slot, a ceiling panel past it over the middle floor;
/// a chute in that floor, and a column whose floor panel shows through a slot at its foot, open
/// at the top onto the exit floor.
fn vertical(b: &mut Build) -> (i32, i32, i32, Option<i32>, i32) {
    let (length, roof, bottom) = (31, 17, -24);
    b.shell(length, roof, bottom, Some(11), false);
    let start = Cuboid::new([0, -1, 0], [10, -1, 5]);
    let middle = Cuboid::new([0, -1, 7], [10, -1, 12]);
    b.put(Cell::Plating, start.min, start.max);
    b.entry = Some(start);
    b.put(Cell::Plating, [0, -1, 6], [10, roof - 1, 6]);
    b.put(Cell::Air, [8, 4, 6], [8, 5, 6]);
    b.put(Cell::Plating, middle.min, middle.max);
    b.put(Cell::Plating, [5, 8, 7], [10, 8, 13]);
    b.panel([-1, 0, 1], [-1, 2, 2], PLUS_X, start);
    b.panel([8, 8, 8], [9, 8, 10], DOWN, start);
    b.chute(0, 4, 13, -16, middle);
    // the column: its slot at the foot, open at the top toward the exit floor
    b.put(Cell::Plating, [6, -4, 17], [9, roof - 1, 21]);
    b.put(Cell::Air, [7, -3, 18], [8, roof - 1, 20]);
    b.put(Cell::Air, [7, -3, 17], [8, -2, 17]);
    b.put(Cell::Air, [7, 11, 21], [8, roof - 1, 21]);
    b.stuck.push(Cuboid::new([7, -4, 18], [8, -3, 20]));
    b.panel([7, -4, 18], [8, -4, 20], [0, 1, 0], middle);
    b.put(Cell::Plating, [0, 10, 22], [10, 10, 30]);
    (length, roof, bottom, Some(11), -20)
}

/// The finale: two chutes from the start floor, the normal one and the deep expert one, a panel
/// low on the entry wall and one very high; an island with a chute and a floor panel at the foot
/// of the finish, high over it.
fn finale(b: &mut Build) -> (i32, i32, i32, Option<i32>, i32) {
    let (length, roof, bottom) = (45, 24, -36);
    b.shell(length, roof, bottom, None, false);
    let start = Cuboid::new([0, -1, 0], [10, -1, 7]);
    let island = Cuboid::new([0, -1, 14], [5, -1, 22]);
    b.put(Cell::Plating, start.min, start.max);
    b.entry = Some(start);
    b.chute(0, 4, 8, -14, start);
    b.chute(0, 8, 8, -28, start);
    // the expert line's mark, before its chute
    b.put(Cell::Expert, [7, -1, 6], [10, -1, 6]);
    b.panel([0, 4, -1], [1, 6, -1], PLUS_Z, start);
    b.panel([8, 20, -1], [9, 22, -1], PLUS_Z, start);
    b.put(Cell::Plating, island.min, island.max);
    b.chute(0, 3, 17, -12, island);
    b.panel([0, -1, 19], [1, -1, 21], [0, 1, 0], island);
    // the finish, over the wall at the end of the island
    b.put(Cell::Plating, [0, -4, 23], [10, 6, 23]);
    b.put(Cell::Gold, [0, 7, 23], [10, 7, length - 1]);
    (length, roof, bottom, None, -32)
}

/// The finish: the gold floor of the last chamber, in its frame.
pub const FINISH_FLOOR: Cuboid = Cuboid::new([0, 7, 23], [WIDTH - 1, 7, 44]);
/// Where a finisher stands, in the frame of the last chamber.
const FINISH_SPOT: [f32; 3] = [5.5, 8.0, 34.5];

/// What a chamber asks of a run: its key, its moves, and the seconds of walking and the shots
/// of each line, the normal one and the expert one.
type Plan = (&'static str, Vec<(Line, Move)>, [f32; 2], [u32; 2]);

impl Chamber {
    fn new(index: usize, origin: [i32; 3]) -> Self {
        let mut b = Build::default();
        let (length, roof, bottom, exit, fall_y) = match index {
            0 => crossing(&mut b),
            1 => first_fling(&mut b),
            2 => cascade(&mut b),
            3 => vertical(&mut b),
            _ => finale(&mut b),
        };
        let (key, moves, walk, shots): Plan = match index {
            0 => (
                "crossing",
                vec![(
                    Line::Both,
                    Move::Cross {
                        into: 0,
                        out: 1,
                        land: Cuboid::new([0, -1, 20], [10, -1, 29]),
                    },
                )],
                [20.0; 2],
                [2; 2],
            ),
            1 => (
                "fling",
                vec![(
                    Line::Both,
                    Move::Fling {
                        from: 0,
                        floor: 0,
                        wall: 1,
                        land: Cuboid::new([0, -4, 19], [10, -4, 29]),
                    },
                )],
                [18.0; 2],
                [2; 2],
            ),
            2 => (
                "cascade",
                vec![
                    (
                        Line::Both,
                        Move::Fling {
                            from: 0,
                            floor: 0,
                            wall: 1,
                            land: Cuboid::new([5, 9, 7], [10, 9, 14]),
                        },
                    ),
                    (
                        Line::Both,
                        Move::Fling {
                            from: 10,
                            floor: 0,
                            wall: 2,
                            land: Cuboid::new([0, 5, 23], [4, 5, 32]),
                        },
                    ),
                ],
                [20.0; 2],
                [3; 2],
            ),
            3 => (
                "vertical",
                vec![
                    (
                        Line::Both,
                        Move::Drop {
                            into: 0,
                            out: 1,
                            land: Cuboid::new([0, -1, 7], [10, -1, 12]),
                        },
                    ),
                    (
                        Line::Both,
                        Move::Rise {
                            from: 0,
                            floor: 2,
                            up: 3,
                            land: Cuboid::new([0, 10, 22], [10, 10, 30]),
                            toward: PLUS_Z,
                        },
                    ),
                ],
                [24.0; 2],
                [4; 2],
            ),
            _ => (
                "finale",
                vec![
                    (
                        Line::Normal,
                        Move::Fling {
                            from: 0,
                            floor: 0,
                            wall: 2,
                            land: Cuboid::new([0, -1, 14], [5, -1, 22]),
                        },
                    ),
                    (
                        Line::Normal,
                        Move::Rise {
                            from: 0,
                            floor: 4,
                            up: 5,
                            land: FINISH_FLOOR,
                            toward: PLUS_Z,
                        },
                    ),
                    (
                        Line::Expert,
                        Move::Fling {
                            from: 0,
                            floor: 1,
                            wall: 3,
                            land: FINISH_FLOOR,
                        },
                    ),
                ],
                [18.0, 11.0],
                [4, 2],
            ),
        };
        let mut chamber = Chamber {
            key,
            origin,
            length,
            exit,
            roof,
            bottom,
            fall_y,
            panels: b.panels,
            moves,
            seen_from: b.seen_from,
            entry: b
                .entry
                .unwrap_or(Cuboid::new([0, -1, 0], [WIDTH - 1, -1, 0])),
            stuck: b.stuck,
            walk,
            shots,
            cells: Vec::new(),
        };
        let size = chamber.size();
        chamber.cells = vec![Cell::Air; size[0] * size[1] * size[2]];
        for (cell, part) in &b.parts {
            for x in part.min[0]..=part.max[0] {
                for y in part.min[1]..=part.max[1] {
                    for z in part.min[2]..=part.max[2] {
                        if let Some(index) = chamber.index([x, y, z]) {
                            chamber.cells[index] = *cell;
                        }
                    }
                }
            }
        }
        chamber
    }

    fn size(&self) -> [usize; 3] {
        [
            (X_MAX - X_MIN + 1) as usize,
            (self.roof - self.bottom + 1) as usize,
            (self.length - Z_MIN + 1) as usize,
        ]
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> Option<usize> {
        let size = self.size();
        let (x, y, z) = (x - X_MIN, y - self.bottom, z - Z_MIN);
        if x < 0 || y < 0 || z < 0 {
            return None;
        }
        let (x, y, z) = (x as usize, y as usize, z as usize);
        (x < size[0] && y < size[1] && z < size[2]).then(|| (x * size[1] + y) * size[2] + z)
    }

    /// What the chamber holds at `cell`, in its frame.
    pub fn cell(&self, cell: [i32; 3]) -> Cell {
        self.index(cell)
            .map_or(Cell::Air, |index| self.cells[index])
    }

    /// The highest cell of the column `(x, z)` the chamber fills, in its frame.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        (self.bottom..=self.roof)
            .rev()
            .find(|&y| self.cell([x, y, z]) != Cell::Air)
    }

    /// The rows of a lane the chamber spans, from the back of its airlock to its end wall, in the
    /// frame of the first chamber.
    pub fn rows(&self) -> std::ops::RangeInclusive<i32> {
        self.origin[2] + Z_MIN..=self.origin[2] + self.length
    }

    /// Feet in its airlock, in its frame.
    fn in_airlock(at: [f32; 3]) -> bool {
        let [x, y, z] = at;
        (4.0..7.0).contains(&x) && (-4.0..-1.0).contains(&z) && (-0.5..2.5).contains(&y)
    }

    /// The seconds of a move along its line, from the step into the first panel to the landing.
    pub fn move_secs(&self, act: &Move) -> f32 {
        match *act {
            Move::Cross { .. } => 0.3,
            Move::Drop { out, land, .. } => {
                let exit_feet =
                    self.panels[out].face_centre()[1] - FLOOR_EXIT_DEPTH - PLAYER_HEIGHT / 2.0;
                fall_secs(exit_feet - land.level() as f32)
            }
            Move::Fling {
                from,
                floor,
                wall,
                land,
            } => {
                let floor = &self.panels[floor];
                let plunge = fall_secs((from - floor.level()) as f32 + PLAYER_HEIGHT / 2.0);
                let exit_feet = self.panels[wall].cells.min[1] as f32 + ALONG_PLAY_WALL;
                plunge + fall_secs(exit_feet - land.level() as f32)
            }
            Move::Rise {
                from,
                floor,
                up,
                land,
                ..
            } => {
                let floor = &self.panels[floor];
                let plunge = fall_secs((from - floor.level()) as f32 + PLAYER_HEIGHT / 2.0);
                let speed = Move::plunge_speed(from, floor);
                let feet = self.panels[up].level() as f32 + FLOOR_EXIT_DEPTH - PLAYER_HEIGHT / 2.0;
                let rise = land.level() as f32 - feet;
                let left = (speed * speed - 2.0 * GRAVITY * rise).max(0.0).sqrt();
                plunge + (speed - left) / GRAVITY
            }
        }
    }

    /// The seconds of the line of a chamber done well: its walk sprinted, each shot aimed in
    /// `SHOT_SECS`, each move flown and `SETTLE_SECS` to find the feet after it.
    pub fn line_secs(&self, expert: bool) -> f32 {
        let line = usize::from(expert);
        let moves: f32 = self
            .moves
            .iter()
            .filter(|(on, _)| on.on(expert))
            .map(|(_, act)| self.move_secs(act) + SETTLE_SECS)
            .sum();
        self.walk[line] / (SPEED * SPRINT_SPEED_MULTIPLIER)
            + self.shots[line] as f32 * SHOT_SECS
            + moves
    }
}

/// How long a good player takes to aim and fire a shot.
pub const SHOT_SECS: f32 = 0.8;
/// How long a good player takes to find its feet after a move.
pub const SETTLE_SECS: f32 = 0.5;

/// The chambers of a lane, one after the other along z, each a few blocks higher or lower than
/// the last as its exit door is, and the medals of the course.
pub struct Course {
    pub chambers: Vec<Chamber>,
    pub medals: Medals,
}

impl Default for Course {
    fn default() -> Self {
        Self::new()
    }
}

/// The ideal times of the course, rounded to whole seconds above: the normal line, and the expert
/// one.
pub fn ideal_ms(course: &Course) -> [u64; 2] {
    [false, true].map(|expert| {
        let secs: f32 = course
            .chambers
            .iter()
            .map(|chamber| chamber.line_secs(expert))
            .sum();
        (secs * 1000.0).ceil() as u64
    })
}

/// A time rounded up to the half second.
fn half_second(ms: f64) -> u64 {
    ((ms / 500.0).ceil() * 500.0) as u64
}

impl Course {
    pub fn new() -> Self {
        let mut chambers: Vec<Chamber> = Vec::with_capacity(CHAMBERS);
        let mut origin = [0, 0, 0];
        for index in 0..CHAMBERS {
            let chamber = Chamber::new(index, origin);
            origin = [
                0,
                origin[1] + chamber.exit.unwrap_or(0),
                origin[2] + chamber.length + 5,
            ];
            chambers.push(chamber);
        }
        let mut course = Course {
            chambers,
            medals: Medals([0; 4]),
        };
        // ember: half way from the expert line done well to the normal one, which no normal run
        // reaches; gold to bronze, the normal line done well and more slowly
        let [normal, expert] = ideal_ms(&course).map(|ms| ms as f64);
        course.medals = Medals([
            half_second((normal + expert) / 2.0),
            half_second(normal * 1.3),
            half_second(normal * 1.8),
            half_second(normal * 2.6),
        ]);
        course
    }

    /// The x of the first column inside `lane`.
    pub fn lane_x(lane: usize) -> i32 {
        LANE_X + LANE_STRIDE * lane as i32
    }

    /// The lane whose cells the column `x` may hold, and `x` in its frame.
    fn lane_of(x: i32) -> Option<(usize, i32)> {
        let shifted = x - LANE_X - X_MIN;
        let lane = usize::try_from(shifted.div_euclid(LANE_STRIDE)).ok()?;
        (lane < LANES).then(|| (lane, shifted.rem_euclid(LANE_STRIDE) + X_MIN))
    }

    /// The point `local` of the chamber `index`, in the world, in the lane `lane`.
    pub fn world(&self, lane: usize, index: usize, local: [f32; 3]) -> [f32; 3] {
        let origin = self.chambers[index].origin;
        [
            (Self::lane_x(lane) + origin[0]) as f32 + local[0],
            (BASE_Y + origin[1]) as f32 + local[1],
            (COURSE_Z + origin[2]) as f32 + local[2],
        ]
    }

    /// The chamber of the row `z` of a lane, in the frame of the first one, and its frame there.
    fn chambers_of(&self, z: i32) -> impl Iterator<Item = &Chamber> + '_ {
        self.chambers
            .iter()
            .filter(move |chamber| chamber.rows().contains(&z))
    }

    /// Feet in the world as the lane, the chamber and the point in its frame they are in, if any.
    fn locate(&self, at: [f32; 3]) -> Option<(usize, usize, [f32; 3])> {
        let (lane, _) = Self::lane_of(at[0].floor() as i32)?;
        let rel = [
            at[0] - Self::lane_x(lane) as f32,
            at[1] - BASE_Y as f32,
            at[2] - COURSE_Z as f32,
        ];
        let index = self
            .chambers
            .iter()
            .position(|chamber| chamber.rows().contains(&(rel[2].floor() as i32)))?;
        let origin = self.chambers[index].origin;
        Some((
            lane,
            index,
            [
                rel[0] - origin[0] as f32,
                rel[1] - origin[1] as f32,
                rel[2] - origin[2] as f32,
            ],
        ))
    }

    /// What the map holds at `(x, y, z)`, the box at the spawn included.
    pub fn cell(&self, x: i32, y: i32, z: i32) -> Cell {
        if let Some(cell) = box_cell(x, y, z) {
            return cell;
        }
        let Some((_, lx)) = Self::lane_of(x) else {
            return Cell::Air;
        };
        let (y, z) = (y - BASE_Y, z - COURSE_Z);
        self.chambers_of(z)
            .map(|chamber| {
                let o = chamber.origin;
                chamber.cell([lx - o[0], y - o[1], z - o[2]])
            })
            .find(|cell| *cell != Cell::Air)
            .unwrap_or(Cell::Air)
    }

    /// The highest block of the column `(x, z)`, if the map puts one there.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        if let Some(top) = box_surface(x, z) {
            return Some(top);
        }
        let (_, lx) = Self::lane_of(x)?;
        let z = z - COURSE_Z;
        self.chambers_of(z)
            .filter_map(|chamber| {
                let o = chamber.origin;
                chamber
                    .surface(lx - o[0], z - o[2])
                    .map(|y| BASE_Y + o[1] + y)
            })
            .max()
    }

    /// The regions of the worldgen: the box, and a region a lane, so that only the chunks a
    /// player comes near are made.
    pub fn regions(&self) -> Vec<([i32; 3], [i32; 3])> {
        let low = self
            .chambers
            .iter()
            .map(|chamber| chamber.origin[1] + chamber.bottom)
            .min()
            .unwrap_or(0);
        let high = self
            .chambers
            .iter()
            .map(|chamber| chamber.origin[1] + chamber.roof)
            .max()
            .unwrap_or(0);
        let last = self.chambers.last().map_or(0, |c| c.origin[2] + c.length);
        let walls = [
            [-BOX_HALF, BOX_Y, -BOX_HALF],
            [BOX_HALF, BOX_Y + BOX_WALL, BOX_HALF],
        ];
        std::iter::once((walls[0], walls[1]))
            .chain((0..LANES).map(|lane| {
                let x = Self::lane_x(lane);
                (
                    [x + X_MIN, BASE_Y + low, COURSE_Z + Z_MIN],
                    [x + X_MAX, BASE_Y + high, COURSE_Z + last],
                )
            }))
            .collect()
    }

    /// Whether feet at `at` stand at the bottom of a chute or a column, with no way on but a
    /// portal.
    pub fn stuck_at(&self, at: [f32; 3]) -> bool {
        self.locate(at).is_some_and(|(_, index, local)| {
            self.chambers[index]
                .stuck
                .iter()
                .any(|zone| zone.holds_feet(local, 0.5))
        })
    }

    /// The chamber a player whose last checkpoint is `checkpoint` is in.
    pub fn chamber_of(checkpoint: usize) -> usize {
        checkpoint.min(CHAMBERS - 1)
    }
}

impl Track for Course {
    /// The course the hub keeps the ghosts of its runs under: a new course is a new name.
    fn ghost_course(&self) -> String {
        "chambers-1".to_string()
    }

    /// The airlock of a chamber (0 the start), or the finish, whatever the lane.
    fn checkpoint_at(&self, at: [f32; 3]) -> Option<usize> {
        let (_, index, local) = self.locate(at)?;
        if index == CHAMBERS - 1 && FINISH_FLOOR.holds_feet(local, 2.5) {
            return Some(FINISH);
        }
        Chamber::in_airlock(local).then_some(index)
    }

    fn fallen(&self, at: [f32; 3], checkpoint: usize) -> bool {
        let index = Course::chamber_of(checkpoint);
        let chamber = &self.chambers[index];
        at[1] < (BASE_Y + chamber.origin[1] + chamber.fall_y) as f32
    }

    fn respawn(&self, checkpoint: usize) -> [f32; 3] {
        self.lane_respawn(0, checkpoint)
    }

    /// The middle of the airlock of the checkpoint's chamber in `lane`, or the finish.
    fn lane_respawn(&self, lane: usize, checkpoint: usize) -> [f32; 3] {
        let lane = lane % LANES;
        if checkpoint >= FINISH {
            return self.world(lane, CHAMBERS - 1, FINISH_SPOT);
        }
        self.world(lane, checkpoint, [5.5, 0.0, -2.5])
    }

    /// Each player in the start airlock of its lane.
    fn start_positions(&self, count: usize) -> Vec<[f32; 3]> {
        (0..count).map(|lane| self.lane_respawn(lane, 0)).collect()
    }

    fn medals(&self) -> Medals {
        self.medals
    }

    fn finish(&self) -> usize {
        FINISH
    }

    /// A ghost runs in the first lane: alone, a player races its best there.
    fn has_ghosts(&self, runners: usize) -> bool {
        runners <= 1
    }
}

/// What the box holds at `(x, y, z)`, if it is one of its cells.
fn box_cell(x: i32, y: i32, z: i32) -> Option<Cell> {
    let inside = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
    let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
    (inside && (y == BOX_Y || (wall && y > BOX_Y && y <= BOX_Y + BOX_WALL))).then_some(Cell::Glass)
}

/// The highest block of the column `(x, z)` of the box, if it is one of its columns.
fn box_surface(x: i32, z: i32) -> Option<i32> {
    let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
    (x.abs() <= BOX_HALF && z.abs() <= BOX_HALF).then_some(if wall {
        BOX_Y + BOX_WALL
    } else {
        BOX_Y
    })
}

#[cfg(test)]
mod tests;
