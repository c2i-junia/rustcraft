//! The map and the rules of Trapline, shared by the pack's two mods: a corridor over the void,
//! east along +x from a glass pen to a chequered finish, cut by eight traps, and a gallery
//! beside it and above it, behind glass, where the trapper walks from button to button. Each
//! button sits on a signal lamp, which the press lights (the engine's signal): the gameplay
//! fires the trap whose lamp lights. A trap shows it is coming for half a second, strikes, then
//! recharges for its cooldown; a light over each trap, one on a post across the corridor for the
//! runners and one in the gallery's glass for the trapper, tells which. `worldgen` lays the map,
//! `gameplay` plays the rounds: both read the same constants. Pure, with no dependency: tested
//! natively.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The height of the corridor's floor blocks: the runners' feet are on `FLOOR_TOP`.
pub const FLOOR_Y: i32 = 64;
pub const FLOOR_TOP: f32 = (FLOOR_Y + 1) as f32;
/// The corridor's floor: x `0..LENGTH`, z `-HALF_WIDTH..=HALF_WIDTH`.
pub const LENGTH: i32 = 96;
pub const HALF_WIDTH: i32 = 1;
/// The start pen, x `PEN_X[0]..=PEN_X[1]`, closed toward the corridor by a glass gate at x 0
/// until the go.
pub const PEN_X: [i32; 2] = [-5, -1];
/// The finish: the line at `FINISH_X`, then a platform to `FINISH_END`.
pub const FINISH_X: i32 = LENGTH;
pub const FINISH_END: i32 = LENGTH + 5;
/// The checkpoints of a run, west edges on x: the pen, then two stripes of the floor. A caught
/// runner goes back to the last one it passed.
pub const CHECKPOINTS: [i32; 3] = [PEN_X[0], 32, 66];
/// The gallery: its floor's blocks at `GALLERY_Y`, x `GALLERY_X[0]..=GALLERY_X[1]`, z
/// `GALLERY_Z[0]..=GALLERY_Z[1]`, its glass toward the corridor at `GALLERY_GLASS_Z`, its back
/// wall at `GALLERY_Z[1] + 1`, three blocks high.
pub const GALLERY_Y: i32 = FLOOR_Y + 4;
pub const GALLERY_X: [i32; 2] = [-6, FINISH_END];
pub const GALLERY_Z: [i32; 2] = [5, 7];
pub const GALLERY_GLASS_Z: i32 = GALLERY_Z[0] - 1;
pub const WALL_HEIGHT: i32 = 3;
/// The posts of the runners' lights, across the corridor from the gallery.
pub const POST_Z: i32 = -HALF_WIDTH - 2;
/// Feet under this height fell off the corridor.
pub const FALL_Y: f32 = (FLOOR_Y - 6) as f32;
/// Where the players wait for the round, on the start pen near the origin, facing the corridor.
pub const WAITING_SPAWN: [f32; 3] = [-2.5, FLOOR_TOP, 0.5];
/// Where the trapper starts, at the west end of the gallery.
pub const TRAPPER_SPAWN: [f32; 3] = [-3.5, (GALLERY_Y + 1) as f32, 6.5];
/// The yaw facing east, along the corridor, as `players.teleport-facing` takes it.
pub const EAST_YAW: f32 = 270.0;

