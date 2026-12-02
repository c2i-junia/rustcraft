//! The map of Rail Rush and its rules, shared by its worldgen and its gameplay: three circuits of
//! rails over the void, each a copy per lane side by side, and over the start of each a glass
//! stand where the players wait for their run and watch the others.
//!
//! A circuit is a line of rails written as pieces ([`Piece`]): straights, boosters (powered
//! rails an inverter beside each keeps powered), curves, slopes, and forks. At a fork the main
//! line takes a detour, and a shortcut goes straight on over a bridge whose middle (its gap)
//! opens and closes on a cycle ([`Cycle`]); a signal beside the junction shows whether it is
//! open, closing or closed. A rider chooses its way live, looking toward the signal as it comes
//! (the gameplay turns the junction's rail and the merge's): a shortcut that closes before it
//! is crossed drops the minecart into the void, and the rider starts again from the station
//! before the fork.
//!
//! The worldgen lays what is no rail (the beds, the inverters, the signals, the arches, the
//! stands); the engine's rails have a shape the worldgen cannot give, so the gameplay lays them
//! (`world::set_rail`) as their chunks load.
//!
//! A plain library with no import of the game, tested natively: its tests follow every rail of
//! every circuit to the next as a minecart does, and check the boosters' power, the lanes, the
//! forks, the cycles and the scoring.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The height of the rails' cells on the flat; their bed is the block under them.
pub const TRACK_Y: i32 = 64;
/// The circuits of a game, raced in order.
pub const CIRCUITS: usize = 3;
/// The most lanes of a circuit: one a player in a grand prix.
pub const LANES: usize = 8;
/// The distance between two lanes of a circuit, on z, and between two circuits.
pub const LANE_GAP: i32 = 18;
pub const CIRCUIT_GAP: i32 = 200;

/// The stand over the start of each circuit: its glass floor's height, its span on x, and its
/// half width on z around the lane 0. Its walls are 2 high.
pub const STAND_Y: i32 = TRACK_Y + 8;
pub const STAND_X: [i32; 2] = [-10, -3];
pub const STAND_HALF_Z: i32 = 4;
pub const STAND_WALL: i32 = 2;
/// Where the players wait for the game, and the spectators watch from: the stand of the first
/// circuit, near the world's origin.
pub const WAITING_SPAWN: [f32; 3] = [-6.5, (STAND_Y + 1) as f32, 0.5];

/// The cells of the main line before a junction where its station stands: where a rider starts
/// again after a fall, and from where it chooses its way at the fork.
pub const STATION_BACK: usize = 6;
/// The rails after the finish, to the buffer that ends the line.
pub const RUN_OUT: usize = 3;
/// How far a rider's feet may be from a checkpoint's cell to pass it: across, and up or down.
pub const PASS_REACH: f32 = 1.6;
pub const PASS_HEIGHT: f32 = 2.5;
/// Feet this far under the lowest rail of the circuit fell off it.
pub const FALL_DEPTH: f32 = 8.0;
/// A rider looking more than this toward the signal's side, as the cosine of the angle between
/// its look and the way ahead (about 20 degrees), takes the shortcut.
pub const LOOK_SIDE: f32 = 0.34;
/// A rider closer than this to its junction's centre has chosen: the rails of the fork are left
/// as they are until it is past.
pub const LOCK_REACH: f32 = 1.4;

/// The longest a run lasts: past it, a rider not at the finish did not finish.
pub const RUN_LIMIT_SECS: u64 = 75;
/// The seconds of the countdown before a run, and of the pause after it.
pub const COUNTDOWN_SECS: u64 = 3;
pub const PAUSE_SECS: u64 = 5;
/// A rider whose minecart moved less than `STUCK_BLOCKS` in `STUCK_SECS` goes back to its
/// station.
pub const STUCK_SECS: u64 = 6;
pub const STUCK_BLOCKS: f32 = 0.5;
/// The seconds before it closes that a shortcut's signal turns yellow.
pub const WARN_SECS: u32 = 2;
/// The circuits a duel's winner needs.
pub const DUEL_WINS: u32 = 2;
/// The points of a circuit of a grand prix, by place at the finish; a rider who did not finish
/// scores none.
pub const PRIX_POINTS: [u32; 8] = [10, 8, 6, 5, 4, 3, 2, 1];

pub const TICKS_PER_SECOND: u64 = 20;
/// The box of a player (`shared::players::PLAYER_HEIGHT`).
pub const PLAYER_HEIGHT: f32 = 1.8;

/// The blocks of the map: the beds of the main line, of the shortcuts and of their gaps, the
/// buffers at the ends, the inverters of the boosters and the block each stands on, the signals
/// (open, closing, closed), the arches of the start and of the finish, and the glass of the
/// stands.
pub const BED_BLOCK: &str = "spruce_planks";
pub const SHORT_BED_BLOCK: &str = "orange_concrete";
pub const GAP_BED_BLOCK: &str = "yellow_terracotta";
pub const BUFFER_BLOCK: &str = "polished_basalt";
pub const INVERTER_BLOCK: &str = "inverter";
pub const SUPPORT_BLOCK: &str = "polished_basalt";
pub const SIGNAL_BLOCKS: [&str; 3] = ["lime_concrete", "yellow_concrete", "red_concrete"];
pub const START_BLOCK: &str = "gold_block";
pub const FINISH_BLOCKS: [&str; 2] = ["white_concrete", "black_concrete"];
pub const GLASS_BLOCK: &str = "glass";
/// The minecart each rider rides, and the icon of the intro's rules.
pub const MINECART: &str = "minecart";
pub const RAIL_ITEM: &str = "rail";
pub const POWERED_RAIL_ITEM: &str = "powered_rail";

/// A horizontal way, `[x, z]`: north is -z, east +x.
pub type Way = [i32; 2];
pub const NORTH: Way = [0, -1];
pub const SOUTH: Way = [0, 1];
pub const EAST: Way = [1, 0];
pub const WEST: Way = [-1, 0];

fn neg([x, z]: Way) -> Way {
    [-x, -z]
}

/// The way on the left of one going `way`.
pub fn left([x, z]: Way) -> Way {
    [z, -x]
}

