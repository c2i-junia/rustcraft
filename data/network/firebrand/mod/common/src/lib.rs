//! The map of Firebrand and its rules, shared by its worldgen and its gameplay: a disk of blocks
//! floating over the void, cut into sides by a line of void that nobody may cross (two sides,
//! Braise west and Givre east, or three for three players), with the pad at its centre where
//! the arrows wait; the border that closes in, a ring at a time; the glass gallery south of it,
//! where the players wait and those out watch; and the scores, the ranking and the side panel.
//!
//! The geometry works around the centre of the cell `(0, 0)`: a cell `(x, z)` has its centre at
//! `(x, z)` from it, and a point of the world `(x, z)` is at `(x - 0.5, z - 0.5)` (`rel`).
//!
//! A plain library with no import of the game, tested natively: its tests check that the line
//! keeps the players of two sides out of reach of each other's blows, and that each of them can
//! reach the pad.

use serde::{Deserialize, Serialize};

/// The height of the field's top, the block the players stand on: the height a new player of a
/// void world stands at (the server's `VOID_SPAWN_HEIGHT`).
pub const FLOOR_Y: i32 = 64;
/// The radius of the widest field, which the worldgen lays; the game lays the field of its
/// players at each round (`start_radius`).
pub const MAX_RADIUS: i32 = 12;
/// The border closes in down to this radius, and no further.
pub const MIN_RADIUS: i32 = 5;
/// The cells whose centre is this close to a line between two sides, or to the centre, are the
/// line: void.
pub const BAND: f32 = 1.0;
/// How close to the line the centre of a player may come: the edge of the line (1.5 from its
/// middle) and half a player's width. Two players of two sides are then at least twice this
/// apart, beyond the reach of a blow (3 blocks from the eyes to the other's box).
pub const LINE_KEEP: f32 = 1.9;
/// How close to the centre, on the level, the centre of a player must come to take an arrow from
/// the pad.
pub const PICKUP_RADIUS: f32 = 2.4;

/// The centre of the glass gallery, on z: south of the field, out of the arrows' way.
pub const GALLERY_Z: i32 = MAX_RADIUS + 7;
/// The half side of the gallery's floor.
pub const GALLERY_HALF: i32 = 4;
/// The height of the gallery's floor, over the field's, to see it from above.
pub const GALLERY_Y: i32 = FLOOR_Y + 4;
/// The height of the gallery's walls, over its floor.
pub const GALLERY_WALL: i32 = 2;
/// Where the players wait for the game, and those out of a round watch from: their feet, in the
/// gallery.
pub const WAITING_SPAWN: [f32; 3] = [0.5, (GALLERY_Y + 1) as f32, GALLERY_Z as f32 + 0.5];

/// Feet under this height fell off the field: the player is out of the round.
pub const FALL_Y: f32 = (FLOOR_Y - 6) as f32;
/// The height of a player's box (`shared::players::PLAYER_HEIGHT`).
pub const PLAYER_HEIGHT: f32 = 1.8;

/// The arrows in play in a round: in the hands, in flight, stuck in the field, or on the pad.
pub const ARROWS: u32 = 2;
/// The seconds an arrow lost to the void takes to come back to the pad.
pub const REDROP_SECS: u64 = 4;
/// The rounds a side must win to take the game, and the rounds a game lasts at most.
pub const WINS_NEEDED: u32 = 3;
pub const MAX_ROUNDS: u32 = 5;
/// The seconds between the start of a round and the arrows on the pad, and between two rounds.
pub const READY_SECS: u64 = 3;
pub const BETWEEN_SECS: u64 = 5;
/// The longest a round lasts: nobody wins it then.
pub const ROUND_CAP_SECS: u64 = 120;
/// The seconds of a round before the border first closes in, between two steps of it, and the
/// warning before each step (its ring turns red).
pub const GRACE_SECS: u64 = 15;
pub const SHRINK_EVERY_SECS: u64 = 8;
pub const WARN_SECS: u64 = 3;

const TICKS_PER_SECOND: u64 = 20;

/// The blocks of the map: the sides' (Braise orange, Givre cyan, gold for a third), the pad
/// with arrows on it and without, a ring about to go, and the gallery.
pub const SIDE_BLOCKS: [&str; 3] = ["orange_concrete", "light_blue_concrete", "yellow_concrete"];
pub const PAD_LOADED_BLOCK: &str = "gold_block";
pub const PAD_EMPTY_BLOCK: &str = "gray_concrete";
pub const WARN_BLOCK: &str = "red_concrete";