pub const TICKS_PER_SECOND: u64 = 20;
/// How long a trap shows it is coming before it strikes.
pub const TELEGRAPH_TICKS: u64 = 10;
/// The last ticks of a cooldown, when the trap's light turns yellow.
pub const WARN_TICKS: u64 = 20;
/// A fall within so long of a pit or a gust striking the zone the runner was in is the trap's
/// catch.
pub const CREDIT_TICKS: u64 = 60;
/// How long a run may last; after it, the runner stops where it is.
pub const RUN_LIMIT_SECS: u64 = 60;
/// What a block short of the finish adds to a run that did not finish, past the limit.
pub const MISSING_MS_PER_BLOCK: u64 = 100;
/// The countdown before the go, and the pause between two rounds.
pub const COUNTDOWN_SECS: u64 = 3;
pub const PAUSE_SECS: u64 = 5;
/// The rounds of a duel (each player runs twice) and of a hunt.
pub const DUEL_ROUNDS: usize = 4;
pub const HUNT_ROUNDS: usize = 4;
/// A hunt's points: the finishers by their place, then one each; the trapper one a catch, and
/// `CLEAN_SWEEP_POINTS` more when nobody finishes.
pub const FINISH_POINTS: [u32; 5] = [5, 4, 3, 2, 1];
pub const LATE_FINISH_POINTS: u32 = 1;
pub const CATCH_POINTS: u32 = 1;
pub const CLEAN_SWEEP_POINTS: u32 = 3;
/// How far a gust throws a runner, in blocks per second: across and off the corridor.
pub const GUST_LAUNCH: [f32; 3] = [0.0, 9.0, -13.0];
/// The colour of Trapline, its runners' and its trapper's.
pub const RUNNER_COLOUR: u32 = 0xFF6A1A;
pub const TRAPPER_COLOUR: u32 = 0x5FE1FF;

/// The blocks of the map, by name.
pub const FLOOR_BLOCK: &str = "hewn_stone";
pub const PIT_BLOCK: &str = "chiseled_stone";
pub const GUST_BLOCK: &str = "polished_stone";
pub const GATE_BLOCK: &str = "polished_slate";
pub const FLAME_BLOCK: &str = "basalt";
pub const FLAMING_BLOCK: &str = "magma";
pub const WARNING_BLOCK: &str = "orange_concrete";
pub const START_BLOCK: &str = "gold_block";
pub const CHECKPOINT_BLOCK: &str = "lime_wool";
pub const FINISH_BLOCKS: [&str; 2] = ["white_concrete", "black_concrete"];
pub const GLASS_BLOCK: &str = "glass";
pub const WALL_BLOCK: &str = "polished_slate";
pub const POST_BLOCK: &str = "polished_basalt";
pub const GALLERY_FLOOR_BLOCK: &str = "spruce_planks";
pub const LAMP_BLOCK: &str = "signal_lamp";
pub const LIT_LAMP_BLOCK: &str = "lit_signal_lamp";
pub const BUTTON_BLOCK: &str = "stone_button";
/// The lights of a trap: ready, coming, striking or recharging, about to be ready.
pub const READY_LIGHT: &str = "lime_concrete";
pub const ARMED_LIGHT: &str = "orange_concrete";
pub const RECHARGING_LIGHT: &str = "red_concrete";
pub const WARN_LIGHT: &str = "yellow_concrete";

/// What a trap does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Its floor opens under the runners.
    Pit,
    /// It throws the runners on it off the corridor.
    Gust,
    /// A wall closes the corridor for a while, and pushes back whoever stands in it.
    Gate,
    /// Its floor burns: a runner standing on it is caught, one in the air is not.
    Flames,
}

impl Kind {
    /// The ticks it strikes for, after its telegraph.
    pub fn active_ticks(self) -> u64 {
        match self {
            Kind::Pit => 30,
            Kind::Gust => 6,
            Kind::Gate => 50,
            Kind::Flames => 16,
        }
    }

    /// The ticks from a press to the next one it takes.
    pub fn cooldown_ticks(self) -> u64 {
        TICKS_PER_SECOND
            * match self {
                Kind::Pit => 6,
                Kind::Gust => 5,
                Kind::Gate => 8,
                Kind::Flames => 4,
            }
    }

    /// The block of its floor at rest.
    pub fn floor(self) -> &'static str {
        match self {
            Kind::Pit => PIT_BLOCK,
            Kind::Gust => GUST_BLOCK,
            Kind::Gate => GATE_BLOCK,
            Kind::Flames => FLAME_BLOCK,
        }
    }

    /// The start of the keys of its texts in the language files (`<key>.caught`).
    pub fn key(self) -> &'static str {
        match self {
            Kind::Pit => "trapline.trap.pit",
            Kind::Gust => "trapline.trap.gust",
            Kind::Gate => "trapline.trap.gate",
            Kind::Flames => "trapline.trap.flames",
        }
    }
}

/// A trap of the corridor: its kind and the floor it covers, x `x[0]..=x[1]`, across the whole
/// width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trap {
    pub kind: Kind,
    pub x: [i32; 2],
}