/// The way on the right of one going `way`.
pub fn right([x, z]: Way) -> Way {
    [-z, x]
}

fn step([x, y, z]: [i32; 3], [dx, dz]: Way, dy: i32) -> [i32; 3] {
    [x + dx, y + dy, z + dz]
}

/// The shape of a rail, as the engine's (`shared::world::rails::RailShape`) and the mod API's
/// `rail-shape`, in the same order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shape {
    NorthSouth,
    EastWest,
    AscendingEast,
    AscendingWest,
    AscendingNorth,
    AscendingSouth,
    SouthEast,
    SouthWest,
    NorthWest,
    NorthEast,
}

impl Shape {
    /// The two ends of a rail of this shape: the side of its cell each reaches, and how high
    /// it is there, 0 or 1 block, as the engine's.
    pub fn ends(self) -> [(Way, i32); 2] {
        match self {
            Shape::NorthSouth => [(NORTH, 0), (SOUTH, 0)],
            Shape::EastWest => [(WEST, 0), (EAST, 0)],
            Shape::AscendingEast => [(WEST, 0), (EAST, 1)],
            Shape::AscendingWest => [(EAST, 0), (WEST, 1)],
            Shape::AscendingNorth => [(SOUTH, 0), (NORTH, 1)],
            Shape::AscendingSouth => [(NORTH, 0), (SOUTH, 1)],
            Shape::SouthEast => [(SOUTH, 0), (EAST, 0)],
            Shape::SouthWest => [(SOUTH, 0), (WEST, 0)],
            Shape::NorthWest => [(NORTH, 0), (WEST, 0)],
            Shape::NorthEast => [(NORTH, 0), (EAST, 0)],
        }
    }

    /// The flat shape that joins the sides `a` and `b`; none for the same side twice.
    pub fn joining(a: Way, b: Way) -> Option<Shape> {
        if a == b {
            return None;
        }
        if a == neg(b) {
            return Some(if a[0] != 0 {
                Shape::EastWest
            } else {
                Shape::NorthSouth
            });
        }
        let has = |side| a == side || b == side;
        Some(match (has(NORTH), has(EAST)) {
            (false, true) => Shape::SouthEast,
            (false, false) => Shape::SouthWest,
            (true, false) => Shape::NorthWest,
            (true, true) => Shape::NorthEast,
        })
    }

    /// A slope rising toward `way`.
    pub fn rising(way: Way) -> Shape {
        match way {
            EAST => Shape::AscendingEast,
            WEST => Shape::AscendingWest,
            NORTH => Shape::AscendingNorth,
            _ => Shape::AscendingSouth,
        }
    }

    pub fn is_curve(self) -> bool {
        let [(a, _), (b, _)] = self.ends();
        a != neg(b)
    }
}

/// Whether the rail of `shape` at `at` has an end that leads to the cell `to`: beside it, a
/// block higher beyond its high end, or a block lower, where a slope comes down to it.
pub fn leads_to(shape: Shape, at: [i32; 3], to: [i32; 3]) -> bool {
    shape.ends().into_iter().any(|(side, rise)| {
        let beyond = step(at, side, rise);
        beyond == to || step(beyond, [0, 0], -1) == to
    })
}

/// Whether a minecart rolls from the rail `a` onto the rail `b`, as the engine's `next_rail`:
/// an end of each leads to the other.
pub fn joined(a: (Shape, [i32; 3]), b: (Shape, [i32; 3])) -> bool {
    leads_to(a.0, a.1, b.1) && leads_to(b.0, b.1, a.1)
}

/// A piece of a circuit, from the way the line goes.
#[derive(Clone, Copy, Debug)]
pub enum Piece {
    /// Rails straight on.
    Straight(u8),
    /// Powered rails straight on, along x only: the inverter that powers each stands south of
    /// it.
    Boost(u8),
    /// A curve to the left or to the right.
    Left,
    Right,
    /// Slopes up or down, a block a rail.
    Up(u8),
    Down(u8),
    /// A fork: the main line and the shortcut part at a junction and meet again at a merge.
    Fork(&'static ForkSpec),
}

/// A fork, from its junction. Each branch starts at the junction's cell (a branch that starts
/// with a curve turns there) and ends going into the merge's; the shortcut goes on from the
/// merge the way it came, and the main line turns there. The rails `gap` of the shortcut (from
/// the first after the junction) are its bridge's middle, there only while it is open.
#[derive(Debug)]
pub struct ForkSpec {
    pub main: &'static [Piece],
    pub short: &'static [Piece],
    pub gap: (usize, usize),
    pub cycle: Cycle,
}

/// The cycle of a shortcut, in seconds from the start of a run: open for `open`, then closed
/// for `closed`, from `offset` into the cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub open: u32,
    pub closed: u32,
    pub offset: u32,
}

/// What a shortcut's signal shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Gate {
    Open,
    /// Open, and closing in `WARN_SECS` at most.
    Closing,
    Closed,
}

impl Gate {
    /// The block of the signal.
    pub fn signal(self) -> &'static str {
        SIGNAL_BLOCKS[self as usize]
    }

    pub fn is_open(self) -> bool {
        self != Gate::Closed
    }
}

impl Cycle {
    /// The gate `ticks` into a run.
    pub fn gate(&self, ticks: u64) -> Gate {
        let period = u64::from(self.open + self.closed) * TICKS_PER_SECOND;
        let at = (ticks + u64::from(self.offset) * TICKS_PER_SECOND) % period;
        let open = u64::from(self.open) * TICKS_PER_SECOND;
        if at >= open {
            Gate::Closed
        } else if open - at <= u64::from(WARN_SECS) * TICKS_PER_SECOND {
            Gate::Closing
        } else {
            Gate::Open
        }
    }
}

/// A rail of a circuit: its cell, its shape, and whether it is a booster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rail {
    pub at: [i32; 3],
    pub shape: Shape,
    pub boost: bool,
}

