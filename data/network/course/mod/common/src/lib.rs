//! The map of Parkour and its rules of play, shared by its worldgen and its gameplay: a course of
//! jumps over the void, from a gold start to a gold finish through three checkpoints, each
//! section harder than the last, and the glass box the players wait in, over the spawn of a void
//! world; where a player is on the course, when it fell, where it goes back to, and how the
//! players rank.
//!
//! A plain library with no import of the game, tested natively: its tests check that every jump
//! of the course can be made with the player's physics (`shared::players::constants`).

/// The height of the glass floor of the box the players wait in: the block a new player of a
/// void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where those who came late watch from: the box, beside the start.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;

/// The start: a square of gold east of the box, its centre column, its half side and its height.
const START_CENTRE: (i32, i32) = (10, 0);
const START_HALF: i32 = 2;
const START_Y: i32 = 64;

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
    /// A platform of the section after this many checkpoints, 0 for the first: its colour
    /// tells the difficulty.
    Step(u8),
}

/// What a platform of the course is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Step,
    Checkpoint,
    Finish,
}

/// A jump of the course, to the next platform: the air between them along x (empty columns), how
/// much higher it is (negative: lower), how far it is aside on z (between centres), its side
/// (an odd number of blocks), and what it is.
#[derive(Clone, Copy, Debug)]
struct Jump {
    gap: i32,
    rise: i32,
    side: i32,
    size: i32,
    kind: Kind,
}

const fn step(gap: i32, rise: i32, side: i32, size: i32) -> Jump {
    Jump {
        gap,
        rise,
        side,
        size,
        kind: Kind::Step,
    }
}

const fn checkpoint(gap: i32, rise: i32, side: i32) -> Jump {
    Jump {
        gap,
        rise,
        side,
        size: 3,
        kind: Kind::Checkpoint,
    }
}

/// The course, from the start eastwards: wide platforms and short gaps first, then narrower,
/// farther, higher and sideways jumps, single blocks in the last two sections.
const JUMPS: [Jump; 33] = [
    // the first section: squares of 3, gaps of 1 and 2, steps up
    step(1, 0, 0, 3),
    step(1, 0, 1, 3),
    step(2, 0, 0, 3),
    step(1, 1, -1, 3),
    step(2, 0, 0, 3),
    step(1, 1, 1, 3),
    step(2, -1, 0, 3),
    checkpoint(2, 0, 0),
    // the second: single blocks appear, gaps of 3, a jump aside
    step(2, 0, 1, 3),
    step(2, 1, 0, 1),
    step(3, 0, 0, 1),
    step(2, 0, 2, 1),
    step(2, 1, 0, 3),
    step(3, -1, -1, 1),
    step(2, 0, -1, 1),
    checkpoint(2, 0, 0),
    // the third: single blocks only, up and aside, a long drop
    step(3, 0, 0, 1),
    step(2, 1, 1, 1),
    step(3, 0, -2, 1),
    step(2, 1, 0, 1),
    step(4, -1, 0, 1),
    step(3, 0, 2, 1),
    step(2, 1, -1, 1),
    checkpoint(2, 0, 0),
    // the last: the longest jumps, up and aside at once
    step(3, 0, 2, 1),
    step(2, 1, -2, 1),
    step(3, 0, 0, 1),
    step(3, 0, 2, 1),
    step(2, 1, 0, 1),
    step(4, -1, 1, 1),
    step(2, 1, -2, 1),
    step(3, 0, 0, 1),
    Jump {
        gap: 3,
        rise: 0,
        side: 0,
        size: 5,
        kind: Kind::Finish,
    },
];

/// The checkpoints of the course, the start (0) and the finish ([`FINISH`]) included.
pub const CHECKPOINTS: usize = 5;
/// The index of the finish among the checkpoints.
pub const FINISH: usize = CHECKPOINTS - 1;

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
    /// Whether it is a checkpoint (the start and the finish included).
    pub checkpoint: bool,
}