const fn trap(kind: Kind, x0: i32, x1: i32) -> Trap {
    Trap { kind, x: [x0, x1] }
}

/// The traps, west to east: two of each kind, the second of each longer than the first.
pub const TRAPS: [Trap; 8] = [
    trap(Kind::Pit, 8, 11),
    trap(Kind::Gust, 18, 21),
    trap(Kind::Gate, 26, 27),
    trap(Kind::Flames, 38, 42),
    trap(Kind::Pit, 50, 54),
    trap(Kind::Gust, 59, 62),
    trap(Kind::Gate, 72, 73),
    trap(Kind::Flames, 82, 87),
];

impl Trap {
    /// The x of its middle, where its button and its lights are.
    pub fn centre(&self) -> i32 {
        (self.x[0] + self.x[1]) / 2
    }

    /// The lamp the trapper's button sits on, against the gallery's glass.
    pub fn lamp(&self) -> [i32; 3] {
        [self.centre(), GALLERY_Y + 1, GALLERY_Z[0]]
    }

    pub fn button(&self) -> [i32; 3] {
        [self.centre(), GALLERY_Y + 2, GALLERY_Z[0]]
    }

    /// The light the trapper reads, in the gallery's glass over its button.
    pub fn gallery_light(&self) -> [i32; 3] {
        [self.centre(), GALLERY_Y + WALL_HEIGHT, GALLERY_GLASS_Z]
    }

    /// The light the runners read, on its post across the corridor.
    pub fn runner_light(&self) -> [i32; 3] {
        [self.centre(), FLOOR_Y + 3, POST_Z]
    }

    /// Whether feet at `feet` are on its floor, or over it within a jump.
    pub fn holds(&self, [x, y, z]: [f32; 3]) -> bool {
        x >= self.x[0] as f32
            && x < (self.x[1] + 1) as f32
            && z >= -HALF_WIDTH as f32
            && z < (HALF_WIDTH + 1) as f32
            && (FLOOR_TOP - 0.5..FLOOR_TOP + 2.5).contains(&y)
    }

    /// Whether its flames catch feet at `feet`: on its floor, not in the air over it.
    pub fn burns(&self, feet: [f32; 3]) -> bool {
        self.kind == Kind::Flames && self.holds(feet) && feet[1] < FLOOR_TOP + 0.3
    }

    /// Where its gate pushes back feet that stand in it.
    pub fn pushed_back(&self, [_, y, z]: [f32; 3]) -> [f32; 3] {
        [self.x[0] as f32 - 0.7, y.max(FLOOR_TOP), z]
    }

    /// The cells of its floor.
    pub fn floor_cells(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        (self.x[0]..=self.x[1])
            .flat_map(|x| (-HALF_WIDTH..=HALF_WIDTH).map(move |z| [x, FLOOR_Y, z]))
    }

    /// The cells of its gate, over its floor.
    pub fn gate_cells(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        self.floor_cells()
            .flat_map(|[x, _, z]| (FLOOR_Y + 1..=FLOOR_Y + WALL_HEIGHT).map(move |y| [x, y, z]))
    }
}

/// Where a trap is in its cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Ready,
    /// Pressed: it shows it is coming.
    Armed,
    /// It strikes.
    Active,
    /// It recharges; `warn` in its last `WARN_TICKS`.
    Cooling {
        warn: bool,
    },
}

impl Phase {
    /// The block of its lights.
    pub fn light(self) -> &'static str {
        match self {
            Phase::Ready => READY_LIGHT,
            Phase::Armed => ARMED_LIGHT,
            Phase::Active | Phase::Cooling { warn: false } => RECHARGING_LIGHT,
            Phase::Cooling { warn: true } => WARN_LIGHT,
        }
    }
}

/// Where a trap of `kind` pressed at the tick `fired` (none: never) is at the tick `now`.
pub fn phase(kind: Kind, fired: Option<u64>, now: u64) -> Phase {
    let Some(fired) = fired else {
        return Phase::Ready;
    };
    let since = now.saturating_sub(fired);
    if since < TELEGRAPH_TICKS {
        Phase::Armed
    } else if since < TELEGRAPH_TICKS + kind.active_ticks() {
        Phase::Active
    } else if since < kind.cooldown_ticks() {
        Phase::Cooling {
            warn: since + WARN_TICKS >= kind.cooldown_ticks(),
        }
    } else {
        Phase::Ready
    }
}

