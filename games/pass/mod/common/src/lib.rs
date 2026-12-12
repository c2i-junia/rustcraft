//! The map of The Pass and its rules, shared by its worldgen and its gameplay: two bases face each
//! other across the void, Braise (ember orange) on the west, Givre (frost cyan) on the east, each
//! with its goal, a hole at its back; between them a corridor of void with a gold keystone at its
//! middle, where the players build their bridges; over each base the glass pen its players wait in
//! after a fall or a goal; and south of the corridor the glass gallery where the players wait for
//! the game and the spectators watch.
//!
//! The map is symmetric across the plane `x = 0.5`, the middle of the keystone's cell: the cell
//! `(x, y, z)` of one base mirrors `(-x, y, z)` of the other. A base is laid in the coordinate
//! `u`, the distance from the keystone toward the base (`u = x` for Givre, `-x` for Braise).
//!
//! The waiting room chooses the variant (`Variant`): Classic, the sword and the bow, or Breach,
//! the sword and two fireballs a point that blow the bridges up, over a wider keystone.
//!
//! A plain library with no import of the game, tested natively: its tests check the map, the
//! goals, the falls, the corridor and its zones, the starts and the scoring.

use serde::{Deserialize, Serialize};

/// The height of the bases' floor, the block the players stand on: the height a new player of a
/// void world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The layers of a base, from its floor down: the depth of the shaft of its goal.
pub const BASE_DEPTH: i32 = 4;
/// The span of a base in `u`, from its front edge, over the corridor, to its back.
pub const BASE_NEAR: i32 = 12;
pub const BASE_FAR: i32 = 22;
/// The half width of a base, on z.
pub const BASE_HALF_Z: i32 = 4;
/// The goal of a base: the hole of 3 by 3 at its back, from `GOAL_NEAR` to `GOAL_FAR` in `u`,
/// `-GOAL_HALF..=GOAL_HALF` on z, open from its floor down to the void.
pub const GOAL_NEAR: i32 = 18;
pub const GOAL_FAR: i32 = 20;
pub const GOAL_HALF: i32 = 1;
/// The column where the players of a base start each point, in `u`, at its front: the goal is
/// behind them, the corridor ahead.
pub const START_U: i32 = 14;

/// The pen over a base: a glass floor at `PEN_Y`, a block over the top of the corridor, from
/// `PEN_NEAR` to `PEN_FAR` in `u` and `-PEN_HALF_Z..=PEN_HALF_Z` on z, walled 2 high around.
pub const PEN_Y: i32 = FLOOR_Y + CORRIDOR_UP + 1;
pub const PEN_NEAR: i32 = 12;
pub const PEN_FAR: i32 = 16;
pub const PEN_HALF_Z: i32 = 5;
pub const PEN_WALL: i32 = 2;

/// The corridor between the bases, where the players build: `-CORRIDOR_U..=CORRIDOR_U` on x,
/// `-CORRIDOR_HALF_Z..=CORRIDOR_HALF_Z` on z, `CORRIDOR_DOWN` under the floor and `CORRIDOR_UP`
/// over it: the towers go high. Its top is under the pens' floor and the gallery's, so that no
/// tower reaches over their walls, nor a fall from one into them.
pub const CORRIDOR_U: i32 = BASE_NEAR - 1;
pub const CORRIDOR_HALF_Z: i32 = 5;
pub const CORRIDOR_DOWN: i32 = 4;
pub const CORRIDOR_UP: i32 = 24;
/// The keystone, the one block of the corridor the map lays: at its middle, on the floor's
/// height, nobody's, unbreakable.
pub const KEYSTONE: [i32; 3] = [0, FLOOR_Y, 0];

/// The glass gallery, south of the corridor: its floor's height, over the top of the corridor,
/// its centre on z and its half side; its walls are 2 high.
pub const GALLERY_Y: i32 = FLOOR_Y + CORRIDOR_UP + 4;
pub const GALLERY_Z: i32 = 16;
pub const GALLERY_HALF: i32 = 4;
pub const GALLERY_WALL: i32 = 2;
/// Where the players wait for the game, and the spectators watch from: their feet, in the
/// gallery, near the world's origin.
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, GALLERY_Z as f32 + 0.5];

/// Feet under this height fell into the void: the player waits in its pen, then goes back to
/// its base.
pub const FALL_Y: f32 = (FLOOR_Y - 12) as f32;
/// The box of a player (`shared::players::PLAYER_HEIGHT`).
pub const PLAYER_HEIGHT: f32 = 1.8;

/// The goals a side needs to win the game, and the time after which the side with more goals
/// wins it anyway.
pub const GOALS_TO_WIN: u32 = 5;
pub const TIME_LIMIT_SECS: u64 = 600;
/// The seconds a player waits in its pen after a fall or a death.
pub const RESPAWN_SECS: u64 = 2;
/// The seconds everyone waits in its pen after a goal, while its replay plays, and the seconds
/// of the replay: the last of the point, played at `REPLAY_SPEED`, half speed (6 seconds).
pub const GOAL_SECS: u64 = 7;
pub const REPLAY_SECS: u64 = 3;
pub const REPLAY_SPEED: f32 = 0.5;
/// The seconds from which the clock of the bar shows red.
pub const URGENT_SECS: u64 = 60;

pub const TICKS_PER_SECOND: u64 = 20;