/// A fork of a laid circuit.
#[derive(Clone, Debug)]
pub struct Fork {
    pub junction: [i32; 3],
    pub merge: [i32; 3],
    /// The shapes of the junction's rail and of the merge's, `[main, shortcut]` each.
    pub junction_shapes: [Shape; 2],
    pub merge_shapes: [Shape; 2],
    /// The rails of the shortcut between them, and those of its gap among them.
    pub short: Vec<Rail>,
    pub gap: std::ops::Range<usize>,
    /// The side of the junction the signal stands on, and its cell (2 blocks high from there).
    pub side: Way,
    pub signal: [i32; 3],
    /// The way the line goes into the junction.
    pub way: Way,
    pub cycle: Cycle,
}

/// What a checkpoint of a circuit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    Start,
    /// The station before the fork: a rider starts again here after a fall, and chooses its way.
    Station(usize),
    /// The merge after the fork.
    Merge(usize),
    Finish,
}

/// A checkpoint: its rail's cell, and the way the line goes there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub mark: Mark,
    pub at: [i32; 3],
    pub way: Way,
}

/// A circuit laid on a lane.
#[derive(Clone, Debug)]
pub struct Circuit {
    /// The rails of the main line, in order, the junctions and the merges with their main
    /// shapes, the run out after the finish included.
    pub rails: Vec<Rail>,
    pub forks: Vec<Fork>,
    pub checkpoints: Vec<Checkpoint>,
    /// The buffers before the first rail and after the last.
    pub buffers: [[i32; 3]; 2],
}

/// The name of each circuit, a key of the language files.
pub const CIRCUIT_KEYS: [&str; CIRCUITS] = [
    "rail.circuit.dawn",
    "rail.circuit.gorge",
    "rail.circuit.ember",
];
/// The English names, for the side panel and the chat.
pub const CIRCUIT_NAMES: [&str; CIRCUITS] = ["Dawn Line", "The Gorge", "Ember Run"];

use Piece::*;

/// The circuits, each from its start going east, within 7 blocks of its lane on z.
pub const PIECES: [&[Piece]; CIRCUITS] = [
    // Dawn Line: two forks whose shortcuts stay open long
    &[
        Straight(2),
        Boost(3),
        Straight(4),
        Fork(&ForkSpec {
            main: &[
                Right,
                Straight(4),
                Left,
                Boost(2),
                Straight(6),
                Left,
                Straight(4),
            ],
            short: &[Straight(8)],
            gap: (3, 3),
            cycle: Cycle {
                open: 7,
                closed: 3,
                offset: 0,
            },
        }),
        Straight(3),
        Boost(3),
        Straight(4),
        Up(2),
        Straight(3),
        Down(2),
        Straight(8),
        Fork(&ForkSpec {
            main: &[Left, Straight(4), Right, Straight(8), Right, Straight(4)],
            short: &[Straight(8)],
            gap: (3, 3),
            cycle: Cycle {
                open: 6,
                closed: 3,
                offset: 2,
            },
        }),
        Straight(2),
        Boost(3),
        Straight(10),
    ],
    // The Gorge: slopes, three forks, one with a long bridge
    &[
        Straight(2),
        Boost(4),
        Straight(3),
        Down(3),
        Straight(6),
        Fork(&ForkSpec {
            main: &[
                Left,
                Straight(5),
                Right,
                Boost(2),
                Straight(6),
                Right,
                Straight(5),
            ],
            short: &[Straight(8)],
            gap: (2, 4),
            cycle: Cycle {
                open: 5,
                closed: 4,
                offset: 1,
            },
        }),
        Straight(2),
        Boost(3),
        Straight(3),
        Up(3),
        Straight(6),
        Fork(&ForkSpec {
            main: &[Right, Straight(3), Left, Straight(4), Left, Straight(3)],
            short: &[Straight(4)],
            gap: (1, 2),
            cycle: Cycle {
                open: 4,
                closed: 3,
                offset: 0,
            },
        }),
        Straight(2),
        Boost(2),
        Straight(4),
        Down(2),
        Straight(6),
        Fork(&ForkSpec {
            main: &[
                Right,
                Straight(5),
                Left,
                Boost(3),
                Straight(7),
                Left,
                Straight(5),
            ],
            short: &[Straight(10)],
            gap: (3, 4),
            cycle: Cycle {
                open: 5,
                closed: 5,
                offset: 3,
            },
        }),
        Straight(2),
        Boost(2),
        Straight(10),
    ],
    // Ember Run: quick cycles, a fork right after another
    &[
        Straight(2),
        Boost(4),
        Straight(6),
        Fork(&ForkSpec {
            main: &[Left, Straight(4), Right, Straight(6), Right, Straight(4)],
            short: &[Straight(6)],
            gap: (2, 2),
            cycle: Cycle {
                open: 3,
                closed: 2,
                offset: 0,
            },
        }),
        Straight(2),
        Boost(3),
        Straight(6),
        Fork(&ForkSpec {
            main: &[
                Right,
                Straight(5),
                Left,
                Boost(2),
                Straight(4),
                Left,
                Straight(5),
            ],
            short: &[Straight(6)],
            gap: (2, 2),
            cycle: Cycle {
                open: 4,
                closed: 3,
                offset: 1,
            },
        }),
        Straight(2),
        Up(2),
        Straight(2),
        Down(2),
        Boost(3),
        Straight(6),
        Fork(&ForkSpec {
            main: &[
                Left,
                Straight(6),
                Right,
                Boost(3),
                Straight(6),
                Right,
                Straight(6),
            ],
            short: &[Straight(9)],
            gap: (2, 5),
            cycle: Cycle {
                open: 4,
                closed: 4,
                offset: 2,
            },
        }),
        Straight(2),
        Boost(3),
        Straight(4),
        Down(2),
        Straight(8),
    ],
];

/// A walker that lays rails from a cell, going a way.
struct Walker {
    at: [i32; 3],
    way: Way,
    rails: Vec<Rail>,
}

impl Walker {
    fn push(&mut self, shape: Shape, boost: bool) {
        self.rails.push(Rail {
            at: self.at,
            shape,
            boost,
        });
    }