/// Whether a fall at the tick `fell` is the catch of a pit or a gust that struck at `struck`.
pub fn credits(kind: Kind, struck: u64, fell: u64) -> bool {
    matches!(kind, Kind::Pit | Kind::Gust) && fell >= struck && fell - struck <= CREDIT_TICKS
}

/// Whether `feet` fell off the corridor.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// The checkpoint a runner at `feet` passed last, an index of `CHECKPOINTS`.
pub fn checkpoint_at(feet: [f32; 3]) -> usize {
    CHECKPOINTS
        .iter()
        .rposition(|&x| feet[0] >= x as f32)
        .unwrap_or(0)
}

/// Where a runner starts again from the checkpoint `index`, facing east.
pub fn checkpoint_feet(index: usize) -> [f32; 3] {
    match index {
        0 => WAITING_SPAWN,
        _ => [CHECKPOINTS[index] as f32 + 1.0, FLOOR_TOP, 0.5],
    }
}

/// Whether `feet` crossed the finish line.
pub fn finished(feet: [f32; 3]) -> bool {
    feet[0] >= FINISH_X as f32 && feet[1] >= FLOOR_TOP - 0.5
}

/// A cell of the map, as the worldgen lays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Floor,
    TrapFloor(Kind),
    Start,
    Checkpoint,
    Finish(usize),
    Glass,
    Wall,
    Post,
    GalleryFloor,
    Lamp,
    Button,
    Light,
}

/// The map: the corridor and its traps, the pen and its gate, the finish, the posts of the
/// runners' lights, and the gallery with its buttons and lights.
pub fn map() -> BTreeMap<[i32; 3], Cell> {
    let mut map = BTreeMap::new();
    let mut put = |at: [i32; 3], cell: Cell| {
        map.insert(at, cell);
    };
    let wide = -HALF_WIDTH..=HALF_WIDTH;
    // the pen, its walls and its gate
    for x in PEN_X[0]..=PEN_X[1] {
        for z in wide.clone() {
            put([x, FLOOR_Y, z], Cell::Start);
        }
        for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
            put([x, y, -HALF_WIDTH - 1], Cell::Glass);
            put([x, y, HALF_WIDTH + 1], Cell::Glass);
        }
    }
    for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
        for z in wide.clone() {
            put([PEN_X[0] - 1, y, z], Cell::Glass);
        }
    }
    for at in start_gate() {
        put(at, Cell::Glass);
    }
    // the corridor, its checkpoints and its traps
    for x in 0..LENGTH {
        for z in wide.clone() {
            put([x, FLOOR_Y, z], Cell::Floor);
        }
    }
    for &x in &CHECKPOINTS[1..] {
        for x in x..=x + 1 {
            for z in wide.clone() {
                put([x, FLOOR_Y, z], Cell::Checkpoint);
            }
        }
    }
    for trap in &TRAPS {
        for at in trap.floor_cells() {
            put(at, Cell::TrapFloor(trap.kind));
        }
        let [x, y, z] = trap.runner_light();
        for post in FLOOR_Y..y {
            put([x, post, z], Cell::Post);
        }
        put([x, y, z], Cell::Light);
    }
    // the finish, chequered, and its rails of glass
    for x in FINISH_X..=FINISH_END {
        for z in -HALF_WIDTH - 1..=HALF_WIDTH + 1 {
            put(
                [x, FLOOR_Y, z],
                Cell::Finish((x + z).rem_euclid(2) as usize),
            );
        }
        for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
            put([x, y, -HALF_WIDTH - 2], Cell::Glass);
            put([x, y, HALF_WIDTH + 2], Cell::Glass);
        }
    }
    for y in FLOOR_Y + 1..=FLOOR_Y + 2 {
        for z in -HALF_WIDTH - 1..=HALF_WIDTH + 1 {
            put([FINISH_END + 1, y, z], Cell::Glass);
        }
    }
    // the gallery: its floor, its glass, its back wall and its ends
    for x in GALLERY_X[0]..=GALLERY_X[1] {
        for z in GALLERY_Z[0]..=GALLERY_Z[1] {
            put([x, GALLERY_Y, z], Cell::GalleryFloor);
        }
        for y in GALLERY_Y + 1..=GALLERY_Y + WALL_HEIGHT {
            put([x, y, GALLERY_GLASS_Z], Cell::Glass);
            put([x, y, GALLERY_Z[1] + 1], Cell::Wall);
        }
    }
    for y in GALLERY_Y + 1..=GALLERY_Y + WALL_HEIGHT {
        for z in GALLERY_Z[0]..=GALLERY_Z[1] {
            put([GALLERY_X[0] - 1, y, z], Cell::Wall);
            put([GALLERY_X[1] + 1, y, z], Cell::Wall);
        }
    }
    for trap in &TRAPS {
        put(trap.lamp(), Cell::Lamp);
        put(trap.button(), Cell::Button);
        put(trap.gallery_light(), Cell::Light);
    }
    map
}

