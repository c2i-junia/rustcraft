use std::collections::{HashSet, VecDeque};

use super::*;

/// Whether a player's box would collide in the cell: everything the map lays is a full block.
fn solid(x: i32, y: i32, z: i32) -> bool {
    cell(x, y, z) != Cell::Air
}

/// The cells a box `[min, max)` overlaps.
fn cells_of(min: [f32; 3], max: [f32; 3]) -> Vec<[i32; 3]> {
    let lo = min.map(|v| v.floor() as i32);
    let hi = max.map(|v| (v - 1e-4).floor() as i32);
    let mut cells = Vec::new();
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                cells.push([x, y, z]);
            }
        }
    }
    cells
}

/// The box of a player standing with its feet at `feet`.
fn standing_box(feet: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let half = PLAYER_WIDTH / 2.0;
    (
        [feet[0] - half, feet[1], feet[2] - half],
        [feet[0] + half, feet[1] + PLAYER_HEIGHT, feet[2] + half],
    )
}

#[test]
fn the_room_is_closed_air_inside_never_reaches_out() {
    // flood the air from the middle of the room: it never leaves the walls' box
    let start = CENTRE.map(|v| v.floor() as i32);
    let start = (0..)
        .map(|up| [start[0] - 5, start[1] + up, start[2] - 5])
        .find(|&[x, y, z]| !solid(x, y, z))
        .unwrap();
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some([x, y, z]) = queue.pop_front() {
        assert!(
            inside(x, y, z),
            "the air of the room leaks at ({x}, {y}, {z})"
        );
        for [dx, dy, dz] in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            let next = [x + dx, y + dy, z + dz];
            if !solid(next[0], next[1], next[2]) && seen.insert(next) {
                queue.push_back(next);
            }
        }
    }
    // and it is most of the room: the cover floats in it, it does not fill it
    let room = (2 * HALF).pow(3) as usize;
    assert!(seen.len() > room * 9 / 10, "{} of {room}", seen.len());
}

#[test]
fn every_wall_is_whole_and_lit_and_the_sides_walls_face_each_other() {
    let mut lamps = [0; 6];
    for a in -HALF - 1..=HALF {
        for b in -HALF - 1..=HALF {
            let h = INNER_LOW + HALF + a;
            let faces = [
                cell(-HALF - 1, h, b),
                cell(HALF, h, b),
                cell(a, h, -HALF - 1),
                cell(a, h, HALF),
                cell(a, BOTTOM_Y, b),
                cell(a, TOP_Y, b),
            ];
            for (face, found) in faces.into_iter().enumerate() {
                assert_ne!(found, Cell::Air, "a hole in the wall {face} at ({a}, {b})");
                lamps[face] += usize::from(found == Cell::Lamp);
            }
        }
    }
    assert!(lamps.iter().all(|&n| n > 0), "{lamps:?}");
    // Braise's colour on the west wall, Givre's on the east one, nowhere else
    let sides = |x: i32| {
        (INNER_LOW..=INNER_HIGH)
            .flat_map(|y| (-HALF..HALF).map(move |z| (y, z)))
            .filter_map(|(y, z)| match cell(x, y, z) {
                Cell::Side(side) => Some(side),
                _ => None,
            })
            .collect::<HashSet<_>>()
    };
    assert_eq!(sides(-HALF - 1), HashSet::from([0]));
    assert_eq!(sides(HALF), HashSet::from([1]));
    for y in INNER_LOW..=INNER_HIGH {
        for x in -HALF..HALF {
            assert!(!matches!(cell(x, y, -HALF - 1), Cell::Side(_)));
            assert!(!matches!(cell(x, y, HALF), Cell::Side(_)));
        }
    }
}

#[test]
fn the_room_mirrors_itself_across_the_middle_the_sides_swapped() {
    let ([x0, y0, z0], [x1, y1, z1]) = region();
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let mirrored = match cell(-1 - x, y, z) {
                    Cell::Side(side) => Cell::Side(1 - side),
                    other => other,
                };
                assert_eq!(cell(x, y, z), mirrored, "({x}, {y}, {z})");
            }
        }
    }
}

#[test]
fn the_cover_floats_clear_of_the_walls() {
    for x in -HALF..HALF {
        for y in INNER_LOW..=INNER_HIGH {
            for z in -HALF..HALF {
                if !solid(x, y, z) {
                    continue;
                }
                // two cells at least between a piece of cover and any wall
                let near_wall = x < -HALF + 2
                    || x >= HALF - 2
                    || z < -HALF + 2
                    || z >= HALF - 2
                    || y < INNER_LOW + 2
                    || y > INNER_HIGH - 2;
                assert!(!near_wall, "cover against a wall at ({x}, {y}, {z})");
            }
        }
    }
    let [x, y, z] = CENTRE.map(|v| v.floor() as i32);
    assert_eq!(cell(x, y, z), Cell::Core, "the core hangs in the middle");
}

