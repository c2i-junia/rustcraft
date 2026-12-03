//! The map of Replica, its models and its rules of scoring, shared by its worldgen and its
//! gameplay: a row of plots floating over the void, each a square of concrete with a grey pad to
//! build on, and before it, over a gap, a smaller pad the model of the round stands on; the glass
//! box the players wait and watch from, north of the plots; the models, by round; how a copy is
//! scored against its model, and what the side panel and the action bar show.
//!
//! A plain library with no import of the game, tested natively: its tests check that every model
//! fits its pad, shows each of its blocks and can be built from the ground up.

/// The height of the glass floor of the box the players wait and watch from: the block a new
/// player of a void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where those who came late watch from: the box, before the models.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;

/// The height of the floor of the plots and of the models' rims.
pub const FLOOR_Y: i32 = 64;
/// The height of the pads, sunk a block under the floor: the top layer of a model is then within
/// reach of a player on the floor, with a jump, and needs no scaffold.
pub const PAD_Y: i32 = FLOOR_Y - 1;
/// The plots: one per player, as many as a round takes players.
pub const PLOTS: usize = 8;
/// The distance between the centres of two plots side by side, on x: their floors leave a gap
/// of three blocks of void.
pub const PLOT_SPACING: i32 = 12;
/// The half side of the floor of a plot (9 by 9).
pub const PLOT_HALF: i32 = 4;
/// The half side of a pad, where a copy is built and where a model stands (5 by 5).
pub const PAD_HALF: i32 = 2;
/// The half side of the floor a model stands on: its pad and a rim (7 by 7).
pub const MODEL_HALF: i32 = 3;
/// The z of the centre of the pads the copies are built on.
pub const BUILD_Z: i32 = 20;
/// The z of the centre of the pads the models stand on: north of the plots, over a gap of one
/// block of void.
pub const MODEL_Z: i32 = BUILD_Z - PLOT_HALF - 1 - MODEL_HALF - 1;

/// The side of a model, and of the place a copy is built in, in blocks.
pub const SIDE: usize = (2 * PAD_HALF + 1) as usize;
/// The layers of blocks a model has at most.
pub const LAYERS: usize = 4;
/// The layers of blocks of the place a copy is built in, over its pad: one more than a model,
/// for a block put too high.
pub const BUILD_LAYERS: usize = LAYERS + 1;

/// Feet under this height fell off a plot: the player goes back onto its own.
pub const FALL_Y: f32 = (FLOOR_Y - 8) as f32;

/// The rounds of a game.
pub const ROUNDS: usize = 5;
/// The seconds the model shows before the players may build.
pub const LOOK_SECS: u64 = 5;
/// The seconds the scores of a round show before the next.
pub const SCORE_SECS: u64 = 5;
/// The points of a perfect copy for each whole second left when it was finished.
pub const BONUS_PER_SECOND: u32 = 2;
/// The seconds the others have left at most once a copy is perfect: nobody waits long for a
/// slow builder.
pub const HURRY_SECS: u64 = 15;

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The walls and floor of the box.
    Glass,
    /// The floor of a plot, and the rim of a model's pad.
    Floor,
    /// The edge of the floor of a plot.
    Trim,
    /// A pad: where a copy is built, or a model stands.
    Pad,
}

/// The plot of index `index`: the first two on either side of the column `x = 0`, the next ones
/// further out, so that the players of a small round are side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plot(pub usize);

impl Plot {
    /// The x of the centre of the plot, of its pad and of its model's.
    pub fn centre_x(self) -> i32 {
        let step = PLOT_SPACING / 2 + PLOT_SPACING * (self.0 / 2) as i32;
        if self.0.is_multiple_of(2) {
            -step
        } else {
            step
        }
    }

    /// The lowest north-west cell of the place a copy is built in: the cell over the north-west
    /// corner of the pad, level with the floor.
    pub fn build_origin(self) -> [i32; 3] {
        [self.centre_x() - PAD_HALF, PAD_Y + 1, BUILD_Z - PAD_HALF]
    }

    /// The lowest north-west cell of the model: the cell over the north-west corner of its pad.
    pub fn model_origin(self) -> [i32; 3] {
        [self.centre_x() - PAD_HALF, PAD_Y + 1, MODEL_Z - PAD_HALF]
    }

    /// The cell of the place a copy is built in at `(x, y, z)`, as its offset from
    /// `build_origin`, if it is in it.
    pub fn build_cell(self, [x, y, z]: [i32; 3]) -> Option<[usize; 3]> {
        let [x0, y0, z0] = self.build_origin();
        let (dx, dy, dz) = (x - x0, y - y0, z - z0);
        let side = 0..SIDE as i32;
        (side.contains(&dx) && (0..BUILD_LAYERS as i32).contains(&dy) && side.contains(&dz))
            .then_some([dx as usize, dy as usize, dz as usize])
    }

    /// Where the player of the plot stands at the start of each round, its feet: on the floor,
    /// south of its pad, the pad and the model before it.
    pub fn stand(self) -> [f32; 3] {
        [
            self.centre_x() as f32 + 0.5,
            (FLOOR_Y + 1) as f32,
            (BUILD_Z + PAD_HALF + 1) as f32 + 0.5,
        ]
    }
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    let reach = Plot(PLOTS - 1).centre_x().abs() + PLOT_HALF;
    (
        [-reach, BOX_Y.min(PAD_Y), -BOX_HALF],
        [reach, BOX_Y + BOX_WALL, BUILD_Z + PLOT_HALF],
    )
}

