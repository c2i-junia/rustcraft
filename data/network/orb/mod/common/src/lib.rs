//! The stadium of The Orb and the rules of its matches, shared by its worldgen and its gameplay
//! (`docs/design/orb.md`).
//!
//! A pitch of grass, 61 blocks long (x) and 35 wide (z), walled all around: Braise (ember orange)
//! defends the goal of the west end, Givre (frost cyan) that of the east. Each goal is a mouth of
//! 9 by 5 in its end wall, framed with gold, opening on a box netted with its side's glass. The
//! centre of the pitch is a circle of rune stones in the grass, where the rituals of the wizards
//! may be cast; a white line crosses it. North of the pitch, over its wall, the glass gallery
//! where the players wait for the match and the spectators watch.
//!
//! The stadium is symmetric across the plane `x = 0.5`, the middle of the centre line's cells:
//! the cell `(x, y, z)` mirrors `(-x, y, z)`, and the point `x` mirrors `1 - x`. A side's half is
//! laid in the coordinate `u`, the distance from the centre line toward its goal (`u = x` for
//! Givre, `-x` for Braise); the pitch is symmetric across `z = 0.5` too.
//!
//! A plain library with no import of the game, tested natively.

use serde::{Deserialize, Serialize};

/// The height of the pitch's grass, the block the players stand on: the height a new player of a
/// void world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The layers of dirt under the grass, then one of bedrock that nothing breaks: a meteor's
/// crater never opens on the void.
pub const DIRT_DEPTH: i32 = 4;
pub const BEDROCK_Y: i32 = FLOOR_Y - DIRT_DEPTH - 1;
/// The pitch: the cells `-HALF_LENGTH..=HALF_LENGTH` on x and `-HALF_WIDTH..=HALF_WIDTH` on z.
pub const HALF_LENGTH: i32 = 30;
pub const HALF_WIDTH: i32 = 17;
/// The walls around the pitch, on the cells just past it, up to `FLOOR_Y + WALL_HEIGHT`: their
/// first `SOLID_COURSES` of stone (of its side's colour on an end), glass above.
pub const WALL_HEIGHT: i32 = 10;
pub const SOLID_COURSES: i32 = 3;
/// The mouth of a goal in its end wall: `-GOAL_HALF..=GOAL_HALF` on z, `GOAL_HEIGHT` high from
/// the grass; the box behind it, `GOAL_DEPTH` deep.
pub const GOAL_HALF: i32 = 4;
pub const GOAL_HEIGHT: i32 = 5;
pub const GOAL_DEPTH: i32 = 4;
/// The circle of rune stones at the centre, in the grass: the stones of a circle of the rituals
/// (`shared::players::spells::RITUAL_STONES`), about the centre cell.
pub const RUNE_STONES: [(i32, i32); 8] = [
    (4, 0),
    (-4, 0),
    (0, 4),
    (0, -4),
    (4, 4),
    (4, -4),
    (-4, 4),
    (-4, -4),
];
/// The glass gallery, north of the pitch over its wall: its floor's height, its cells on z (from
/// the wall out) and its half length on x; its rail is 2 high.
pub const GALLERY_Y: i32 = FLOOR_Y + WALL_HEIGHT + 2;
pub const GALLERY_Z: (i32, i32) = (-HALF_WIDTH - 6, -HALF_WIDTH - 2);
pub const GALLERY_HALF: i32 = 12;
pub const GALLERY_RAIL: i32 = 2;
/// Where the players wait for the match and the spectators watch: their feet, in the gallery.
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, (-HALF_WIDTH - 4) as f32 + 0.5];
/// How high over the pitch a match clears what the spells left, after each goal.
pub const CLEAR_HEIGHT: i32 = 30;

/// The half size of the orb's body (`MobKind::EtherOrb`, 0.9 across).
pub const ORB_RADIUS: f32 = 0.45;
/// Where the orb comes in at a kick-off: its feet, over the centre spot; and after it went out,
/// dropped from higher.
pub const KICKOFF_DROP: f32 = 2.5;
pub const OUT_DROP: f32 = 9.0;