    /// Lays `piece` (no fork) from the walker's cell.
    fn lay(&mut self, piece: Piece) {
        match piece {
            Straight(n) | Boost(n) => {
                let shape = Shape::joining(neg(self.way), self.way).expect("a way");
                for _ in 0..n {
                    self.push(shape, matches!(piece, Boost(_)));
                    self.at = step(self.at, self.way, 0);
                }
            }
            Left | Right => {
                let turned = if matches!(piece, Left) {
                    left(self.way)
                } else {
                    right(self.way)
                };
                let shape = Shape::joining(neg(self.way), turned).expect("a turn");
                self.push(shape, false);
                self.way = turned;
                self.at = step(self.at, self.way, 0);
            }
            Up(n) => {
                for _ in 0..n {
                    self.push(Shape::rising(self.way), false);
                    self.at = step(self.at, self.way, 1);
                }
            }
            Down(n) => {
                for _ in 0..n {
                    self.at = step(self.at, [0, 0], -1);
                    self.push(Shape::rising(neg(self.way)), false);
                    self.at = step(self.at, self.way, 0);
                }
            }
            Fork(_) => unreachable!("a fork is laid by the circuit"),
        }
    }
}

/// The origin of `lane` of `circuit`: the cell of its first rail.
pub fn origin(circuit: usize, lane: usize) -> [i32; 3] {
    [
        0,
        TRACK_Y,
        circuit as i32 * CIRCUIT_GAP + lane as i32 * LANE_GAP,
    ]
}

/// A branch of a fork laid from its junction at `at`, the line coming `way`: the shape of the
/// junction's rail and the way out of it, the rails after it, and the cell and the way it goes
/// into the merge.
fn branch(pieces: &[Piece], at: [i32; 3], way: Way) -> (Shape, Way, Vec<Rail>, [i32; 3], Way) {
    let mut walker = Walker {
        at,
        way,
        rails: Vec::new(),
    };
    let rest = match pieces.first() {
        Some(turn @ (Left | Right)) => {
            walker.lay(*turn);
            &pieces[1..]
        }
        _ => {
            walker.lay(Straight(1));
            pieces
        }
    };
    let junction = walker.rails.remove(0).shape;
    let exit = walker.way;
    for &piece in rest {
        walker.lay(piece);
    }
    (junction, exit, walker.rails, walker.at, walker.way)
}

/// The circuit `index` laid on `lane`.
pub fn circuit(index: usize, lane: usize) -> Circuit {
    let start = origin(index, lane);
    let mut walker = Walker {
        at: start,
        way: EAST,
        rails: Vec::new(),
    };
    let mut forks = Vec::new();
    let mut checkpoints = vec![Checkpoint {
        mark: Mark::Start,
        at: start,
        way: EAST,
    }];
    for &piece in PIECES[index] {
        let Fork(spec) = piece else {
            walker.lay(piece);
            continue;
        };
        let station = walker.rails.len().saturating_sub(STATION_BACK);
        let station = walker.rails[station];
        checkpoints.push(Checkpoint {
            mark: Mark::Station(forks.len()),
            at: station.at,
            way: way_of(station.shape, &walker.rails, station.at),
        });
        let junction = walker.at;
        let way = walker.way;
        let (main_j, main_exit, main, main_at, main_way) = branch(spec.main, junction, way);
        let (short_j, _, short, short_at, short_way) = branch(spec.short, junction, way);
        assert_eq!(main_at, short_at, "the branches of a fork meet");
        let out = short_way;
        let merge_main = Shape::joining(neg(main_way), out).expect("a merge");
        let merge_short = Shape::joining(neg(short_way), out).expect("a merge");
        let used = [neg(way), main_exit, out];
        let side = [left(way), right(way)]
            .into_iter()
            .find(|side| !used.contains(side))
            .expect("a free side");
        walker.push(main_j, false);
        walker.rails.extend(main.iter().copied());
        walker.at = main_at;
        walker.push(merge_main, false);
        checkpoints.push(Checkpoint {
            mark: Mark::Merge(forks.len()),
            at: main_at,
            way: out,
        });
        forks.push(Fork {
            junction,
            merge: main_at,
            junction_shapes: [main_j, short_j],
            merge_shapes: [merge_main, merge_short],
            short,
            gap: spec.gap.0..spec.gap.0 + spec.gap.1,
            side,
            signal: step(junction, side, 0),
            way,
            cycle: spec.cycle,
        });
        walker.way = out;
        walker.at = step(main_at, out, 0);
    }
    for _ in 0..RUN_OUT {
        walker.lay(Straight(1));
    }
    let finish = walker.rails[walker.rails.len() - 1 - RUN_OUT];
    checkpoints.push(Checkpoint {
        mark: Mark::Finish,
        at: finish.at,
        way: walker.way,
    });
    Circuit {
        buffers: [step(start, WEST, 0), walker.at],
        rails: walker.rails,
        forks,
        checkpoints,
    }
}

/// The way the line goes at the rail at `at` of `rails`, toward the next one.
fn way_of(shape: Shape, rails: &[Rail], at: [i32; 3]) -> Way {
    let index = rails.iter().position(|rail| rail.at == at).expect("a rail");
    let next = rails.get(index + 1).map_or(at, |rail| rail.at);
    let [dx, dz] = [next[0] - at[0], next[2] - at[2]];
    if [dx, dz] == [0, 0] {
        shape.ends()[1].0
    } else {
        [dx.signum(), dz.signum()]
    }
}

impl Circuit {
    /// The lowest rail of the circuit, the shortcuts' included.
    pub fn lowest(&self) -> i32 {
        self.rails
            .iter()
            .chain(self.forks.iter().flat_map(|fork| fork.short.iter()))
            .map(|rail| rail.at[1])
            .min()
            .unwrap_or(TRACK_Y)
    }

    /// Whether feet at `feet` fell off the circuit.
    pub fn fallen(&self, feet: [f32; 3]) -> bool {
        feet[1] < self.lowest() as f32 - FALL_DEPTH
    }

