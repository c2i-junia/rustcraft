//! The map of the Arena and its rules of play, shared by its worldgen and its gameplay: a closed
//! hall over the void, symmetric, with a base at each end, one per team; over it the glass box
//! the players wait in, and the two rooms the dead of each team wait in before they go back to
//! their base. Who scores, when the round is over and who won.
//!
//! A plain library with no import of the game, tested natively.

/// The names of the two teams, in the order of the kit's `Settings::teams`: the first one's base
/// is on the side of -x, the second one's on the side of +x.
pub const TEAMS: [&str; 2] = ["Red", "Blue"];

/// The height of the floor of the hall.
pub const FLOOR_Y: i32 = 40;
/// The half sizes of the floor of the hall: it spans `-HALF_X..=HALF_X` on x and
/// `-HALF_Z..=HALF_Z` on z, walled all around.
pub const HALF_X: i32 = 24;
pub const HALF_Z: i32 = 12;
/// The height of the walls of the hall, over its floor; its roof of glass lies on them.
pub const WALL_HEIGHT: i32 = 6;
/// The height of the roof of glass.
pub const ROOF_Y: i32 = FLOOR_Y + WALL_HEIGHT + 1;
/// The column of the middle of the base of the second team, on x; the first team's is at
/// `-BASE_X`.
pub const BASE_X: i32 = 20;
/// The half side of a base: its coloured floor spans `BASE_HALF` blocks around its middle.
pub const BASE_HALF: i32 = 3;
/// The height of the pillars the players take cover behind.
pub const PILLAR_HEIGHT: i32 = 3;
/// The columns of the pillars on the side of +x and +z; the map mirrors them on the other
/// sides.
pub const PILLARS: [(i32, i32); 3] = [(8, 6), (14, 6), (14, 0)];

/// The height of the glass floors of the boxes over the hall: the block a new player of a void
/// world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box the players wait in, around the column `(0, 0)`.
pub const BOX_HALF: i32 = 4;
/// The column of the middle of the room the dead of the second team wait in, on x; the first
/// team's is at `-ROOM_X`. Far enough from the box and from each other that no fist reaches.
pub const ROOM_X: i32 = 12;
/// The half side of a room of the dead.
pub const ROOM_HALF: i32 = 2;
/// The height of the walls of the boxes and rooms, over their floor: too high to jump over.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where the players who came late watch the round.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;

/// The eliminations a team needs to win.
pub const TARGET: i64 = 20;
/// The length of a round, in ticks: 5 minutes. The best score then wins.
pub const TIME_LIMIT_TICKS: u64 = 5 * 60 * TICKS_PER_SECOND;
/// The ticks a dead player waits before it goes back to its base: 5 seconds.
pub const RESPAWN_TICKS: u64 = 5 * TICKS_PER_SECOND;
/// The server's ticks in a second.
pub const TICKS_PER_SECOND: u64 = 20;

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The floor of the hall.
    Floor,
    /// Its walls.
    Wall,
    /// Its roof, and the boxes over it.
    Glass,
    /// The floor of a team's base: 0 for the first team, 1 for the second.
    Base(usize),
    /// A pillar to take cover behind.
    Pillar,
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub const REGION: ([i32; 3], [i32; 3]) = (
    [-HALF_X - 1, FLOOR_Y, -HALF_Z - 1],
    [HALF_X + 1, BOX_Y + BOX_WALL, HALF_Z + 1],
);

/// The middle of the base of `team`, on x.
pub fn base_x(team: usize) -> i32 {
    if team == 0 {
        -BASE_X
    } else {
        BASE_X
    }
}

/// The middle of the room of the dead of `team`, on x.
pub fn room_x(team: usize) -> i32 {
    if team == 0 {
        -ROOM_X
    } else {
        ROOM_X
    }
}

/// Whether `(x, z)` is in the square of half side `half` around `(cx, 0)`, and whether it is on
/// its edge.
fn square(x: i32, z: i32, cx: i32, half: i32) -> Option<bool> {
    let (dx, dz) = ((x - cx).abs(), z.abs());
    (dx <= half && dz <= half).then_some(dx == half || dz == half)
}