impl Platform {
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

/// The map: the platforms of the course, in their order, and its checkpoints.
#[derive(Clone, Debug)]
pub struct Course {
    pub platforms: Vec<Platform>,
    /// The indices in `platforms` of the checkpoints, the start first and the finish last.
    pub checkpoints: Vec<usize>,
}

impl Default for Course {
    fn default() -> Self {
        Self::new()
    }
}

impl Course {
    /// Lays the course from its jumps.
    pub fn new() -> Self {
        let mut platforms = vec![Platform {
            centre: START_CENTRE,
            y: START_Y,
            half: START_HALF,
            cell: Cell::Gold,
            section: 0,
            checkpoint: true,
        }];
        let mut checkpoints = vec![0];
        let mut section = 0;
        for jump in JUMPS {
            let previous = platforms[platforms.len() - 1];
            let half = jump.size / 2;
            let x = previous.centre.0 + previous.half + 1 + jump.gap + half;
            let z = previous.centre.1 + jump.side;
            let cell = match jump.kind {
                Kind::Step => Cell::Step(section.min(3) as u8),
                Kind::Checkpoint => {
                    section += 1;
                    Cell::Checkpoint
                }
                Kind::Finish => {
                    section += 1;
                    Cell::Gold
                }
            };
            if jump.kind != Kind::Step {
                checkpoints.push(platforms.len());
            }
            platforms.push(Platform {
                centre: (x, z),
                y: previous.y + jump.rise,
                half,
                cell,
                section,
                checkpoint: jump.kind != Kind::Step,
            });
        }
        Self {
            platforms,
            checkpoints,
        }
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
                platform.section == index || (platform.checkpoint && platform.section == index + 1)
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

    /// What the map holds at `(x, y, z)`.
    pub fn cell(&self, x: i32, y: i32, z: i32) -> Cell {
        let in_box = x.abs() <= BOX_HALF && z.abs() <= BOX_HALF;
        if in_box && y == BOX_Y {
            return Cell::Glass;
        }
        if in_box
            && y > BOX_Y
            && y <= BOX_Y + BOX_WALL
            && (x.abs() == BOX_HALF || z.abs() == BOX_HALF)
        {
            return Cell::Glass;
        }
        self.platforms
            .iter()
            .find(|platform| platform.y == y && platform.holds(x, z))
            .map_or(Cell::Air, |platform| platform.cell)
    }

    /// The highest block of the column `(x, z)`, if the map puts one there.
    pub fn surface(&self, x: i32, z: i32) -> Option<i32> {
        if x.abs() <= BOX_HALF && z.abs() <= BOX_HALF {
            let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
            return Some(if wall { BOX_Y + BOX_WALL } else { BOX_Y });
        }
        self.platforms
            .iter()
            .filter(|platform| platform.holds(x, z))
            .map(|platform| platform.y)
            .max()
    }

    /// The box of blocks the map fills, corners included: the worldgen's region.
    pub fn region(&self) -> ([i32; 3], [i32; 3]) {
        let mut min = [-BOX_HALF, BOX_Y, -BOX_HALF];
        let mut max = [BOX_HALF, BOX_Y + BOX_WALL, BOX_HALF];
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
}

/// Where the `count` players of a round start, their feet: spread on the start, each in the
/// middle of a block, in rows across the way.
pub fn start_positions(count: usize) -> Vec<[f32; 3]> {
    let side = (2 * START_HALF + 1) as usize;
    (0..count)
        .map(|i| {
            let row = (i / side % side) as i32;
            let column = (i % side) as i32;
            [
                (START_CENTRE.0 - START_HALF + row) as f32 + 0.5,
                (START_Y + 1) as f32,
                (START_CENTRE.1 - START_HALF + column) as f32 + 0.5,
            ]
        })
        .collect()
}

/// How far a sprinting player goes, along the ground, before its feet come down to `rise`
/// blocks over the ones it jumped from; none when it cannot rise that high.
pub fn jump_reach(rise: i32) -> Option<f32> {
    let rise = rise as f32;
    let peak = JUMP_VELOCITY * JUMP_VELOCITY / (2.0 * GRAVITY);
    if rise > peak {
        return None;
    }
    // the second root of v t - g t² / 2 = rise: on the way down
    let root = (JUMP_VELOCITY * JUMP_VELOCITY - 2.0 * GRAVITY * rise).sqrt();
    let air = (JUMP_VELOCITY + root) / GRAVITY;
    Some(air * SPEED * SPRINT_SPEED_MULTIPLIER)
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
/// and its checkpoint, or its final time.
pub fn action_bar(elapsed_ms: u64, run: &Run) -> String {
    match run.finished_ms {
        Some(time) => format!("Finished in {}", clock(time)),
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

/// The side panel of the round: the time left, the players ranked (live), and the viewer's
/// place, or that it watches. `ranked` is [`ranking`]'s, by name; `viewer` its index there.
pub fn sidebar(
    seconds_left: u64,
    ranked: &[(String, Run, u32)],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![
        format!("Time left: {}:{:02}", seconds_left / 60, seconds_left % 60),
        String::new(),
    ];
    // 15 lines at most: the first ones, then how many more
    const ROWS: usize = 10;
    let shown = if ranked.len() <= ROWS + 1 {
        ranked.len()
    } else {
        ROWS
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
            cell: Cell::Step(0),
            section: 0,
            checkpoint: false,
        };
        let from = platform(0, 64, 0);
        assert_eq!(distance(&from, &platform(4, 64, 0)), 3.0);
        assert_eq!(distance(&from, &platform(1, 64, 1)), 0.0);
        assert!(can_jump(&from, &platform(4, 64, 0)), "three of air");
        assert!(!can_jump(&from, &platform(6, 64, 0)), "five");
        assert!(can_jump(&from, &platform(3, 65, 0)), "two, a block up");
        assert!(!can_jump(&from, &platform(4, 65, 0)), "three, a block up");
        assert!(!can_jump(&from, &platform(2, 66, 0)), "two blocks up");
    }

    #[test]
    fn every_jump_of_the_course_can_be_made() {
        let course = Course::new();
        assert_eq!(course.platforms.len(), JUMPS.len() + 1);
        for pair in course.platforms.windows(2) {
            assert!(
                can_jump(&pair[0], &pair[1]),
                "{:?} to {:?}",
                pair[0],
                pair[1]
            );
            assert!(distance(&pair[0], &pair[1]) >= 1.0, "a jump, not a step");
            assert!(pair[1].y - pair[0].y <= 1);
        }
        // the course gets harder: the gaps and the sizes of each section
        let mean_gap = |section: usize| {
            let gaps: Vec<f32> = course
                .platforms
                .windows(2)
                .filter(|pair| pair[1].section == section && !pair[1].checkpoint)
                .map(|pair| distance(&pair[0], &pair[1]))
                .collect();
            gaps.iter().sum::<f32>() / gaps.len() as f32
        };
        for section in 0..3 {
            assert!(mean_gap(section) < mean_gap(section + 1), "{section}");
        }
    }

    #[test]
    fn the_checkpoints_lead_from_the_start_to_the_finish() {
        let course = Course::new();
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
        for platform in course.platforms.iter().filter(|p| !p.checkpoint) {
            assert_eq!(course.checkpoint_at(platform.top()), None, "{platform:?}");
        }
    }

    #[test]
    fn a_fall_is_under_the_section_of_the_last_checkpoint() {
        let course = Course::new();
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

    #[test]
    fn the_box_and_the_course_over_the_void() {
        let course = Course::new();
        assert_eq!(course.cell(0, BOX_Y, 0), Cell::Glass);
        assert_eq!(course.cell(BOX_HALF, BOX_Y + 1, 0), Cell::Glass, "a wall");
        assert_eq!(course.cell(0, BOX_Y + 1, 0), Cell::Air);
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(course.cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(course.cell(10, START_Y, 0), Cell::Gold, "the start");
        assert_eq!(course.cell(10, START_Y - 1, 0), Cell::Air);
        assert_eq!(course.surface(0, 0), Some(BOX_Y));
        assert_eq!(course.surface(10, 2), Some(START_Y));
        assert_eq!(course.surface(10, 30), None);
        // the start is apart from the box, and no platform overlaps another
        assert!(START_CENTRE.0 - START_HALF > BOX_HALF + 1);
        for (i, a) in course.platforms.iter().enumerate() {
            for b in &course.platforms[i + 1..] {
                assert!(distance(a, b) >= 1.0, "{a:?} {b:?}");
            }
        }
        let colours: Vec<Cell> = course.platforms.iter().map(|p| p.cell).collect();
        for level in 0..4 {
            assert!(colours.contains(&Cell::Step(level)), "{level}");
        }
    }

    #[test]
    fn the_map_fits_its_region() {
        let course = Course::new();
        let ([x0, y0, z0], [x1, y1, z1]) = course.region();
        for x in x0 - 3..=x1 + 3 {
            for z in z0 - 3..=z1 + 3 {
                for y in y0 - 3..=y1 + 3 {
                    let inside =
                        (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                    if !inside {
                        assert_eq!(course.cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
                    }
                }
            }
        }
        // a few chunks: the server generates them all at once
        assert!(
            x1 - x0 < 16 * 10 && z1 - z0 < 16 * 3 && y1 - y0 < 16,
            "{:?}",
            course.region()
        );
    }

    #[test]
    fn the_players_start_on_the_start() {
        let course = Course::new();
        for count in 1..=16 {
            let starts = start_positions(count);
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
        let going = Run {
            checkpoint: 2,
            reached_ms: 40_000,
            finished_ms: None,
        };
        assert_eq!(action_bar(61_250, &going), "1:01.2  |  Checkpoint 2/3");
        let done = Run {
            checkpoint: FINISH,
            reached_ms: 83_450,
            finished_ms: Some(83_450),
        };
        assert_eq!(action_bar(90_000, &done), "Finished in 1:23.4");

        let ranked = vec![("ann".to_string(), done, 1), ("bob".to_string(), going, 2)];
        assert_eq!(
            sidebar(185, &ranked, Some(1)),
            [
                "Time left: 3:05",
                "",
                "1. ann 1:23.4",
                "2. bob CP 2/3",
                "",
                "You: #2, CP 2/3"
            ]
        );
        let many: Vec<(String, Run, u32)> = (0..16)
            .map(|i| (format!("a_rather_long_player_name_{i}"), going, i + 1))
            .collect();
        let lines = sidebar(0, &many, None);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(
            lines.iter().all(|line| line.chars().count() <= 40),
            "{lines:?}"
        );
        assert!(lines.contains(&"and 6 more".to_string()), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "Spectating");
    }
}