/// The glass of the pen's gate, across the corridor's start, gone from the go to the round's
/// end.
pub fn start_gate() -> impl Iterator<Item = [i32; 3]> {
    (FLOOR_Y + 1..=FLOOR_Y + 2)
        .flat_map(|y| (-HALF_WIDTH..=HALF_WIDTH).map(move |z| [PEN_X[1] + 1, y, z]))
}

/// The box that holds the map, its corners.
pub fn region() -> ([i32; 3], [i32; 3]) {
    let map = map();
    let mut min = [i32::MAX; 3];
    let mut max = [i32::MIN; 3];
    for at in map.keys() {
        for i in 0..3 {
            min[i] = min[i].min(at[i]);
            max[i] = max[i].max(at[i]);
        }
    }
    (min, max)
}

/// The kind of game a number of players plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mode {
    /// Two: one runs, the other traps, the roles swapping each round; the lower total of the
    /// runs wins.
    #[default]
    Duel,
    /// Three to eight: one traps, the others run; the first to finish traps the next round.
    Hunt,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        if players <= 2 {
            Mode::Duel
        } else {
            Mode::Hunt
        }
    }

    pub fn rounds(self) -> usize {
        match self {
            Mode::Duel => DUEL_ROUNDS,
            Mode::Hunt => HUNT_ROUNDS,
        }
    }
}

/// The trapper of the round `round` of a duel, by the players' order: the second first.
pub fn duel_trapper(round: usize) -> usize {
    (round + 1) % 2
}

/// The trapper of the next round of a hunt: the first runner who finished, else the one who
/// got furthest (`progress`, the farthest x of each player), the first of them at a tie; the
/// trapper `current` again only when nobody ran. `present` says who is still there.
pub fn next_trapper(
    current: usize,
    finish_order: &[usize],
    progress: &[f32],
    present: &[bool],
) -> usize {
    if let Some(&first) = finish_order.iter().find(|&&i| i != current && present[i]) {
        return first;
    }
    (0..progress.len())
        .filter(|&i| i != current && present[i])
        .max_by(|&a, &b| progress[a].total_cmp(&progress[b]).then_with(|| b.cmp(&a)))
        .unwrap_or(current)
}

/// The time a run counts for: its own, or the limit and what it was short of the finish.
pub fn run_ms(time: Option<u64>, progress: f32) -> u64 {
    match time {
        Some(ms) => ms,
        None => {
            let missing = (FINISH_X as f32 - progress).max(0.0).ceil() as u64;
            RUN_LIMIT_SECS * 1000 + missing * MISSING_MS_PER_BLOCK
        }
    }
}

/// The winner of a duel by the totals of its runs: the lower; none at a tie.
pub fn duel_winner(totals: [u64; 2]) -> Option<usize> {
    match totals[0].cmp(&totals[1]) {
        std::cmp::Ordering::Less => Some(0),
        std::cmp::Ordering::Greater => Some(1),
        std::cmp::Ordering::Equal => None,
    }
}