/// The blocks of the map: the floor of each base, the layers under it, the gold rim of the goals
/// and the keystone, and the glass of the pens and the gallery.
pub const FLOOR_BLOCKS: [&str; 2] = ["orange_concrete", "light_blue_concrete"];
pub const UNDER_BLOCK: &str = "polished_basalt";
pub const GOLD_BLOCK: &str = "gold_block";
pub const GLASS_BLOCK: &str = "glass";
/// The blocks each side builds with, a stack a point.
pub const WOOL_ITEMS: [&str; 2] = ["orange_wool", "light_blue_wool"];
pub const WOOL_COUNT: u32 = 64;
/// The arms of each player, given again at each point: a sword, a bow and a few arrows.
pub const SWORD_ITEM: &str = "iron_sword";
pub const BOW_ITEM: &str = "bow";
pub const ARROW_ITEM: &str = "arrow";
/// The accessory each player is lent: the slide.
pub const GREAVES_ITEM: &str = "slide_greaves";
/// How much a fall hurts here, in percent of the game's (the `fall_damage_percent` rule): two
/// and a half times, so that a drop off a tower of a dozen blocks onto a bridge kills and one
/// of three or four only stings. Building a tower to bridge from it costs a life if it goes wrong.
pub const FALL_DAMAGE_PERCENT: u32 = 250;
pub const ARROWS: u32 = 3;

/// Breach: the fireballs of each player a point, given once at its start and never again in it
/// (a fall or a death gives back those it held, not those it threw), and the wool of a point,
/// fewer than in Classic, as a bridge blown up costs blocks.
pub const FIREBALL_ITEM: &str = "fireball";
pub const FIREBALLS: u32 = 2;
pub const BREACH_WOOL_COUNT: u32 = 32;
/// The half side of Breach's keystone, wider than Classic's one block: the middle no fireball
/// takes away.
pub const BREACH_KEYSTONE_HALF: i32 = 1;
/// A fireball, as Bed Wars's: its speed in blocks a tick, how long it flies at most, the ticks
/// between two of a player, and its blast (`world::explode`), which breaks the wool within about
/// 2 blocks and throws the players within `BLAST_REACH`, hurting them `BLAST_DAMAGE` at most,
/// the farther the less, and its thrower `BLAST_SELF_DAMAGE`.
pub const FIREBALL_SPEED: f32 = 0.9;
pub const FIREBALL_TICKS: u32 = 60;
pub const FIREBALL_COOLDOWN: u32 = 10;
pub const FIREBALL_POWER: f32 = 2.0;
pub const BLAST_REACH: f32 = 4.0;
pub const BLAST_DAMAGE: u32 = 4;
pub const BLAST_SELF_DAMAGE: u32 = 1;
/// A blast this many seconds before a goal or less made the goal, for the measures of a point
/// (`Point::line`).
pub const BLAST_BEFORE_GOAL_SECS: u64 = 5;

/// The variant of the game, an option of the waiting room; the game never changes it itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variant {
    /// The sword, the bow and its arrows, a stack of wool, the keystone one block.
    #[default]
    Classic,
    /// The sword, two fireballs a point, half a stack of wool, the keystone 3 by 3.
    Breach,
}

impl Variant {
    pub const ALL: [Variant; 2] = [Variant::Classic, Variant::Breach];
    /// The id of the option.
    pub const OPTION: &'static str = "variant";

    /// The id of its choice.
    pub fn id(self) -> &'static str {
        match self {
            Variant::Classic => "classic",
            Variant::Breach => "breach",
        }
    }

    /// The variant of the choice `id`, Classic for any other.
    pub fn of(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|variant| variant.id() == id)
            .unwrap_or_default()
    }

    /// The wool each player has at each start.
    pub fn wool(self) -> u32 {
        match self {
            Variant::Classic => WOOL_COUNT,
            Variant::Breach => BREACH_WOOL_COUNT,
        }
    }

    /// The fireballs of each player a point.
    pub fn fireballs(self) -> u32 {
        match self {
            Variant::Classic => 0,
            Variant::Breach => FIREBALLS,
        }
    }
}

/// The colour tags of the sides in the side panel, and their names.
pub const SIDE_TAGS: [&str; 2] = ["{ember}", "{frost}"];
pub const SIDE_NAMES: [&str; 2] = ["Braise", "Givre"];

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The floor of the base of a side.
    Floor(usize),
    /// The layers under a base's floor.
    Under,
    /// The gold of the rim of a goal and of the keystone.
    Gold,
    /// The pens and the gallery.
    Glass,
}

/// The way from the keystone to the base of `side`, on x: -1 for Braise, 1 for Givre.
pub fn toward(side: usize) -> i32 {
    if side == 0 {
        -1
    } else {
        1
    }
}

/// The column `x` in the frame of the base of `side`: how far it is from the keystone toward it.
pub fn u_of(side: usize, x: i32) -> i32 {
    x * toward(side)
}

/// The column of the frame of `side` that is `u` from the keystone, on x.
pub fn x_of(side: usize, u: i32) -> i32 {
    u * toward(side)
}

/// Whether the column `(u, z)` of a base is its goal's hole.
pub fn in_goal(u: i32, z: i32) -> bool {
    (GOAL_NEAR..=GOAL_FAR).contains(&u) && z.abs() <= GOAL_HALF
}

/// What a base holds at `(u, y, z)` in its frame.
fn base(side: usize, u: i32, y: i32, z: i32) -> Cell {
    if (BASE_NEAR..=BASE_FAR).contains(&u)
        && z.abs() <= BASE_HALF_Z
        && (FLOOR_Y - BASE_DEPTH + 1..=FLOOR_Y).contains(&y)
    {
        if in_goal(u, z) {
            return Cell::Air;
        }
        if y < FLOOR_Y {
            return Cell::Under;
        }
        let rim = (GOAL_NEAR - 1..=GOAL_FAR + 1).contains(&u) && z.abs() <= GOAL_HALF + 1;
        return if rim { Cell::Gold } else { Cell::Floor(side) };
    }
    if (PEN_NEAR..=PEN_FAR).contains(&u) && z.abs() <= PEN_HALF_Z {
        let wall = u == PEN_NEAR || u == PEN_FAR || z.abs() == PEN_HALF_Z;
        if y == PEN_Y || (wall && (PEN_Y + 1..=PEN_Y + PEN_WALL).contains(&y)) {
            return Cell::Glass;
        }
    }
    Cell::Air
}