/// The colour tags of the sides in the side panel and the action bar.
pub const SIDE_TAGS: [&str; 3] = ["{ember}", "{frost}", "{gold}"];
/// The names of the two sides of a duel or of two teams.
pub const SIDE_NAMES: [&str; 2] = ["Braise", "Givre"];

/// The game, by its players at the start: two, a duel, Braise against Givre; three, each for
/// themselves, on three sides (two against one would not be fair); four, two teams of two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Duel,
    Melee,
    Teams,
}

impl Mode {
    pub fn of(players: usize) -> Mode {
        match players {
            3 => Mode::Melee,
            4.. => Mode::Teams,
            _ => Mode::Duel,
        }
    }

    /// The sides of the field.
    pub fn sides(self) -> usize {
        match self {
            Mode::Melee => 3,
            _ => 2,
        }
    }

    /// The side of the player `index`, in the order of the start.
    pub fn side_of(self, index: usize) -> usize {
        index % self.sides()
    }
}

/// The radius of the field for `players` at the start of a round.
pub fn start_radius(players: usize) -> i32 {
    match players {
        0..=2 => 10,
        3 => 11,
        _ => MAX_RADIUS,
    }
}

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    /// The field of a side.
    Side(usize),
    /// The pad at the centre, where the arrows wait.
    Pad,
    /// The floor and the walls of the gallery.
    Glass,
}

/// A point of the world `(x, z)` from the centre of the field.
pub fn rel(x: f32, z: f32) -> [f32; 2] {
    [x - 0.5, z - 0.5]
}

/// Whether the cell `(x, z)` is on the disk of `radius`.
pub fn in_disk(x: i32, z: i32, radius: i32) -> bool {
    x * x + z * z <= radius * radius + radius
}

/// The angle, in degrees, of the line between side `k - 1` and side `k` of `sides`: they go
/// round counterclockwise from +z, so that two sides are Braise west and Givre east.
fn line_angle(k: usize, sides: usize) -> f32 {
    90.0 + k as f32 * 360.0 / sides as f32
}

/// The distance from `p` to the half line from the centre at `degrees`.
fn distance_to_ray(p: [f32; 2], degrees: f32) -> f32 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let along = p[0] * cos + p[1] * sin;
    if along <= 0.0 {
        (p[0] * p[0] + p[1] * p[1]).sqrt()
    } else {
        let (dx, dz) = (p[0] - along * cos, p[1] - along * sin);
        (dx * dx + dz * dz).sqrt()
    }
}

/// Whether the cell `(x, z)` is on the line between the sides, or at the centre.
pub fn on_line(x: i32, z: i32, sides: usize) -> bool {
    let p = [x as f32, z as f32];
    x * x + z * z <= 2
        || (0..sides).any(|k| distance_to_ray(p, line_angle(k, sides)) <= BAND + 1e-3)
}

/// The side of `sides` a point `p` (`rel`) is in.
pub fn side_at(p: [f32; 2], sides: usize) -> usize {
    let angle = p[1].atan2(p[0]).to_degrees();
    let span = 360.0 / sides as f32;
    ((angle - 90.0).rem_euclid(360.0) / span) as usize % sides
}

/// What the field of `sides` and `radius` holds at `(x, FLOOR_Y, z)`.
pub fn field(x: i32, z: i32, sides: usize, radius: i32) -> Cell {
    if x == 0 && z == 0 {
        Cell::Pad
    } else if !in_disk(x, z, radius) || on_line(x, z, sides) {
        Cell::Air
    } else {
        Cell::Side(side_at([x as f32, z as f32], sides))
    }
}