    /// The rails of the line taken through each fork as `short` says (none: the main line), in
    /// order: the way of a minecart.
    pub fn line(&self, short: &[bool]) -> Vec<Rail> {
        let mut line = Vec::new();
        let mut forks = self.forks.iter().enumerate().peekable();
        let mut skipping: Option<usize> = None;
        for rail in &self.rails {
            if let Some(index) = skipping {
                if rail.at != self.forks[index].merge {
                    continue;
                }
                skipping = None;
                line.push(Rail {
                    shape: self.forks[index].merge_shapes[1],
                    ..*rail
                });
                continue;
            }
            match forks.peek() {
                Some(&(index, fork)) if fork.junction == rail.at => {
                    forks.next();
                    if short.get(index).copied().unwrap_or(false) {
                        line.push(Rail {
                            shape: fork.junction_shapes[1],
                            ..*rail
                        });
                        line.extend(fork.short.iter().copied());
                        skipping = Some(index);
                    } else {
                        line.push(*rail);
                    }
                }
                _ => line.push(*rail),
            }
        }
        line
    }

    /// The checkpoint `index` passed by feet at `feet`.
    pub fn passes(&self, index: usize, feet: [f32; 3]) -> bool {
        self.checkpoints
            .get(index)
            .is_some_and(|checkpoint| near(checkpoint.at, feet))
    }

    /// Where a minecart is put on the rail of a checkpoint, the feet of its rider over it, and
    /// the yaw the rider faces, in degrees (0 toward -z, 90 toward -x).
    pub fn seat(&self, index: usize) -> ([f32; 3], f32) {
        let checkpoint = self.checkpoints[index];
        let [x, y, z] = checkpoint.at;
        (
            [x as f32 + 0.5, y as f32, z as f32 + 0.5],
            yaw(checkpoint.way),
        )
    }
}

/// Whether feet at `feet` are at the cell `at`'s rail, within `PASS_REACH` across.
pub fn near(at: [i32; 3], feet: [f32; 3]) -> bool {
    let dx = feet[0] - (at[0] as f32 + 0.5);
    let dz = feet[2] - (at[2] as f32 + 0.5);
    dx * dx + dz * dz <= PASS_REACH * PASS_REACH && (feet[1] - at[1] as f32).abs() <= PASS_HEIGHT
}

/// The yaw of one going `way`, in degrees: 0 toward -z, 90 toward -x.
pub fn yaw([x, z]: Way) -> f32 {
    match (x, z) {
        (0, -1) => 0.0,
        (-1, 0) => 90.0,
        (0, 1) => 180.0,
        _ => 270.0,
    }
}

/// Whether a rider coming into a fork going `way`, its signal on `side`, looking `look`, takes
/// the shortcut: it looks toward the signal's side by more than `LOOK_SIDE`.
pub fn takes_shortcut(side: Way, look: [f32; 3]) -> bool {
    let flat = (look[0] * look[0] + look[2] * look[2]).sqrt();
    if flat < 1e-3 {
        return false;
    }
    (look[0] * side[0] as f32 + look[2] * side[1] as f32) / flat > LOOK_SIDE
}

/// Whether the junction of a fork at `junction` is too close to feet at `feet` to turn now.
pub fn locked(junction: [i32; 3], feet: [f32; 3]) -> bool {
    let dx = feet[0] - (junction[0] as f32 + 0.5);
    let dz = feet[2] - (junction[2] as f32 + 0.5);
    dx * dx + dz * dz <= LOCK_REACH * LOCK_REACH
}

/// What the map holds in a cell, besides the rails the gameplay lays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The bed of the main line.
    Bed,
    /// The bed of a shortcut, and of its gap.
    ShortBed,
    GapBed,
    Buffer,
    /// The inverter beside a booster, facing it (north), and the block it stands on.
    Inverter,
    Support,
    /// A signal, open as the worldgen lays it.
    Signal,
    /// The arch of the start, and the squares of the finish's.
    Start,
    Finish(usize),
    Glass,
}

/// Every cell the map holds on `lane` of `circuit`, with what it holds.
pub fn lane_cells(index: usize, lane: usize) -> Vec<([i32; 3], Cell)> {
    let circuit = circuit(index, lane);
    let mut cells = Vec::new();
    let below = |at: [i32; 3]| step(at, [0, 0], -1);
    for rail in &circuit.rails {
        cells.push((below(rail.at), Cell::Bed));
    }
    for fork in &circuit.forks {
        for (i, rail) in fork.short.iter().enumerate() {
            let bed = if fork.gap.contains(&i) {
                Cell::GapBed
            } else {
                Cell::ShortBed
            };
            cells.push((below(rail.at), bed));
        }
        cells.push((below(fork.signal), Cell::Support));
        cells.push((fork.signal, Cell::Signal));
        cells.push((step(fork.signal, [0, 0], 1), Cell::Signal));
    }
    for rail in circuit.rails.iter().filter(|rail| rail.boost) {
        let inverter = step(rail.at, SOUTH, 0);
        cells.push((inverter, Cell::Inverter));
        cells.push((below(inverter), Cell::Support));
    }
    for buffer in circuit.buffers {
        cells.push((buffer, Cell::Buffer));
        cells.push((below(buffer), Cell::Buffer));
    }
    // the arches: two posts 3 high either side of the line, and a beam over it
    let arch = |at: [i32; 3],
                way: Way,
                cells: &mut Vec<([i32; 3], Cell)>,
                block: &dyn Fn(i32, i32) -> Cell| {
        let side = left(way);
        for k in -2..=2_i32 {
            let [x, y, z] = at;
            let base = [x + side[0] * k, y, z + side[1] * k];
            if k.abs() == 2 {
                for h in -1..=3 {
                    cells.push(([base[0], y + h, base[2]], block(k, h)));
                }
            } else {
                cells.push(([base[0], y + 4, base[2]], block(k, 4)));
            }
        }
    };
    let start = circuit.checkpoints[0];
    arch(
        step(start.at, start.way, 1),
        start.way,
        &mut cells,
        &|_, _| Cell::Start,
    );
    let finish = circuit.checkpoints[circuit.checkpoints.len() - 1];
    arch(finish.at, finish.way, &mut cells, &|k, h| {
        Cell::Finish(((k + h).rem_euclid(2)) as usize)
    });
    cells
}