#[test]
fn the_zone_holds_the_whole_room_and_leaves_the_gallery_out() {
    let ([x0, _, z0], [x1, _, z1]) = region();
    // every cell of the room, its walls and a margin round them, in the zone: a player held to
    // a wall, its head toward the middle, or pressed into a corner, weighs nothing
    for x in x0 - ZONE_MARGIN..=x1 + ZONE_MARGIN {
        for z in z0 - ZONE_MARGIN..=z1 + ZONE_MARGIN {
            let (dx, dz) = (x - x.clamp(x0, x1), z - z.clamp(z0, z1));
            if dx * dx + dz * dz > ZONE_MARGIN * ZONE_MARGIN {
                continue;
            }
            for y in BOTTOM_Y - ZONE_MARGIN..=TOP_Y + ZONE_MARGIN {
                assert!(zone_holds(x, y, z), "({x}, {y}, {z}) out of the zone");
            }
        }
    }
    // the gallery and its players weigh as in the world
    for x in -GALLERY_HALF..GALLERY_HALF {
        for z in -GALLERY_HALF..GALLERY_HALF {
            for y in GALLERY_Y..=GALLERY_ROOF + 1 {
                assert!(!zone_holds(x, y, z), "({x}, {y}, {z}) in the zone");
            }
        }
    }
    let [x, y, z] = WAITING_SPAWN;
    let head = y + PLAYER_HEIGHT;
    assert!(!zone_holds(
        x.floor() as i32,
        head.floor() as i32,
        z.floor() as i32
    ));
}

#[test]
fn the_waiting_spawn_stands_on_the_gallery_floor() {
    let feet = WAITING_SPAWN.map(|v| v.floor() as i32);
    let [x, y, z] = feet;
    assert!(solid(x, y - 1, z), "a floor under the feet");
    let (min, max) = standing_box(WAITING_SPAWN);
    for [x, y, z] in cells_of(min, max) {
        assert!(
            !solid(x, y, z),
            "the box of a waiting player in ({x}, {y}, {z})"
        );
    }
}

#[test]
fn each_side_starts_against_its_own_wall_opposite_the_other() {
    let mut boxes = Vec::new();
    for side in 0..2 {
        for index in 0..SPOTS.len() {
            let (feet, _) = spawn(side, index);
            let (min, max) = standing_box(feet);
            // inside the room, clear of every block
            for [x, y, z] in cells_of(min, max) {
                assert!(inside(x, y, z), "{side} {index} out of the room");
                assert!(
                    !solid(x, y, z),
                    "{side} {index} in a block at ({x}, {y}, {z})"
                );
            }
            // its box within the boots' reach of its side's wall, solid all along its side
            let face = wall_face(side);
            let (near, wall_x) = if side == 0 {
                (min[0] - face, -HALF - 1)
            } else {
                (face - max[0], HALF)
            };
            assert!((0.0..0.05).contains(&near), "{side} {index}: {near}");
            for [_, y, z] in cells_of(min, max) {
                assert!(solid(wall_x, y, z), "{side} {index}: no wall at ({y}, {z})");
            }
            boxes.push((side, min, max));
        }
    }
    // the two sides on opposite walls, the room between them; no two players in one place
    for (i, (side, min, max)) in boxes.iter().enumerate() {
        for (other, omin, omax) in &boxes[i + 1..] {
            let overlap = (0..3).all(|k| min[k] < omax[k] && omin[k] < max[k]);
            assert!(!overlap, "two starts overlap");
            if side != other {
                let gap = (min[0] - omax[0]).max(omin[0] - max[0]);
                assert!(gap > 2.0 * HALF as f32 - 2.0, "{gap}");
            }
        }
    }
}

#[test]
fn every_start_sees_across_the_room_to_the_other_wall() {
    // held by its boots, a player stands out of its wall along x: what it looks at across the
    // room is the corridor of its width from one wall to the other, which no cover may block
    let half = PLAYER_WIDTH / 2.0;
    for side in 0..2 {
        for index in 0..SPOTS.len() {
            let (feet, _) = spawn(side, index);
            let (y, z) = (feet[1] + PLAYER_HEIGHT / 2.0, feet[2]);
            let min = [-HALF as f32, y - half, z - half];
            let max = [HALF as f32, y + half, z + half];
            for [x, y, z] in cells_of(min, max) {
                assert!(
                    !solid(x, y, z),
                    "{side} {index}: blinded by ({x}, {y}, {z})"
                );
            }
        }
    }
}

#[test]
fn a_side_reaching_the_hits_or_the_clock_ends_the_match() {
    let time = TIME_SECS * TICKS_PER_SECOND;
    assert!(!decided([0, 0], HITS_TO_WIN, 0));
    assert!(!decided([HITS_TO_WIN - 1, 3], HITS_TO_WIN, time - 1));
    assert!(decided([2, HITS_TO_WIN], HITS_TO_WIN, 10));
    assert!(decided([3, 3], HITS_TO_WIN, time), "a tie at the time");
    // the more hits first, a tie shared and won by no one
    let places = placements([4, 7]);
    assert!(won(places[1], places) && !won(places[0], places));
    let tied = placements([5, 5]);
    assert_eq!(tied[0], tied[1]);
    assert!(!won(tied[0], tied));
    // a hit counts for the other side
    assert_eq!(scoring_side(0), 1);
    assert_eq!(scoring_side(1), 0);
}

#[test]
fn a_hit_pushes_away_from_the_striker() {
    let at = [3.0, 100.0, 0.0];
    let v = push(at, Some([0.0, 100.0, 0.0]));
    assert!(v[0] > 0.0 && v[1].abs() < 1e-6, "{v:?}");
    assert_eq!(push(at, None), [0.0; 3]);
}

#[test]
fn every_line_of_the_side_panel_fits() {
    let rows: Vec<Row> = (0..8)
        .map(|i| Row {
            name: "A_very_long_player_name".into(),
            side: i % 2,
            hits: 99,
            frozen: 99,
        })
        .collect();
    for viewer in [Some(0), Some(1), None] {
        let lines = sidebar([99, 99], HITS_TO_WIN, 0, &rows, viewer);
        assert!(lines.len() <= 15);
        for line in lines {
            let plain = line
                .replace("{ember}", "")
                .replace("{frost}", "")
                .replace("{/}", "");
            assert!(plain.chars().count() <= 40, "{plain}");
        }
    }
}