/// The goals a side needs by default (the option Goals), and those it may choose.
pub const GOALS_DEFAULT: u32 = 5;
pub const GOALS_CHOICES: [u32; 3] = [3, 5, 7];
/// The time of a match; a tie then plays a golden goal for `OVERTIME_SECS` more, then is a draw.
pub const TIME_SECS: u64 = 360;
pub const OVERTIME_SECS: u64 = 120;
/// The seconds of the countdown of a kick-off, of the cheers of a goal, and of the pause after
/// the orb went out.
pub const KICKOFF_SECS: u64 = 3;
pub const GOAL_SECS: u64 = 4;
pub const OUT_SECS: u64 = 2;
/// The seconds from which the clock of the bar shows red.
pub const URGENT_SECS: u64 = 30;
/// How long before a goal another touch of a team mate counts as its assist.
pub const ASSIST_SECS: u64 = 10;

pub const TICKS_PER_SECOND: u64 = 20;

/// The blocks of the stadium, by their names in the content.
pub const GRASS_BLOCK: &str = "grass";
pub const DIRT_BLOCK: &str = "dirt";
pub const BEDROCK_BLOCK: &str = "bedrock";
pub const LINE_BLOCK: &str = "white_concrete";
pub const RUNE_BLOCK: &str = "rune_stone";
pub const WALL_BLOCK: &str = "polished_basalt";
pub const GLASS_BLOCK: &str = "glass";
pub const GOLD_BLOCK: &str = "gold_block";
pub const SIDE_BLOCKS: [&str; 2] = ["orange_concrete", "light_blue_concrete"];
pub const NET_BLOCKS: [&str; 2] = ["orange_stained_glass", "light_blue_stained_glass"];
/// What each wizard holds: a staff, or the Ember Sceptre (more ether, faster back) for each of a
/// side with fewer players; and the orb.
pub const STAFF_ITEM: &str = "wizard_staff";
pub const SCEPTRE_ITEM: &str = "ember_sceptre";
pub const ORB_MOB: &str = "ether_orb";
/// The glyphs every wizard knows for the match: all of them.
pub const GLYPHS: [&str; 8] = [
    "fire", "wall", "frost", "storm", "blink", "bloom", "lift", "gust",
];

/// The colour tags of the sides in the side panel, and their names.
pub const SIDE_TAGS: [&str; 2] = ["{ember}", "{frost}"];
pub const SIDE_NAMES: [&str; 2] = ["Braise", "Givre"];

/// What the stadium holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Air,
    /// The grass of the pitch, the dirt under it and the bedrock under that.
    Grass,
    Dirt,
    Bedrock,
    /// The centre line, and the rune stones of the centre circle.
    Line,
    Rune,
    /// The stone and the glass of the walls.
    Wall,
    Glass,
    /// The frame of the goals.
    Gold,
    /// The colour of a side: the lower courses of its end wall and the floor of its goal.
    Side(usize),
    /// The netted glass of the goal of a side.
    Net(usize),
}

impl Cell {
    /// The name of its block in the content; none for air.
    pub fn block(self) -> Option<&'static str> {
        Some(match self {
            Cell::Air => return None,
            Cell::Grass => GRASS_BLOCK,
            Cell::Dirt => DIRT_BLOCK,
            Cell::Bedrock => BEDROCK_BLOCK,
            Cell::Line => LINE_BLOCK,
            Cell::Rune => RUNE_BLOCK,
            Cell::Wall => WALL_BLOCK,
            Cell::Glass => GLASS_BLOCK,
            Cell::Gold => GOLD_BLOCK,
            Cell::Side(side) => SIDE_BLOCKS[side % 2],
            Cell::Net(side) => NET_BLOCKS[side % 2],
        })
    }
}

/// The way from the centre line to the goal of `side`, on x: -1 for Braise, 1 for Givre.
pub fn toward(side: usize) -> i32 {
    if side == 0 {
        -1
    } else {
        1
    }
}

/// The side whose half holds the column `x`: Braise west, Givre east (the centre line's
/// column, 0, is Givre's: it mirrors itself).
pub fn side_of_x(x: i32) -> usize {
    usize::from(x >= 0)
}