/// What the map holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let in_box = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
    if in_box && y == BOX_Y {
        return Cell::Glass;
    }
    if in_box && y > BOX_Y && y <= BOX_Y + BOX_WALL && (x.abs() == BOX_HALF || z.abs() == BOX_HALF)
    {
        return Cell::Glass;
    }
    if y != FLOOR_Y && y != PAD_Y {
        return Cell::Air;
    }
    for plot in (0..PLOTS).map(Plot) {
        let dx = (x - plot.centre_x()).abs();
        let (build, model) = ((z - BUILD_Z).abs(), (z - MODEL_Z).abs());
        if dx <= PAD_HALF && (build <= PAD_HALF || model <= PAD_HALF) {
            return if y == PAD_Y { Cell::Pad } else { Cell::Air };
        }
        if y != FLOOR_Y {
            continue;
        }
        if dx <= PLOT_HALF && build <= PLOT_HALF {
            let edge = dx == PLOT_HALF || build == PLOT_HALF;
            return if edge { Cell::Trim } else { Cell::Floor };
        }
        if dx <= MODEL_HALF && model <= MODEL_HALF {
            return Cell::Floor;
        }
    }
    Cell::Air
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    if x.abs() <= BOX_HALF && z.abs() <= BOX_HALF {
        let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
        return Some(if wall { BOX_Y + BOX_WALL } else { BOX_Y });
    }
    [FLOOR_Y, PAD_Y]
        .into_iter()
        .find(|&y| cell(x, y, z) != Cell::Air)
}

/// Whether feet at `feet` fell off the plots.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// The seconds a player stays walled in (`walled_in`) before it is taken back onto its plot.
pub const WALLED_SECS: u64 = 2;

/// A pad of a plot, as the feet of a player over it find it: the place its copy is built in, or
/// the pad its model stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    Copy(Plot),
    Model(Plot),
}

/// The pad feet at `feet` are over, from the pad itself to a block over the top of a copy one
/// layer too high, if any. A model is never a place to stand, nor a copy but its builder's while
/// it builds: the gameplay takes a player found there back onto its plot, so that nobody falls
/// into a hollow build and stays there.
pub fn pad_under(feet: [f32; 3]) -> Option<Pad> {
    let [x, y, z] = feet.map(|v| v.floor() as i32);
    if y <= PAD_Y || y > PAD_Y + 1 + BUILD_LAYERS as i32 {
        return None;
    }
    let plot = (0..PLOTS)
        .map(Plot)
        .find(|plot| (x - plot.centre_x()).abs() <= PAD_HALF)?;
    if (z - BUILD_Z).abs() <= PAD_HALF {
        Some(Pad::Copy(plot))
    } else if (z - MODEL_Z).abs() <= PAD_HALF {
        Some(Pad::Model(plot))
    } else {
        None
    }
}

/// How far a player walled in can walk, on x, on z and up: one that walks further is not.
const WALLED_REACH: i32 = SIDE as i32;

/// Whether a player whose feet are in the cell `feet` is walled in, whatever walls it, a model,
/// a copy or anything else: walking and jumping onto steps of a block (with room over its head),
/// it reaches no edge to drop from, and no cell `WALLED_REACH` away. Pillaring up is not counted:
/// a player walled in has no wool to spare, or none at all once its round is over. `solid`
/// tells whether a cell holds a block.
pub fn walled_in(feet: [i32; 3], solid: impl Fn([i32; 3]) -> bool) -> bool {
    let mut known: Vec<([i32; 3], bool)> = Vec::new();
    let mut solid = |cell: [i32; 3]| match known.iter().find(|(at, _)| *at == cell) {
        Some(&(_, is)) => is,
        None => {
            let is = solid(cell);
            known.push((cell, is));
            is
        }
    };
    let mut seen = vec![feet];
    let mut todo = vec![feet];
    while let Some([x, y, z]) = todo.pop() {
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let (nx, nz) = (x + dx, z + dz);
            let next = if !solid([nx, y, nz]) && !solid([nx, y + 1, nz]) {
                // an edge: the drop is a way out
                if !solid([nx, y - 1, nz]) {
                    return false;
                }
                [nx, y, nz]
            } else if solid([nx, y, nz])
                && !solid([nx, y + 1, nz])
                && !solid([nx, y + 2, nz])
                && !solid([x, y + 2, z])
            {
                [nx, y + 1, nz]
            } else {
                continue;
            };
            let far = (next[0] - feet[0]).abs().max((next[2] - feet[2]).abs());
            if far > WALLED_REACH || next[1] - feet[1] > WALLED_REACH {
                return false;
            }
            if !seen.contains(&next) {
                seen.push(next);
                todo.push(next);
            }
        }
    }
    true
}

/// The colours of the blocks of the models: the wool of each, which the players get.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Colour {
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    Red,
    Black,
}

impl Colour {
    /// Every colour, in the order of the dyes.
    pub const ALL: [Colour; 15] = [
        Colour::White,
        Colour::Orange,
        Colour::Magenta,
        Colour::LightBlue,
        Colour::Yellow,
        Colour::Lime,
        Colour::Pink,
        Colour::Gray,
        Colour::Cyan,
        Colour::Purple,
        Colour::Blue,
        Colour::Brown,
        Colour::Green,
        Colour::Red,
        Colour::Black,
    ];

