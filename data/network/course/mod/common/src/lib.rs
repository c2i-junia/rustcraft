//! The map of The Maze and its rules of play, shared by its worldgen and its gameplay: courses of
//! jumps over the void, from a gold start to a gold finish through three checkpoints. Between two
//! checkpoints a section offers two lines: the normal one, wide platforms of the section's colour
//! winding aside, and the expert one, single purple blocks farther apart, straight ahead, harder
//! and faster. Each of the twelve layouts draws its own lines; the month picks the one played
//! (`layout_at`). Also: the glass box the players wait in, at the spawn of the void world; where a
//! player is on the course, when it fell, where it goes back to, the medals of a time, the gates
//! of a race of three players or more, and how the players rank.
//!
//! A plain library with no import of the game, tested natively: its tests check that every jump
//! of every layout can be made with the player's physics (`shared::players::constants`).

/// The layouts, one a month: the worldgen lays them all, side by side along z.
pub const LAYOUTS: usize = 12;
/// How far apart along z the layouts are, from the centre of one to the next.
pub const STRIP: i32 = 40;

/// The height of the glass floor of the box the players wait in: the block a new player of a
/// void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box, whatever the
/// layout. A client enters the game once the chunks around where it spawned came, so the box is
/// at the spawn of a void world, by the first layout's start; the round's start takes the players
/// to the month's.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where those who came late, and those out at a gate, watch from: the box too.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;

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

/// The start: a square of gold east of the box, its centre column on x, its half side and its
/// height. The checkpoints follow every `SECTION_LEN` blocks, each a block higher.
const START_X: i32 = 10;
const START_HALF: i32 = 2;
const START_Y: i32 = 64;
const SECTION_LEN: i32 = 40;
/// The half side of the checkpoints between the start and the finish.
const CHECKPOINT_HALF: i32 = 1;

/// The sections of a course, between its checkpoints.
pub const SECTIONS: usize = 4;
/// The checkpoints of the course, the start (0) and the finish ([`FINISH`]) included.
pub const CHECKPOINTS: usize = SECTIONS + 1;
/// The index of the finish among the checkpoints.
pub const FINISH: usize = SECTIONS;

/// How far aside the normal line goes at least: its platforms keep clear of the expert line.
const DETOUR_MIN: i32 = 4;
/// How far along x from each end of a section the normal line keeps close to `DETOUR_MIN`
/// aside: it leaves its checkpoint, and comes back to the next one, in a jump.
const SETTLE: i32 = 4;

/// The longest a round lasts, in seconds: then the players still on the course are ranked by
/// how far they went.
pub const TIME_LIMIT_SECS: u64 = 5 * 60;
/// How far under the lowest platform of its section a player's feet go before it is taken back
/// to its last checkpoint.
pub const FALL_MARGIN: i32 = 4;

/// The height of a player's body, and its width: the server's `PLAYER_HEIGHT` and
/// `PLAYER_WIDTH`.
pub const PLAYER_HEIGHT: f32 = 1.8;
const PLAYER_WIDTH: f32 = 0.8;
/// The physics of a jump (`shared::players::constants`): the gravity, the velocity a jump
/// starts with, the walking speed and the sprinting one's factor, in blocks and seconds.
const GRAVITY: f32 = 30.0;
const JUMP_VELOCITY: f32 = 8.66;
const SPEED: f32 = 5.0;
const SPRINT_SPEED_MULTIPLIER: f32 = 1.3;
/// The part of the longest sprinting jump the course asks at most: room for a jump not made at
/// the very edge.
const JUMP_SLACK: f32 = 0.8;

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The walls and floor of the box.
    Glass,
    /// The start and the finish.
    Gold,
    /// A checkpoint.
    Checkpoint,
    /// A platform of the normal line of the section after this many checkpoints, 0 for the
    /// first: its colour tells the difficulty.
    Step(u8),
    /// A block of an expert line.
    Expert,
}

/// The two lines of a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Wide platforms, short gaps, a detour aside.
    Normal,
    /// Single blocks, long gaps, straight ahead.
    Expert,
}

/// A platform of the course: a square of blocks one thick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Platform {
    /// Its centre column, on x and z.
    pub centre: (i32, i32),
    /// The height of its blocks: a player stands at `y + 1`.
    pub y: i32,
    /// Half its side: it spans `centre ± half`.
    pub half: i32,
    pub cell: Cell,
    /// The checkpoints before it, itself included if it is one: its section.
    pub section: usize,
    /// Its line; none for a checkpoint (the start and the finish included).
    pub line: Option<Line>,
}

impl Platform {
    /// Whether it is a checkpoint (the start and the finish included).
    pub fn checkpoint(&self) -> bool {
        self.line.is_none()
    }

    /// Whether the column `(x, z)` is on it.
    pub fn holds(&self, x: i32, z: i32) -> bool {
        (x - self.centre.0).abs() <= self.half && (z - self.centre.1).abs() <= self.half
    }

    /// The feet of a player standing at its centre.
    pub fn top(&self) -> [f32; 3] {
        [
            self.centre.0 as f32 + 0.5,
            (self.y + 1) as f32,
            self.centre.1 as f32 + 0.5,
        ]
    }

    /// Whether the feet `at` stand on it or just over it: in its columns (or the body over
    /// their edge), up to three blocks over it.
    pub fn zone_holds(&self, at: [f32; 3]) -> bool {
        let reach = self.half as f32 + 0.5 + PLAYER_WIDTH / 2.0 - 0.1;
        let (cx, cz) = (self.centre.0 as f32 + 0.5, self.centre.1 as f32 + 0.5);
        let top = (self.y + 1) as f32;
        (at[0] - cx).abs() <= reach
            && (at[2] - cz).abs() <= reach
            && at[1] >= top - 0.25
            && at[1] <= top + 3.0
    }
}