/// A glass box of half side `half` around `(cx, BOX_Y, 0)`: its floor and its walls.
fn glass_box(x: i32, y: i32, z: i32, cx: i32, half: i32) -> bool {
    match square(x, z, cx, half) {
        Some(_) if y == BOX_Y => true,
        Some(true) => (BOX_Y + 1..=BOX_Y + BOX_WALL).contains(&y),
        _ => false,
    }
}

/// Whether a pillar stands on the column `(x, z)`: those of `PILLARS`, mirrored around the
/// middle of the hall.
fn pillar(x: i32, z: i32) -> bool {
    PILLARS
        .iter()
        .any(|&(px, pz)| x.abs() == px && z.abs() == pz)
}

/// What the map holds at `(x, y, z)`.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    if glass_box(x, y, z, 0, BOX_HALF)
        || glass_box(x, y, z, -ROOM_X, ROOM_HALF)
        || glass_box(x, y, z, ROOM_X, ROOM_HALF)
    {
        return Cell::Glass;
    }
    let (ax, az) = (x.abs(), z.abs());
    if ax > HALF_X + 1 || az > HALF_Z + 1 || !(FLOOR_Y..=ROOF_Y).contains(&y) {
        return Cell::Air;
    }
    let edge = ax == HALF_X + 1 || az == HALF_Z + 1;
    if y == ROOF_Y {
        return Cell::Glass;
    }
    if edge {
        return Cell::Wall;
    }
    if y == FLOOR_Y {
        for team in 0..TEAMS.len() {
            if square(x, z, base_x(team), BASE_HALF).is_some() {
                return Cell::Base(team);
            }
        }
        return Cell::Floor;
    }
    if y <= FLOOR_Y + PILLAR_HEIGHT && pillar(x, z) {
        return Cell::Pillar;
    }
    Cell::Air
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    for (cx, half) in [(0, BOX_HALF), (-ROOM_X, ROOM_HALF), (ROOM_X, ROOM_HALF)] {
        if let Some(wall) = square(x, z, cx, half) {
            return Some(if wall { BOX_Y + BOX_WALL } else { BOX_Y });
        }
    }
    (x.abs() <= HALF_X + 1 && z.abs() <= HALF_Z + 1).then_some(ROOF_Y)
}

/// Where the `slot`-th player of `team` appears in its base, its feet: on a grid of nine places
/// two blocks apart, the next ones on the same places again.
pub fn base_spawn(team: usize, slot: usize) -> [f32; 3] {
    let slot = slot % 9;
    let dx = (slot % 3) as i32 * 2 - 2;
    let dz = (slot / 3) as i32 * 2 - 2;
    [
        (base_x(team) + dx) as f32 + 0.5,
        FLOOR_Y as f32 + 1.0,
        dz as f32 + 0.5,
    ]
}

/// Where the dead of `team` come back to life and wait to go back to their base, their feet.
pub fn room_spawn(team: usize) -> [f32; 3] {
    [room_x(team) as f32 + 0.5, BOX_Y as f32 + 1.0, 0.5]
}

/// The team an elimination of a player of `victim` by a player of `killer` scores for: the
/// killer's, unless they are the same team (or the killer has none).
pub fn scorer(victim: Option<usize>, killer: Option<usize>) -> Option<usize> {
    killer.filter(|&killer| Some(killer) != victim && killer < TEAMS.len())
}

/// The ticks of the round left at `elapsed`.
pub fn time_left(elapsed: u64) -> u64 {
    TIME_LIMIT_TICKS.saturating_sub(elapsed)
}

/// Whether the round is over: a team reached `TARGET`, the time is up, or a team has no player
/// left (`alive`, per team).
pub fn is_over(scores: [i64; 2], elapsed: u64, alive: [usize; 2]) -> bool {
    scores.iter().any(|&score| score >= TARGET) || elapsed >= TIME_LIMIT_TICKS || alive.contains(&0)
}

/// How a round ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// This team won.
    Winner(usize),
    /// The scores are equal at the end of the time: no one won, both teams share the first
    /// place.
    Draw,
}

