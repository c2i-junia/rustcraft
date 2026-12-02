//! The map of Breaking Ground and its rules of play, shared by its worldgen and its gameplay:
//! three floors of snow over the void, the glass box the players wait and watch from above them,
//! where the round puts them, when one is out, and which snow crumbles under whom.
//!
//! A plain library with no import of the game, tested natively.

/// The heights of the floors of snow, the top one first: one block thick, over the void.
pub const FLOORS: [i32; 3] = [50, 38, 26];
/// The radius of the disks of snow, in blocks around the column `(0, 0)`.
pub const FLOOR_RADIUS: i32 = 14;
/// The height of the glass floor of the box the players wait and watch from: the block a new
/// player of a void world stands on (the server's `VOID_SPAWN_HEIGHT`).
pub const BOX_Y: i32 = 64;
/// The half side of the box: its floor spans `-BOX_HALF..=BOX_HALF` on x and z.
pub const BOX_HALF: i32 = 4;
/// The height of the walls of the box, over its floor.
pub const BOX_WALL: i32 = 2;

/// Where the players wait for the round, their feet: on the floor of the box.
pub const WAITING_SPAWN: [f32; 3] = [0.5, BOX_Y as f32 + 1.0, 0.5];
/// Where the players out of the round watch it: the box, over the floors.
pub const SPECTATOR_SPAWN: [f32; 3] = WAITING_SPAWN;
/// The radius of the ring the players start on, on the top floor.
pub const START_RING: f32 = 8.0;
/// A player whose body (its centre) is under this height fell below the last floor: it is out.
pub const ELIMINATION_Y: f32 = FLOORS[2] as f32 - 6.0;

/// The ticks of the round before the snow starts to crumble under the players' feet.
pub const GRACE_TICKS: u64 = 5 * 20;
/// The ticks a block of snow lasts once a player stood on it.
pub const CRUMBLE_TICKS: u64 = 20;

/// The height of a player's body, and its width: the server's `PLAYER_HEIGHT` and
/// `PLAYER_WIDTH`.
const PLAYER_HEIGHT: f32 = 1.8;
const PLAYER_WIDTH: f32 = 0.8;

/// What the map holds in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Nothing: the map leaves the void as it is.
    Air,
    Snow,
    Glass,
}

/// The box of blocks the map fills, corners included: the worldgen's region.
pub const REGION: ([i32; 3], [i32; 3]) = (
    [-FLOOR_RADIUS - 1, FLOORS[2], -FLOOR_RADIUS - 1],
    [FLOOR_RADIUS + 1, BOX_Y + BOX_WALL, FLOOR_RADIUS + 1],
);

/// Whether the column `(x, z)` is on the disk of a floor.
pub fn on_disk(x: i32, z: i32) -> bool {
    x * x + z * z <= FLOOR_RADIUS * FLOOR_RADIUS + FLOOR_RADIUS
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
    if FLOORS.contains(&y) && on_disk(x, z) {
        return Cell::Snow;
    }
    Cell::Air
}

/// The highest block of the column `(x, z)`, if the map puts one there.
pub fn surface(x: i32, z: i32) -> Option<i32> {
    if x.abs() <= BOX_HALF && z.abs() <= BOX_HALF {
        let wall = x.abs() == BOX_HALF || z.abs() == BOX_HALF;
        return Some(if wall { BOX_Y + BOX_WALL } else { BOX_Y });
    }
    on_disk(x, z).then_some(FLOORS[0])
}

/// Every cell of snow the map lays, floor by floor: what a new round puts back.
pub fn snow_cells() -> impl Iterator<Item = [i32; 3]> {
    FLOORS.into_iter().flat_map(|y| {
        (-FLOOR_RADIUS..=FLOOR_RADIUS).flat_map(move |x| {
            (-FLOOR_RADIUS..=FLOOR_RADIUS)
                .filter(move |&z| on_disk(x, z))
                .map(move |z| [x, y, z])
        })
    })
}