/// The medals of a time, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Medal {
    /// The time of the course's maker: the expert line all the way, hardly a step wasted.
    Ember,
    Gold,
    Silver,
    Bronze,
}

impl Medal {
    pub const ALL: [Medal; 4] = [Medal::Ember, Medal::Gold, Medal::Silver, Medal::Bronze];

    /// Its name in the side panel.
    pub fn name(self) -> &'static str {
        match self {
            Medal::Ember => "Ember",
            Medal::Gold => "Gold",
            Medal::Silver => "Silver",
            Medal::Bronze => "Bronze",
        }
    }

    /// The key of its title in the lang files (`course.medal.<name>`).
    pub fn key(self) -> &'static str {
        match self {
            Medal::Ember => "course.medal.ember",
            Medal::Gold => "course.medal.gold",
            Medal::Silver => "course.medal.silver",
            Medal::Bronze => "course.medal.bronze",
        }
    }

    /// The key of the line of a time with it in the results (`course.results.<name>`).
    pub fn result_key(self) -> &'static str {
        match self {
            Medal::Ember => "course.results.ember",
            Medal::Gold => "course.results.gold",
            Medal::Silver => "course.results.silver",
            Medal::Bronze => "course.results.bronze",
        }
    }
}

/// The time each medal asks at most, in milliseconds, in the order of [`Medal::ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Medals(pub [u64; 4]);

impl Medals {
    /// The best medal `time_ms` earns, if any.
    pub fn of(&self, time_ms: u64) -> Option<Medal> {
        Medal::ALL
            .into_iter()
            .zip(self.0)
            .find(|&(_, limit)| time_ms <= limit)
            .map(|(medal, _)| medal)
    }

    /// The time `medal` asks at most.
    pub fn time(&self, medal: Medal) -> u64 {
        self.0[medal as usize]
    }
}

/// The map of one layout: the platforms of its course, the checkpoints and both lines of each
/// section, and its medals.
#[derive(Clone, Debug)]
pub struct Course {
    /// Its layout, `0..LAYOUTS`.
    pub layout: usize,
    /// The centre of its strip along z: the box and the checkpoints stand on it.
    pub z0: i32,
    /// The start, then for each section its normal line, its expert line and the checkpoint
    /// after them.
    pub platforms: Vec<Platform>,
    /// The indices in `platforms` of the checkpoints, the start first and the finish last.
    pub checkpoints: Vec<usize>,
    /// The time of a sprint along the normal lines and along the expert ones, in milliseconds,
    /// as [`line_ms`] reckons it.
    pub ideal_ms: [u64; 2],
    pub medals: Medals,
}

impl Default for Course {
    fn default() -> Self {
        Self::new(0)
    }
}

/// A random generator of the layouts (splitmix64): the same seed, the same course.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number of `lo..=hi`.
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }

    fn pick(&mut self, among: &[i32]) -> i32 {
        among[(self.next() % among.len() as u64) as usize]
    }
}

/// How a line of a section is drawn: the sides of its platforms, its gaps (the empty columns
/// between two along x), how it rises and falls, and the widest gap it may leave before the
/// checkpoint at its end.
struct Style {
    sizes: &'static [i32],
    gaps: (i32, i32),
    rises: &'static [i32],
    last_gap: i32,
}

fn style(section: usize, line: Line) -> Style {
    match (line, section) {
        (Line::Normal, 0) => Style {
            sizes: &[3],
            gaps: (1, 2),
            rises: &[0, 0, 1, -1],
            last_gap: 2,
        },
        (Line::Normal, 1) => Style {
            sizes: &[3, 3, 1],
            gaps: (1, 2),
            rises: &[0, 1, -1],
            last_gap: 2,
        },
        (Line::Normal, 2) => Style {
            sizes: &[3, 1, 1],
            gaps: (1, 3),
            rises: &[0, 1, -1],
            last_gap: 2,
        },
        (Line::Normal, _) => Style {
            sizes: &[1, 1, 3],
            gaps: (1, 3),
            rises: &[0, 1, -1, 1],
            last_gap: 2,
        },
        (Line::Expert, 0) => Style {
            sizes: &[1],
            gaps: (2, 3),
            rises: &[0, 1, -1],
            last_gap: 3,
        },
        (Line::Expert, 1) => Style {
            sizes: &[1],
            gaps: (3, 3),
            rises: &[0, 1, -1],
            last_gap: 3,
        },
        (Line::Expert, _) => Style {
            sizes: &[1],
            gaps: (3, 4),
            rises: &[0, 1, -1, 1],
            last_gap: 3,
        },
    }
}

/// The empty columns along x between `from` and `to`, the next one east.
fn gap_x(from: &Platform, to: &Platform) -> i32 {
    (to.centre.0 - to.half) - (from.centre.0 + from.half) - 1
}