    /// The name of its wool, the block and its item: the white one is `wool`.
    pub fn wool(self) -> &'static str {
        match self {
            Colour::White => "wool",
            Colour::Orange => "orange_wool",
            Colour::Magenta => "magenta_wool",
            Colour::LightBlue => "light_blue_wool",
            Colour::Yellow => "yellow_wool",
            Colour::Lime => "lime_wool",
            Colour::Pink => "pink_wool",
            Colour::Gray => "gray_wool",
            Colour::Cyan => "cyan_wool",
            Colour::Purple => "purple_wool",
            Colour::Blue => "blue_wool",
            Colour::Brown => "brown_wool",
            Colour::Green => "green_wool",
            Colour::Red => "red_wool",
            Colour::Black => "black_wool",
        }
    }

    /// The colour a letter of a model stands for, if any: `.` is air.
    fn of(letter: u8) -> Option<Colour> {
        Some(match letter {
            b'W' => Colour::White,
            b'O' => Colour::Orange,
            b'M' => Colour::Magenta,
            b'A' => Colour::LightBlue,
            b'Y' => Colour::Yellow,
            b'L' => Colour::Lime,
            b'K' => Colour::Pink,
            b'D' => Colour::Gray,
            b'C' => Colour::Cyan,
            b'P' => Colour::Purple,
            b'B' => Colour::Blue,
            b'N' => Colour::Brown,
            b'G' => Colour::Green,
            b'R' => Colour::Red,
            b'X' => Colour::Black,
            _ => return None,
        })
    }
}

/// A model: its name, and its layers of blocks, the bottom one first. A layer is 5 rows of 5
/// letters, the north row (the smallest z) first, each row from west to east; a letter is a
/// colour (`Colour::of`), `.` is air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub name: &'static str,
    pub layers: &'static [[&'static str; SIDE]],
}

impl Model {
    /// The colour of the block at `[x, y, z]`, offsets from the north-west corner of its lowest
    /// layer, if there is one.
    pub fn at(&self, [x, y, z]: [usize; 3]) -> Option<Colour> {
        let row = self.layers.get(y)?.get(z)?;
        Colour::of(*row.as_bytes().get(x)?)
    }

    /// Its blocks, with their offsets, layer by layer from the bottom.
    pub fn blocks(&self) -> Vec<([usize; 3], Colour)> {
        let mut blocks = Vec::new();
        for y in 0..self.layers.len() {
            for z in 0..SIDE {
                for x in 0..SIDE {
                    if let Some(colour) = self.at([x, y, z]) {
                        blocks.push(([x, y, z], colour));
                    }
                }
            }
        }
        blocks
    }

    /// How many blocks of each colour it has, in the order of the colours.
    pub fn colours(&self) -> Vec<(Colour, u32)> {
        let mut counts: Vec<(Colour, u32)> = Vec::new();
        for (_, colour) in self.blocks() {
            match counts.iter_mut().find(|(other, _)| *other == colour) {
                Some((_, count)) => *count += 1,
                None => counts.push((colour, 1)),
            }
        }
        counts.sort();
        counts
    }

    /// The key of its name in the language files: `replica.model.<name>`, in lowercase.
    pub fn key(&self) -> String {
        format!("replica.model.{}", self.name.to_lowercase())
    }

    /// The seconds the players have to build it: 15, and a second and a half per block.
    pub fn build_secs(&self) -> u64 {
        15 + self.blocks().len() as u64 * 3 / 2
    }
}