/// Where the `count` players of a round start, their feet: spread on a ring of the top floor,
/// each in the middle of a block.
pub fn start_positions(count: usize) -> Vec<[f32; 3]> {
    (0..count)
        .map(|i| {
            let angle = i as f32 / count.max(1) as f32 * std::f32::consts::TAU;
            let x = (START_RING * angle.cos()).floor() + 0.5;
            let z = (START_RING * angle.sin()).floor() + 0.5;
            [x, FLOORS[0] as f32 + 1.0, z]
        })
        .collect()
}

/// The cells right under the feet of a player whose body's centre is `at`: those its feet
/// overlap, one to four.
pub fn cells_under(at: [f32; 3]) -> Vec<[i32; 3]> {
    let feet = at[1] - PLAYER_HEIGHT / 2.0;
    let y = (feet - 0.05).floor() as i32;
    let half = PLAYER_WIDTH / 2.0 - 0.05;
    let mut cells = Vec::with_capacity(4);
    for dx in [-half, half] {
        for dz in [-half, half] {
            let cell = [(at[0] + dx).floor() as i32, y, (at[2] + dz).floor() as i32];
            if !cells.contains(&cell) {
                cells.push(cell);
            }
        }
    }
    cells
}

/// The floor a player whose body's centre is `at` is on or above, 1 for the top one; none
/// under the last one.
pub fn floor_of(at: [f32; 3]) -> Option<usize> {
    let feet = at[1] - PLAYER_HEIGHT / 2.0;
    FLOORS
        .iter()
        .position(|&floor| feet >= floor as f32)
        .map(|index| index + 1)
}

/// Whether a player whose body's centre is `at` fell below the last floor.
pub fn is_out(at: [f32; 3]) -> bool {
    at[1] < ELIMINATION_Y
}

/// The side panel of the round: the time, the players in the game and their names, and the
/// floor of the viewer, or that it watches. `alive` holds the names of those not out.
pub fn sidebar(seconds: u64, alive: &[String], total: usize, viewer: Viewer) -> Vec<String> {
    let mut lines = vec![
        format!("Time: {}:{:02}", seconds / 60, seconds % 60),
        format!("In the game: {}/{total}", alive.len()),
        String::new(),
    ];
    // 15 lines at most: the names that fit, then how many more
    const NAMES: usize = 9;
    if alive.len() <= NAMES {
        lines.extend(alive.iter().cloned());
    } else {
        lines.extend(alive[..NAMES - 1].iter().cloned());
        lines.push(format!("and {} more", alive.len() - (NAMES - 1)));
    }
    lines.push(String::new());
    lines.push(match viewer {
        Viewer::On(Some(floor)) => format!("Floor {floor}/{}", FLOORS.len()),
        Viewer::On(None) => "Falling!".to_string(),
        Viewer::Spectating => "Spectating".to_string(),
    });
    lines
}