/// Who won a round over, with `scores` and `alive` players per team: a team left alone wins,
/// whatever the scores (the other gave up); else the best score; equal scores are a draw.
pub fn verdict(scores: [i64; 2], alive: [usize; 2]) -> Verdict {
    match alive {
        [0, n] if n > 0 => return Verdict::Winner(1),
        [n, 0] if n > 0 => return Verdict::Winner(0),
        _ => {}
    }
    match scores[0].cmp(&scores[1]) {
        std::cmp::Ordering::Greater => Verdict::Winner(0),
        std::cmp::Ordering::Less => Verdict::Winner(1),
        std::cmp::Ordering::Equal => Verdict::Draw,
    }
}

/// `ticks` as `m:ss`, rounded up to the second.
pub fn clock(ticks: u64) -> String {
    let seconds = ticks.div_ceil(TICKS_PER_SECOND);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The eliminations and deaths of a player of the round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub kills: u32,
    pub deaths: u32,
}

/// Who looks at a side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewer {
    /// A player of this team, with its tally.
    Player(usize, Tally),
    /// One who came late, or left its team.
    Spectating,
}

/// The side panel of the round: the time left, the score of each team, the best players
/// (`best`: names and eliminations, the best first) and the viewer's team and tally.
pub fn sidebar(
    elapsed: u64,
    scores: [i64; 2],
    best: &[(String, u32)],
    viewer: Viewer,
) -> Vec<String> {
    let mut lines = vec![
        format!("Time left: {}", clock(time_left(elapsed))),
        String::new(),
    ];
    for (team, name) in TEAMS.iter().enumerate() {
        lines.push(format!("{name}: {}", scores[team]));
    }
    lines.push(format!("First to {TARGET} wins"));
    if !best.is_empty() {
        lines.push(String::new());
        for (name, kills) in best.iter().take(3) {
            lines.push(format!("{name}: {kills}"));
        }
    }
    lines.push(String::new());
    match viewer {
        Viewer::Player(team, tally) => {
            lines.push(format!("Team: {}", TEAMS[team]));
            lines.push(format!(
                "Eliminations: {}  Deaths: {}",
                tally.kills, tally.deaths
            ));
        }
        Viewer::Spectating => lines.push("Spectating".to_string()),
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_hall_with_a_base_at_each_end() {
        assert_eq!(cell(0, FLOOR_Y, 0), Cell::Floor);
        assert_eq!(cell(-BASE_X, FLOOR_Y, 0), Cell::Base(0));
        assert_eq!(cell(BASE_X, FLOOR_Y, 0), Cell::Base(1));
        assert_eq!(cell(BASE_X + BASE_HALF, FLOOR_Y, BASE_HALF), Cell::Base(1));
        assert_eq!(cell(BASE_X - BASE_HALF - 1, FLOOR_Y, 0), Cell::Floor);
        assert_eq!(cell(0, FLOOR_Y + 1, 0), Cell::Air);
        // walled all around up to the roof, which covers the walls too
        for y in FLOOR_Y + 1..ROOF_Y {
            assert_eq!(cell(HALF_X + 1, y, 0), Cell::Wall, "{y}");
            assert_eq!(cell(-HALF_X - 1, y, 5), Cell::Wall, "{y}");
            assert_eq!(cell(3, y, HALF_Z + 1), Cell::Wall, "{y}");
            assert_eq!(cell(3, y, -HALF_Z - 1), Cell::Wall, "{y}");
        }
        assert_eq!(cell(0, ROOF_Y, 0), Cell::Glass);
        assert_eq!(cell(HALF_X + 1, ROOF_Y, HALF_Z + 1), Cell::Glass);
        assert_eq!(cell(HALF_X + 2, FLOOR_Y + 1, 0), Cell::Air);
        assert_eq!(cell(0, FLOOR_Y - 1, 0), Cell::Air, "the void below");
        assert_eq!(cell(8, FLOOR_Y + 1, 6), Cell::Pillar);
        assert_eq!(cell(8, FLOOR_Y + PILLAR_HEIGHT + 1, 6), Cell::Air);
        const { assert!(ROOF_Y < BOX_Y - 2, "the boxes are over the roof") };
    }

    #[test]
    fn the_hall_is_the_same_seen_from_either_base() {
        let ([x0, y0, z0], [x1, y1, z1]) = REGION;
        for x in x0..=x1 {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    let mirrored = match cell(-x, y, z) {
                        Cell::Base(team) => Cell::Base(1 - team),
                        other => other,
                    };
                    assert_eq!(cell(x, y, z), mirrored, "({x}, {y}, {z})");
                    assert_eq!(cell(x, y, z), cell(x, y, -z), "({x}, {y}, {z})");
                }
            }
        }
    }

    #[test]
    fn the_map_fits_its_region() {
        let ([x0, y0, z0], [x1, y1, z1]) = REGION;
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
        assert_eq!(surface(0, 0), Some(BOX_Y));
        assert_eq!(surface(ROOM_X + ROOM_HALF, 0), Some(BOX_Y + BOX_WALL));
        assert_eq!(surface(20, 10), Some(ROOF_Y));
        assert_eq!(surface(HALF_X + 2, 0), None);
    }

    #[test]
    fn the_spawns_stand_on_the_map() {
        let stands_on = |[x, y, z]: [f32; 3], under: Cell| {
            let (bx, by, bz) = (x.floor() as i32, y as i32, z.floor() as i32);
            assert_eq!(cell(bx, by - 1, bz), under, "({x}, {y}, {z})");
            assert_eq!(cell(bx, by, bz), Cell::Air, "({x}, {y}, {z})");
            assert_eq!(cell(bx, by + 1, bz), Cell::Air, "({x}, {y}, {z})");
        };
        stands_on(WAITING_SPAWN, Cell::Glass);
        for team in 0..2 {
            stands_on(room_spawn(team), Cell::Glass);
            let mut places = Vec::new();
            for slot in 0..9 {
                let at = base_spawn(team, slot);
                stands_on(at, Cell::Base(team));
                places.push((at[0] as i32, at[2] as i32));
            }
            places.sort();
            places.dedup();
            assert_eq!(places.len(), 9, "each its place");
            assert_eq!(base_spawn(team, 9), base_spawn(team, 0));
        }
        // no fist reaches from a room to the box or to the other room
        let gap = ROOM_X - ROOM_HALF - BOX_HALF;
        assert!(gap >= 5, "{gap}");
    }

    #[test]
    fn an_elimination_scores_for_the_other_team_only() {
        assert_eq!(scorer(Some(0), Some(1)), Some(1));
        assert_eq!(scorer(Some(1), Some(0)), Some(0));
        assert_eq!(scorer(Some(0), Some(0)), None, "no friendly fire");
        assert_eq!(scorer(Some(0), None), None, "no killer");
    }

    #[test]
    fn the_round_ends_at_twenty_or_at_the_time() {
        assert!(!is_over([19, 12], 0, [2, 2]));
        assert!(is_over([20, 12], 0, [2, 2]));
        assert!(is_over([3, 20], 0, [2, 2]));
        assert!(!is_over([3, 4], TIME_LIMIT_TICKS - 1, [2, 2]));
        assert!(is_over([3, 4], TIME_LIMIT_TICKS, [2, 2]));
        assert!(is_over([3, 4], 10, [0, 2]), "a team left");
        assert_eq!(verdict([20, 12], [2, 2]), Verdict::Winner(0));
        assert_eq!(verdict([3, 4], [2, 2]), Verdict::Winner(1));
        assert_eq!(verdict([4, 4], [2, 2]), Verdict::Draw);
        assert_eq!(verdict([9, 4], [0, 2]), Verdict::Winner(1), "gave up");
        assert_eq!(time_left(TIME_LIMIT_TICKS + 5), 0);
        assert_eq!(clock(TIME_LIMIT_TICKS), "5:00");
        assert_eq!(clock(19), "0:01");
    }

    #[test]
    fn the_side_panel_shows_the_scores() {
        let best = vec![("ann".to_string(), 5), ("bob".to_string(), 3)];
        let tally = Tally {
            kills: 5,
            deaths: 1,
        };
        let lines = sidebar(20 * 65, [7, 4], &best, Viewer::Player(0, tally));
        assert_eq!(
            lines,
            [
                "Time left: 3:55",
                "",
                "Red: 7",
                "Blue: 4",
                "First to 20 wins",
                "",
                "ann: 5",
                "bob: 3",
                "",
                "Team: Red",
                "Eliminations: 5  Deaths: 1",
            ]
        );
        assert!(lines.len() <= 15 && lines.iter().all(|line| line.len() <= 40));
        let lines = sidebar(0, [0, 0], &[], Viewer::Spectating);
        assert_eq!(lines.last().unwrap(), "Spectating");
    }
}