/// The models: ten from the easiest to the hardest, then ten more likewise; `ROUND_MODELS`
/// deals them out to the rounds.
pub const MODELS: [Model; 20] = [
    Model {
        name: "Flower",
        layers: &[
            [".....", ".....", "..G..", ".....", "....."],
            [".....", ".....", "..G..", ".....", "....."],
            [".....", "..K..", ".KYK.", "..K..", "....."],
        ],
    },
    Model {
        name: "Arch",
        layers: &[
            [".....", ".....", "B...B", ".....", "....."],
            [".....", ".....", "B...B", ".....", "....."],
            [".....", ".....", "OOYOO", ".....", "....."],
        ],
    },
    Model {
        name: "Mushroom",
        layers: &[
            [".....", ".....", "..W..", ".....", "....."],
            [".....", ".....", "..W..", ".....", "....."],
            [".....", ".WRR.", ".RRR.", ".RRW.", "....."],
        ],
    },
    Model {
        name: "Heart",
        layers: &[
            [".....", ".....", "..R..", ".....", "....."],
            [".....", ".....", ".RRR.", ".....", "....."],
            [".....", ".....", "RKRRR", ".....", "....."],
            [".....", ".....", ".R.R.", ".....", "....."],
        ],
    },
    Model {
        name: "Duck",
        layers: &[
            [".....", ".....", "AAAAA", ".....", "....."],
            [".....", ".....", "YYYY.", ".....", "....."],
            [".....", ".....", "...YO", ".....", "....."],
            [".....", ".....", "...Y.", ".....", "....."],
        ],
    },
    Model {
        name: "Lighthouse",
        layers: &[
            [".....", ".AAA.", ".ARA.", ".A.A.", "....."],
            [".....", ".....", "..W..", ".....", "....."],
            [".....", ".....", "..R..", ".....", "....."],
            [".....", ".....", "..Y..", ".....", "....."],
        ],
    },
    Model {
        name: "Tree",
        layers: &[
            [".....", ".....", "..N..", ".....", "....."],
            [".....", ".....", "..N..", ".....", "....."],
            [".....", ".GGG.", ".GNG.", ".GGG.", "....."],
            [".....", "..G..", ".G.G.", "..R..", "....."],
        ],
    },
    Model {
        name: "Rainbow",
        layers: &[
            [".....", ".....", "RY.YR", ".....", "....."],
            [".....", ".....", "RY.YR", ".....", "....."],
            [".....", ".....", "RYYYR", ".....", "....."],
            [".....", ".....", ".RRR.", ".....", "....."],
        ],
    },
    Model {
        name: "House",
        layers: &[
            [".....", ".WWW.", ".W.W.", ".W.W.", "....."],
            [".....", ".WAW.", ".A.A.", ".WWW.", "....."],
            [".....", ".RRR.", ".RRR.", ".RRR.", "....."],
            [".....", "...X.", ".....", ".....", "....."],
        ],
    },
    Model {
        name: "Castle",
        layers: &[
            ["BBBBB", "B...B", "B...B", "B...B", "BB.BB"],
            ["BBBBB", "B...B", "B...B", "B...B", "BBYBB"],
            ["B.B.B", ".....", "B...B", ".....", "B.B.B"],
        ],
    },
    Model {
        name: "Candle",
        layers: &[
            [".....", ".....", "YYWYY", ".....", "....."],
            [".....", ".....", "..W..", ".....", "....."],
            [".....", ".....", "..W..", ".....", "....."],
            [".....", ".....", "..O..", ".....", "....."],
        ],
    },
    Model {
        name: "Sign",
        layers: &[
            [".....", ".....", "..N..", ".....", "....."],
            [".....", ".....", "..N..", ".....", "....."],
            [".....", ".....", ".YYY.", ".....", "....."],
            [".....", ".....", ".YYY.", ".....", "....."],
        ],
    },
    Model {
        name: "Cactus",
        layers: &[
            [".....", ".....", "..G..", ".....", "....."],
            [".....", ".....", "GGGGG", ".....", "....."],
            [".....", ".....", "G.G.G", ".....", "....."],
            [".....", ".....", "..K..", ".....", "....."],
        ],
    },
    Model {
        name: "Snowman",
        layers: &[
            [".....", ".....", "..W..", ".....", "....."],
            [".....", ".....", ".NWN.", ".....", "....."],
            [".....", ".....", "..W..", "..O..", "....."],
            [".....", ".....", "..X..", ".....", "....."],
        ],
    },
    Model {
        name: "Rocket",
        layers: &[
            [".....", ".....", ".RWR.", ".....", "....."],
            [".....", "..A..", "..W..", "..A..", "....."],
            [".....", ".....", ".RWR.", ".....", "....."],
            [".....", ".....", "..R..", ".....", "....."],
        ],
    },
    Model {
        name: "Robot",
        layers: &[
            [".....", ".....", ".B.B.", ".....", "....."],
            [".....", ".....", ".BBB.", ".....", "....."],
            [".....", ".....", "ABBBA", ".....", "....."],
            [".....", ".....", ".BYB.", ".....", "....."],
        ],
    },
    Model {
        name: "Well",
        layers: &[
            [".....", ".AAA.", ".A.A.", ".AAA.", "....."],
            [".....", ".N.N.", ".....", ".N.N.", "....."],
            [".....", ".RRR.", ".RRR.", ".RRR.", "....."],
        ],
    },
    Model {
        name: "Chair",
        layers: &[
            [".....", ".N.N.", ".....", ".N.N.", "....."],
            [".....", ".NNN.", ".NNN.", ".NNN.", "....."],
            [".....", ".NNN.", ".....", ".....", "....."],
            [".....", ".NNN.", ".....", ".....", "....."],
        ],
    },
    Model {
        name: "Bridge",
        layers: &[
            [".....", "N...N", "N...N", "N...N", "....."],
            [".....", "N...N", "N...N", "N...N", "....."],
            [".....", "NNNNN", "NNNNN", "NNNNN", "....."],
            [".....", "R.R.R", ".....", "R.R.R", "....."],
        ],
    },
    Model {
        name: "Ship",
        layers: &[
            [".....", ".NNN.", "NNNNN", ".NNN.", "....."],
            [".....", "..N..", "R...R", ".....", "....."],
            [".....", ".WNW.", ".....", ".....", "....."],
            [".....", ".WNW.", ".....", ".....", "....."],
        ],
    },
];

/// The models each round draws from, by their index in `MODELS`: harder at each round, four to
/// a round, so that two games seldom show the same five.
pub const ROUND_MODELS: [[usize; 4]; ROUNDS] = [
    [0, 1, 10, 11],
    [2, 3, 12, 13],
    [4, 5, 14, 15],
    [6, 7, 16, 17],
    [8, 9, 18, 19],
];