/// What the pitch holds at `(x, y, z)`, inside it.
fn pitch(x: i32, y: i32, z: i32) -> Cell {
    match y {
        FLOOR_Y if RUNE_STONES.contains(&(x, z)) => Cell::Rune,
        FLOOR_Y if x == 0 => Cell::Line,
        FLOOR_Y => Cell::Grass,
        BEDROCK_Y => Cell::Bedrock,
        y if (BEDROCK_Y + 1..FLOOR_Y).contains(&y) => Cell::Dirt,
        _ => Cell::Air,
    }
}

/// What the goal of `side` holds at `(u, y, z)` in its frame, `u` past the end wall's plane.
fn goal(side: usize, u: i32, y: i32, z: i32) -> Cell {
    let back = HALF_LENGTH + GOAL_DEPTH + 2;
    if !(HALF_LENGTH + 2..=back).contains(&u)
        || z.abs() > GOAL_HALF + 1
        || !(BEDROCK_Y..=FLOOR_Y + GOAL_HEIGHT + 1).contains(&y)
    {
        return Cell::Air;
    }
    if y == BEDROCK_Y {
        return Cell::Bedrock;
    }
    if y < FLOOR_Y {
        return Cell::Wall;
    }
    if y == FLOOR_Y {
        return Cell::Side(side);
    }
    let shell = u == back || z.abs() == GOAL_HALF + 1 || y == FLOOR_Y + GOAL_HEIGHT + 1;
    if shell {
        Cell::Net(side)
    } else {
        Cell::Air
    }
}

/// What a wall holds at the height `y`: stone (or `solid`) below, glass above.
fn wall(y: i32, solid: Cell) -> Cell {
    match y {
        y if y <= BEDROCK_Y => Cell::Bedrock,
        y if y <= FLOOR_Y + SOLID_COURSES => solid,
        y if y <= FLOOR_Y + WALL_HEIGHT => Cell::Glass,
        _ => Cell::Air,
    }
}

/// What the gallery holds at `(x, y, z)`.
fn gallery(x: i32, y: i32, z: i32) -> Cell {
    let (z0, z1) = GALLERY_Z;
    if x.abs() > GALLERY_HALF || !(z0..=z1).contains(&z) {
        return Cell::Air;
    }
    let edge = x.abs() == GALLERY_HALF || z == z0 || z == z1;
    if y == GALLERY_Y || (edge && (GALLERY_Y + 1..=GALLERY_Y + GALLERY_RAIL).contains(&y)) {
        Cell::Glass
    } else {
        Cell::Air
    }
}

/// What the stadium holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    if y < BEDROCK_Y {
        return Cell::Air;
    }
    let gallery = gallery(x, y, z);
    if gallery != Cell::Air {
        return gallery;
    }
    let side = side_of_x(x);
    let u = x * toward(side);
    let inside_x = x.abs() <= HALF_LENGTH;
    let inside_z = z.abs() <= HALF_WIDTH;
    if inside_x && inside_z {
        return pitch(x, y, z);
    }
    // the side walls, the corners with them
    if z.abs() == HALF_WIDTH + 1 && u <= HALF_LENGTH + 1 {
        return wall(y, Cell::Wall);
    }
    // the end walls, with the mouths of the goals framed with gold
    if u == HALF_LENGTH + 1 && inside_z {
        let up = y - FLOOR_Y;
        if z.abs() <= GOAL_HALF && (1..=GOAL_HEIGHT).contains(&up) {
            return Cell::Air;
        }
        if z.abs() <= GOAL_HALF + 1 && (1..=GOAL_HEIGHT + 1).contains(&up) {
            return Cell::Gold;
        }
        return match wall(y, Cell::Side(side)) {
            // the floor of the end wall under the mouth is the pitch's dirt
            Cell::Side(_) if y <= FLOOR_Y => Cell::Wall,
            other => other,
        };
    }
    goal(side, u, y, z)
}

/// The box of blocks the stadium fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    let far = HALF_LENGTH + GOAL_DEPTH + 2;
    (
        [-far, BEDROCK_Y, GALLERY_Z.0],
        [far, GALLERY_Y + GALLERY_RAIL, HALF_WIDTH + 1],
    )
}

