//! The circuits of La Ligne Rouge (*Redline*) and its rules of play, shared by its worldgen and
//! its gameplay: a kill-to-move speedrun over the void. Each section of a circuit holds fragile
//! targets, struck down in one blow (the dagger, an arrow, a dash through them), and ends on a
//! red gate that opens once each of them is down: the finish counts only with every target of
//! the circuit struck. Each kill gives the runner its moves back at once, in the air too (the
//! air jump of the Gust Anklet, the dash of the Dash Bracer: `players.recharge-moves`), and the
//! **chains**, gaps too wide for every move, are crossed only by striking their targets down on
//! the way (`physics`).
//!
//! Every player runs its own copy of the circuit, in a lane of its own ([`lane_origin`]): the
//! targets it strikes are its alone ([`Lane`]). A fall takes it back to its last checkpoint, and
//! the targets of the sections it had not closed stand again.
//!
//! A plain library with no import of the game, tested natively: its tests fly every gap of every
//! circuit with the player's physics (`physics`), chains with their kills and without.

pub mod course;
pub mod physics;

pub use course::{circuits, Block, Circuit, Gate, Pad, Target, TargetKind};
use rustcraft_minigame_kit::race::{action_bar_of, Medals, Run, Track};
use rustcraft_modapi::client::lang;
use rustcraft_modapi::LangText;
use serde::{Deserialize, Serialize};

/// The lanes of each circuit: one a player, eight at most.
pub const LANES: usize = 8;
/// How far apart along z two lanes are, from the middle of one to the next; the lanes of the
/// circuits take turns (`lane_origin`).
pub const LANE_GAP: i32 = 16;
/// Where the lanes start along x: east of the box.
pub const START_X: i32 = 12;

/// The height of the glass floor of the box the players wait in: the block a new player of a
/// void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = course::BASE;
/// The half side of the box, and the height of its walls.
pub const BOX_HALF: i32 = 4;
pub const BOX_WALL: i32 = 2;
/// Where the players wait for the round, their feet: on the floor of the box, at the spawn of
/// the void world. The round's start takes each to the start of its lane.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// The longest a round lasts, in seconds.
pub const TIME_LIMIT_SECS: u64 = 4 * 60;

/// The lowest corner of the lane `lane` of the circuit `circuit`, in the world: what a lane's
/// coordinates are counted from. The lanes of the circuits take turns along z, so that the first
/// lane of each is by the box.
pub fn lane_origin(circuit: usize, lane: usize, circuits: usize) -> [i32; 3] {
    let strip = (lane * circuits + circuit) as i32;
    [START_X, 0, strip * LANE_GAP]
}

/// The lane, and the circuit, whose strip holds the row `z`, and `z` in the lane.
fn strip_of(z: i32, circuits: usize) -> Option<(usize, usize, i32)> {
    let strip = (z + LANE_GAP / 2).div_euclid(LANE_GAP);
    let strip = usize::try_from(strip)
        .ok()
        .filter(|&s| s < LANES * circuits)?;
    Some((
        strip % circuits,
        strip / circuits,
        z - strip as i32 * LANE_GAP,
    ))
}

/// What the map holds in a cell of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The walls and floor of the box.
    Glass,
    Block(Block),
}

/// The box and every lane of every circuit: what the worldgen lays.
pub struct Map {
    pub circuits: Vec<Circuit>,
    /// The cells of each circuit laid out in a box, read for every cell of every chunk the
    /// worldgen makes: an index where a lookup in the circuit's map took the most of a chunk.
    grids: Vec<Grid>,
}

/// The cells of a circuit in the box around them, in the coordinates of a lane.
struct Grid {
    min: [i32; 3],
    size: [i32; 3],
    cells: Vec<Option<Block>>,
}