/// The stand of `circuit`: its glass floor and walls.
pub fn stand_cells(circuit: usize) -> Vec<([i32; 3], Cell)> {
    let z0 = origin(circuit, 0)[2];
    let mut cells = Vec::new();
    for x in STAND_X[0]..=STAND_X[1] {
        for z in z0 - STAND_HALF_Z..=z0 + STAND_HALF_Z {
            cells.push(([x, STAND_Y, z], Cell::Glass));
            let edge = x == STAND_X[0] || x == STAND_X[1] || (z - z0).abs() == STAND_HALF_Z;
            if edge {
                for h in 1..=STAND_WALL {
                    cells.push(([x, STAND_Y + h, z], Cell::Glass));
                }
            }
        }
    }
    cells
}

/// The whole map, by cell: every lane of every circuit and the stands. A later cell of the
/// same place wins: a stand over a buffer.
pub fn map() -> BTreeMap<[i32; 3], Cell> {
    let mut map = BTreeMap::new();
    for index in 0..CIRCUITS {
        for lane in 0..LANES {
            map.extend(lane_cells(index, lane));
        }
        map.extend(stand_cells(index));
    }
    map
}

/// The box of the map, both corners included, which the worldgen claims.
pub fn region() -> ([i32; 3], [i32; 3]) {
    let map = map();
    let mut min = [i32::MAX; 3];
    let mut max = [i32::MIN; 3];
    for at in map.keys() {
        for axis in 0..3 {
            min[axis] = min[axis].min(at[axis]);
            max[axis] = max[axis].max(at[axis]);
        }
    }
    (min, max)
}

/// Where a rider waits on the stand of `circuit`: the place `index` of a row along it, facing
/// the circuit (east).
pub fn stand_spot(circuit: usize, index: usize) -> ([f32; 3], f32) {
    let z0 = origin(circuit, 0)[2];
    let z = z0 - STAND_HALF_Z + 1 + (index as i32 % (2 * STAND_HALF_Z - 1));
    let x = STAND_X[1] - 1 - (index as i32 / (2 * STAND_HALF_Z - 1)).min(3);
    (
        [x as f32 + 0.5, (STAND_Y + 1) as f32, z as f32 + 0.5],
        270.0,
    )
}

/// The game, by its players at the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Alone: the three circuits against one's own best ghost, for practice.
    Solo,
    /// Two: one rides each circuit, then the other against its ghost; the faster wins it.
    Duel,
    /// Three to eight: a grand prix, everyone at once on a lane of each circuit.
    Prix,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        match players {
            0 | 1 => Mode::Solo,
            2 => Mode::Duel,
            _ => Mode::Prix,
        }
    }
}

/// The runs of `circuit`, each the riders (by their order) who ride it together: in a duel one
/// after the other, the first of the first circuit first, the other first on the next; else
/// all at once.
pub fn heats(mode: Mode, circuit: usize, riders: usize) -> Vec<Vec<usize>> {
    match mode {
        Mode::Duel => {
            let first = circuit % 2;
            vec![vec![first], vec![1 - first]]
        }
        _ => vec![(0..riders).collect()],
    }
}

/// The circuit's winner of a duel, by the times of its two riders: the faster finisher; none
/// when neither finished, or at a tie.
pub fn duel_winner(times: [Option<u64>; 2]) -> Option<usize> {
    match times {
        [Some(a), Some(b)] if a < b => Some(0),
        [Some(a), Some(b)] if b < a => Some(1),
        [Some(_), None] => Some(0),
        [None, Some(_)] => Some(1),
        _ => None,
    }
}

/// Whether a duel is decided after `played` circuits with these circuits won: one has
/// `DUEL_WINS`, or the other cannot catch up, or the three are played.
pub fn duel_decided(won: [u32; 2], played: usize) -> bool {
    let left = (CIRCUITS - played) as u32;
    played >= CIRCUITS || won[0] > won[1] + left || won[1] > won[0] + left
}

/// The points of the grand prix of each rider of a circuit, by their times: the finishers by
/// their place, `PRIX_POINTS`, those who did not finish none.
pub fn prix_points(times: &[Option<u64>]) -> Vec<u32> {
    let mut order: Vec<usize> = (0..times.len()).filter(|&i| times[i].is_some()).collect();
    order.sort_by_key(|&i| (times[i], i));
    let mut points = vec![0; times.len()];
    for (place, &i) in order.iter().enumerate() {
        points[i] = PRIX_POINTS.get(place).copied().unwrap_or(0);
    }
    points
}

/// The time a run counts for in a total: its own, or the limit when not finished.
pub fn counted_ms(time: Option<u64>) -> u64 {
    time.unwrap_or(RUN_LIMIT_SECS * 1000)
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

/// A rider's line of the side panel.
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub times: [Option<u64>; CIRCUITS],
    /// The circuits a duel's rider won, or a grand prix's points.
    pub score: u32,
}

