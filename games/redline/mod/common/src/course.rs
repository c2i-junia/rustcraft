//! The circuits of La Ligne Rouge, built in the coordinates of a lane: `x` along the way from
//! the west end of the start (0), `y` the height of the world, `z` across, the lane's middle row
//! 0. Each player runs its own copy of the circuit, in a lane of its own ([`crate::lane_origin`]).
//!
//! A circuit is a run of [`Build`] steps: floors three blocks wide over the void, jumps of each
//! kind (`Leap`), walls a mantle climbs, chimneys climbed by wall kicks, **chains** (gaps only
//! kills in the air cross, `physics::chain`), and targets. Each section ends on a red gate, the
//! **red line**, that opens once each target of the section is struck down, and a light blue
//! checkpoint after it; the last one is the gold finish.

use std::collections::HashMap;

use crate::physics::{self, Act, Chain};

/// The rows of a floor, and of a checkpoint.
pub const ROWS: [i32; 2] = [-1, 1];
pub const PAD_ROWS: [i32; 2] = [-2, 2];
/// The height of the start: the glass floor of the box, where the players wait.
pub const BASE: i32 = 64;
/// How high the panes of a gate stand over its floor, and its frame one more.
pub const GATE_HEIGHT: i32 = 4;
/// How far aside a sniper's target hangs, over the void: the bow strikes it.
pub const SNIPER_SIDE: f32 = 6.0;
/// How far under the lowest floor of its section a runner's feet go before it is taken back to
/// its last checkpoint.
pub const FALL_MARGIN: i32 = 6;

/// What a cell of a circuit holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Block {
    /// The floors along the way.
    Floor,
    /// The edge of a floor before a gap a dash or a chain crosses: where to take off.
    Edge,
    /// The light blue checkpoints.
    Pad,
    /// The start and the finish.
    Gold,
    /// The walls of the chimneys and a mantle's walls.
    Wall,
    /// The frame of a gate.
    Frame,
    /// The red panes of a gate, while it is closed.
    Gate,
}

/// How a jump across a gap is made, the most it asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leap {
    /// A sprinting jump.
    Sprint,
    /// A slide's long jump on the flat.
    Long,
    /// A sprinting jump and the air jump at its top.
    AirJump,
    /// A sprinting jump, the air jump at its top and a dash at the top of that.
    Dash,
}

impl Leap {
    /// The plan of its flight (`physics::fly`).
    pub fn plan(self) -> Vec<(f32, Act)> {
        let apex = physics::to_apex();
        match self {
            Leap::Sprint | Leap::Long => Vec::new(),
            Leap::AirJump => vec![(apex, Act::AirJump)],
            Leap::Dash => vec![(apex, Act::AirJump), (2.0 * apex, Act::Dash)],
        }
    }

    /// The widest gap it clears to a floor `rise` blocks higher, with the margins.
    pub fn max_gap(self, rise: i32) -> i32 {
        match self {
            Leap::Sprint => physics::clears(physics::SPRINT, rise),
            Leap::Long => physics::clears(physics::long_jump_speed(), rise),
            Leap::AirJump | Leap::Dash => {
                let points = physics::fly(physics::CHAIN_SLACK, &self.plan(), rise as f32);
                physics::landing(&points, rise as f32)
                    .map_or(0, |reach| (reach - physics::CHAIN_MARGIN).floor() as i32)
            }
        }
    }

    /// How long it is in the air, in seconds, to a floor `rise` blocks higher.
    fn secs(self, rise: i32) -> f32 {
        let points = physics::fly(1.0, &self.plan(), rise as f32);
        points.last().map_or(0.0, |point| point.t)
    }
}

/// A move a circuit asks for, where it asks for it: what the tests check against the physics.
#[derive(Clone, Debug, PartialEq)]
pub enum Feat {
    /// A jump along +x across `gap` empty columns from the floor block `from`, its last, to a
    /// floor `rise` blocks higher (under it for a negative one).
    Leap {
        from: [i32; 3],
        gap: i32,
        rise: i32,
        leap: Leap,
    },
    /// A wall `rise` high whose lowest cell is `at`, climbed by a jump and a mantle.
    Mantle { at: [i32; 3], rise: i32 },
    /// A chimney two blocks wide climbed by wall kicks, its floor `floor` and its ledges `steps`
    /// apart.
    Chimney { floor: [i32; 3], steps: Vec<i32> },
    /// A chain off the floor block `from`: its gap, and its targets, which only kills cross.
    Chain { from: [i32; 3], chain: Chain },
}