/// Who looks at a side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewer {
    /// A player in the game, on this floor (`floor_of`).
    On(Option<usize>),
    /// A player out, or who came late.
    Spectating,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_floors_of_snow_under_a_glass_box() {
        for &y in &FLOORS {
            assert_eq!(cell(0, y, 0), Cell::Snow);
            assert_eq!(cell(FLOOR_RADIUS, y, 0), Cell::Snow);
            assert_eq!(cell(FLOOR_RADIUS + 1, y, 0), Cell::Air);
            assert_eq!(cell(FLOOR_RADIUS, y, FLOOR_RADIUS), Cell::Air, "a disk");
            assert_eq!(cell(0, y + 1, 0), Cell::Air);
        }
        assert!(FLOORS.windows(2).all(|pair| pair[0] - pair[1] >= 10));
        assert_eq!(cell(0, BOX_Y, 0), Cell::Glass);
        assert_eq!(cell(BOX_HALF, BOX_Y + 1, 0), Cell::Glass, "a wall");
        assert_eq!(cell(0, BOX_Y + 1, 0), Cell::Air);
        assert_eq!(cell(BOX_HALF, BOX_Y + BOX_WALL + 1, 0), Cell::Air);
        assert_eq!(cell(0, FLOORS[2] - 1, 0), Cell::Air);
        assert_eq!(surface(0, 0), Some(BOX_Y));
        assert_eq!(surface(10, 0), Some(FLOORS[0]));
        assert_eq!(surface(20, 0), None);
    }

    #[test]
    fn the_snow_cells_are_every_cell_of_snow() {
        let ([x0, y0, z0], [x1, y1, z1]) = REGION;
        let mut snow = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if cell(x, y, z) == Cell::Snow {
                        snow.push([x, y, z]);
                    }
                }
            }
        }
        let mut cells: Vec<[i32; 3]> = snow_cells().collect();
        cells.sort_by_key(|&[x, y, z]| (y, x, z));
        assert_eq!(cells, snow);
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
    }

    #[test]
    fn the_spawns_stand_on_the_map() {
        let [x, y, z] = WAITING_SPAWN;
        assert_eq!(cell(x as i32, y as i32 - 1, z as i32), Cell::Glass);
        assert_eq!(SPECTATOR_SPAWN, WAITING_SPAWN);
        for count in 1..=12 {
            let starts = start_positions(count);
            assert_eq!(starts.len(), count);
            for [x, y, z] in starts {
                let (bx, by, bz) = (x.floor() as i32, y as i32 - 1, z.floor() as i32);
                assert_eq!(by, FLOORS[0]);
                assert_eq!(cell(bx, by, bz), Cell::Snow, "{count}: ({x}, {z})");
                assert!(
                    bx.abs() > BOX_HALF || bz.abs() > BOX_HALF,
                    "not under the box"
                );
            }
        }
        let twelve = start_positions(12);
        for (i, a) in twelve.iter().enumerate() {
            for b in &twelve[i + 1..] {
                assert!(
                    (a[0] - b[0]).abs() + (a[2] - b[2]).abs() >= 2.0,
                    "{a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn the_cells_under_a_player_are_those_its_feet_cover() {
        let centre = |x: f32, feet: f32, z: f32| [x, feet + PLAYER_HEIGHT / 2.0, z];
        assert_eq!(cells_under(centre(0.5, 51.0, 0.5)), vec![[0, 50, 0]]);
        let mut edge = cells_under(centre(1.0, 51.0, -3.0));
        edge.sort();
        assert_eq!(
            edge,
            vec![[0, 50, -4], [0, 50, -3], [1, 50, -4], [1, 50, -3]]
        );
    }

    #[test]
    fn a_player_is_on_a_floor_until_it_falls_below_the_last() {
        let centre = |feet: f32| [0.5, feet + PLAYER_HEIGHT / 2.0, 0.5];
        assert_eq!(floor_of(centre(51.0)), Some(1));
        assert_eq!(floor_of(centre(45.0)), Some(2));
        assert_eq!(floor_of(centre(27.0)), Some(3));
        assert_eq!(floor_of(centre(20.0)), None);
        assert!(!is_out(centre(27.0)));
        assert!(!is_out(centre(ELIMINATION_Y)));
        assert!(is_out(centre(ELIMINATION_Y - 1.0)));
    }

    #[test]
    fn the_side_panel_lists_the_players_in_the_game() {
        let names: Vec<String> = ["Ann", "Bob"].map(String::from).to_vec();
        assert_eq!(
            sidebar(65, &names, 3, Viewer::On(Some(2))),
            [
                "Time: 1:05",
                "In the game: 2/3",
                "",
                "Ann",
                "Bob",
                "",
                "Floor 2/3"
            ]
        );
        let many: Vec<String> = (0..12).map(|i| format!("P{i}")).collect();
        let lines = sidebar(0, &many, 12, Viewer::Spectating);
        assert!(lines.len() <= 15, "{lines:?}");
        assert!(lines.contains(&"and 4 more".to_string()), "{lines:?}");
        assert_eq!(lines.last().unwrap(), "Spectating");
    }
}