/// The platforms of the line `line` of the section `section` from the checkpoint `a` to `b`, as
/// `dice` draws them; none when the draw leads nowhere (the caller draws again).
fn lay_line(
    a: &Platform,
    b: &Platform,
    section: usize,
    line: Line,
    side: i32,
    dice: &mut Dice,
) -> Option<Vec<Platform>> {
    let style = style(section, line);
    let (amp, waves) = (dice.range(10, 13), dice.range(2, 3));
    let (low, high) = (a.y, a.y + 2);
    let z0 = a.centre.1;
    let cell = match line {
        Line::Normal => Cell::Step(section.min(3) as u8),
        Line::Expert => Cell::Expert,
    };
    let mut platforms: Vec<Platform> = Vec::new();
    let mut previous = *a;
    loop {
        let left = gap_x(&previous, b);
        if left <= style.last_gap && can_jump(&previous, b) {
            return Some(platforms);
        }
        if left < 3 {
            return None;
        }
        let mut size = dice.pick(style.sizes);
        if left < size + 2 {
            size = 1;
        }
        let half = size / 2;
        let mut gap = dice.range(style.gaps.0, style.gaps.1).min(left - size - 1);
        let rise = dice.pick(style.rises);
        // how far aside from the checkpoints' row: the normal line winds out and back in waves,
        // in close by its end, three blocks aside a jump at most
        let from = previous.centre.1 - z0;
        let aside = match line {
            Line::Normal => {
                let at = previous.centre.0 + previous.half + 1 + gap + half;
                let span = (b.centre.0 - a.centre.0 - 2 * SETTLE) as f32;
                let t = ((at - a.centre.0 - SETTLE) as f32 / span).clamp(0.0, 1.0);
                // a triangle wave: plain arithmetic, the same on every target (no `sin`)
                let phase = t * waves as f32;
                let wave = 1.0 - (2.0 * (phase - phase.floor()) - 1.0).abs();
                let target =
                    side * (DETOUR_MIN + ((amp - DETOUR_MIN) as f32 * wave).round() as i32);
                let stepped = target.clamp(from - 3, from + 3);
                if stepped * side < DETOUR_MIN {
                    side * DETOUR_MIN
                } else {
                    stepped
                }
            }
            Line::Expert => dice.pick(&[-1, 0, 0, 1]),
        };
        // whether the platform may come a block nearer the previous one aside
        let nearer = |z: i32| {
            let step = z + (previous.centre.1 - z).signum();
            match line {
                Line::Normal => (step - z0) * side >= DETOUR_MIN && step != z,
                Line::Expert => step != z,
            }
        };
        let mut platform = Platform {
            centre: (
                previous.centre.0 + previous.half + 1 + gap + half,
                z0 + aside,
            ),
            y: (previous.y + rise).clamp(low, high),
            half,
            cell,
            section,
            line: Some(line),
        };
        while !can_jump(&previous, &platform) {
            if platform.y > previous.y - 1 && platform.y > low {
                platform.y -= 1;
            } else if nearer(platform.centre.1) {
                platform.centre.1 += (previous.centre.1 - platform.centre.1).signum();
            } else if gap > 1 {
                gap -= 1;
                platform.centre.0 -= 1;
            } else {
                return None;
            }
        }
        platforms.push(platform);
        previous = platform;
    }
}

impl Course {
    /// Lays the course of `layout`: its checkpoints, then both lines of each section, drawn
    /// from the layout's seed until each line leads to its checkpoint.
    pub fn new(layout: usize) -> Self {
        let z0 = layout as i32 * STRIP;
        let checkpoint = |index: usize| {
            let end = index == 0 || index == FINISH;
            Platform {
                centre: (START_X + index as i32 * SECTION_LEN, z0),
                y: START_Y + index as i32,
                half: if end { START_HALF } else { CHECKPOINT_HALF },
                cell: if end { Cell::Gold } else { Cell::Checkpoint },
                section: index,
                line: None,
            }
        };
        let mut platforms = vec![checkpoint(0)];
        let mut checkpoints = vec![0];
        let mut ideal_ms = [0; 2];
        for section in 0..SECTIONS {
            let (a, b) = (checkpoint(section), checkpoint(section + 1));
            let side = if (layout + section).is_multiple_of(2) {
                1
            } else {
                -1
            };
            for (index, line) in [Line::Normal, Line::Expert].into_iter().enumerate() {
                let laid = (0..256)
                    .find_map(|attempt: u64| {
                        let seed = (layout as u64) << 32 | (section as u64) << 16 | attempt << 1;
                        let mut dice = Dice(seed | index as u64);
                        lay_line(&a, &b, section, line, side, &mut dice)
                    })
                    .expect("a line to the checkpoint");
                let path: Vec<Platform> = std::iter::once(a)
                    .chain(laid.iter().copied())
                    .chain(std::iter::once(b))
                    .collect();
                ideal_ms[index] += line_ms(&path);
                platforms.extend(laid);
            }
            checkpoints.push(platforms.len());
            platforms.push(b);
        }
        // the maker's time takes the expert lines, the gold one a little slack; silver and
        // bronze are for those who keep to the normal lines
        let round = |ms: f32| (ms / 500.0).ceil() as u64 * 500;
        let (normal, expert) = (ideal_ms[0] as f32, ideal_ms[1] as f32);
        let medals = Medals([
            round(expert * 1.15),
            round(expert * 1.45),
            round(normal * 1.4),
            round(normal * 2.0),
        ]);
        Self {
            layout,
            z0,
            platforms,
            checkpoints,
            ideal_ms,
            medals,
        }
    }

    /// The platforms from the checkpoint `section` to the next one along `line`, both ends
    /// included.
    pub fn line(&self, section: usize, line: Line) -> Vec<Platform> {
        std::iter::once(self.checkpoint(section))
            .chain(
                self.platforms
                    .iter()
                    .filter(|p| p.section == section && p.line == Some(line))
                    .copied(),
            )
            .chain(std::iter::once(self.checkpoint(section + 1)))
            .collect()
    }