/// What the map, as the worldgen lays it, holds at `(x, y, z)`: the widest field of two sides
/// and the gallery.
pub fn cell(x: i32, y: i32, z: i32) -> Cell {
    let (gx, gz) = (x.abs(), (z - GALLERY_Z).abs());
    if gx <= GALLERY_HALF && gz <= GALLERY_HALF {
        let wall = gx == GALLERY_HALF || gz == GALLERY_HALF;
        if y == GALLERY_Y || (wall && y > GALLERY_Y && y <= GALLERY_Y + GALLERY_WALL) {
            return Cell::Glass;
        }
    }
    if y == FLOOR_Y {
        return field(x, z, 2, MAX_RADIUS);
    }
    Cell::Air
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub fn region() -> ([i32; 3], [i32; 3]) {
    (
        [-MAX_RADIUS, FLOOR_Y, -MAX_RADIUS],
        [
            MAX_RADIUS,
            GALLERY_Y + GALLERY_WALL,
            GALLERY_Z + GALLERY_HALF,
        ],
    )
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    (FLOOR_Y..=GALLERY_Y + GALLERY_WALL)
        .rev()
        .find(|&y| cell(x, y, z) != Cell::Air)
}

/// Whether feet at `feet` fell off the field.
pub fn fallen(feet: [f32; 3]) -> bool {
    feet[1] < FALL_Y
}

/// The normals of the lines that bound `side`, pointing into it.
fn normals(side: usize, sides: usize) -> [[f32; 2]; 2] {
    let (sin_a, cos_a) = line_angle(side, sides).to_radians().sin_cos();
    let (sin_b, cos_b) = line_angle(side + 1, sides).to_radians().sin_cos();
    [[-sin_a, cos_a], [sin_b, -cos_b]]
}

/// Where a player of `side` at `p` (`rel`) is kept: as it is when it is at least `LINE_KEEP`
/// from both lines of its side, else the nearest point that is.
pub fn keep_in_side(p: [f32; 2], side: usize, sides: usize) -> [f32; 2] {
    let lines = normals(side, sides);
    let inside = |q: [f32; 2], n: [f32; 2]| q[0] * n[0] + q[1] * n[1];
    let kept = |q: [f32; 2]| lines.iter().all(|&n| inside(q, n) >= LINE_KEEP - 1e-4);
    if kept(p) {
        return p;
    }
    // onto the line it crossed, when that keeps it off the other
    for n in lines {
        let depth = LINE_KEEP - inside(p, n);
        if depth > 0.0 {
            let q = [p[0] + n[0] * depth, p[1] + n[1] * depth];
            if kept(q) {
                return q;
            }
        }
    }
    // else the corner where both meet
    let [a, b] = lines;
    let det = a[0] * b[1] - a[1] * b[0];
    [
        LINE_KEEP * (b[1] - a[1]) / det,
        LINE_KEEP * (a[0] - b[0]) / det,
    ]
}

/// Where player `index` of the `count` of `side` starts a round of `sides` on a field of
/// `radius`: its feet, in the middle of a cell, and the yaw that looks at the centre (degrees, 0
/// toward -z, 90 toward -x, as `players::teleport_facing` takes it).
pub fn start(
    index: usize,
    count: usize,
    side: usize,
    sides: usize,
    radius: i32,
) -> ([f32; 3], f32) {
    let span = 360.0 / sides as f32;
    let (sin, cos) = (90.0 + (side as f32 + 0.5) * span).to_radians().sin_cos();
    let distance = (radius - 3) as f32;
    let across = (index as f32 - (count.max(1) - 1) as f32 / 2.0) * 3.0;
    let x = (distance * cos - across * sin).round();
    let z = (distance * sin + across * cos).round();
    let yaw = x.atan2(z).to_degrees().rem_euclid(360.0);
    ([x + 0.5, (FLOOR_Y + 1) as f32, z + 0.5], yaw)
}

/// Whether feet at `feet` (in the world) are near enough the pad to take an arrow from it.
pub fn near_pad(feet: [f32; 3]) -> bool {
    let [x, z] = rel(feet[0], feet[2]);
    let level = feet[1] - (FLOOR_Y + 1) as f32;
    x * x + z * z <= PICKUP_RADIUS * PICKUP_RADIUS && (-0.5..=1.5).contains(&level)
}

/// The radius of the field `ticks` into a round that started at `start`: the same through the
/// grace, then a block less every `SHRINK_EVERY_SECS`, down to `MIN_RADIUS`.
pub fn radius_at(start: i32, ticks: u64) -> i32 {
    let grace = GRACE_SECS * TICKS_PER_SECOND;
    if ticks < grace {
        return start;
    }
    let steps = (ticks - grace) / (SHRINK_EVERY_SECS * TICKS_PER_SECOND) + 1;
    (start - steps.min(start as u64) as i32).max(MIN_RADIUS.min(start))
}

/// The radius of the ring about to go, `ticks` into a round that started at `start`: within
/// `WARN_SECS` of the next step of the border.
pub fn closing(start: i32, ticks: u64) -> Option<i32> {
    let now = radius_at(start, ticks);
    (radius_at(start, ticks + WARN_SECS * TICKS_PER_SECOND) < now).then_some(now)
}

/// Whether the cell `(x, z)` is in the ring of `radius`: on its disk, not on the next one in.
pub fn in_ring(x: i32, z: i32, radius: i32) -> bool {
    in_disk(x, z, radius) && !in_disk(x, z, radius - 1)
}

/// The arrows to put back on the pad: those of the `ARROWS` that are neither held, nor in
/// flight or stuck in the field, nor on the pad already.
pub fn missing_arrows(held: u32, flying: u32, on_pad: u32) -> u32 {
    ARROWS.saturating_sub(held + flying + on_pad)
}

/// The side that wins a round whose sides still standing are `standing`, once it is over: the
/// one left, or none when nobody is.
pub fn round_winner(standing: &[bool]) -> Option<usize> {
    match standing.iter().filter(|&&up| up).count() {
        1 => standing.iter().position(|&up| up),
        _ => None,
    }
}

/// Whether a round whose sides still standing are `standing` is over: one side or none left.
pub fn round_over(standing: &[bool]) -> bool {
    standing.iter().filter(|&&up| up).count() <= 1
}

/// Whether the game is over after `played` rounds, the rounds won by each side `wins`: a side
/// won `WINS_NEEDED`, or `MAX_ROUNDS` were played.
pub fn decided(played: u32, wins: &[u32]) -> bool {
    played >= MAX_ROUNDS || wins.iter().any(|&won| won >= WINS_NEEDED)
}

/// The places of the sides by the rounds they won, in the same order: 1 for the most, ties
/// sharing a place.
pub fn placements(wins: &[u32]) -> Vec<u32> {
    wins.iter()
        .map(|won| 1 + wins.iter().filter(|other| *other > won).count() as u32)
        .collect()
}

/// Whether the side of place `placement` among `placements` won the game: first, and alone.
pub fn won(placement: u32, placements: &[u32]) -> bool {
    placement == 1 && placements.iter().filter(|&&p| p == 1).count() == 1
}

/// A player as the side panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub side: usize,
    /// Out of this round.
    pub out: bool,
    /// The players it shot down in the game.
    pub hits: u32,
}