/// The highest block of the column `(x, z)`, if the stadium puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    let ([_, y0, _], [_, y1, _]) = region();
    (y0..=y1).rev().find(|&y| cell(x, y, z) != Cell::Air)
}

/// A box of cells, both corners included.
pub type Zone = ([i32; 3], [i32; 3]);

/// What a match lays again after each goal, in this order: the air over the pitch and in the
/// goals (what the spells raised, the fires, the trees), the dirt and the grass under it (the
/// craters), then the centre line and the rune stones. Each is a box and what fills it.
pub fn restore() -> Vec<(Zone, Cell)> {
    let (l, w) = (HALF_LENGTH, HALF_WIDTH);
    let mut fills = vec![
        (
            [[-l, FLOOR_Y + 1, -w], [l, FLOOR_Y + CLEAR_HEIGHT, w]],
            Cell::Air,
        ),
        ([[-l, BEDROCK_Y + 1, -w], [l, FLOOR_Y - 1, w]], Cell::Dirt),
        ([[-l, FLOOR_Y, -w], [l, FLOOR_Y, w]], Cell::Grass),
        ([[0, FLOOR_Y, -w], [0, FLOOR_Y, w]], Cell::Line),
    ];
    for side in 0..2 {
        let near = (HALF_LENGTH + 2) * toward(side);
        let far = (HALF_LENGTH + GOAL_DEPTH + 1) * toward(side);
        let (x0, x1) = (near.min(far), near.max(far));
        fills.push((
            [
                [x0, FLOOR_Y + 1, -GOAL_HALF],
                [x1, FLOOR_Y + GOAL_HEIGHT, GOAL_HALF],
            ],
            Cell::Air,
        ));
        fills.push((
            [[x0, FLOOR_Y, -GOAL_HALF], [x1, FLOOR_Y, GOAL_HALF]],
            Cell::Side(side),
        ));
    }
    for (x, z) in RUNE_STONES {
        fills.push(([[x, FLOOR_Y, z], [x, FLOOR_Y, z]], Cell::Rune));
    }
    fills
        .into_iter()
        .flat_map(|([a, b], cell)| slabs((a, b)).into_iter().map(move |zone| (zone, cell)))
        .collect()
}

/// The most cells a mod fills at once (the server's `FILL_CELLS`): a bigger box fills nothing.
pub const FILL_CELLS: i64 = 32_768;

/// `zone` cut across x into slabs of at most `FILL_CELLS` cells each.
fn slabs((a, b): Zone) -> Vec<Zone> {
    let cross = i64::from(b[1] - a[1] + 1) * i64::from(b[2] - a[2] + 1);
    let width = (FILL_CELLS / cross).max(1) as i32;
    (a[0]..=b[0])
        .step_by(width as usize)
        .map(|x| ([x, a[1], a[2]], [(x + width - 1).min(b[0]), b[1], b[2]]))
        .collect()
}

/// The boxes no blast breaks a block in (`world::set_blast_shields`): the walls, the goals and the
/// gallery. The pitch itself breaks, and is laid again after each goal.
pub fn shields() -> Vec<Zone> {
    let (l, w, top) = (HALF_LENGTH, HALF_WIDTH, FLOOR_Y + WALL_HEIGHT);
    let far = HALF_LENGTH + GOAL_DEPTH + 2;
    let (z0, z1) = GALLERY_Z;
    vec![
        ([-l - 1, BEDROCK_Y, -w - 1], [l + 1, top, -w - 1]),
        ([-l - 1, BEDROCK_Y, w + 1], [l + 1, top, w + 1]),
        ([-far, BEDROCK_Y, -w], [-l - 1, top, w]),
        ([l + 1, BEDROCK_Y, -w], [far, top, w]),
        (
            [-GALLERY_HALF, GALLERY_Y, z0],
            [GALLERY_HALF, GALLERY_Y + GALLERY_RAIL, z1],
        ),
    ]
}