impl Grid {
    fn of(circuit: &Circuit) -> Self {
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        for cell in circuit.cells.keys() {
            for axis in 0..3 {
                min[axis] = min[axis].min(cell[axis]);
                max[axis] = max[axis].max(cell[axis]);
            }
        }
        let size = [0, 1, 2].map(|axis| (max[axis] - min[axis] + 1).max(0));
        let mut grid = Self {
            min,
            size,
            cells: vec![None; (size[0] * size[1] * size[2]) as usize],
        };
        for (&cell, &block) in &circuit.cells {
            let index = grid.index(cell).expect("within its box");
            grid.cells[index] = Some(block);
        }
        grid
    }

    fn index(&self, cell: [i32; 3]) -> Option<usize> {
        let [x, y, z] = [0, 1, 2].map(|axis| cell[axis] - self.min[axis]);
        let [sx, sy, sz] = self.size;
        ((0..sx).contains(&x) && (0..sy).contains(&y) && (0..sz).contains(&z))
            .then(|| ((x * sy + y) * sz + z) as usize)
    }

    fn get(&self, cell: [i32; 3]) -> Option<Block> {
        self.index(cell).and_then(|index| self.cells[index])
    }
}

impl Default for Map {
    fn default() -> Self {
        Self::new()
    }
}

impl Map {
    pub fn new() -> Self {
        let circuits = circuits();
        let grids = circuits.iter().map(Grid::of).collect();
        Self { circuits, grids }
    }

    /// What the map holds at `(x, y, z)`.
    pub fn cell(&self, x: i32, y: i32, z: i32) -> Cell {
        let inside = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
        let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
        if inside && (y == BOX_Y || (wall && y > BOX_Y && y <= BOX_Y + BOX_WALL)) {
            return Cell::Glass;
        }
        let Some((circuit, _, lz)) = strip_of(z, self.circuits.len()) else {
            return Cell::Air;
        };
        self.grids[circuit]
            .get([x - START_X, y, lz])
            .map_or(Cell::Air, Cell::Block)
    }

    /// The highest block of the column `(x, z)`, if the map puts one there.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        if x.abs() <= BOX_HALF && z.abs() <= BOX_HALF {
            let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
            return Some(if wall { BOX_Y + BOX_WALL } else { BOX_Y });
        }
        let (circuit, _, lz) = strip_of(z, self.circuits.len())?;
        self.circuits[circuit]
            .columns
            .get(&(x - START_X, lz))
            .copied()
    }

    /// The regions of the worldgen: the box, and a region a lane, so that only the chunks a
    /// player comes near are made.
    pub fn regions(&self) -> Vec<([i32; 3], [i32; 3])> {
        let mut regions = vec![(
            [-BOX_HALF, BOX_Y, -BOX_HALF],
            [BOX_HALF, BOX_Y + BOX_WALL, BOX_HALF],
        )];
        let count = self.circuits.len();
        for (index, circuit) in self.circuits.iter().enumerate() {
            let (min, max) = circuit.bounds();
            for lane in 0..LANES {
                let o = lane_origin(index, lane, count);
                regions.push((
                    [min[0] + o[0], min[1], min[2] + o[2]],
                    [max[0] + o[0], max[1], max[2] + o[2]],
                ));
            }
        }
        regions
    }
}

/// `at` in the lane of origin `origin`, and back.
pub fn to_lane(at: [f32; 3], origin: [i32; 3]) -> [f32; 3] {
    [
        at[0] - origin[0] as f32,
        at[1] - origin[1] as f32,
        at[2] - origin[2] as f32,
    ]
}

pub fn to_world(at: [f32; 3], origin: [i32; 3]) -> [f32; 3] {
    [
        at[0] + origin[0] as f32,
        at[1] + origin[1] as f32,
        at[2] + origin[2] as f32,
    ]
}

/// The medals of a circuit, from the time of a clean run at the game's speeds: the Ember close
/// to it, bronze for a run that took its time.
pub fn medals(circuit: &Circuit) -> Medals {
    let round = |secs: f32| (secs * 2.0).ceil() as u64 * 500;
    let par = circuit.par_secs;
    Medals([
        round(par * 1.15),
        round(par * 1.4),
        round(par * 1.8),
        round(par * 2.5),
    ])
}