    /// The checkpoint `index` (0 the start, [`FINISH`] the finish).
    pub fn checkpoint(&self, index: usize) -> Platform {
        self.platforms[self.checkpoints[index.min(FINISH)]]
    }

    /// Where a player goes back to, its feet, once it reached the checkpoint `index` and fell.
    pub fn respawn(&self, index: usize) -> [f32; 3] {
        self.checkpoint(index).top()
    }

    /// The checkpoint whose zone the feet `at` are in, if any.
    pub fn checkpoint_at(&self, at: [f32; 3]) -> Option<usize> {
        (0..CHECKPOINTS).find(|&index| self.checkpoint(index).zone_holds(at))
    }

    /// The height under which the feet of a player whose last checkpoint is `index` fell: some
    /// blocks under the lowest platform between it and the next one.
    pub fn fall_y(&self, index: usize) -> f32 {
        let lowest = self
            .platforms
            .iter()
            .filter(|platform| {
                platform.section == index
                    || (platform.checkpoint() && platform.section == index + 1)
            })
            .map(|platform| platform.y)
            .min()
            .unwrap_or(START_Y);
        (lowest - FALL_MARGIN) as f32
    }

    /// Whether the feet `at` of a player whose last checkpoint is `index` fell off the course.
    pub fn fallen(&self, at: [f32; 3], index: usize) -> bool {
        at[1] < self.fall_y(index)
    }

    /// What the course holds at `(x, y, z)` (the box aside: [`Maze::cell`]).
    pub fn cell(&self, x: i32, y: i32, z: i32) -> Cell {
        self.platforms
            .iter()
            .find(|platform| platform.y == y && platform.holds(x, z))
            .map_or(Cell::Air, |platform| platform.cell)
    }

    /// The highest block of the course in the column `(x, z)`, if it puts one there.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.platforms
            .iter()
            .filter(|platform| platform.holds(x, z))
            .map(|platform| platform.y)
            .max()
    }

    /// The box of blocks the course fills, corners included: a region of the worldgen.
    pub fn region(&self) -> ([i32; 3], [i32; 3]) {
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        for platform in &self.platforms {
            let (x, z) = platform.centre;
            min[0] = min[0].min(x - platform.half);
            min[1] = min[1].min(platform.y);
            min[2] = min[2].min(z - platform.half);
            max[0] = max[0].max(x + platform.half);
            max[1] = max[1].max(platform.y);
            max[2] = max[2].max(z + platform.half);
        }
        (min, max)
    }

    /// Where the `count` players of a round start, their feet: spread on the start, each in the
    /// middle of a block, in rows across the way.
    pub fn start_positions(&self, count: usize) -> Vec<[f32; 3]> {
        let side = (2 * START_HALF + 1) as usize;
        (0..count)
            .map(|i| {
                let row = (i / side % side) as i32;
                let column = (i % side) as i32;
                [
                    (START_X - START_HALF + row) as f32 + 0.5,
                    (START_Y + 1) as f32,
                    (self.z0 - START_HALF + column) as f32 + 0.5,
                ]
            })
            .collect()
    }
}

/// The box and the layouts, side by side: what the worldgen lays.
pub struct Maze {
    pub courses: Vec<Course>,
}

impl Default for Maze {
    fn default() -> Self {
        Self::new()
    }
}

impl Maze {
    pub fn new() -> Self {
        Self {
            courses: (0..LAYOUTS).map(Course::new).collect(),
        }
    }

    /// The course whose strip holds the row `z`, if any.
    fn course(&self, z: i32) -> Option<&Course> {
        let index = (z + STRIP / 2).div_euclid(STRIP);
        usize::try_from(index)
            .ok()
            .and_then(|index| self.courses.get(index))
    }

    /// The regions of the worldgen: the box, and a region a layout, so that only the chunks a
    /// player comes near are made.
    pub fn regions(&self) -> Vec<([i32; 3], [i32; 3])> {
        let walls = [
            [-BOX_HALF, BOX_Y, -BOX_HALF],
            [BOX_HALF, BOX_Y + BOX_WALL, BOX_HALF],
        ];
        std::iter::once((walls[0], walls[1]))
            .chain(self.courses.iter().map(Course::region))
            .collect()
    }

    /// What the map holds at `(x, y, z)`.
    pub fn cell(&self, x: i32, y: i32, z: i32) -> Cell {
        box_cell(x, y, z).unwrap_or_else(|| {
            self.course(z)
                .map_or(Cell::Air, |course| course.cell(x, y, z))
        })
    }

    /// The highest block of the column `(x, z)`, if the map puts one there.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        box_surface(x, z).or_else(|| self.course(z).and_then(|course| course.surface(x, z)))
    }
}

/// The layout of the month of `unix_secs` (seconds since 1970, UTC): January's is 0.
pub fn layout_at(unix_secs: u64) -> usize {
    // the month of a day, after Howard Hinnant's `civil_from_days`
    let days = (unix_secs / 86_400) as i64 + 719_468;
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    (month - 1) as usize % LAYOUTS
}

/// How long a jump of a sprinting player is in the air, in seconds, to land `rise` blocks over
/// where it jumped from; none when it cannot rise that high.
fn airtime(rise: i32) -> Option<f32> {
    let rise = rise as f32;
    let peak = JUMP_VELOCITY * JUMP_VELOCITY / (2.0 * GRAVITY);
    if rise > peak {
        return None;
    }
    // the second root of v t - g t² / 2 = rise: on the way down
    let root = (JUMP_VELOCITY * JUMP_VELOCITY - 2.0 * GRAVITY * rise).sqrt();
    Some((JUMP_VELOCITY + root) / GRAVITY)
}