/// Where the player `index` of the `count` of `side` stands at a kick-off: its feet, in its half,
/// and the yaw that looks toward the other goal (degrees, 0 toward -z, 90 toward -x, as
/// `players::teleport_facing` takes it). The first is the forward, the second the keeper, then
/// the wings; past six, a player shares the place of the one six before.
pub fn kickoff(side: usize, index: usize, count: usize) -> ([f32; 3], f32) {
    const PLACES: [(i32, i32); 6] = [(7, 0), (24, 0), (13, -8), (13, 8), (19, -12), (19, 12)];
    let (u, z) = if count == 1 {
        (12, 0)
    } else {
        PLACES[index % 6]
    };
    let x = u * toward(side);
    let yaw = if side == 0 { 270.0 } else { 90.0 };
    ([x as f32 + 0.5, (FLOOR_Y + 1) as f32, z as f32 + 0.5], yaw)
}

/// Where a wizard of `side` knocked out comes back: before its goal, the `index`th of its side
/// a little aside of the others.
pub fn comeback(side: usize, index: usize) -> [f32; 3] {
    const ASIDE: [i32; 4] = [0, -3, 3, -6];
    let x = (HALF_LENGTH - 2) * toward(side);
    [
        x as f32 + 0.5,
        (FLOOR_Y + 1) as f32,
        ASIDE[index % 4] as f32 + 0.5,
    ]
}

/// The feet of the orb as it comes in, `drop` over the centre spot.
pub fn orb_spawn(drop: f32) -> [f32; 3] {
    [0.5, (FLOOR_Y + 1) as f32 + drop, 0.5]
}

/// Where the orb is, for the match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrbCheck {
    /// On the pitch, or over it: play goes on.
    Play,
    /// Wholly in the goal of the side given: a goal against that side.
    Goal(usize),
    /// Gone from the stadium: over a wall, under the pitch, or too high.
    Out,
}

/// What the centre of the orb at `at` means.
pub fn check_orb(at: [f32; 3]) -> OrbCheck {
    let [x, y, z] = at;
    let side = usize::from(x >= 0.5);
    let u = (x - 0.5) * toward(side) as f32;
    let across = (z - 0.5).abs();
    let line = HALF_LENGTH as f32 + 0.5;
    let low = (FLOOR_Y + 1) as f32;
    let past_line = u > line + ORB_RADIUS;
    let in_mouth =
        across <= GOAL_HALF as f32 + 0.5 && y >= low && y <= low + GOAL_HEIGHT as f32 + 0.5;
    if past_line && in_mouth && u <= line + GOAL_DEPTH as f32 + 1.0 {
        return OrbCheck::Goal(side);
    }
    let fell = y < (BEDROCK_Y - 2) as f32;
    let flew = y > (FLOOR_Y + 160) as f32;
    // over a side wall's cells: on its top, where no spell would reach it, or beyond
    let left = across > HALF_WIDTH as f32 + 0.5 || past_line;
    if fell || flew || left {
        OrbCheck::Out
    } else {
        OrbCheck::Play
    }
}

/// The side the goal of a goal against `conceding` counts for.
pub fn scoring_side(conceding: usize) -> usize {
    1 - conceding % 2
}

/// The ticks of play left in the normal time, `elapsed` ticks in; 0 in the golden goal.
pub fn left_ticks(elapsed: u64) -> u64 {
    (TIME_SECS * TICKS_PER_SECOND).saturating_sub(elapsed)
}

/// Whether a match `elapsed` ticks in plays its golden goal: the time is up on a tie.
pub fn golden_goal(goals: [u32; 2], elapsed: u64) -> bool {
    left_ticks(elapsed) == 0 && goals[0] == goals[1]
}

/// The ticks left of the golden goal, `elapsed` ticks in.
pub fn overtime_left(elapsed: u64) -> u64 {
    ((TIME_SECS + OVERTIME_SECS) * TICKS_PER_SECOND).saturating_sub(elapsed)
}

/// Whether a match is over at `goals`, `elapsed` ticks in, `needed` goals winning it: a side
/// reached them, or the time is up and a side leads (a golden goal decides a tie), or the golden
/// goal ran out, a draw.
pub fn decided(goals: [u32; 2], needed: u32, elapsed: u64) -> bool {
    goals.iter().any(|&g| g >= needed)
        || (left_ticks(elapsed) == 0 && goals[0] != goals[1])
        || overtime_left(elapsed) == 0
}