/// Where a target stands in a lane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    /// To be made to appear (the round starts, or its section stands again).
    #[default]
    Pending,
    /// Up, as the mob `(hi, lo)`.
    Up(u64, u64),
    /// Struck down.
    Down,
}

/// A target struck down: whether its section is now clear, its gate to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strike {
    pub section: usize,
    pub cleared: bool,
}

/// The lane of a player: its targets, and the gates it opened.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lane {
    pub player: u64,
    pub lane: usize,
    pub targets: Vec<Standing>,
    pub open: Vec<bool>,
}

impl Lane {
    pub fn new(player: u64, lane: usize, circuit: &Circuit) -> Self {
        Self {
            player,
            lane,
            targets: vec![Standing::Pending; circuit.targets.len()],
            open: vec![false; circuit.sections()],
        }
    }

    /// The targets struck down, and all of them.
    pub fn count(&self) -> (usize, usize) {
        let down = self
            .targets
            .iter()
            .filter(|t| **t == Standing::Down)
            .count();
        (down, self.targets.len())
    }

    /// The targets of `section` struck down, and all of them.
    pub fn count_in(&self, circuit: &Circuit, section: usize) -> (usize, usize) {
        let all: Vec<usize> = circuit.section_targets(section).collect();
        let down = all
            .iter()
            .filter(|&&index| self.targets[index] == Standing::Down)
            .count();
        (down, all.len())
    }

    /// Whether every target of `section` is down.
    pub fn cleared(&self, circuit: &Circuit, section: usize) -> bool {
        let (down, all) = self.count_in(circuit, section);
        down == all
    }

    /// Whether the checkpoint `checkpoint` counts: every target of every section before it is
    /// down. The finish counts with every target of the circuit down.
    pub fn counts(&self, circuit: &Circuit, checkpoint: usize) -> bool {
        (0..checkpoint.min(circuit.sections())).all(|section| self.cleared(circuit, section))
    }

    /// The target `index` is struck down; none if it was down already.
    pub fn strike(&mut self, circuit: &Circuit, index: usize) -> Option<Strike> {
        if self.targets[index] == Standing::Down {
            return None;
        }
        self.targets[index] = Standing::Down;
        let section = circuit.targets[index].section;
        let cleared = self.cleared(circuit, section) && !self.open[section];
        if cleared {
            self.open[section] = true;
        }
        Some(Strike { section, cleared })
    }

    /// The runner fell back to `checkpoint`: the targets of its section and of those after it
    /// stand again (those still up stay as they are), and their gates close. Returns the gates
    /// to close.
    pub fn fall(&mut self, circuit: &Circuit, checkpoint: usize) -> Vec<usize> {
        for (index, target) in circuit.targets.iter().enumerate() {
            if target.section >= checkpoint && self.targets[index] == Standing::Down {
                self.targets[index] = Standing::Pending;
            }
        }
        let mut closed = Vec::new();
        for (section, open) in self.open.iter_mut().enumerate().skip(checkpoint) {
            if *open {
                *open = false;
                closed.push(section);
            }
        }
        closed
    }
}

/// Whether a runner whose body's centre went from `from` to `to` in a tick ran into the body
/// of the target standing at `feet`, all in the same coordinates: its body swept along the way
/// against the target's, with a little to spare.
pub fn runs_into(from: [f32; 3], to: [f32; 3], feet: [f32; 3]) -> bool {
    let centre = [feet[0], feet[1] + course::TARGET_HEIGHT / 2.0, feet[2]];
    let half = [
        (physics::BODY_WIDTH + course::TARGET_WIDTH) / 2.0 + 0.3,
        (physics::BODY_HEIGHT + course::TARGET_HEIGHT) / 2.0 + 0.2,
        (physics::BODY_WIDTH + course::TARGET_WIDTH) / 2.0 + 0.3,
    ];
    // the segment against the box widened by the runner's body (slabs)
    let (mut enter, mut exit) = (0.0f32, 1.0f32);
    for axis in 0..3 {
        let (lo, hi) = (centre[axis] - half[axis], centre[axis] + half[axis]);
        let d = to[axis] - from[axis];
        if d.abs() < 1e-6 {
            if from[axis] < lo || from[axis] > hi {
                return false;
            }
        } else {
            let (a, b) = ((lo - from[axis]) / d, (hi - from[axis]) / d);
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return false;
            }
        }
    }
    true
}