/// The model of round `round` (0 for the first) of a game drawn with `seed`, by its index in
/// `MODELS`.
pub fn pick(round: usize, seed: u64) -> usize {
    let choices = &ROUND_MODELS[round.min(ROUNDS - 1)];
    let mut h = seed ^ (round as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    choices[(h % choices.len() as u64) as usize]
}

/// How a copy compares with its model, cell by cell over the place it is built in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// The blocks of the model, each with its colour in the copy.
    pub correct: u32,
    /// The blocks of the model with a block of another colour in the copy.
    pub wrong: u32,
    /// The blocks of the model with air in the copy.
    pub missing: u32,
    /// The blocks of the copy where the model has air.
    pub extra: u32,
}

impl Tally {
    /// The blocks of the model.
    pub fn blocks(&self) -> u32 {
        self.correct + self.wrong + self.missing
    }

    /// The accuracy of the copy, in percent: its correct blocks over the blocks of the model and
    /// those it has too many. 100 only for a perfect copy.
    pub fn accuracy(&self) -> u32 {
        let of = self.blocks() + self.extra;
        if of == 0 {
            return 0;
        }
        self.correct * 100 / of
    }

    pub fn perfect(&self) -> bool {
        self.blocks() > 0 && self.correct == self.blocks() && self.extra == 0
    }
}

/// Compares the copy whose cell `[x, y, z]` (offsets from the build origin) holds `copy(cell)`
/// with `model`, over the `BUILD_LAYERS` layers of the place it is built in.
pub fn compare(model: &Model, copy: impl Fn([usize; 3]) -> Option<Colour>) -> Tally {
    let mut tally = Tally::default();
    for y in 0..BUILD_LAYERS {
        for z in 0..SIDE {
            for x in 0..SIDE {
                let cell = [x, y, z];
                match (model.at(cell), copy(cell)) {
                    (Some(want), Some(have)) if want == have => tally.correct += 1,
                    (Some(_), Some(_)) => tally.wrong += 1,
                    (Some(_), None) => tally.missing += 1,
                    (None, Some(_)) => tally.extra += 1,
                    (None, None) => {}
                }
            }
        }
    }
    tally
}

/// The points of a round: the accuracy, and for a perfect copy `BONUS_PER_SECOND` per whole
/// second left when it was finished.
pub fn points(tally: &Tally, secs_left: u64) -> u32 {
    let bonus = if tally.perfect() {
        BONUS_PER_SECOND * secs_left as u32
    } else {
        0
    };
    tally.accuracy() + bonus
}

/// The places of `totals`, in the same order: 1 for the best, ties sharing a place.
pub fn placements(totals: &[u32]) -> Vec<u32> {
    totals
        .iter()
        .map(|total| 1 + totals.iter().filter(|other| *other > total).count() as u32)
        .collect()
}

/// `secs` as `m:ss`.
pub fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// What the round is doing, for the side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The model shows; the building starts in that many seconds.
    Look(u64),
    /// The players build; that many seconds are left.
    Build(u64),
    /// The scores of the round show.
    Scores,
}

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// The accuracy of its copy now, in percent.
    pub accuracy: u32,
    /// Its points of the rounds before, and of this one once scored.
    pub total: u32,
    /// Whether its copy of this round is perfect.
    pub done: bool,
}

/// The side panel of a round: the round and its model, the time, then the players by score with
/// their copy's accuracy (a `*` once it is perfect), and the viewer's place (`None` for a
/// spectator).
pub fn sidebar(
    round: usize,
    model: &str,
    stage: Stage,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![
        format!("Round {}/{ROUNDS}: {model}", round + 1),
        match stage {
            Stage::Look(secs) => format!("Look! Build in {secs} s"),
            Stage::Build(secs) => format!("Time left: {}", clock(secs)),
            Stage::Scores => "Scores".to_string(),
        },
        String::new(),
        format!("{:<16}{:>6}{:>7}", "Player", "Copy", "Score"),
    ];
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(rows[index].total));
    // 15 lines at most: the four above, a row per player, a blank and the viewer's place
    for &index in order.iter().take(9) {
        let row = &rows[index];
        let name: String = row.name.chars().take(15).collect();
        let copy = format!("{}%{}", row.accuracy, if row.done { "*" } else { " " });
        lines.push(format!("{name:<16}{copy:>6}{:>7}", row.total));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => {
            let totals: Vec<u32> = rows.iter().map(|row| row.total).collect();
            format!(
                "You: place {} of {}",
                placements(&totals)[index],
                rows.len()
            )
        }
        None => "Spectating".to_string(),
    });
    lines
}

/// The action bar of a player while it builds: the time left, and its copy's accuracy.
pub fn action_bar(secs_left: u64, tally: &Tally) -> String {
    format!(
        "{}  -  {}/{} blocks  -  {}%",
        clock(secs_left),
        tally.correct,
        tally.blocks(),
        tally.accuracy()
    )
}