/// The points of a hunt's finisher, by its place from 0.
pub fn finish_points(place: usize) -> u32 {
    FINISH_POINTS
        .get(place)
        .copied()
        .unwrap_or(LATE_FINISH_POINTS)
}

/// The points of a hunt's trapper for a round of `catches` where `finishers` finished.
pub fn trapper_points(catches: u32, finishers: usize) -> u32 {
    catches * CATCH_POINTS
        + if finishers == 0 {
            CLEAN_SWEEP_POINTS
        } else {
            0
        }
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

/// A player's line of the side panel: its name, the total of its runs (a duel) or its points
/// (a hunt).
#[derive(Clone, Debug)]
pub struct Row {
    pub name: String,
    pub total_ms: u64,
    pub points: u32,
    pub trapper: bool,
}

/// The side panel: the round, the trapper, then each player, the viewer marked.
pub fn sidebar(
    mode: Mode,
    round: usize,
    clock: &str,
    rows: &[Row],
    viewer: Option<usize>,
) -> Vec<String> {
    let mut lines = vec![
        format!("Round {}/{}", round + 1, mode.rounds()),
        format!("Time: {clock}"),
        String::new(),
    ];
    for (i, row) in rows.iter().enumerate() {
        let mark = if Some(i) == viewer { "> " } else { "" };
        let role = if row.trapper { " (traps)" } else { "" };
        let value = match mode {
            Mode::Duel => time(row.total_ms),
            Mode::Hunt => row.points.to_string(),
        };
        lines.push(format!("{mark}{}{role}: {value}", row.name));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_traps_lie_on_the_corridor_apart_from_each_other_and_the_checkpoints() {
        for pair in TRAPS.windows(2) {
            assert!(pair[0].x[1] + 4 <= pair[1].x[0], "{pair:?}");
        }
        for trap in &TRAPS {
            assert!(trap.x[0] >= 4 && trap.x[1] < LENGTH, "{trap:?}");
            for &x in &CHECKPOINTS[1..] {
                assert!(trap.x[1] < x - 2 || trap.x[0] > x + 3, "{trap:?} by {x}");
            }
            // a sprint jumps over none of them at rest but the gates
            if trap.kind != Kind::Gate {
                assert!(trap.x[1] - trap.x[0] + 1 >= 4, "{trap:?}");
            }
        }
        for kind in [Kind::Pit, Kind::Gust, Kind::Gate, Kind::Flames] {
            assert_eq!(TRAPS.iter().filter(|t| t.kind == kind).count(), 2);
        }
    }

    #[test]
    fn each_button_sits_on_its_lamp_in_the_gallery_in_front_of_its_trap() {
        let map = map();
        for trap in &TRAPS {
            let [x, y, z] = trap.button();
            assert_eq!(map.get(&[x, y, z]), Some(&Cell::Button));
            assert_eq!(
                map.get(&[x, y - 1, z]),
                Some(&Cell::Lamp),
                "under the button"
            );
            assert_eq!(map.get(&[x, y - 2, z]), Some(&Cell::GalleryFloor));
            assert!((trap.x[0]..=trap.x[1]).contains(&x));
            // the trapper reaches it from the gallery's floor, behind it
            assert_eq!(map.get(&[x, GALLERY_Y + 1, z + 1]), None, "room before it");
            assert_eq!(map.get(&trap.gallery_light()), Some(&Cell::Light));
            assert_eq!(map.get(&trap.runner_light()), Some(&Cell::Light));
            let [lx, ly, lz] = trap.runner_light();
            assert_eq!(map.get(&[lx, ly - 1, lz]), Some(&Cell::Post));
        }
        // no two buttons light each other's lamps
        for pair in TRAPS.windows(2) {
            assert!(pair[1].lamp()[0] - pair[0].lamp()[0] >= 3);
        }
    }

    #[test]
    fn the_gallery_is_out_of_the_runners_reach_and_the_corridor_open_over_the_void() {
        let map = map();
        // a jump of a block and a quarter reaches nothing of it from the corridor
        assert!(GALLERY_Y - FLOOR_Y >= 4);
        assert!(GALLERY_GLASS_Z - HALF_WIDTH >= 3);
        for x in 0..LENGTH {
            for z in -HALF_WIDTH..=HALF_WIDTH {
                assert!(map.contains_key(&[x, FLOOR_Y, z]), "floor at {x} {z}");
                for y in FLOOR_Y + 1..=FLOOR_Y + 3 {
                    let gate = x == PEN_X[1] + 1 && y <= FLOOR_Y + 2;
                    assert!(gate || !map.contains_key(&[x, y, z]), "open at {x} {y} {z}");
                }
                assert!(
                    !map.contains_key(&[x, FLOOR_Y - 1, z]),
                    "void under {x} {z}"
                );
            }
        }
        // the gallery's floor runs from end to end behind its glass
        for x in GALLERY_X[0]..=GALLERY_X[1] {
            for z in GALLERY_Z[0]..=GALLERY_Z[1] {
                assert_eq!(map.get(&[x, GALLERY_Y, z]), Some(&Cell::GalleryFloor));
            }
        }
        let [tx, ty, tz] = TRAPPER_SPAWN;
        assert_eq!(
            map.get(&[tx.floor() as i32, ty as i32 - 1, tz.floor() as i32]),
            Some(&Cell::GalleryFloor)
        );
    }

    #[test]
    fn the_players_wait_in_the_pen_near_the_origin_behind_its_gate() {
        let map = map();
        let [x, y, z] = WAITING_SPAWN;
        assert!(x.abs() < 8.0 && z.abs() < 8.0);
        assert_eq!(
            map.get(&[x.floor() as i32, y as i32 - 1, z.floor() as i32]),
            Some(&Cell::Start)
        );
        for at in start_gate() {
            assert_eq!(map.get(&at), Some(&Cell::Glass));
        }
        assert_eq!(checkpoint_at(WAITING_SPAWN), 0);
        for (i, &x) in CHECKPOINTS.iter().enumerate().skip(1) {
            let feet = checkpoint_feet(i);
            assert_eq!(checkpoint_at(feet), i);
            assert_eq!(
                map.get(&[feet[0].floor() as i32, FLOOR_Y, 0]),
                Some(&Cell::Checkpoint)
            );
            assert!(feet[0] >= x as f32);
        }
    }

    #[test]
    fn a_trap_shows_it_is_coming_strikes_then_recharges() {
        for trap in &TRAPS {
            let kind = trap.kind;
            assert!(kind.cooldown_ticks() >= TELEGRAPH_TICKS + kind.active_ticks() + WARN_TICKS);
            assert_eq!(phase(kind, None, 500), Phase::Ready);
            assert_eq!(phase(kind, Some(100), 100), Phase::Armed);
            assert_eq!(phase(kind, Some(100), 100 + TELEGRAPH_TICKS), Phase::Active);
            let cooling = 100 + TELEGRAPH_TICKS + kind.active_ticks();
            assert_eq!(
                phase(kind, Some(100), cooling),
                Phase::Cooling { warn: false }
            );
            let ready = 100 + kind.cooldown_ticks();
            assert_eq!(
                phase(kind, Some(100), ready - 1),
                Phase::Cooling { warn: true }
            );
            assert_eq!(phase(kind, Some(100), ready), Phase::Ready);
        }
        assert_eq!(Phase::Ready.light(), READY_LIGHT);
        assert_eq!(Phase::Armed.light(), ARMED_LIGHT);
        assert_eq!(Phase::Cooling { warn: true }.light(), WARN_LIGHT);
    }

    #[test]
    fn flames_catch_on_the_floor_a_gate_pushes_back_and_a_fall_is_credited_a_while() {
        let flames = TRAPS[3];
        assert!(flames.burns([40.5, FLOOR_TOP, 0.5]));
        assert!(!flames.burns([40.5, FLOOR_TOP + 0.8, 0.5]), "in the air");
        assert!(!flames.burns([37.9, FLOOR_TOP, 0.5]), "before it");
        assert!(
            !TRAPS[0].burns([9.5, FLOOR_TOP, 0.5]),
            "a pit does not burn"
        );
        let gust = TRAPS[1];
        assert!(gust.holds([18.0, FLOOR_TOP, -1.0]));
        assert!(gust.holds([21.9, FLOOR_TOP + 1.0, 1.9]));
        assert!(!gust.holds([22.0, FLOOR_TOP, 0.5]));
        let gate = TRAPS[2];
        let back = gate.pushed_back([26.5, FLOOR_TOP, 0.2]);
        assert!(back[0] < gate.x[0] as f32 && back[2] == 0.2);
        assert_eq!(gate.gate_cells().count(), 2 * 3 * 3);
        assert!(credits(Kind::Pit, 100, 100 + CREDIT_TICKS));
        assert!(!credits(Kind::Pit, 100, 101 + CREDIT_TICKS));
        assert!(!credits(Kind::Gate, 100, 110));
        assert!(fallen([5.0, FALL_Y - 0.1, 0.0]));
        assert!(!fallen([5.0, FLOOR_TOP, 0.0]));
        assert!(finished([FINISH_X as f32 + 0.1, FLOOR_TOP, 0.0]));
        assert!(!finished([FINISH_X as f32 - 0.1, FLOOR_TOP, 0.0]));
    }

    #[test]
    fn a_duel_swaps_the_roles_and_a_hunt_gives_the_traps_to_the_first_finisher() {
        let trappers: Vec<usize> = (0..DUEL_ROUNDS).map(duel_trapper).collect();
        assert_eq!(trappers, [1, 0, 1, 0]);
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(3), Mode::Hunt);
        let all = [true; 6];
        let progress = [0.0, 40.0, 70.0, 96.0, 96.0, 20.0];
        assert_eq!(next_trapper(0, &[4, 3], &progress, &all), 4);
        assert_eq!(
            next_trapper(0, &[], &progress, &all),
            3,
            "the furthest, first"
        );
        let gone = [true, true, true, false, false, true];
        assert_eq!(
            next_trapper(0, &[4, 3], &progress, &gone),
            2,
            "those still here"
        );
        assert_eq!(next_trapper(0, &[], &[0.0], &[true]), 0);
    }

    #[test]
    fn the_scores_of_a_duel_and_of_a_hunt() {
        assert_eq!(run_ms(Some(31_200), 96.0), 31_200);
        assert_eq!(run_ms(None, 86.0), 60_000 + 10 * MISSING_MS_PER_BLOCK);
        assert_eq!(run_ms(None, 120.0), 60_000);
        assert_eq!(duel_winner([50_000, 61_000]), Some(0));
        assert_eq!(duel_winner([61_000, 50_000]), Some(1));
        assert_eq!(duel_winner([50_000, 50_000]), None);
        assert_eq!(finish_points(0), 5);
        assert_eq!(finish_points(6), LATE_FINISH_POINTS);
        assert_eq!(trapper_points(3, 2), 3);
        assert_eq!(trapper_points(2, 0), 2 + CLEAN_SWEEP_POINTS);
        assert_eq!(placements(&[(7, 0), (9, 0), (7, 0)]), [2, 1, 2]);
        assert_eq!(time(61_250), "1:01.2");
        let rows = [
            Row {
                name: "Ann".into(),
                total_ms: 31_200,
                points: 0,
                trapper: false,
            },
            Row {
                name: "Bob".into(),
                total_ms: 0,
                points: 0,
                trapper: true,
            },
        ];
        let lines = sidebar(Mode::Duel, 0, "0:12.0", &rows, Some(1));
        assert_eq!(lines[0], "Round 1/4");
        assert_eq!(lines[3], "Ann: 0:31.2");
        assert_eq!(lines[4], "> Bob (traps): 0:00.0");
    }

    #[test]
    fn the_map_is_whole_and_in_its_region() {
        let map = map();
        let (min, max) = region();
        for at in map.keys() {
            for i in 0..3 {
                assert!(min[i] <= at[i] && at[i] <= max[i]);
            }
        }
        assert!(min[1] >= FLOOR_Y && max[1] <= GALLERY_Y + WALL_HEIGHT);
        assert!(map
            .values()
            .any(|cell| matches!(cell, Cell::Finish(0)) || matches!(cell, Cell::Finish(1))));
        for trap in &TRAPS {
            for at in trap.floor_cells() {
                assert_eq!(map.get(&at), Some(&Cell::TrapFloor(trap.kind)));
            }
        }
    }
}