/// How far a sprinting player goes, along the ground, before its feet come down to `rise`
/// blocks over the ones it jumped from; none when it cannot rise that high.
pub fn jump_reach(rise: i32) -> Option<f32> {
    airtime(rise).map(|air| air * SPEED * SPRINT_SPEED_MULTIPLIER)
}

/// The time of a sprint along `path`, platform to platform, in milliseconds: each hop the
/// distance between the centres at a sprint, or the time in the air if longer.
pub fn line_ms(path: &[Platform]) -> u64 {
    let sprint = SPEED * SPRINT_SPEED_MULTIPLIER;
    let seconds: f32 = path
        .windows(2)
        .map(|pair| {
            let dx = (pair[1].centre.0 - pair[0].centre.0) as f32;
            let dz = (pair[1].centre.1 - pair[0].centre.1) as f32;
            let run = (dx * dx + dz * dz).sqrt() / sprint;
            run.max(airtime(pair[1].y - pair[0].y).unwrap_or(0.0))
        })
        .sum();
    (seconds * 1000.0).round() as u64
}

/// The horizontal distance between the edges of two platforms, in blocks.
pub fn distance(from: &Platform, to: &Platform) -> f32 {
    let axis = |a: i32, ha: i32, b: i32, hb: i32| ((a - b).abs() - ha - hb - 1).max(0) as f32;
    let dx = axis(from.centre.0, from.half, to.centre.0, to.half);
    let dz = axis(from.centre.1, from.half, to.centre.1, to.half);
    (dx * dx + dz * dz).sqrt()
}

/// Whether a sprinting player can jump from `from` to `to`, with room to spare: its body may
/// hang over the edges by almost half its width at both ends.
pub fn can_jump(from: &Platform, to: &Platform) -> bool {
    let needed = distance(from, to) - (PLAYER_WIDTH - 0.2);
    jump_reach(to.y - from.y).is_some_and(|reach| needed <= reach * JUMP_SLACK)
}

/// The places of each gate, the checkpoints between the start and the finish, in a race of
/// `players`: once that many players passed a gate, those still behind it are out. The last
/// gate leaves two for the end; a race of fewer than three has no gate.
pub fn gate_places(players: usize) -> Option<[usize; SECTIONS - 1]> {
    if players < 3 {
        return None;
    }
    let out = players - 2;
    Some(std::array::from_fn(|gate| {
        let gate = gate + 1;
        players - (gate * out).div_ceil(SECTIONS - 1)
    }))
}

/// How far a player went: its last checkpoint, when it reached it (milliseconds since the
/// start), and its time if it finished.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub checkpoint: usize,
    pub reached_ms: u64,
    pub finished_ms: Option<u64>,
}

impl Run {
    /// The key a player ranks by, the smallest first: the farthest checkpoint, then the soonest
    /// reached. A finisher ranks by its time.
    fn key(&self) -> (std::cmp::Reverse<usize>, u64) {
        (std::cmp::Reverse(self.checkpoint), self.reached_ms)
    }
}

/// The players by rank, with their placement (1 for the first; equal runs share it).
pub fn ranking<T: Copy>(runs: &[(T, Run)]) -> Vec<(T, Run, u32)> {
    let mut sorted: Vec<(T, Run)> = runs.to_vec();
    sorted.sort_by_key(|(_, run)| run.key());
    let mut ranked: Vec<(T, Run, u32)> = Vec::with_capacity(sorted.len());
    for (index, (player, run)) in sorted.into_iter().enumerate() {
        let placement = match ranked.last() {
            Some((_, previous, placement)) if previous.key() == run.key() => *placement,
            _ => index as u32 + 1,
        };
        ranked.push((player, run, placement));
    }
    ranked
}

/// `ms` as `m:ss.d`.
pub fn clock(ms: u64) -> String {
    let tenths = ms / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// The text over the hotbar of a player of the round, `elapsed_ms` since the start: its time
/// and its checkpoint, or its final time and its medal.
pub fn action_bar(elapsed_ms: u64, run: &Run, medals: &Medals) -> String {
    match run.finished_ms {
        Some(time) => match medals.of(time) {
            Some(medal) => format!("Finished in {}: {} medal", clock(time), medal.name()),
            None => format!("Finished in {}", clock(time)),
        },
        None => format!(
            "{}  |  Checkpoint {}/{}",
            clock(elapsed_ms),
            run.checkpoint,
            FINISH - 1
        ),
    }
}

/// How a run shows in the side panel: its time if it finished, else its checkpoint.
fn progress(run: &Run) -> String {
    match run.finished_ms {
        Some(time) => clock(time),
        None => format!("CP {}/{}", run.checkpoint, FINISH - 1),
    }
}

/// The next gate still open: its checkpoint, and how many of its places are left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub checkpoint: usize,
    pub left: usize,
}