/// What a target asks to be struck down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    /// On the floor, in the way: the dagger, or a dash through it.
    Runway,
    /// Over a gap, at the height of a dash across it: a dash through it, or an arrow.
    Hanging,
    /// A link of a chain: struck down in the air, it gives the air jump and the dash back.
    Chain,
    /// Aside over the void: the bow.
    Sniper,
}

/// A target of a circuit: where its feet are, in the lane's coordinates, its section, and what
/// it asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub feet: [f32; 3],
    pub section: usize,
    pub kind: TargetKind,
}

impl Target {
    /// The centre of its body.
    pub fn centre(&self) -> [f32; 3] {
        let [x, y, z] = self.feet;
        [x, y + TARGET_HEIGHT / 2.0, z]
    }
}

/// The size of a target's body (`redline_target` in the content), its height and width.
pub const TARGET_HEIGHT: f32 = 1.6;
pub const TARGET_WIDTH: f32 = 0.7;

/// A checkpoint, the start and the finish included: its columns, its rows (`PAD_ROWS`), and
/// the level of its blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pad {
    pub xs: [i32; 2],
    pub level: i32,
}

impl Pad {
    /// The feet of a runner at its middle.
    pub fn top(&self) -> [f32; 3] {
        [
            (self.xs[0] + self.xs[1] + 1) as f32 / 2.0,
            (self.level + 1) as f32,
            0.5,
        ]
    }

    /// Whether the feet `at` stand on it or just over it.
    pub fn holds(&self, at: [f32; 3]) -> bool {
        let reach = physics::BODY_WIDTH / 2.0 - 0.1;
        let top = (self.level + 1) as f32;
        at[0] >= self.xs[0] as f32 - reach
            && at[0] <= (self.xs[1] + 1) as f32 + reach
            && at[2] >= PAD_ROWS[0] as f32 - reach
            && at[2] <= (PAD_ROWS[1] + 1) as f32 + reach
            && at[1] >= top - 0.25
            && at[1] <= top + 3.0
    }
}

/// The gate at the end of a section: its column and the level of its floor. Its panes fill the
/// floor's rows, `GATE_HEIGHT` high over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub x: i32,
    pub level: i32,
}

impl Gate {
    /// The corners of its panes.
    pub fn panes(&self) -> ([i32; 3], [i32; 3]) {
        (
            [self.x, self.level + 1, ROWS[0]],
            [self.x, self.level + GATE_HEIGHT, ROWS[1]],
        )
    }
}

/// A circuit, built.
#[derive(Clone, Debug)]
pub struct Circuit {
    /// Its name in the option `circuit` and in the course of its ghosts.
    pub id: &'static str,
    pub cells: HashMap<[i32; 3], Block>,
    /// The highest cell of each column `(x, z)`.
    pub columns: HashMap<(i32, i32), i32>,
    pub targets: Vec<Target>,
    /// The start, a checkpoint after each gate, the finish last.
    pub pads: Vec<Pad>,
    /// The gate at the end of each section.
    pub gates: Vec<Gate>,
    /// The lowest floor of each section, its pads included.
    pub lowest: Vec<i32>,
    pub feats: Vec<Feat>,
    /// The time of a clean run, in seconds: the sum of its moves at the game's speeds.
    pub par_secs: f32,
}

impl Circuit {
    /// Its sections: the gates.
    pub fn sections(&self) -> usize {
        self.gates.len()
    }

    /// The targets of `section`, by their indices in `targets`.
    pub fn section_targets(&self, section: usize) -> impl Iterator<Item = usize> + '_ {
        self.targets
            .iter()
            .enumerate()
            .filter(move |(_, target)| target.section == section)
            .map(|(index, _)| index)
    }

    /// The box of cells it fills, corners included, its targets too.
    pub fn bounds(&self) -> ([i32; 3], [i32; 3]) {
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        let points = self
            .cells
            .keys()
            .copied()
            .chain(self.targets.iter().map(|target| {
                let [x, y, z] = target.feet;
                [x.floor() as i32, y.floor() as i32 + 2, z.floor() as i32]
            }));
        for point in points {
            for axis in 0..3 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        (min, max)
    }
}