/// What the map holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    if [x, y, z] == KEYSTONE {
        return Cell::Gold;
    }
    let (gx, gz) = (x.abs(), (z - GALLERY_Z).abs());
    if gx <= GALLERY_HALF && gz <= GALLERY_HALF {
        let wall = gx == GALLERY_HALF || gz == GALLERY_HALF;
        if y == GALLERY_Y || (wall && y > GALLERY_Y && y <= GALLERY_Y + GALLERY_WALL) {
            return Cell::Glass;
        }
    }
    let side = usize::from(x > 0);
    base(side, u_of(side, x), y, z)
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [
            -BASE_FAR,
            FLOOR_Y - BASE_DEPTH + 1,
            -BASE_HALF_Z.max(PEN_HALF_Z),
        ],
        [BASE_FAR, GALLERY_Y + GALLERY_WALL, GALLERY_Z + GALLERY_HALF],
    )
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    let ([_, y0, _], [_, y1, _]) = region();
    (y0..=y1).rev().find(|&y| cell(x, y, z) != Cell::Air)
}

/// A box of cells, both corners included.
pub type Zone = ([i32; 3], [i32; 3]);

/// The corridor, whole: what the game clears after each goal, the bridges and all, before it
/// lays the keystone again.
pub fn corridor() -> Zone {
    (
        [-CORRIDOR_U, FLOOR_Y - CORRIDOR_DOWN, -CORRIDOR_HALF_Z],
        [CORRIDOR_U, FLOOR_Y + CORRIDOR_UP, CORRIDOR_HALF_Z],
    )
}

/// The keystone of `variant`, on the floor's height at the middle of the corridor: Classic's one
/// block (`KEYSTONE`, which the worldgen lays), Breach's 3 by 3 around it (which the game lays).
pub fn keystone(variant: Variant) -> Zone {
    let [x, y, z] = KEYSTONE;
    let half = match variant {
        Variant::Classic => 0,
        Variant::Breach => BREACH_KEYSTONE_HALF,
    };
    ([x - half, y, z - half], [x + half, y, z + half])
}

/// Whether `(x, y, z)` is in the box `zone`, its corners included.
pub fn in_zone(([x0, y0, z0], [x1, y1, z1]): Zone, [x, y, z]: [i32; 3]) -> bool {
    (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z)
}

/// Where the players build (`players::set_build_zones`): the corridor but the keystone of
/// `variant`, in six boxes.
pub fn build_zones(variant: Variant) -> Vec<Zone> {
    let ([x0, y0, z0], [x1, y1, z1]) = corridor();
    let ([a0, b0, c0], [a1, b1, c1]) = keystone(variant);
    vec![
        ([x0, y0, z0], [a0 - 1, y1, z1]),
        ([a1 + 1, y0, z0], [x1, y1, z1]),
        ([a0, y0, z0], [a1, y1, c0 - 1]),
        ([a0, y0, c1 + 1], [a1, y1, z1]),
        ([a0, b1 + 1, c0], [a1, y1, c1]),
        ([a0, y0, c0], [a1, b0 - 1, c1]),
    ]
}

/// Whether a player may build at `(x, y, z)` in `variant`.
pub fn can_build(variant: Variant, x: i32, y: i32, z: i32) -> bool {
    build_zones(variant)
        .into_iter()
        .any(|zone| in_zone(zone, [x, y, z]))
}

/// The damage of a fireball's blast at `centre` to a body whose centre is at `body`: none past
/// `BLAST_REACH`, `BLAST_SELF_DAMAGE` to its thrower (`own`), else `BLAST_DAMAGE` the nearer,
/// at least 1.
pub fn blast_damage(centre: [f32; 3], body: [f32; 3], own: bool) -> Option<u32> {
    let length = (0..3)
        .map(|i| (body[i] - centre[i]).powi(2))
        .sum::<f32>()
        .sqrt();
    if length.is_nan() || length > BLAST_REACH {
        return None;
    }
    if own {
        return Some(BLAST_SELF_DAMAGE);
    }
    let near = 1.0 - length / BLAST_REACH;
    Some(((BLAST_DAMAGE as f32 * (0.4 + 0.6 * near)).round() as u32).max(1))
}

/// Where player `index` of the `count` of `side` starts a point: its feet, at the front of its
/// base, and the yaw that looks across the corridor (degrees, 0 toward -z, 90 toward -x, as
/// `players::teleport_facing` takes it).
pub fn start(side: usize, index: usize, count: usize) -> ([f32; 3], f32) {
    let (feet, yaw) = spot(side, index, count, FLOOR_Y + 1);
    (feet, yaw)
}

/// Where player `index` of the `count` of `side` waits in its pen: over its start.
pub fn pen(side: usize, index: usize, count: usize) -> ([f32; 3], f32) {
    spot(side, index, count, PEN_Y + 1)
}

fn spot(side: usize, index: usize, count: usize, y: i32) -> ([f32; 3], f32) {
    // four places across a base, two blocks apart; a fifth player of a side shares the first
    let count = count.clamp(1, 4) as i32;
    let index = (index % 4) as i32 % count;
    let z = index * 2 - (count - 1);
    let x = x_of(side, START_U);
    let yaw = if side == 0 { 270.0 } else { 90.0 };
    ([x as f32 + 0.5, y as f32, z as f32 + 0.5], yaw)
}