/// What a player is told over its hotbar when it put `placed` where `model` has `wanted` (none
/// for a block taken away), its copy then at `tally`.
pub fn feedback(wanted: Option<Colour>, placed: Option<Colour>, tally: &Tally) -> String {
    let what = match (wanted, placed) {
        (_, None) => "Removed",
        (Some(wanted), Some(placed)) if wanted == placed => "+1 correct",
        (Some(_), Some(_)) => "Wrong colour",
        (None, Some(_)) => "Not in the model",
    };
    format!("{what}  -  {}%", tally.accuracy())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The feet of a player standing in the cell `[x, y, z]`.
    fn standing([x, y, z]: [i32; 3]) -> [f32; 3] {
        [x as f32 + 0.5, y as f32, z as f32 + 0.5]
    }

    #[test]
    fn the_pads_are_found_under_the_feet_and_the_plots_are_not() {
        let plot = Plot(1);
        let [x, y, z] = plot.build_origin();
        assert_eq!(pad_under(standing([x, y, z])), Some(Pad::Copy(plot)));
        // on top of a copy one layer too high
        let top = y + BUILD_LAYERS as i32;
        assert_eq!(
            pad_under(standing([x + 4, top, z + 4])),
            Some(Pad::Copy(plot))
        );
        let [mx, my, mz] = plot.model_origin();
        assert_eq!(
            pad_under(standing([mx + 2, my, mz + 2])),
            Some(Pad::Model(plot))
        );
        // the floor of the plot, where its player stands, its rim, the box, the void below
        let [sx, sy, sz] = plot.stand();
        assert_eq!(pad_under([sx, sy, sz]), None);
        assert_eq!(pad_under(standing([mx - 1, FLOOR_Y + 1, mz])), None);
        assert_eq!(pad_under(standing([0, BOX_Y + 1, 0])), None);
        assert_eq!(pad_under(standing([x, PAD_Y - 3, z])), None);
    }

    #[test]
    fn a_player_in_a_hollow_model_is_walled_in_and_one_beside_it_is_not() {
        let castle = MODELS.iter().find(|model| model.name == "Castle").unwrap();
        let solid = |[x, y, z]: [i32; 3]| {
            y == -1
                || (x >= 0 && y >= 0 && z >= 0)
                    && castle.at([x as usize, y as usize, z as usize]).is_some()
        };
        // in the courtyard of the castle, on its pad, and in its corner
        assert!(walled_in([2, 0, 2], solid));
        assert!(walled_in([1, 0, 1], solid));
        // outside it, on its pad
        assert!(!walled_in([2, 0, 6], solid));
        assert!(!walled_in([-1, 0, 2], solid));
        // the Well's middle: a step under a roof
        let well = MODELS.iter().find(|model| model.name == "Well").unwrap();
        let solid = |[x, y, z]: [i32; 3]| {
            y == -1
                || (x >= 0 && y >= 0 && z >= 0)
                    && well.at([x as usize, y as usize, z as usize]).is_some()
        };
        assert!(walled_in([2, 0, 2], solid));
        // a step alone is no wall: it is jumped onto
        let step = |[x, y, z]: [i32; 3]| y == -1 || (y == 0 && (x, z) != (0, 0));
        assert!(!walled_in([0, 0, 0], step));
    }

    #[test]
    fn the_plots_are_apart_and_the_first_two_side_by_side() {
        assert_eq!(Plot(0).centre_x(), -6);
        assert_eq!(Plot(1).centre_x(), 6);
        assert_eq!(Plot(2).centre_x(), -18);
        let mut centres: Vec<i32> = (0..PLOTS).map(|i| Plot(i).centre_x()).collect();
        centres.sort();
        for pair in centres.windows(2) {
            assert_eq!(pair[1] - pair[0], PLOT_SPACING);
            // three blocks of void between two floors
            assert_eq!(pair[1] - pair[0] - 2 * PLOT_HALF - 1, 3);
        }
        // a block of void between a plot and its model's floor
        assert_eq!(BUILD_Z - PLOT_HALF - (MODEL_Z + MODEL_HALF), 2);
        // the models' floors are south of the box
        assert!(MODEL_Z - MODEL_HALF > BOX_HALF + 1);
    }

    #[test]
    fn each_plot_has_its_pads_its_floor_and_its_stand() {
        for plot in (0..PLOTS).map(Plot) {
            let [x0, y0, z0] = plot.build_origin();
            let [mx, my, mz] = plot.model_origin();
            assert_eq!((y0, my), (FLOOR_Y, FLOOR_Y), "level with the floor");
            for dx in 0..SIDE as i32 {
                for dz in 0..SIDE as i32 {
                    assert_eq!(cell(x0 + dx, PAD_Y, z0 + dz), Cell::Pad);
                    assert_eq!(cell(mx + dx, PAD_Y, mz + dz), Cell::Pad);
                    for dy in 0..BUILD_LAYERS as i32 {
                        assert_eq!(cell(x0 + dx, y0 + dy, z0 + dz), Cell::Air);
                        let at = [x0 + dx, y0 + dy, z0 + dz];
                        assert_eq!(
                            plot.build_cell(at),
                            Some([dx as usize, dy as usize, dz as usize])
                        );
                        for other in (0..PLOTS).map(Plot).filter(|&other| other != plot) {
                            assert_eq!(other.build_cell(at), None);
                        }
                    }
                }
            }
            assert_eq!(plot.build_cell([x0 - 1, y0, z0]), None);
            assert_eq!(plot.build_cell([x0, y0 - 1, z0]), None, "the pad itself");
            assert_eq!(plot.build_cell([x0, y0 + BUILD_LAYERS as i32, z0]), None);
            assert_eq!(plot.build_cell([mx, my, mz]), None, "the model");
            // the rim of the model's floor, the floor of the plot and its edge
            assert_eq!(cell(mx - 1, FLOOR_Y, mz), Cell::Floor);
            assert_eq!(cell(x0 - 1, FLOOR_Y, z0), Cell::Floor);
            assert_eq!(
                cell(plot.centre_x() + PLOT_HALF, FLOOR_Y, BUILD_Z),
                Cell::Trim
            );
            let [x, y, z] = plot.stand();
            let under = (x.floor() as i32, y as i32 - 1, z.floor() as i32);
            assert_eq!(cell(under.0, under.1, under.2), Cell::Floor);
            assert_eq!(plot.build_cell([under.0, under.1 + 1, under.2]), None);
            assert!(!fallen(plot.stand()));
        }
        assert!(fallen([0.5, FALL_Y - 1.0, 20.5]));
    }

    #[test]
    fn the_box_holds_the_spawns_and_the_map_fits_its_region() {
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(cell(BOX_HALF, BOX_Y + 1, 0), Cell::Glass, "a wall");
        assert_eq!(cell(0, BOX_Y + 1, 0), Cell::Air);
        assert_eq!(surface(0, 0), Some(BOX_Y));
        assert_eq!(surface(Plot(0).centre_x(), BUILD_Z), Some(PAD_Y), "a pad");
        assert_eq!(surface(Plot(0).centre_x(), BUILD_Z + 3), Some(FLOOR_Y));
        assert_eq!(surface(0, BUILD_Z), None, "the gap between two plots");
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0 - 3..=x1 + 3 {
            for z in z0 - 3..=z1 + 3 {
                for y in y0 - 3..=y1 + 3 {
                    let inside =
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                    if !inside {
                        assert_eq!(cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
                    }
                }
            }
        }
    }

    #[test]
    fn every_model_fits_its_pad_and_its_letters_are_colours() {
        for model in &MODELS {
            assert!((1..=LAYERS).contains(&model.layers.len()), "{}", model.name);
            for layer in model.layers {
                for row in layer {
                    assert_eq!(row.len(), SIDE, "{}: {row}", model.name);
                    for letter in row.bytes() {
                        assert!(
                            letter == b'.' || Colour::of(letter).is_some(),
                            "{}: {}",
                            model.name,
                            letter as char
                        );
                    }
                }
            }
            assert!(!model.blocks().is_empty(), "{}", model.name);
            assert!(model.layers[0].iter().any(|row| row.contains(|c| c != '.')));
            let colours = model.colours();
            assert_eq!(
                colours.iter().map(|(_, count)| count).sum::<u32>() as usize,
                model.blocks().len()
            );
            // no grey, too close to the pads'
            assert!(colours.iter().all(|(colour, _)| *colour != Colour::Gray));
        }
    }

    /// A block is seen when one of its faces touches air (the pad under the lowest layer is no
    /// air).
    #[test]
    fn every_block_of_a_model_shows() {
        for model in &MODELS {
            for ([x, y, z], _) in model.blocks() {
                let air = |dx: i32, dy: i32, dz: i32| {
                    let (x, y, z) = (x as i32 + dx, y as i32 + dy, z as i32 + dz);
                    if y < 0 {
                        return false;
                    }
                    if x < 0 || z < 0 || x >= SIDE as i32 || z >= SIDE as i32 {
                        return true;
                    }
                    model.at([x as usize, y as usize, z as usize]).is_none()
                };
                let faces = [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ];
                assert!(
                    faces.iter().any(|&(dx, dy, dz)| air(dx, dy, dz)),
                    "{}: ({x}, {y}, {z}) is hidden",
                    model.name
                );
            }
        }
    }

    /// A block is placed against a face of another, or on the pad: every block of a model is
    /// reached from the pad through blocks of the model, so that no scaffold is needed.
    #[test]
    fn every_model_can_be_built_from_the_pad_up() {
        for model in &MODELS {
            let blocks: Vec<[usize; 3]> = model.blocks().into_iter().map(|(at, _)| at).collect();
            let mut reached: Vec<[usize; 3]> =
                blocks.iter().copied().filter(|at| at[1] == 0).collect();
            let mut grew = true;
            while grew {
                grew = false;
                for &at in &blocks {
                    if reached.contains(&at) {
                        continue;
                    }
                    let touches = reached.iter().any(|other| {
                        (0..3)
                            .map(|axis| at[axis].abs_diff(other[axis]))
                            .sum::<usize>()
                            == 1
                    });
                    if touches {
                        reached.push(at);
                        grew = true;
                    }
                }
            }
            assert_eq!(reached.len(), blocks.len(), "{}", model.name);
        }
    }

    #[test]
    fn the_rounds_draw_harder_and_harder_models() {
        let size = |index: usize| MODELS[index].blocks().len();
        for round in 0..ROUNDS {
            for &index in &ROUND_MODELS[round] {
                if round > 0 {
                    let before = ROUND_MODELS[round - 1].iter().map(|&i| size(i)).min();
                    assert!(size(index) >= before.unwrap(), "{}", MODELS[index].name);
                }
            }
        }
        let first = &MODELS[ROUND_MODELS[0][0]];
        assert!(
            first.blocks().len() <= 9,
            "a first model of about 3 by 3 by 3"
        );
        // each model is drawn by one round only: a game never shows the same twice
        let mut dealt: Vec<usize> = ROUND_MODELS.iter().flatten().copied().collect();
        dealt.sort();
        dealt.dedup();
        assert_eq!(dealt.len(), ROUND_MODELS.len() * ROUND_MODELS[0].len());
        assert_eq!(MODELS[0].key(), "replica.model.flower");
        // each model is drawn by some round, and a game is the same for the same seed
        for index in 0..MODELS.len() {
            assert!(ROUND_MODELS.iter().any(|round| round.contains(&index)));
        }
        let drawn = |seed| {
            (0..ROUNDS)
                .map(|r| MODELS[pick(r, seed)].name)
                .collect::<Vec<_>>()
        };
        assert_eq!(drawn(42), drawn(42));
        assert!(
            (0..20).any(|seed| drawn(seed) != drawn(0)),
            "the seed counts"
        );
        for round in 0..ROUNDS {
            let names: Vec<&str> = (0..64).map(|seed| MODELS[pick(round, seed)].name).collect();
            for &index in &ROUND_MODELS[round] {
                assert!(names.contains(&MODELS[index].name), "round {round}");
            }
        }
        assert_eq!(MODELS[0].build_secs(), 25);
        assert!(MODELS.iter().all(|model| model.build_secs() <= 75));
    }

    fn mushroom() -> &'static Model {
        MODELS.iter().find(|m| m.name == "Mushroom").unwrap()
    }

    #[test]
    fn a_copy_is_scored_cell_by_cell() {
        let model = mushroom();
        assert_eq!(model.blocks().len(), 11);
        assert_eq!(
            model.colours(),
            [(Colour::White, 4), (Colour::Red, 7)],
            "the stem and two spots"
        );
        // nothing built
        let empty = compare(model, |_| None);
        assert_eq!(
            empty,
            Tally {
                missing: 11,
                ..Default::default()
            }
        );
        assert_eq!(empty.accuracy(), 0);
        // a perfect copy
        let perfect = compare(model, |at| model.at(at));
        assert_eq!(perfect.correct, 11);
        assert_eq!(perfect.accuracy(), 100);
        assert!(perfect.perfect());
        // a wrong colour and a block too many: 10 right of 11 and 1 extra
        let off = compare(model, |at| match at {
            [1, 2, 1] => Some(Colour::Red),
            [0, 0, 0] => Some(Colour::Blue),
            _ => model.at(at),
        });
        assert_eq!(
            off,
            Tally {
                correct: 10,
                wrong: 1,
                missing: 0,
                extra: 1
            }
        );
        assert_eq!(off.accuracy(), 83, "10 of 12");
        assert!(!off.perfect());
        // a block put over the highest layer of the model still counts against
        let high = compare(model, |at| match at {
            [2, 4, 2] => Some(Colour::Red),
            _ => model.at(at),
        });
        assert_eq!(high.extra, 1);
        // the stem only
        let stem = compare(model, |at| (at[1] < 2).then(|| model.at(at)).flatten());
        assert_eq!(stem.accuracy(), 18, "2 of 11");
    }

    #[test]
    fn a_perfect_copy_earns_a_bonus_for_its_time_left() {
        let model = mushroom();
        let perfect = compare(model, |at| model.at(at));
        assert_eq!(points(&perfect, 0), 100);
        assert_eq!(points(&perfect, 12), 100 + 12 * BONUS_PER_SECOND);
        let half = compare(model, |at| (at[1] < 2).then(|| model.at(at)).flatten());
        assert_eq!(points(&half, 12), 18, "no bonus for an unfinished copy");
        assert_eq!(placements(&[120, 80, 120, 0]), [1, 3, 1, 4]);
    }

    #[test]
    fn the_side_panel_ranks_the_players_and_fits_the_screen() {
        let rows = vec![
            Row {
                name: "Bob".into(),
                accuracy: 45,
                total: 98,
                done: false,
            },
            Row {
                name: "Ann".into(),
                accuracy: 100,
                total: 142,
                done: true,
            },
        ];
        let lines = sidebar(1, "Heart", Stage::Build(31), &rows, Some(0));
        assert_eq!(
            lines,
            [
                "Round 2/5: Heart",
                "Time left: 0:31",
                "",
                "Player            Copy  Score",
                "Ann              100%*    142",
                "Bob               45%      98",
                "",
                "You: place 2 of 2",
            ]
        );
        assert_eq!(
            sidebar(0, "Flower", Stage::Look(3), &rows, None)[1],
            "Look! Build in 3 s"
        );
        let many: Vec<Row> = (0..8)
            .map(|i| Row {
                name: format!("a_very_long_player_name_{i}"),
                accuracy: 100,
                total: 9999,
                done: true,
            })
            .collect();
        let lines = sidebar(4, "Lighthouse", Stage::Scores, &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(lines.iter().all(|line| line.len() <= 40), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "Spectating");
    }

    #[test]
    fn the_action_bar_tells_the_time_and_each_block() {
        let model = mushroom();
        let tally = compare(model, |at| (at[1] < 2).then(|| model.at(at)).flatten());
        assert_eq!(action_bar(65, &tally), "1:05  -  2/11 blocks  -  18%");
        let red = Some(Colour::Red);
        assert_eq!(feedback(red, red, &tally), "+1 correct  -  18%");
        assert_eq!(
            feedback(red, Some(Colour::White), &tally),
            "Wrong colour  -  18%"
        );
        assert_eq!(feedback(None, red, &tally), "Not in the model  -  18%");
        assert_eq!(feedback(red, None, &tally), "Removed  -  18%");
    }
}