/// A circuit being built: where the way stands, its section, and what it laid.
pub struct Build {
    x: i32,
    level: i32,
    section: usize,
    circuit: Circuit,
}

impl Build {
    /// A circuit `id` from its gold start, five columns long.
    pub fn new(id: &'static str) -> Self {
        let mut build = Build {
            x: 0,
            level: BASE,
            section: 0,
            circuit: Circuit {
                id,
                cells: HashMap::new(),
                columns: HashMap::new(),
                targets: Vec::new(),
                pads: Vec::new(),
                gates: Vec::new(),
                lowest: vec![BASE],
                feats: Vec::new(),
                par_secs: 0.0,
            },
        };
        build.pad(5, Block::Gold);
        build
    }

    fn set(&mut self, at: [i32; 3], block: Block) {
        self.circuit.cells.insert(at, block);
        let top = self.circuit.columns.entry((at[0], at[2])).or_insert(at[1]);
        *top = (*top).max(at[1]);
    }

    fn fill(&mut self, from: [i32; 3], to: [i32; 3], block: Block) {
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    self.set([x, y, z], block);
                }
            }
        }
    }

    fn floor_at(&mut self, xs: [i32; 2], level: i32, rows: [i32; 2], block: Block) {
        self.fill([xs[0], level, rows[0]], [xs[1], level, rows[1]], block);
        let lowest = &mut self.circuit.lowest[self.section];
        *lowest = (*lowest).min(level);
    }

    fn pad(&mut self, n: i32, block: Block) {
        let xs = [self.x, self.x + n - 1];
        self.floor_at(xs, self.level, PAD_ROWS, block);
        self.circuit.pads.push(Pad {
            xs,
            level: self.level,
        });
        self.x += n;
        self.par(n as f32 / physics::SPRINT);
    }

    fn par(&mut self, secs: f32) {
        self.circuit.par_secs += secs;
    }

    /// The block under the feet before a gap: the last floor column, in the middle row.
    fn edge(&self) -> [i32; 3] {
        [self.x - 1, self.level, 0]
    }

    /// `n` columns of floor.
    pub fn run(mut self, n: i32) -> Self {
        self.floor_at([self.x, self.x + n - 1], self.level, ROWS, Block::Floor);
        self.x += n;
        self.par(n as f32 / physics::SPRINT);
        self
    }

    /// Marks the last column of floor as an edge to take off from.
    fn mark_edge(&mut self) {
        let x = self.x - 1;
        self.fill(
            [x, self.level, ROWS[0]],
            [x, self.level, ROWS[1]],
            Block::Edge,
        );
    }

    /// `n` empty columns crossed by `leap`, to a floor `rise` higher.
    pub fn leap(mut self, n: i32, rise: i32, leap: Leap) -> Self {
        let from = self.edge();
        if matches!(leap, Leap::Dash) {
            self.mark_edge();
        }
        self.circuit.feats.push(Feat::Leap {
            from,
            gap: n,
            rise,
            leap,
        });
        self.par(leap.secs(rise));
        self.x += n;
        self.level += rise;
        self
    }

    /// A wall two blocks high, climbed by a jump and a mantle: the next run is on its top.
    pub fn up(mut self) -> Self {
        let at = [self.x, self.level + 1, 0];
        self.circuit.feats.push(Feat::Mantle { at, rise: 2 });
        self.fill(
            [self.x, self.level + 1, ROWS[0]],
            [self.x, self.level + 2, ROWS[1]],
            Block::Wall,
        );
        self.level += 2;
        self.par(0.4);
        self
    }

    /// A step `drop` blocks down.
    pub fn down(mut self, drop: i32) -> Self {
        self.level -= drop;
        self.par((2.0 * drop as f32 / physics::GRAVITY).sqrt());
        self
    }

    /// A chimney climbed by wall kicks, its ledges `steps` apart one a side in turn, its exit on
    /// its east wall (The Skyway's): four columns, the west wall with a door at the floor, two
    /// inside, the east wall, walled on both sides of the rows.
    pub fn chimney(mut self, steps: &[i32]) -> Self {
        let x = self.x;
        let floor = self.level;
        let top = floor + steps.iter().sum::<i32>();
        let [r0, r1] = ROWS;
        self.floor_at([x, x + 3], floor, [r0 - 1, r1 + 1], Block::Floor);
        self.fill([x, floor + 3, r0 - 1], [x, top, r1 + 1], Block::Wall);
        self.fill(
            [x + 3, floor + 1, r0 - 1],
            [x + 3, top - 1, r1 + 1],
            Block::Wall,
        );
        self.fill([x + 3, top, r0], [x + 3, top, r1], Block::Floor);
        for z in [r0 - 1, r1 + 1] {
            self.fill([x, floor + 1, z], [x + 3, top, z], Block::Wall);
        }
        let mut level = floor;
        for (k, step) in steps[..steps.len() - 1].iter().enumerate() {
            level += step;
            let side = if k % 2 == 0 { x + 2 } else { x + 1 };
            self.fill([side, level, r0], [side, level, r1], Block::Floor);
        }
        self.circuit.feats.push(Feat::Chimney {
            floor: [x + 1, floor, 0],
            steps: steps.to_vec(),
        });
        self.par(0.9 * steps.len() as f32 + 0.6);
        self.x = x + 4;
        self.level = top;
        self
    }

    fn target(&mut self, feet: [f32; 3], kind: TargetKind) {
        self.circuit.targets.push(Target {
            feet,
            section: self.section,
            kind,
        });
    }

    /// A target on the floor, `back` columns before the end of the floor laid.
    pub fn runway(mut self, back: i32) -> Self {
        let x = (self.x - 1 - back) as f32 + 0.5;
        self.target([x, (self.level + 1) as f32, 0.5], TargetKind::Runway);
        self
    }

    /// A target aside over the void by the floor `back` columns before its end, `side` the
    /// side (1 south, -1 north), `height` over the floor: the bow's.
    pub fn sniper(mut self, back: i32, side: f32, height: f32) -> Self {
        let x = (self.x - 1 - back) as f32 + 0.5;
        let feet = [
            x,
            (self.level + 1) as f32 + height,
            0.5 + side * SNIPER_SIDE,
        ];
        self.target(feet, TargetKind::Sniper);
        self
    }

    /// A gap a dash crosses (`Leap::Dash`), `n` columns, a target hanging halfway through the
    /// dash, where it passes.
    pub fn hanging(mut self, n: i32) -> Self {
        let leap = Leap::Dash;
        let points = physics::fly(physics::CHAIN_SLACK, &leap.plan(), 0.0);
        let dash_at = 2.0 * physics::to_apex() + physics::DASH_MS as f32 / 2000.0;
        let mid = points
            .iter()
            .find(|point| point.t >= dash_at)
            .copied()
            .expect("a dash within the flight");
        let feet = [
            self.x as f32 + mid.x,
            (self.level + 1) as f32 + mid.y + 0.1,
            0.5,
        ];
        self.target(feet, TargetKind::Hanging);
        self.leap(n, 0, leap)
    }

    /// A chain of `kills` targets: a gap only kills in the air cross (`physics::chain`).
    pub fn chain(mut self, kills: usize) -> Self {
        let chain = physics::chain(kills);
        let from = self.edge();
        self.mark_edge();
        for &(x, y) in &chain.targets {
            // the target's body about the runner's, which goes level through it
            let feet = [self.x as f32 + x, (self.level + 1) as f32 + y + 0.1, 0.5];
            self.target(feet, TargetKind::Chain);
        }
        let (plan, _) = physics::chain_plan(kills);
        let secs = physics::fly(1.0, &plan, 0.0).last().map_or(0.0, |p| p.t);
        self.par(secs);
        self.x += chain.gap;
        self.circuit.feats.push(Feat::Chain { from, chain });
        self
    }

    /// The end of a section: a column of floor under the red gate, its frame about it, and the
    /// checkpoint after it (the gold finish after the last).
    pub fn gate(mut self, finish: bool) -> Self {
        let (x, level) = (self.x, self.level);
        self.floor_at([x, x], level, PAD_ROWS, Block::Floor);
        let [r0, r1] = PAD_ROWS;
        let top = level + GATE_HEIGHT + 1;
        self.fill([x, level + 1, r0], [x, top, r0], Block::Frame);
        self.fill([x, level + 1, r1], [x, top, r1], Block::Frame);
        self.fill([x, top, r0], [x, top, r1], Block::Frame);
        let gate = Gate { x, level };
        let (from, to) = gate.panes();
        self.fill(from, to, Block::Gate);
        self.circuit.gates.push(gate);
        self.x += 1;
        self.par(1.0 / physics::SPRINT);
        self.section += 1;
        self.circuit.lowest.push(level);
        if finish {
            self.pad(5, Block::Gold);
        } else {
            self.pad(4, Block::Pad);
        }
        self
    }

    pub fn done(self) -> Circuit {
        let mut circuit = self.circuit;
        // the finish has no section of its own
        circuit.lowest.truncate(circuit.gates.len());
        circuit
    }
}