/// What the feet of a player of `side` at `feet` mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// Nothing: it plays on.
    Playing,
    /// It dropped into the other side's goal: a goal for its side.
    Scored,
    /// It dropped into its own goal, which scores nothing: it waits in its pen, as after a fall.
    OwnGoal,
    /// It fell into the void.
    Fell,
}

/// What the feet `feet` of a player of `side` mean: dropped into a goal (a block down into its
/// hole, which only its opening leads to), or fallen into the void.
pub fn check(side: usize, feet: [f32; 3]) -> Check {
    let (x, z) = (feet[0].floor() as i32, feet[2].floor() as i32);
    if feet[1] < FLOOR_Y as f32 && feet[1] >= FALL_Y {
        for goal in 0..2 {
            if in_goal(u_of(goal, x), z) {
                return if goal == side {
                    Check::OwnGoal
                } else {
                    Check::Scored
                };
            }
        }
    }
    if feet[1] < FALL_Y {
        Check::Fell
    } else {
        Check::Playing
    }
}

/// Who scores in a tick, by the sides of the players who dropped into the other side's goal in
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scoring {
    Nobody,
    /// One side, by one of its players or more.
    Side(usize),
    /// Both sides at once: the point is played again, no goal for either.
    Both,
}

/// Who scores in a tick where players of `sides` dropped into the other side's goal.
pub fn scoring(sides: impl IntoIterator<Item = usize>) -> Scoring {
    let mut seen = [false; 2];
    for side in sides {
        seen[side % 2] = true;
    }
    match seen {
        [false, false] => Scoring::Nobody,
        [true, true] => Scoring::Both,
        [braise, _] => Scoring::Side(usize::from(!braise)),
    }
}

/// How a point ended, for its measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointEnd {
    /// A goal of a side.
    Goal(usize),
    /// Both sides scored in the same tick: it is played again.
    Replayed,
    /// The time ran out during it.
    Unfinished,
}

/// What a point did, measured for the tuning of the variants (`docs/MINIGAMES.md`, The Pass):
/// how long it lasted, when its fireballs were thrown, and its last blast.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    /// The tick it started at.
    pub start: u64,
    /// The ticks of its fireballs thrown, since its start.
    pub fired: Vec<u64>,
    /// The tick of its last blast, since its start.
    pub last_blast: Option<u64>,
}

impl Point {
    pub fn new(start: u64) -> Self {
        Point {
            start,
            ..Default::default()
        }
    }

    /// A fireball thrown at `now`.
    pub fn fired(&mut self, now: u64) {
        self.fired.push(now.saturating_sub(self.start));
    }

    /// A blast at `now`.
    pub fn blast(&mut self, now: u64) {
        self.last_blast = Some(now.saturating_sub(self.start));
    }

    /// Whether a blast came `BLAST_BEFORE_GOAL_SECS` or less before a goal at `now`.
    pub fn blast_before_goal(&self, now: u64, end: PointEnd) -> bool {
        let at = now.saturating_sub(self.start);
        matches!(end, PointEnd::Goal(_))
            && self.last_blast.is_some_and(|blast| {
                at.saturating_sub(blast) <= BLAST_BEFORE_GOAL_SECS * TICKS_PER_SECOND
            })
    }

    /// The line of the server's log of the point of `variant` ended at `now` by `end`: its
    /// variant, how it ended, its seconds, the second of each fireball and whether a blast made
    /// its goal.
    pub fn line(&self, variant: Variant, now: u64, end: PointEnd) -> String {
        let seconds = |ticks: u64| format!("{:.1}", ticks as f32 / TICKS_PER_SECOND as f32);
        let how = match end {
            PointEnd::Goal(side) => format!("goal {}", SIDE_NAMES[side % 2]),
            PointEnd::Replayed => "replayed".to_string(),
            PointEnd::Unfinished => "unfinished".to_string(),
        };
        let fired: Vec<String> = self.fired.iter().map(|&tick| seconds(tick)).collect();
        format!(
            "point: variant {} end {how} seconds {} fireballs [{}] blast_before_goal {}",
            variant.id(),
            seconds(now.saturating_sub(self.start)),
            fired.join(" "),
            self.blast_before_goal(now, end),
        )
    }
}

/// The ticks left of a game `elapsed` ticks in.
pub fn left_ticks(elapsed: u64) -> u64 {
    (TIME_LIMIT_SECS * TICKS_PER_SECOND).saturating_sub(elapsed)
}

/// Whether the game is over at the goals `goals`, `elapsed` ticks in: a side scored
/// `GOALS_TO_WIN`, or the time is up.
pub fn decided(goals: [u32; 2], elapsed: u64) -> bool {
    goals.iter().any(|&g| g >= GOALS_TO_WIN) || left_ticks(elapsed) == 0
}

/// The places of the two sides by their keys (the goals), 1 for the more, a tie sharing it.
pub fn placements(keys: [u32; 2]) -> [u32; 2] {
    [
        1 + u32::from(keys[1] > keys[0]),
        1 + u32::from(keys[0] > keys[1]),
    ]
}

/// Whether the side of place `placement` among `placements` won the game: first, and alone.
pub fn won(placement: u32, placements: [u32; 2]) -> bool {
    placement == 1 && placements.iter().filter(|&&p| p == 1).count() == 1
}

/// The replay of a goal: the tick of the players' ghosts it starts from, `point` ticks of
/// recording long; none for a point recorded past what a ghost keeps (6000 ticks).
pub fn replay_from(point: u64) -> Option<i32> {
    let replay = REPLAY_SECS * TICKS_PER_SECOND;
    (point < 6000).then(|| point.saturating_sub(replay) as i32)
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
    /// Its goals, and the players of the other side it killed, in the game.
    pub goals: u32,
    pub kills: u32,
    /// Its fireballs left in the point, in Breach.
    pub fireballs: Option<u32>,
}