/// The side panel of the round: the time left, the medals, the next gate, the players ranked
/// (live), and the viewer's place, or that it watches. `ranked` is [`ranking`]'s, by name;
/// `viewer` its index there.
pub fn sidebar(
    seconds_left: u64,
    medals: &Medals,
    gate: Option<Gate>,
    ranked: &[(String, Run, u32)],
    viewer: Option<usize>,
) -> Vec<String> {
    let time = |medal| clock(medals.time(medal));
    let mut lines = vec![
        format!("Time left: {}:{:02}", seconds_left / 60, seconds_left % 60),
        format!("Ember {}  Gold {}", time(Medal::Ember), time(Medal::Gold)),
        format!(
            "Silver {}  Bronze {}",
            time(Medal::Silver),
            time(Medal::Bronze)
        ),
    ];
    if let Some(gate) = gate {
        let places = if gate.left == 1 { "place" } else { "places" };
        lines.push(format!(
            "Gate {}: {} {places} left",
            gate.checkpoint, gate.left
        ));
    }
    lines.push(String::new());
    // 15 lines at most: the first ones, then how many more
    let rows = 15 - lines.len() - 3;
    let shown = if ranked.len() <= rows + 1 {
        ranked.len()
    } else {
        rows
    };
    for (name, run, placement) in &ranked[..shown] {
        let name: String = name.chars().take(16).collect();
        lines.push(format!("{placement}. {name} {}", progress(run)));
    }
    if shown < ranked.len() {
        lines.push(format!("and {} more", ranked.len() - shown));
    }
    lines.push(String::new());
    lines.push(match viewer.and_then(|index| ranked.get(index)) {
        Some((_, run, placement)) => format!("You: #{placement}, {}", progress(run)),
        None => "Spectating".to_string(),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn courses() -> Vec<Course> {
        (0..LAYOUTS).map(Course::new).collect()
    }

    #[test]
    fn the_jumps_of_the_physics() {
        // a jump rises 1.25 blocks: one block up, never two
        assert!(jump_reach(1).is_some());
        assert!(jump_reach(2).is_none());
        let flat = jump_reach(0).unwrap();
        assert!((3.7..3.8).contains(&flat), "{flat}");
        assert!(jump_reach(1).unwrap() < flat && flat < jump_reach(-1).unwrap());
        let platform = |x: i32, y: i32, z: i32| Platform {
            centre: (x, z),
            y,
            half: 0,
            cell: Cell::Expert,
            section: 0,
            line: Some(Line::Expert),
        };
        let from = platform(0, 64, 0);
        assert!(can_jump(&from, &platform(4, 64, 0)), "a gap of 3");
        assert!(!can_jump(&from, &platform(5, 65, 0)), "4 and up");
        assert!(!can_jump(&from, &platform(0, 66, 2)), "two up");
        assert_eq!(distance(&from, &platform(4, 64, 3)), (9.0f32 + 4.0).sqrt());
    }

    #[test]
    fn every_jump_of_every_layout_can_be_made() {
        for course in courses() {
            for section in 0..SECTIONS {
                for line in [Line::Normal, Line::Expert] {
                    let path = course.line(section, line);
                    assert!(path.len() >= 4, "{} {section} {line:?}", course.layout);
                    for pair in path.windows(2) {
                        let (from, to) = (&pair[0], &pair[1]);
                        assert!(can_jump(from, to), "{from:?} to {to:?}");
                        assert!(distance(from, to) >= 1.0, "a jump, not a step");
                        assert!(to.y - from.y <= 1);
                        assert!(to.centre.0 > from.centre.0, "always eastwards");
                    }
                }
            }
        }
    }

    #[test]
    fn the_expert_line_is_harder_and_faster() {
        // the gaps along the way, the empty columns from one platform to the next
        let mean_gap = |path: &[Platform]| {
            let gaps: Vec<f32> = path
                .windows(2)
                .map(|p| gap_x(&p[0], &p[1]) as f32)
                .collect();
            gaps.iter().sum::<f32>() / gaps.len() as f32
        };
        for course in courses() {
            for section in 0..SECTIONS {
                let normal = course.line(section, Line::Normal);
                let expert = course.line(section, Line::Expert);
                assert!(mean_gap(&expert) > mean_gap(&normal), "{section}");
                assert!(normal[1..normal.len() - 1].iter().any(|p| p.half == 1));
                assert!(expert[1..expert.len() - 1].iter().all(|p| p.half == 0));
                assert!(
                    expert[1..expert.len() - 1]
                        .iter()
                        .all(|p| (p.centre.1 - course.z0).abs() <= 1),
                    "straight ahead"
                );
                assert!(
                    normal[1..normal.len() - 1]
                        .iter()
                        .all(|p| (p.centre.1 - course.z0).abs() >= DETOUR_MIN),
                    "aside"
                );
            }
            let [normal, expert] = course.ideal_ms;
            assert!(
                normal as f32 >= expert as f32 * 1.15,
                "{}: {normal} against {expert}",
                course.layout
            );
            // the medals ask more and more, the maker's time a fair sprint
            let times = course.medals.0;
            assert!(times.windows(2).all(|t| t[0] < t[1]), "{times:?}");
            assert!(times[0] > expert && times[0] % 500 == 0, "{times:?}");
            assert!((15_000..60_000).contains(&times[0]), "{times:?}");
            assert_eq!(course.medals.of(times[0]), Some(Medal::Ember));
            assert_eq!(course.medals.of(times[1]), Some(Medal::Gold));
            assert_eq!(course.medals.of(times[2] - 1), Some(Medal::Silver));
            assert_eq!(course.medals.of(times[3]), Some(Medal::Bronze));
            assert_eq!(course.medals.of(times[3] + 1), None);
        }
    }

    #[test]
    fn the_layouts_differ_and_each_draw_is_the_same_again() {
        let all = courses();
        for (i, a) in all.iter().enumerate() {
            assert_eq!(a.platforms, Course::new(i).platforms);
            assert_eq!(a.z0, i as i32 * STRIP);
            for b in &all[i + 1..] {
                let shifted: Vec<(i32, i32, i32)> = b
                    .platforms
                    .iter()
                    .map(|p| (p.centre.0, p.centre.1 - b.z0, p.y))
                    .collect();
                let own: Vec<(i32, i32, i32)> = a
                    .platforms
                    .iter()
                    .map(|p| (p.centre.0, p.centre.1 - a.z0, p.y))
                    .collect();
                assert_ne!(own, shifted, "{} and {}", a.layout, b.layout);
            }
        }
    }

    #[test]
    fn the_month_picks_the_layout() {
        let day = 86_400;
        assert_eq!(layout_at(0), 0, "1970-01-01");
        assert_eq!(layout_at(31 * day - 1), 0, "1970-01-31");
        assert_eq!(layout_at(31 * day), 1, "1970-02-01");
        // 2026-12-02 and 2027-01-01
        assert_eq!(layout_at(1_796_169_600), 11);
        assert_eq!(layout_at(1_798_761_600), 0);
        // 2028-02-29, a leap day
        assert_eq!(layout_at(1_835_395_200), 1);
    }

    #[test]
    fn the_checkpoints_lead_from_the_start_to_the_finish() {
        for course in courses() {
            assert_eq!(course.checkpoints.len(), CHECKPOINTS);
            assert_eq!(course.checkpoints[0], 0);
            assert_eq!(
                *course.checkpoints.last().unwrap(),
                course.platforms.len() - 1
            );
            assert_eq!(course.checkpoint(0).cell, Cell::Gold);
            assert_eq!(course.checkpoint(FINISH).cell, Cell::Gold);
            for index in 0..CHECKPOINTS {
                let platform = course.checkpoint(index);
                assert_eq!(platform.section, index);
                assert_eq!(platform.centre.1, course.z0);
                let feet = course.respawn(index);
                assert_eq!(course.checkpoint_at(feet), Some(index), "{index}");
                assert!(!course.fallen(feet, index));
                let [x, y, z] = feet;
                assert_eq!(
                    course.cell(x.floor() as i32, y as i32 - 1, z.floor() as i32),
                    platform.cell
                );
                // jumping on it, or at its edge, is still in its zone; the air beyond is not
                let edge = platform.half as f32 + 0.7;
                assert_eq!(course.checkpoint_at([x + edge, y + 1.2, z]), Some(index));
                assert_eq!(course.checkpoint_at([x + edge + 0.5, y, z]), None);
                assert_eq!(course.checkpoint_at([x, y + 4.0, z]), None);
                assert_eq!(course.checkpoint_at([x, y - 2.0, z]), None);
            }
            // the platforms between two checkpoints are in no zone
            for platform in course.platforms.iter().filter(|p| !p.checkpoint()) {
                assert_eq!(course.checkpoint_at(platform.top()), None, "{platform:?}");
            }
        }
    }

    #[test]
    fn a_fall_is_under_the_section_of_the_last_checkpoint() {
        for course in courses() {
            for index in 0..CHECKPOINTS {
                let fall = course.fall_y(index);
                for platform in course.platforms.iter().filter(|p| p.section == index) {
                    assert!(
                        platform.y as f32 + 1.0 - fall >= FALL_MARGIN as f32,
                        "{platform:?} over {fall}"
                    );
                    assert!(!course.fallen(platform.top(), index));
                }
                let [x, _, z] = course.respawn(index);
                assert!(course.fallen([x, fall - 0.1, z], index));
            }
        }
    }

    #[test]
    fn the_box_and_the_course_over_the_void() {
        let maze = Maze::new();
        assert_eq!(maze.cell(0, BOX_Y, 0), Cell::Glass);
        assert_eq!(maze.cell(BOX_HALF, BOX_Y + 1, 0), Cell::Glass, "a wall");
        assert_eq!(maze.cell(0, BOX_Y + 1, 0), Cell::Air);
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(maze.cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(maze.surface(0, 0), Some(BOX_Y));
        assert_eq!(maze.surface(BOX_HALF, 0), Some(BOX_Y + BOX_WALL));
        for course in maze.courses {
            let z0 = course.z0;
            assert_eq!(course.cell(10, START_Y, z0), Cell::Gold, "the start");
            assert_eq!(course.cell(10, START_Y - 1, z0), Cell::Air);
            assert_eq!(course.surface(10, z0 + 2), Some(START_Y));
            assert_eq!(course.surface(10, z0 + 12), None);
            // the start is apart from the box, and no platform overlaps another
            assert!(START_X - START_HALF > BOX_HALF + 1);
            for (i, a) in course.platforms.iter().enumerate() {
                for b in &course.platforms[i + 1..] {
                    assert!(distance(a, b) >= 1.0, "{a:?} {b:?}");
                }
            }
            let colours: Vec<Cell> = course.platforms.iter().map(|p| p.cell).collect();
            for level in 0..4 {
                assert!(colours.contains(&Cell::Step(level)), "{level}");
            }
            assert!(colours.contains(&Cell::Expert));
        }
    }

    #[test]
    fn the_layouts_fit_their_strips_and_regions() {
        let maze = Maze::new();
        for course in &maze.courses {
            let ([x0, y0, z0], [x1, y1, z1]) = course.region();
            // its own strip, apart from the next ones
            assert!(z0 > course.z0 - STRIP / 2 && z1 < course.z0 + STRIP / 2 - 1);
            for x in x0 - 3..=x1 + 3 {
                for z in z0 - 3..=z1 + 3 {
                    for y in y0 - 3..=y1 + 3 {
                        let inside = (x0..=x1).contains(&x)
                            && (y0..=y1).contains(&y)
                            && (z0..=z1).contains(&z);
                        if !inside {
                            assert_eq!(course.cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
                        }
                        assert_eq!(maze.cell(x, y, z), course.cell(x, y, z));
                    }
                }
            }
            // a few chunks: those the players come near are made
            assert!(
                x1 - x0 < 16 * 12 && z1 - z0 < 16 * 2 && y1 - y0 < 16,
                "{:?}",
                course.region()
            );
        }
        // the box fits its own region, and the layouts' are apart from it
        let regions = maze.regions();
        assert_eq!(regions.len(), LAYOUTS + 1);
        let ([x0, y0, z0], [x1, y1, z1]) = regions[0];
        for x in x0 - 2..=x1 + 2 {
            for z in z0 - 2..=z1 + 2 {
                for y in y0 - 2..=y1 + 2 {
                    let inside =
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                    if !inside {
                        assert_eq!(box_cell(x, y, z), None, "({x}, {y}, {z})");
                    }
                }
            }
        }
        assert!(regions[1..].iter().all(|(min, _)| min[0] > x1 + 1));
        assert_eq!(maze.cell(20, START_Y, -STRIP), Cell::Air, "no layout there");
    }

    #[test]
    fn the_players_start_on_the_start() {
        for course in courses() {
            for count in 1..=16 {
                let starts = course.start_positions(count);
                assert_eq!(starts.len(), count);
                for at in starts {
                    assert_eq!(course.checkpoint_at(at), Some(0), "{count}: {at:?}");
                    let [x, y, z] = at;
                    assert_eq!(
                        course.cell(x.floor() as i32, y as i32 - 1, z.floor() as i32),
                        Cell::Gold
                    );
                }
            }
        }
    }

    #[test]
    fn the_gates_let_fewer_and_fewer_through() {
        assert_eq!(gate_places(1), None);
        assert_eq!(gate_places(2), None);
        assert_eq!(gate_places(3), Some([2, 2, 2]));
        assert_eq!(gate_places(4), Some([3, 2, 2]));
        assert_eq!(gate_places(5), Some([4, 3, 2]));
        assert_eq!(gate_places(16), Some([11, 6, 2]));
        for players in 3..=16 {
            let places = gate_places(players).unwrap();
            assert!(places[0] < players, "one out at least: {players}");
            assert!(places.windows(2).all(|p| p[0] >= p[1]));
            assert_eq!(places[SECTIONS - 2], 2, "two for the end");
        }
    }

    #[test]
    fn the_players_rank_by_their_time_then_how_far_they_went() {
        let run = |checkpoint, reached_ms, finished: bool| Run {
            checkpoint,
            reached_ms,
            finished_ms: finished.then_some(reached_ms),
        };
        let runs = [
            ('a', run(2, 30_000, false)),
            ('b', run(FINISH, 90_000, true)),
            ('c', run(2, 20_000, false)),
            ('d', run(FINISH, 70_000, true)),
            ('e', run(0, 0, false)),
            ('f', run(0, 0, false)),
        ];
        let ranked: Vec<(char, u32)> = ranking(&runs)
            .into_iter()
            .map(|(player, _, placement)| (player, placement))
            .collect();
        assert_eq!(
            ranked,
            [('d', 1), ('b', 2), ('c', 3), ('a', 4), ('e', 5), ('f', 5)]
        );
        let tie = [
            ('x', run(FINISH, 5000, true)),
            ('y', run(FINISH, 5000, true)),
        ];
        let placements: Vec<u32> = ranking(&tie).iter().map(|(_, _, p)| *p).collect();
        assert_eq!(placements, [1, 1]);
    }

    #[test]
    fn the_clock_the_action_bar_and_the_side_panel() {
        assert_eq!(clock(0), "0:00.0");
        assert_eq!(clock(83_450), "1:23.4");
        assert_eq!(clock(600_000), "10:00.0");
        let medals = Medals([30_000, 40_000, 55_000, 80_000]);
        let going = Run {
            checkpoint: 2,
            reached_ms: 40_000,
            finished_ms: None,
        };
        assert_eq!(
            action_bar(61_250, &going, &medals),
            "1:01.2  |  Checkpoint 2/3"
        );
        let done = Run {
            checkpoint: FINISH,
            reached_ms: 38_450,
            finished_ms: Some(38_450),
        };
        assert_eq!(
            action_bar(90_000, &done, &medals),
            "Finished in 0:38.4: Gold medal"
        );
        let slow = Run {
            finished_ms: Some(83_450),
            ..done
        };
        assert_eq!(action_bar(90_000, &slow, &medals), "Finished in 1:23.4");

        let ranked = vec![("ann".to_string(), done, 1), ("bob".to_string(), going, 2)];
        assert_eq!(
            sidebar(185, &medals, None, &ranked, Some(1)),
            [
                "Time left: 3:05",
                "Ember 0:30.0  Gold 0:40.0",
                "Silver 0:55.0  Bronze 1:20.0",
                "",
                "1. ann 0:38.4",
                "2. bob CP 2/3",
                "",
                "You: #2, CP 2/3"
            ]
        );
        let gate = Gate {
            checkpoint: 2,
            left: 1,
        };
        let lines = sidebar(185, &medals, Some(gate), &ranked, Some(0));
        assert_eq!(lines[3], "Gate 2: 1 place left");
        let many: Vec<(String, Run, u32)> = (0..16)
            .map(|i| (format!("a_rather_long_player_name_{i}"), going, i + 1))
            .collect();
        let lines = sidebar(0, &medals, Some(gate), &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(
            lines.iter().all(|line| line.chars().count() <= 40),
            "{lines:?}"
        );
        assert!(lines.contains(&"and 9 more".to_string()), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "Spectating");
    }
}