/// The circuits, in the order of the option `circuit`.
pub fn circuits() -> Vec<Circuit> {
    vec![ligne(), fil(), crete()]
}

/// **La Ligne**: the first, a lesson of each move. A target on the runway, a dash through a
/// hanging one, a first chain, a sniper's target, a chimney, and two chains to the finish.
fn ligne() -> Circuit {
    Build::new("ligne")
        // the runway
        .run(8)
        .runway(2)
        .run(4)
        .leap(3, 0, Leap::Sprint)
        .run(4)
        .up()
        .run(5)
        .runway(1)
        .hanging(9)
        .run(4)
        .gate(false)
        // the first chain
        .run(5)
        .chain(2)
        .run(5)
        .sniper(2, 1.0, 2.0)
        .leap(4, 0, Leap::Long)
        .run(5)
        .gate(false)
        // the chimney
        .run(3)
        .runway(1)
        .chimney(&[4, 4])
        .run(4)
        .sniper(1, -1.0, 1.0)
        .leap(4, 0, Leap::AirJump)
        .run(3)
        .down(4)
        .run(4)
        .runway(0)
        .gate(false)
        // the red line
        .run(5)
        .chain(2)
        .run(3)
        .hanging(9)
        .run(3)
        .chain(2)
        .run(3)
        .gate(true)
        .done()
}