/// A circuit in a round, as the race of the kit reads it: each player in its lane, its
/// checkpoints counting only once the targets before them are down.
pub struct Round<'a> {
    pub circuit: &'a Circuit,
    pub index: usize,
    pub circuits: usize,
    pub lanes: &'a [Lane],
    pub medals: Medals,
}

impl Round<'_> {
    fn lane(&self, player: u64) -> Option<&Lane> {
        self.lanes.iter().find(|lane| lane.player == player)
    }

    /// The origin of the lane `lane`.
    pub fn origin(&self, lane: usize) -> [i32; 3] {
        lane_origin(self.index, lane, self.circuits)
    }
}

impl Track for Round<'_> {
    /// The course of its circuit, as the hub keeps its ghosts. A run is recorded in the lane it
    /// was run in, and played there: alone, a runner runs the first lane, where its ghosts were
    /// run ([`Track::has_ghosts`]).
    fn ghost_course(&self) -> String {
        format!("redline-{}", self.circuit.id)
    }

    fn checkpoint_at(&self, at: [f32; 3]) -> Option<usize> {
        let local = to_lane(at, self.origin(0));
        self.circuit.pads.iter().position(|pad| pad.holds(local))
    }

    /// Under the lowest floor of its section: the same height in every lane.
    fn fallen(&self, at: [f32; 3], checkpoint: usize) -> bool {
        let section = checkpoint.min(self.circuit.lowest.len() - 1);
        at[1] < (self.circuit.lowest[section] - course::FALL_MARGIN) as f32
    }

    fn respawn(&self, checkpoint: usize) -> [f32; 3] {
        to_world(self.circuit.pads[checkpoint].top(), self.origin(0))
    }

    /// The start of each lane, a player a lane.
    fn start_positions(&self, count: usize) -> Vec<[f32; 3]> {
        (0..count)
            .map(|lane| to_world(self.circuit.pads[0].top(), self.origin(lane)))
            .collect()
    }

    fn medals(&self) -> Medals {
        self.medals
    }

    fn finish(&self) -> usize {
        self.circuit.sections()
    }

    fn checkpoint_of(&self, player: u64, at: [f32; 3]) -> Option<usize> {
        let lane = self.lane(player)?;
        let local = to_lane(at, self.origin(lane.lane));
        self.circuit
            .pads
            .iter()
            .position(|pad| pad.holds(local))
            .filter(|&checkpoint| lane.counts(self.circuit, checkpoint))
    }

    /// The checkpoint in the runner's own lane: its lane is its rank among the starts, as the
    /// gameplay deals them ([`Lane::lane`]).
    fn lane_respawn(&self, lane: usize, checkpoint: usize) -> [f32; 3] {
        to_world(self.circuit.pads[checkpoint].top(), self.origin(lane))
    }

    /// Alone only: in a race, a run recorded in one lane would play in another.
    fn has_ghosts(&self, runners: usize) -> bool {
        runners <= 1
    }

    /// The time, the targets down and those of the circuit, the checkpoint; the final time
    /// and the medal once finished.
    fn action_bar_for(&self, player: u64, elapsed_ms: u64, run: &Run) -> LangText {
        match (run.finished_ms, self.lane(player)) {
            (None, Some(lane)) => {
                let (down, all) = lane.count();
                lang(
                    "redline.bar",
                    &[
                        &rustcraft_minigame_kit::race::clock(elapsed_ms),
                        &down.to_string(),
                        &all.to_string(),
                        &run.checkpoint.to_string(),
                        &(self.finish() - 1).to_string(),
                    ],
                )
            }
            _ => action_bar_of(elapsed_ms, run, &self.medals, self.finish()),
        }
    }
}

#[cfg(test)]
mod tests;