/// The side panel: the circuit and the run, the clock, then each rider's times and score.
pub fn sidebar(
    mode: Mode,
    circuit: usize,
    clock: &str,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![
        format!(
            "Circuit {}/{}: {}",
            circuit + 1,
            CIRCUITS,
            CIRCUIT_NAMES[circuit.min(CIRCUITS - 1)]
        ),
        format!("Run: {clock}"),
        String::new(),
    ];
    let score = match mode {
        Mode::Solo => "",
        Mode::Duel => "Won",
        Mode::Prix => "Pts",
    };
    lines.push(format!(
        "{:<12}{:>7}{:>7}{:>7}{:>5}",
        "Rider", "C1", "C2", "C3", score
    ));
    for (i, row) in rows.iter().take(8).enumerate() {
        let name: String = row.name.chars().take(11).collect();
        let tag = if Some(i) == viewer { "{gold}" } else { "" };
        let close = if tag.is_empty() { "" } else { "{/}" };
        let cells: Vec<String> = row
            .times
            .iter()
            .map(|t| t.map_or("-".to_string(), |ms| format!("{:.1}", ms as f64 / 1000.0)))
            .collect();
        let score = if mode == Mode::Solo {
            String::new()
        } else {
            row.score.to_string()
        };
        lines.push(format!(
            "{tag}{name:<12}{:>7}{:>7}{:>7}{score:>5}{close}",
            cells[0], cells[1], cells[2]
        ));
    }
    lines.push(String::new());
    lines.push(if viewer.is_some() {
        "Look toward a signal to switch".to_string()
    } else {
        "Spectating".to_string()
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashSet};

    fn all_lanes() -> impl Iterator<Item = (usize, usize, Circuit)> {
        (0..CIRCUITS).flat_map(|c| (0..LANES).map(move |l| (c, l, circuit(c, l))))
    }

    /// Every way through the forks of a circuit.
    fn routes(forks: usize) -> Vec<Vec<bool>> {
        (0..1u32 << forks)
            .map(|bits| (0..forks).map(|i| bits >> i & 1 == 1).collect())
            .collect()
    }

    #[test]
    fn a_minecart_rolls_from_each_rail_to_the_next_on_every_way_through_the_forks() {
        for (c, lane, circuit) in all_lanes() {
            for route in routes(circuit.forks.len()) {
                let line = circuit.line(&route);
                for pair in line.windows(2) {
                    assert!(
                        joined((pair[0].shape, pair[0].at), (pair[1].shape, pair[1].at)),
                        "circuit {c} lane {lane} route {route:?}: {:?} to {:?}",
                        pair[0],
                        pair[1]
                    );
                }
                // no cell twice, and the line ends at its buffer
                let cells: HashSet<[i32; 3]> = line.iter().map(|r| r.at).collect();
                assert_eq!(cells.len(), line.len(), "circuit {c} crosses itself");
                let last = line.last().unwrap();
                assert!(leads_to(last.shape, last.at, circuit.buffers[1]));
                assert!(leads_to(line[0].shape, line[0].at, circuit.buffers[0]));
            }
        }
    }

    #[test]
    fn a_shortcut_is_shorter_and_its_gap_inside_it_and_a_station_before_its_fork() {
        for (c, _, circuit) in all_lanes() {
            for (f, fork) in circuit.forks.iter().enumerate() {
                let mut route = vec![false; circuit.forks.len()];
                let main = circuit.line(&route).len();
                route[f] = true;
                let short = circuit.line(&route).len();
                assert!(
                    short + 6 <= main,
                    "circuit {c} fork {f}: {short} rails against {main}"
                );
                assert!(fork.gap.end < fork.short.len() && fork.gap.start > 0);
                // the shortcut runs straight and flat, so that its gap is a bridge to jump
                assert!(fork
                    .short
                    .iter()
                    .all(|rail| !rail.shape.is_curve() && rail.at[1] == fork.junction[1]));
                // its signal stands beside the junction, on no rail
                assert!(!circuit.line(&route).iter().any(|r| r.at == fork.signal));
            }
            // a station, a merge, in order, and each station's rail before its junction
            let marks: Vec<Mark> = circuit.checkpoints.iter().map(|cp| cp.mark).collect();
            let mut expected = vec![Mark::Start];
            for f in 0..circuit.forks.len() {
                expected.extend([Mark::Station(f), Mark::Merge(f)]);
            }
            expected.push(Mark::Finish);
            assert_eq!(marks, expected);
            let line = circuit.line(&[]);
            let index = |at| line.iter().position(|r| r.at == at).unwrap();
            for (f, fork) in circuit.forks.iter().enumerate() {
                let station = circuit.checkpoints[1 + 2 * f].at;
                assert_eq!(index(fork.junction) - index(station), STATION_BACK);
                if f > 0 {
                    assert!(index(station) > index(circuit.forks[f - 1].merge));
                }
            }
        }
    }

    #[test]
    fn each_booster_has_its_inverter_south_on_nothing_else() {
        let map = map();
        for (c, lane, circuit) in all_lanes() {
            let rails: HashSet<[i32; 3]> = circuit
                .rails
                .iter()
                .chain(circuit.forks.iter().flat_map(|f| f.short.iter()))
                .map(|r| r.at)
                .collect();
            for rail in circuit.rails.iter().filter(|r| r.boost) {
                // along x, so that the inverter south of it is beside the line, not on it
                assert_eq!(rail.shape, Shape::EastWest, "circuit {c} lane {lane}");
                let inverter = step(rail.at, SOUTH, 0);
                assert!(!rails.contains(&inverter), "circuit {c}: {inverter:?}");
                assert_eq!(map[&inverter], Cell::Inverter);
                assert_eq!(map[&step(inverter, [0, 0], -1)], Cell::Support);
            }
            // a powered rail is never curved, and each rail lies on a bed
            for rail in circuit.rails.iter() {
                assert!(!(rail.boost && rail.shape.is_curve()));
                assert!(matches!(map[&step(rail.at, [0, 0], -1)], Cell::Bed));
                assert!(
                    !map.contains_key(&rail.at),
                    "a rail's own cell is the gameplay's"
                );
            }
        }
    }

    #[test]
    fn the_lanes_and_the_circuits_keep_apart_and_the_stands_over_none() {
        let mut seen: BTreeMap<[i32; 3], (usize, usize)> = BTreeMap::new();
        for (c, lane, _) in all_lanes() {
            for (at, _) in lane_cells(c, lane) {
                // within 7 blocks of its lane on z, so that two lanes keep 3 blocks apart
                let z0 = origin(c, lane)[2];
                assert!((at[2] - z0).abs() <= 7, "circuit {c} lane {lane}: {at:?}");
                if let Some(other) = seen.insert(at, (c, lane)) {
                    assert_eq!(other, (c, lane), "{at:?} shared");
                }
            }
        }
        assert!(LANE_GAP >= 2 * 7 + 3);
        // a circuit is not too long to ride, nor too short to race
        for c in 0..CIRCUITS {
            let circuit = circuit(c, 0);
            let rails = circuit.line(&[]).len();
            assert!((90..=200).contains(&rails), "circuit {c}: {rails} rails");
            let extent = circuit.rails.iter().map(|r| r.at[0]).max().unwrap();
            assert!(extent < 180, "circuit {c} ends at x {extent}");
        }
        // the stands stand west of the starts, over nothing of the lanes
        for c in 0..CIRCUITS {
            for (at, _) in stand_cells(c) {
                assert!(at[0] < -1 && at[1] >= STAND_Y);
            }
        }
        let (min, max) = region();
        assert!(min[0] >= STAND_X[0] && min[1] >= TRACK_Y - 10 && max[1] <= STAND_Y + STAND_WALL);
        assert!(max[2] < CIRCUIT_GAP * 3);
    }

    #[test]
    fn the_waiting_spawn_is_on_the_first_stand_near_the_origin() {
        let map = map();
        let [x, y, z] = WAITING_SPAWN;
        let under = [x.floor() as i32, y as i32 - 1, z.floor() as i32];
        assert_eq!(map[&under], Cell::Glass);
        assert!(x.abs() < 16.0 && z.abs() < 16.0);
        for c in 0..CIRCUITS {
            for i in 0..LANES {
                let ([x, y, z], _) = stand_spot(c, i);
                let under = [x.floor() as i32, y as i32 - 1, z.floor() as i32];
                assert_eq!(map[&under], Cell::Glass, "circuit {c} spot {i}");
                let inside = [x.floor() as i32, y as i32, z.floor() as i32];
                assert!(!map.contains_key(&inside), "a wall at {inside:?}");
            }
        }
    }

    #[test]
    fn a_rider_looks_toward_the_signal_to_take_the_shortcut() {
        let fork = &circuit(0, 0).forks[0];
        // the main line turns right: the signal is on the left, north
        assert_eq!(fork.side, NORTH);
        assert!(takes_shortcut(fork.side, [0.6, 0.0, -0.8]));
        assert!(!takes_shortcut(fork.side, [1.0, 0.0, 0.0]), "ahead");
        assert!(!takes_shortcut(fork.side, [0.6, 0.0, 0.8]), "the other way");
        assert!(!takes_shortcut(fork.side, [0.0, -1.0, 0.0]), "down");
        assert!(locked(
            fork.junction,
            [
                fork.junction[0] as f32 + 0.5,
                64.0,
                fork.junction[2] as f32 + 1.2
            ]
        ));
        assert!(!locked(
            fork.junction,
            [fork.junction[0] as f32 - 2.0, 64.0, 0.5]
        ));
    }

    #[test]
    fn a_shortcut_opens_and_closes_on_its_cycle_yellow_before_it_closes() {
        let cycle = Cycle {
            open: 6,
            closed: 3,
            offset: 2,
        };
        let at = |secs: u64| cycle.gate(secs * TICKS_PER_SECOND);
        assert_eq!(at(0), Gate::Open);
        assert_eq!(at(2), Gate::Closing);
        assert_eq!(at(4), Gate::Closed);
        assert_eq!(at(6), Gate::Closed);
        assert_eq!(at(7), Gate::Open);
        assert_eq!(at(9), Gate::Open);
        assert_eq!(at(11), Gate::Closing);
        assert!(Gate::Closing.is_open() && !Gate::Closed.is_open());
        // every shortcut is open a run's first seconds at least once in a while
        for c in 0..CIRCUITS {
            for fork in circuit(c, 0).forks {
                let open = (0..400)
                    .filter(|&t| fork.cycle.gate(t * 5).is_open())
                    .count();
                assert!(open > 100 && open < 360, "circuit {c}");
                assert!(fork.cycle.open > WARN_SECS);
            }
        }
    }

    #[test]
    fn a_duel_alternates_its_first_rider_and_a_prix_races_everyone_at_once() {
        assert_eq!(heats(Mode::Duel, 0, 2), vec![vec![0], vec![1]]);
        assert_eq!(heats(Mode::Duel, 1, 2), vec![vec![1], vec![0]]);
        assert_eq!(heats(Mode::Prix, 2, 4), vec![vec![0, 1, 2, 3]]);
        assert_eq!(heats(Mode::Solo, 0, 1), vec![vec![0]]);
        assert_eq!(Mode::of(1), Mode::Solo);
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(5), Mode::Prix);
    }

    #[test]
    fn the_scores_of_a_duel_and_of_a_grand_prix() {
        assert_eq!(duel_winner([Some(30_000), Some(31_000)]), Some(0));
        assert_eq!(duel_winner([None, Some(70_000)]), Some(1));
        assert_eq!(duel_winner([Some(5), Some(5)]), None);
        assert_eq!(duel_winner([None, None]), None);
        assert!(duel_decided([2, 0], 2));
        assert!(!duel_decided([1, 1], 2));
        assert!(!duel_decided([1, 0], 1));
        assert!(duel_decided([1, 1], 3));
        assert!(duel_decided([0, 0], 3));
        assert_eq!(
            prix_points(&[Some(40), None, Some(30), Some(50)]),
            vec![8, 0, 10, 6]
        );
        assert_eq!(placements(&[(2, -10), (2, -10), (3, 0)]), vec![2, 2, 1]);
        assert_eq!(counted_ms(None), RUN_LIMIT_SECS * 1000);
        assert_eq!(time(41_230), "0:41.2");
        assert_eq!(time(75_000), "1:15.0");
        let rows = [
            Row {
                name: "Ann".into(),
                times: [Some(30_500), None, None],
                score: 1,
            },
            Row {
                name: "Bob".into(),
                times: [Some(31_000), None, None],
                score: 0,
            },
        ];
        let lines = sidebar(Mode::Duel, 0, "0:12", &rows, Some(0));
        assert!(lines[0].contains("Dawn Line"));
        assert!(lines
            .iter()
            .any(|l| l.contains("30.5") && l.contains("{gold}")));
        assert!(lines.len() <= 15 && lines.iter().all(|l| l.chars().count() <= 48));
    }

    #[test]
    fn the_map_is_whole_and_its_cells_distinct_kinds() {
        let map = map();
        let kinds: BTreeSet<String> = map.values().map(|c| format!("{c:?}")).collect();
        for kind in [
            "Bed", "ShortBed", "GapBed", "Inverter", "Signal", "Glass", "Start", "Buffer",
        ] {
            assert!(kinds.contains(kind), "{kind}");
        }
        // every gap bed lies under a shortcut's rail
        for c in 0..CIRCUITS {
            let circuit = circuit(c, 0);
            for fork in &circuit.forks {
                for i in fork.gap.clone() {
                    let at = step(fork.short[i].at, [0, 0], -1);
                    assert_eq!(map[&at], Cell::GapBed);
                }
            }
        }
    }
}