/// The state of the round the side panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    /// The round, 0 for the first.
    pub round: u32,
    /// The rounds won by each side.
    pub wins: Vec<u32>,
    /// The arrows on the pad, and those held.
    pub on_pad: u32,
    pub held: u32,
    pub radius: i32,
    /// Whether a ring is about to go.
    pub closing: bool,
}

/// The side panel: the round, the score of the sides, the arrows, the border, then the players
/// and the viewer's side or place (`None` for a spectator). The colour tags of the sides are
/// not counted in a line's 40 characters.
pub fn sidebar(mode: Mode, panel: &Panel, rows: &[Row], viewer: Option<usize>) -> Vec<String> {
    let mut lines = vec![format!(
        "Round {} - first to {WINS_NEEDED}",
        panel.round + 1
    )];
    if mode != Mode::Melee {
        lines.push(format!(
            "{{ember}}{} {}{{/}} - {{frost}}{} {}",
            SIDE_NAMES[0],
            panel.wins.first().unwrap_or(&0),
            panel.wins.get(1).unwrap_or(&0),
            SIDE_NAMES[1],
        ));
    }
    lines.push(format!(
        "Arrows: {{gold}}{}{{/}} on the pad, {} held",
        panel.on_pad, panel.held
    ));
    lines.push(if panel.closing {
        format!("Border: {} {{red}}closing in!", panel.radius)
    } else {
        format!("Border: {}", panel.radius)
    });
    lines.push(String::new());
    lines.push(match mode {
        Mode::Melee => format!("{:<20}{:>5}{:>5}", "Player", "Wins", "Hits"),
        _ => format!("{:<20}{:>10}", "Player", "Hits"),
    });
    for row in rows.iter().take(4) {
        let name: String = row.name.chars().take(14).collect();
        let tag = SIDE_TAGS[row.side % SIDE_TAGS.len()];
        let mark = if row.out { "{grey}x{/}" } else { " " };
        lines.push(match mode {
            Mode::Melee => {
                let wins = panel.wins.get(row.side).unwrap_or(&0);
                format!("{tag}{name:<18}{{/}} {mark}{wins:>5}{:>5}", row.hits)
            }
            _ => format!("{tag}{name:<18}{{/}} {mark}{:>10}", row.hits),
        });
    }
    lines.push(String::new());
    lines.push(match viewer {
        Some(index) => {
            let side = rows[index].side;
            let tag = SIDE_TAGS[side % SIDE_TAGS.len()];
            match mode {
                Mode::Melee => {
                    let place = placements(&panel.wins)[side];
                    format!("You: {tag}place {place} of {}", rows.len())
                }
                _ => format!("You: {tag}{}", SIDE_NAMES[side % 2]),
            }
        }
        None => "Spectating".to_string(),
    });
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The length of `line` as the client reads it: without its colour tags.
    fn shown(line: &str) -> usize {
        let mut text = line.to_string();
        for tag in [
            "{ember}", "{gold}", "{frost}", "{green}", "{red}", "{grey}", "{white}", "{/}",
        ] {
            text = text.replace(tag, "");
        }
        text.chars().count()
    }

    #[test]
    fn two_sides_split_by_a_line_of_void_with_the_pad_at_its_centre() {
        let r = MAX_RADIUS;
        assert_eq!(field(-5, 0, 2, r), Cell::Side(0), "Braise west");
        assert_eq!(field(5, 3, 2, r), Cell::Side(1), "Givre east");
        assert_eq!(field(0, 0, 2, r), Cell::Pad);
        for x in -1..=1 {
            for z in [-9, -3, 2, 8] {
                assert_eq!(
                    field(x, z, 2, r),
                    Cell::Air,
                    "the line, three wide: ({x}, {z})"
                );
            }
        }
        assert_eq!(field(2, 0, 2, r), Cell::Side(1));
        assert_eq!(field(r, 0, 2, r), Cell::Side(1));
        assert_eq!(field(r + 1, 0, 2, r), Cell::Air, "the void past the border");
        assert_eq!(field(r, r, 2, r), Cell::Air, "a disk");
        assert_eq!(cell(-5, FLOOR_Y, 0), Cell::Side(0));
        assert_eq!(cell(-5, FLOOR_Y + 1, 0), Cell::Air);
        assert_eq!(cell(0, GALLERY_Y, GALLERY_Z), Cell::Glass, "the gallery");
        assert_eq!(cell(GALLERY_HALF, GALLERY_Y + 1, GALLERY_Z), Cell::Glass);
        assert_eq!(cell(0, GALLERY_Y + 1, GALLERY_Z), Cell::Air);
        assert!(
            GALLERY_Z - GALLERY_HALF > MAX_RADIUS + 1,
            "apart from the field"
        );
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(surface(0, GALLERY_Z), Some(GALLERY_Y));
        assert_eq!(surface(-5, 0), Some(FLOOR_Y));
        assert_eq!(surface(0, 5), None);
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
    }

    #[test]
    fn every_side_has_its_share_of_the_field_and_the_line_parts_them() {
        for sides in [2, 3] {
            let mut cells = vec![0; sides];
            for x in -MAX_RADIUS..=MAX_RADIUS {
                for z in -MAX_RADIUS..=MAX_RADIUS {
                    let Cell::Side(side) = field(x, z, sides, MAX_RADIUS) else {
                        continue;
                    };
                    cells[side] += 1;
                    // no cell of another side touches it, by a face or a corner
                    for (dx, dz) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                        if let Cell::Side(other) = field(x + dx, z + dz, sides, MAX_RADIUS) {
                            assert_eq!(other, side, "{sides} sides: ({x}, {z})");
                        }
                    }
                }
            }
            let (least, most) = (cells.iter().min().unwrap(), cells.iter().max().unwrap());
            assert!(most - least <= most / 10, "{sides} sides: {cells:?}");
        }
    }

    #[test]
    fn the_line_keeps_two_sides_out_of_reach_of_each_others_blows() {
        for sides in [2, 3] {
            let mut kept: Vec<(usize, [f32; 2])> = Vec::new();
            for side in 0..sides {
                for x in -12..=12 {
                    for z in -12..=12 {
                        let p = [x as f32 * 0.5, z as f32 * 0.5];
                        let q = keep_in_side(p, side, sides);
                        for n in normals(side, sides) {
                            let inside = q[0] * n[0] + q[1] * n[1];
                            assert!(inside >= LINE_KEEP - 1e-3, "{sides}: {p:?} -> {q:?}");
                        }
                        if side_at(p, sides) == side
                            && (0..sides).all(|k| {
                                distance_to_ray(p, line_angle(k, sides)) >= LINE_KEEP + 0.01
                            })
                        {
                            assert_eq!(q, p, "a player well in its side stays");
                        }
                        kept.push((side, q));
                    }
                }
            }
            // the centres of two players of two sides are at least 3.4 apart: from the eyes of
            // one to the box of the other (0.4 from its centre), more than the 3 of a blow
            let near = kept
                .iter()
                .flat_map(|a| kept.iter().map(move |b| (a, b)))
                .filter(|(a, b)| a.0 != b.0)
                .map(|(a, b)| ((a.1[0] - b.1[0]).powi(2) + (a.1[1] - b.1[1]).powi(2)).sqrt())
                .fold(f32::MAX, f32::min);
            assert!(near >= 3.4 + 0.3, "{sides} sides: {near}");
            // and each side reaches the pad
            for side in 0..sides {
                let [x, z] = keep_in_side([0.0, 0.0], side, sides);
                let feet = [x + 0.5, (FLOOR_Y + 1) as f32, z + 0.5];
                assert!(near_pad(feet), "{sides} sides: side {side} at {feet:?}");
            }
        }
        let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-4;
        assert!(close(keep_in_side([0.3, 4.0], 0, 2), [-LINE_KEEP, 4.0]));
        assert!(close(keep_in_side([-0.3, -4.0], 1, 2), [LINE_KEEP, -4.0]));
        assert!(!near_pad([0.5, 50.0, 0.5]), "fallen under the pad");
    }

    #[test]
    fn the_players_start_on_their_side_facing_the_centre() {
        for players in 2..=4 {
            let mode = Mode::of(players);
            let sides = mode.sides();
            let radius = start_radius(players);
            assert!(radius <= MAX_RADIUS);
            let mut starts = Vec::new();
            for side in 0..sides {
                let members: Vec<usize> =
                    (0..players).filter(|&i| mode.side_of(i) == side).collect();
                for (index, _) in members.iter().enumerate() {
                    let (feet, yaw) = start(index, members.len(), side, sides, radius);
                    let (x, z) = (feet[0].floor() as i32, feet[2].floor() as i32);
                    assert_eq!(feet[1], (FLOOR_Y + 1) as f32);
                    assert_eq!(field(x, z, sides, radius), Cell::Side(side), "{players}");
                    let p = rel(feet[0], feet[2]);
                    assert_eq!(
                        keep_in_side(p, side, sides),
                        p,
                        "{players}: not on the line"
                    );
                    // looking at the centre: yaw 0 looks toward -z, 90 toward -x
                    let (sin, cos) = yaw.to_radians().sin_cos();
                    let len = (p[0] * p[0] + p[1] * p[1]).sqrt();
                    assert!(
                        (-sin * -p[0] + -cos * -p[1]) / len > 0.99,
                        "{players}: {yaw}"
                    );
                    starts.push(feet);
                }
            }
            for (i, a) in starts.iter().enumerate() {
                for b in &starts[i + 1..] {
                    assert!(
                        (a[0] - b[0]).abs() + (a[2] - b[2]).abs() >= 3.0,
                        "{a:?} {b:?}"
                    );
                }
            }
        }
        assert_eq!(Mode::of(2), Mode::Duel);
        assert_eq!(Mode::of(3), Mode::Melee);
        assert_eq!(Mode::of(4), Mode::Teams);
        assert_eq!(
            (0..4).map(|i| Mode::Teams.side_of(i)).collect::<Vec<_>>(),
            [0, 1, 0, 1]
        );
    }

    #[test]
    fn the_border_closes_in_a_ring_at_a_time_after_a_warning() {
        let second = TICKS_PER_SECOND;
        for start in [start_radius(2), start_radius(3), start_radius(4)] {
            assert_eq!(radius_at(start, 0), start);
            assert_eq!(radius_at(start, GRACE_SECS * second - 1), start);
            assert_eq!(radius_at(start, GRACE_SECS * second), start - 1);
            let mut last = start;
            let mut steps = Vec::new();
            for tick in 0..ROUND_CAP_SECS * second {
                let radius = radius_at(start, tick);
                assert!(radius == last || radius == last - 1, "a ring at a time");
                if radius < last {
                    steps.push(tick);
                    let before = tick - WARN_SECS * second;
                    assert_eq!(closing(start, before), Some(last), "warned at {before}");
                    assert_eq!(closing(start, before - 1), None);
                }
                last = radius;
            }
            assert_eq!(
                last, MIN_RADIUS,
                "down to the smallest field before the cap"
            );
            assert_eq!(steps.len() as i32, start - MIN_RADIUS);
            assert!(steps
                .windows(2)
                .all(|w| w[1] - w[0] == SHRINK_EVERY_SECS * second));
            assert_eq!(
                closing(start, 100 * second),
                None,
                "no warning at the smallest"
            );
        }
        assert!(in_ring(10, 0, 10));
        assert!(!in_ring(9, 0, 10));
        assert!(in_ring(7, 7, 10));
        // a ring is whole: every cell of the disk is in the ring of its radius
        for x in -10..=10 {
            for z in -10..=10 {
                let rings = (1..=10).filter(|&r| in_ring(x, z, r)).count();
                assert_eq!(rings, usize::from(in_disk(x, z, 10) && (x, z) != (0, 0)));
            }
        }
    }

    #[test]
    fn two_arrows_in_play_and_three_rounds_won_take_the_game() {
        assert_eq!(missing_arrows(0, 0, 0), 2);
        assert_eq!(missing_arrows(1, 0, 0), 1);
        assert_eq!(missing_arrows(0, 1, 1), 0);
        assert_eq!(
            missing_arrows(3, 0, 0),
            0,
            "an arrow too many takes nothing away"
        );
        assert_eq!(round_winner(&[true, false]), Some(0));
        assert_eq!(round_winner(&[false, false, true]), Some(2));
        assert_eq!(round_winner(&[false, false]), None);
        assert!(!round_over(&[true, true]));
        assert!(round_over(&[false, true]));
        assert!(!round_over(&[true, false, true]));
        assert!(!decided(4, &[2, 2]));
        assert!(decided(3, &[3, 0]));
        assert!(decided(5, &[2, 2]), "five rounds at most");
        assert!(!decided(4, &[2, 1, 1]));
        assert_eq!(placements(&[3, 1]), [1, 2]);
        assert_eq!(placements(&[1, 2, 2]), [3, 1, 1]);
        assert!(won(1, &placements(&[3, 1])));
        assert!(!won(1, &placements(&[2, 2])), "a draw is no one's victory");
    }

    #[test]
    fn the_side_panel_shows_the_score_the_arrows_and_the_border() {
        let row = |name: &str, side, out, hits| Row {
            name: name.into(),
            side,
            out,
            hits,
        };
        let panel = Panel {
            round: 2,
            wins: vec![1, 1],
            on_pad: 1,
            held: 1,
            radius: 8,
            closing: true,
        };
        let rows = [row("Ann", 0, false, 1), row("Bob", 1, true, 1)];
        let lines = sidebar(Mode::Duel, &panel, &rows, Some(1));
        assert_eq!(
            lines,
            [
                "Round 3 - first to 3",
                "{ember}Braise 1{/} - {frost}1 Givre",
                "Arrows: {gold}1{/} on the pad, 1 held",
                "Border: 8 {red}closing in!",
                "",
                "Player                    Hits",
                "{ember}Ann               {/}           1",
                "{frost}Bob               {/} {grey}x{/}         1",
                "",
                "You: {frost}Givre",
            ]
        );
        let many: Vec<Row> = (0..3)
            .map(|i| row(&format!("a_very_long_player_name_{i}"), i, i == 0, 9))
            .collect();
        let panel = Panel {
            wins: vec![2, 0, 1],
            closing: false,
            ..panel
        };
        let lines = sidebar(Mode::Melee, &panel, &many, Some(2));
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(lines.iter().all(|line| shown(line) <= 40), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "You: {gold}place 2 of 3");
        assert_eq!(
            sidebar(Mode::Teams, &panel, &many, None).last().unwrap(),
            "Spectating"
        );
    }
}