/// `ticks` as `m:ss`.
fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The side panel: the goals of each side, the time left, then the players (with their fireballs
/// left, in Breach) and the viewer's side (`None` for a spectator). The kit cuts a line at 40
/// characters, its colour tags not counted: each line fits.
pub fn sidebar(goals: [u32; 2], left: u64, rows: &[Row], viewer: Option<usize>) -> Vec<String> {
    let breach = rows.iter().any(|row| row.fireballs.is_some());
    let header = if breach {
        "pass.sidebar.header.breach"
    } else {
        "pass.sidebar.header"
    };
    let mut lines = vec![
        lang("pass.sidebar.first_to", &[&GOALS_TO_WIN.to_string()]),
        format!(
            "{{ember}}{} {}{{/}} - {{frost}}{} {}",
            SIDE_NAMES[0], goals[0], goals[1], SIDE_NAMES[1],
        ),
        lang("pass.sidebar.time_left", &[&clock(left)]),
        String::new(),
        lang(header, &[]),
    ];
    for row in rows.iter().take(8) {
        let name: String = row.name.chars().take(15).collect();
        let tag = SIDE_TAGS[row.side % 2];
        let fireballs = row.fireballs.map_or(String::new(), |n| format!("{n:>6}"));
        lines.push(format!(
            "{tag}{name:<16}{{/}}{:>6}{:>6}{fireballs}",
            row.goals, row.kills
        ));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => {
            let side = rows[index].side % 2;
            lang("pass.sidebar.you", &[SIDE_TAGS[side], SIDE_NAMES[side]])
        }
        None => lang("minigame.spectating", &[]),
    });
    lines
}