/// **Le Fil**: the wire, chains back to back, three kills long, with dashes between.
fn fil() -> Circuit {
    Build::new("fil")
        .run(6)
        .runway(1)
        .hanging(9)
        .run(3)
        .chain(2)
        .run(4)
        .gate(false)
        .run(4)
        .chain(3)
        .run(4)
        .sniper(1, 1.0, 1.0)
        .leap(3, 1, Leap::AirJump)
        .run(4)
        .gate(false)
        .run(3)
        .hanging(9)
        .run(2)
        .up()
        .run(3)
        .runway(0)
        .chain(2)
        .run(4)
        .gate(false)
        .run(4)
        .sniper(2, -1.0, 2.0)
        .chain(3)
        .run(3)
        .hanging(8)
        .run(4)
        .gate(true)
        .done()
}

/// **La Crête**: the ridge, up and down: chimneys, walls, drops and long jumps between the
/// chains.
fn crete() -> Circuit {
    Build::new("crete")
        .run(5)
        .runway(1)
        .chimney(&[4, 4])
        .run(4)
        .chain(2)
        .run(4)
        .gate(false)
        .run(3)
        .up()
        .run(3)
        .up()
        .run(4)
        .runway(1)
        .sniper(0, 1.0, 2.0)
        .leap(4, 0, Leap::Long)
        .run(3)
        .down(3)
        .run(3)
        .hanging(9)
        .run(3)
        .gate(false)
        .run(3)
        .chimney(&[5, 4])
        .run(3)
        .chain(2)
        .run(3)
        .runway(0)
        .gate(false)
        .run(4)
        .down(4)
        .run(4)
        .sniper(1, -1.0, 1.0)
        .chain(3)
        .run(4)
        .leap(4, 0, Leap::AirJump)
        .run(3)
        .gate(true)
        .done()
}