/// The goals needed by the choice `choice` of the option Goals, the default for another.
pub fn goals_needed(choice: &str) -> u32 {
    choice
        .parse()
        .ok()
        .filter(|goals| GOALS_CHOICES.contains(goals))
        .unwrap_or(GOALS_DEFAULT)
}

/// The places of the two sides by their keys (the goals), 1 for the more, a tie sharing it.
pub fn placements(keys: [u32; 2]) -> [u32; 2] {
    [
        1 + u32::from(keys[1] > keys[0]),
        1 + u32::from(keys[0] > keys[1]),
    ]
}

/// Whether the side of place `placement` among `placements` won the match: first, and alone.
pub fn won(placement: u32, placements: [u32; 2]) -> bool {
    placement == 1 && placements.iter().filter(|&&p| p == 1).count() == 1
}

/// The side, if any, whose wizards hold the Ember Sceptre: the one with fewer players.
pub fn sceptre_side(sizes: [usize; 2]) -> Option<usize> {
    match sizes[0].cmp(&sizes[1]) {
        std::cmp::Ordering::Less => Some(0),
        std::cmp::Ordering::Greater => Some(1),
        std::cmp::Ordering::Equal => None,
    }
}

/// A touch of the orb, as the match remembers it: who, of which side, and when (a tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Touch {
    pub player: u64,
    pub side: usize,
    pub tick: u64,
}

/// Who scored a goal against `conceding` at `now`, from the touches of the orb, the last last:
/// the last toucher, and its assist, the last other player of its side who touched the orb
/// within `ASSIST_SECS` before its touch. A last toucher of the conceding side scored an own
/// goal: it is given, with no assist.
pub fn scorer(touches: &[Touch], conceding: usize) -> Option<(Touch, Option<Touch>)> {
    let last = *touches.last()?;
    if last.side == conceding {
        return Some((last, None));
    }
    let window = ASSIST_SECS * TICKS_PER_SECOND;
    let assist = touches
        .iter()
        .rev()
        .skip(1)
        .take_while(|touch| last.tick.saturating_sub(touch.tick) <= window)
        .find(|touch| touch.side == last.side && touch.player != last.player)
        .copied();
    Some((last, assist))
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

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub side: usize,
    /// Its goals, its assists, and the wizards of the other side it knocked out.
    pub goals: u32,
    pub assists: u32,
    pub knockouts: u32,
}

/// `ticks` as `m:ss`.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The side panel: the goals needed, the score, the time left (or the golden goal), then the
/// players and the viewer's side (`None` for a spectator). The kit cuts a line at 40
/// characters, its colour tags not counted: each line fits.
pub fn sidebar(
    goals: [u32; 2],
    needed: u32,
    elapsed: u64,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let time = if golden_goal(goals, elapsed) {
        lang("orb.sidebar.golden_goal", &[&clock(overtime_left(elapsed))])
    } else {
        lang("orb.sidebar.time_left", &[&clock(left_ticks(elapsed))])
    };
    let mut lines = vec![
        lang("orb.sidebar.first_to", &[&needed.to_string()]),
        format!(
            "{{ember}}{} {}{{/}} - {{frost}}{} {}",
            SIDE_NAMES[0], goals[0], goals[1], SIDE_NAMES[1],
        ),
        time,
        String::new(),
        lang("orb.sidebar.header", &[]),
    ];
    let mut order: Vec<&Row> = rows.iter().collect();
    order.sort_by_key(|row| row.side);
    for row in order.into_iter().take(8) {
        let name: String = row.name.chars().take(14).collect();
        let tag = SIDE_TAGS[row.side % 2];
        lines.push(format!(
            "{tag}{name:<15}{{/}}{:>4}{:>4}{:>4}",
            row.goals, row.assists, row.knockouts
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => {
            let side = rows[index].side % 2;
            lang("orb.sidebar.you", &[SIDE_TAGS[side], SIDE_NAMES[side]])
        }
        None => lang("minigame.spectating", &[]),
    });
    lines
}

#[cfg(test)]
mod tests;