/// The cells (x, z) of a bridge of `side` across the corridor in the lane `lane`, in the order
/// a bot lays them, from the edge of its base to that of the other: straight, or with `turn`
/// (where in the middle half, 0–1, and to which side, -1 or 1) turning a block aside once, a
/// step laid to the side of the block before so that each cell touches the one before by a
/// face. A lane at an edge of the corridor turns toward its middle.
pub fn bridge(side: usize, lane: i32, turn: Option<(f32, i32)>) -> Vec<(i32, i32)> {
    let step = -toward(side);
    let first = x_of(side, BASE_NEAR - 1);
    let last = x_of(1 - side, BASE_NEAR - 1);
    let length = (last - first).abs();
    let mut cells = Vec::new();
    let Some((at, aside)) = turn else {
        return (0..=length).map(|i| (first + i * step, lane)).collect();
    };
    let kink = (length / 4 + (at.clamp(0.0, 1.0) * (length / 2) as f32) as i32).max(1);
    let aside = match lane {
        z if z >= CORRIDOR_HALF_Z - 1 => -1,
        z if z <= -CORRIDOR_HALF_Z + 1 => 1,
        _ => aside.signum(),
    };
    for i in 0..=length {
        let x = first + i * step;
        if i == kink {
            cells.push((x - step, lane + aside));
        }
        cells.push((x, if i >= kink { lane + aside } else { lane }));
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcraft_minigame_kit::sidebar::clip_lines;

    #[test]
    fn two_bases_face_each_other_across_the_void_each_with_its_goal() {
        // Givre's base on the east, Braise's on the west
        assert_eq!(cell(13, FLOOR_Y, 0), Cell::Floor(1));
        assert_eq!(cell(-13, FLOOR_Y, 0), Cell::Floor(0));
        assert_eq!(cell(13, FLOOR_Y - 1, 0), Cell::Under);
        assert_eq!(cell(13, FLOOR_Y - BASE_DEPTH, 0), Cell::Air, "its bottom");
        assert_eq!(cell(BASE_NEAR - 1, FLOOR_Y, 0), Cell::Air, "the corridor");
        assert_eq!(cell(BASE_FAR + 1, FLOOR_Y, 0), Cell::Air, "behind");
        assert_eq!(cell(13, FLOOR_Y, BASE_HALF_Z + 1), Cell::Air, "aside");
        // the goal: a hole of 3 by 3 through every layer, ringed with gold
        for y in FLOOR_Y - BASE_DEPTH + 1..=FLOOR_Y {
            for u in GOAL_NEAR..=GOAL_FAR {
                for z in -GOAL_HALF..=GOAL_HALF {
                    assert_eq!(cell(u, y, z), Cell::Air);
                    assert_eq!(cell(-u, y, z), Cell::Air);
                }
            }
            // its walls all around, down its shaft
            assert_ne!(cell(GOAL_NEAR - 1, y, 0), Cell::Air);
            assert_ne!(cell(GOAL_FAR + 1, y, 0), Cell::Air);
            assert_ne!(cell(19, y, GOAL_HALF + 1), Cell::Air);
        }
        assert_eq!(cell(GOAL_NEAR - 1, FLOOR_Y, 0), Cell::Gold);
        assert_eq!(cell(-GOAL_FAR - 1, FLOOR_Y, 2), Cell::Gold);
        // the keystone, the pens and the gallery
        assert_eq!(cell(0, FLOOR_Y, 0), Cell::Gold);
        assert_eq!(cell(0, FLOOR_Y, 1), Cell::Air);
        assert_eq!(cell(14, PEN_Y, 0), Cell::Glass);
        assert_eq!(cell(PEN_NEAR, PEN_Y + PEN_WALL, 0), Cell::Glass);
        assert_eq!(cell(14, PEN_Y + 1, 0), Cell::Air);
        assert_eq!(cell(0, GALLERY_Y, GALLERY_Z), Cell::Glass);
        // the map mirrors itself across the middle of the keystone
        let ([x0, y0, z0], [x1, y1, z1]) = region();
        for x in x0 - 2..=x1 + 2 {
            for y in y0 - 2..=y1 + 2 {
                for z in z0 - 2..=z1 + 2 {
                    let mirrored = match cell(-x, y, z) {
                        Cell::Floor(side) => Cell::Floor(1 - side),
                        other => other,
                    };
                    assert_eq!(cell(x, y, z), mirrored, "({x}, {y}, {z})");
                }
            }
        }
        // the gallery stands apart from the corridor, near the origin
        assert!(GALLERY_Z - GALLERY_HALF > CORRIDOR_HALF_Z + 2);
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(cell(x as i32, y as i32, z as i32), Cell::Air);
        assert!(x.abs() + z.abs() < 24.0, "near the origin");
    }

    #[test]
    fn the_map_fits_its_region() {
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
        assert_eq!(surface(13, 0), Some(PEN_Y));
        assert_eq!(surface(20, 3), Some(FLOOR_Y));
        assert_eq!(surface(19, 0), None, "the goal");
        assert_eq!(surface(0, 0), Some(FLOOR_Y), "the keystone");
        assert_eq!(surface(5, 0), None, "the corridor");
    }

    #[test]
    fn a_drop_into_the_other_goal_scores_and_into_ones_own_does_not() {
        let deep = |x: f32, z: f32, y: f32| [x, y, z];
        // standing on the rim, or over the hole on the floor's height, is not a goal yet
        assert_eq!(check(0, deep(17.5, 0.5, 65.0)), Check::Playing);
        assert_eq!(check(0, deep(19.5, 0.5, 64.0)), Check::Playing);
        // a block down into Givre's goal: Braise scores; Givre's own does not count
        assert_eq!(check(0, deep(19.5, 0.5, 63.9)), Check::Scored);
        assert_eq!(check(0, deep(18.1, -0.9, 61.0)), Check::Scored);
        assert_eq!(check(1, deep(19.5, 0.5, 63.0)), Check::OwnGoal);
        // and the other way round, mirrored
        assert_eq!(check(1, deep(-18.5, 0.5, 62.0)), Check::Scored);
        assert_eq!(check(0, deep(-18.5, 0.5, 62.0)), Check::OwnGoal);
        // every cell of each hole, and none around it
        for side in 0..2 {
            for u in GOAL_NEAR - 2..=GOAL_FAR + 2 {
                for z in -3..=3 {
                    let x = x_of(side, u);
                    let feet = [x as f32 + 0.5, 62.5, z as f32 + 0.5];
                    let expected = if in_goal(u, z) {
                        Check::Scored
                    } else {
                        Check::Playing
                    };
                    assert_eq!(check(1 - side, feet), expected, "{side} ({u}, {z})");
                }
            }
        }
        // under a base, or off the bridge, it is a fall
        assert_eq!(check(0, deep(5.5, 0.5, 60.0)), Check::Playing, "falling");
        assert_eq!(check(0, deep(5.5, 0.5, FALL_Y - 0.1)), Check::Fell);
        assert_eq!(
            check(0, deep(19.5, 0.5, FALL_Y - 0.1)),
            Check::Fell,
            "too deep"
        );
    }

    #[test]
    fn the_players_build_in_the_corridor_only_and_never_on_the_keystone() {
        let ([x0, y0, z0], [x1, y1, z1]) = corridor();
        assert_eq!((x0, x1), (-11, 11));
        assert!(y1 < PEN_Y, "under the pens");
        assert!(y1 < GALLERY_Y, "under the gallery");
        assert_eq!(y1 - FLOOR_Y, 24, "the towers go high");
        for variant in Variant::ALL {
            let zones = build_zones(variant);
            assert!(zones.len() <= 32, "the engine's limit");
            let stone = keystone(variant);
            assert!(in_zone(corridor(), stone.0) && in_zone(corridor(), stone.1));
            let mut cells = 0;
            for x in x0 - 2..=x1 + 2 {
                for y in y0 - 2..=y1 + 2 {
                    for z in z0 - 2..=z1 + 2 {
                        let inside = in_zone(corridor(), [x, y, z]);
                        let expected = inside && !in_zone(stone, [x, y, z]);
                        assert_eq!(
                            can_build(variant, x, y, z),
                            expected,
                            "{variant:?} ({x}, {y}, {z})"
                        );
                        if expected {
                            cells += 1;
                            if !in_zone(keystone(Variant::Breach), [x, y, z]) {
                                assert_eq!(cell(x, y, z), Cell::Air, "the corridor is void");
                            }
                        }
                    }
                }
            }
            // the zones do not overlap: each cell of the corridor is in one only
            let total: i32 = zones
                .iter()
                .map(|([a, b, c], [d, e, f])| (d - a + 1) * (e - b + 1) * (f - c + 1))
                .sum();
            assert_eq!(total, cells, "{variant:?}");
            // the bases, their floors, rims, pens: never
            assert!(!can_build(variant, 12, FLOOR_Y + 1, 0));
            assert!(!can_build(variant, -14, FLOOR_Y, 0));
            assert!(!can_build(variant, 14, PEN_Y + 1, 0));
            // the bridge reaches the edge of each base, and the keystone from either side
            assert!(can_build(variant, 11, FLOOR_Y, 0) && can_build(variant, -11, FLOOR_Y, 0));
            let ([a0, _, _], [a1, _, _]) = stone;
            assert!(can_build(variant, a0 - 1, FLOOR_Y, 0));
            assert!(can_build(variant, a1 + 1, FLOOR_Y, 0));
        }
        // the keystone the worldgen lays is Classic's; Breach's is wider, around it
        assert_eq!(keystone(Variant::Classic), (KEYSTONE, KEYSTONE));
        assert!(in_zone(keystone(Variant::Breach), KEYSTONE));
        let width = |([a, _, c], [d, _, f]): Zone| (d - a + 1) * (f - c + 1);
        assert!(width(keystone(Variant::Breach)) > width(keystone(Variant::Classic)));
        // clearing the corridor stays well within what a fill takes in a call
        let volume = (x1 - x0 + 1) * (y1 - y0 + 1) * (z1 - z0 + 1);
        assert!(volume <= 32_768, "{volume}");
    }

    #[test]
    fn the_variant_of_the_waiting_room_is_read_back_from_its_id() {
        for variant in Variant::ALL {
            assert_eq!(Variant::of(variant.id()), variant);
        }
        assert_eq!(
            Variant::of(""),
            Variant::Classic,
            "a room without the option"
        );
        assert_eq!(Variant::of("nonsense"), Variant::Classic);
        // Breach trades the bow for fireballs, and some of the wool
        assert_eq!(Variant::Classic.fireballs(), 0);
        assert!(Variant::Breach.fireballs() > 0);
        assert!(Variant::Breach.wool() < Variant::Classic.wool());
    }

    #[test]
    fn a_blast_hurts_the_nearer_more_its_thrower_a_little_and_nobody_out_of_reach() {
        let centre = [0.0, 65.0, 0.0];
        let at = |d: f32| [d, 65.0, 0.0];
        let near = blast_damage(centre, at(0.5), false).unwrap();
        let far = blast_damage(centre, at(BLAST_REACH - 0.1), false).unwrap();
        assert!(near > far && far >= 1, "{near} {far}");
        assert!(
            blast_damage(centre, at(0.5), true).unwrap() < near,
            "its thrower less"
        );
        assert_eq!(blast_damage(centre, at(BLAST_REACH + 0.1), false), None);
        assert_eq!(blast_damage(centre, [f32::NAN; 3], false), None);
        // never a kill from full health by itself
        assert!(blast_damage(centre, centre, false).unwrap() < 20);
    }

    #[test]
    fn a_goal_of_both_sides_in_one_tick_replays_the_point_rather_than_the_first_listed() {
        assert_eq!(scoring([]), Scoring::Nobody);
        assert_eq!(scoring([0]), Scoring::Side(0));
        assert_eq!(scoring([1]), Scoring::Side(1));
        assert_eq!(scoring([1, 1]), Scoring::Side(1), "two of a side: one goal");
        assert_eq!(scoring([0, 1]), Scoring::Both);
        assert_eq!(scoring([1, 0]), Scoring::Both, "whatever the order");
    }

    #[test]
    fn a_point_measures_its_length_its_fireballs_and_a_blast_just_before_its_goal() {
        let second = TICKS_PER_SECOND;
        let mut point = Point::new(1000);
        point.fired(1000 + second);
        point.fired(1000 + 3 * second);
        point.blast(1000 + 4 * second);
        assert_eq!(point.fired, [second, 3 * second], "since its start");
        let soon = 1000 + 4 * second + BLAST_BEFORE_GOAL_SECS * second;
        assert!(point.blast_before_goal(soon, PointEnd::Goal(0)));
        assert!(
            !point.blast_before_goal(soon + 1, PointEnd::Goal(0)),
            "too long before"
        );
        assert!(
            !point.blast_before_goal(soon, PointEnd::Replayed),
            "no goal"
        );
        assert!(
            !Point::new(0).blast_before_goal(second, PointEnd::Goal(1)),
            "no blast"
        );
        let line = point.line(Variant::Breach, soon, PointEnd::Goal(1));
        assert!(line.contains(Variant::Breach.id()) && line.contains(SIDE_NAMES[1]));
        assert!(!line.contains('\n'), "one line of the log");
    }

    #[test]
    fn the_players_start_at_the_front_of_their_base_facing_the_corridor() {
        for count in 1..=4 {
            for side in 0..2 {
                let mut places = Vec::new();
                for index in 0..count {
                    let (feet, yaw) = start(side, index, count);
                    let [x, y, z] = feet.map(|c| c.floor() as i32);
                    assert_eq!(y, FLOOR_Y + 1);
                    assert_eq!(cell(x, FLOOR_Y, z), Cell::Floor(side));
                    assert_eq!(cell(x, y, z), Cell::Air);
                    assert_eq!(cell(x, y + 1, z), Cell::Air);
                    assert_eq!(yaw, if side == 0 { 270.0 } else { 90.0 });
                    assert_eq!(check(side, feet), Check::Playing);
                    // its place in the pen is over it, inside the walls
                    let (above, _) = pen(side, index, count);
                    let [px, py, pz] = above.map(|c| c.floor() as i32);
                    assert_eq!((px, pz), (x, z));
                    assert_eq!(cell(px, py - 1, pz), Cell::Glass);
                    assert_eq!(cell(px, py, pz), Cell::Air);
                    assert!(pz.abs() < PEN_HALF_Z);
                    places.push((x, z));
                }
                places.dedup();
                assert_eq!(places.len(), count, "each its place");
            }
        }
        // the starts of both sides mirror each other
        let (braise, _) = start(0, 0, 2);
        let (givre, _) = start(1, 0, 2);
        assert_eq!(braise[0] - 0.5, -(givre[0] - 0.5));
        assert_eq!(braise[2], givre[2]);
    }

    #[test]
    fn the_first_to_five_goals_wins_or_the_most_when_time_is_up() {
        let second = TICKS_PER_SECOND;
        assert!(!decided([4, 4], 0));
        assert!(decided([5, 2], 0));
        assert!(decided([0, 5], 0));
        assert!(!decided([1, 1], TIME_LIMIT_SECS * second - 1));
        assert!(decided([1, 1], TIME_LIMIT_SECS * second));
        assert_eq!(placements([5, 3]), [1, 2]);
        assert_eq!(placements([2, 2]), [1, 1]);
        assert!(won(1, placements([5, 3])));
        assert!(!won(1, placements([2, 2])), "a draw is no one's victory");
        // the replay plays the last 3 s of the point, from its start when shorter
        assert_eq!(replay_from(400), Some(340));
        assert_eq!(replay_from(20), Some(0));
        assert_eq!(replay_from(7000), None, "longer than a ghost keeps");
    }

    #[test]
    fn the_side_panel_shows_the_goals_the_time_and_the_players() {
        let row = |name: &str, side, goals, kills| Row {
            name: name.into(),
            side,
            goals,
            kills,
            fireballs: None,
        };
        let rows = [row("Ann", 0, 3, 1), row("Bob", 1, 2, 0)];
        let lines = sidebar([3, 2], 125 * TICKS_PER_SECOND, &rows, Some(1));
        assert_eq!(
            lines,
            [
                lang("pass.sidebar.first_to", &["5"]),
                "{ember}Braise 3{/} - {frost}2 Givre".to_string(),
                lang("pass.sidebar.time_left", &["2:05"]),
                String::new(),
                lang("pass.sidebar.header", &[]),
                "{ember}Ann             {/}     3     1".to_string(),
                "{frost}Bob             {/}     2     0".to_string(),
                String::new(),
                lang("pass.sidebar.you", &["{frost}", "Givre"]),
            ]
        );
        // in Breach, each player's fireballs left too, under a header that says so
        let armed: Vec<Row> = rows
            .iter()
            .map(|r| Row {
                fireballs: Some(FIREBALLS),
                ..r.clone()
            })
            .collect();
        let breach = sidebar([3, 2], 0, &armed, Some(1));
        assert!(breach.contains(&lang("pass.sidebar.header.breach", &[])));
        assert!(!breach.contains(&lang("pass.sidebar.header", &[])));
        // what the players read: the lines as the kit cuts them
        let shown = clip_lines(breach);
        assert!(shown[5].ends_with(&FIREBALLS.to_string()), "{}", shown[5]);
        for variant in [None, Some(99)] {
            let many: Vec<Row> = (0..8)
                .map(|i| Row {
                    fireballs: variant,
                    ..row(&format!("a_very_long_player_name_{i}"), i % 2, 99, 99)
                })
                .collect();
            let lines = sidebar([0, 0], 0, &many, None);
            // the kit cuts nothing of it: no line, no column
            assert_eq!(clip_lines(lines.clone()), lines);
            assert_eq!(lines.last().unwrap(), &lang("minigame.spectating", &[]));
        }
    }

    #[test]
    fn the_header_of_the_side_panel_lines_up_with_its_columns_in_every_language() {
        // where each word of a text ends, in characters
        let ends = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            (0..chars.len())
                .filter(|&i| chars[i] != ' ' && chars.get(i + 1).is_none_or(|&c| c == ' '))
                .map(|i| i + 1)
                .collect::<Vec<_>>()
        };
        // the columns of a row, past the name: a short name and figures of one digit
        let row = Row {
            name: "a".into(),
            side: 0,
            goals: 1,
            kills: 2,
            fireballs: Some(3),
        };
        let line = sidebar([0, 0], 0, &[row], None)[5].clone();
        let plain = ["{ember}", "{frost}", "{/}"]
            .iter()
            .fold(line, |line, tag| line.replace(tag, ""));
        let columns = &ends(&plain)[1..];
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../assets/lang");
        let mut checked = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            for (key, count) in [
                ("pass.sidebar.header", columns.len() - 1),
                ("pass.sidebar.header.breach", columns.len()),
            ] {
                let prefix = format!("\"{key}\": \"");
                let Some(header) = text
                    .lines()
                    .find_map(|line| line.trim().strip_prefix(prefix.as_str()))
                    .and_then(|rest| rest.strip_suffix("\","))
                else {
                    continue;
                };
                // each label ends where its column does, past the player's
                assert_eq!(
                    ends(header)[1..],
                    columns[..count],
                    "{key} in {path:?}: {header:?}"
                );
                checked += 1;
            }
        }
        assert!(checked >= 2, "no header found in {dir}");
    }

    #[test]
    fn a_bridge_crooked_or_not_goes_across_a_face_at_a_time() {
        for side in 0..2 {
            for lane in -(CORRIDOR_HALF_Z - 1)..=(CORRIDOR_HALF_Z - 1) {
                for turn in [None, Some((0.0, 1)), Some((0.5, -1)), Some((0.99, 1))] {
                    let cells = bridge(side, lane, turn);
                    // from the edge of its base to that of the other
                    assert_eq!(cells[0].0, x_of(side, BASE_NEAR - 1));
                    assert_eq!(cells.last().unwrap().0, x_of(1 - side, BASE_NEAR - 1));
                    for pair in cells.windows(2) {
                        let ((x0, z0), (x1, z1)) = (pair[0], pair[1]);
                        assert_eq!(
                            (x0 - x1).abs() + (z0 - z1).abs(),
                            1,
                            "{side} {lane} {turn:?}"
                        );
                    }
                    // inside the corridor, turned once at most
                    assert!(cells.iter().all(|&(_, z)| z.abs() < CORRIDOR_HALF_Z));
                    let lanes = cells
                        .iter()
                        .map(|&(_, z)| z)
                        .collect::<std::collections::BTreeSet<_>>();
                    assert_eq!(lanes.len(), if turn.is_some() { 2 } else { 1 });
                }
            }
        }
    }
}
