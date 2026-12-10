//! The chambers flown with the player's physics: each move lands where it should from wherever in
//! the opening the player comes out, each panel is seen from where it is shot, no gap a move
//! crosses is jumped, and a portal opens on the panels alone.

use super::*;

const SPRINT: f32 = SPEED * SPRINT_SPEED_MULTIPLIER;
const UP: [f32; 3] = [0.0, 1.0, 0.0];

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn float(v: [i32; 3]) -> [f32; 3] {
    v.map(|c| c as f32)
}

fn cell_of(p: [f32; 3]) -> [i32; 3] {
    p.map(|c| c.floor() as i32)
}

/// Whether a player's box centred on `centre` meets a solid cell of `chamber`, but those of
/// `passable` (the panel it comes out of, whose cells let it through).
fn collides(chamber: &Chamber, centre: [f32; 3], passable: &[Cuboid]) -> bool {
    let (w, h) = (PLAYER_WIDTH / 2.0 - 1e-3, PLAYER_HEIGHT / 2.0 - 1e-3);
    [-w, w].into_iter().any(|dx| {
        [-w, w].into_iter().any(|dz| {
            [-h, 0.0, h].into_iter().any(|dy| {
                let cell = cell_of([centre[0] + dx, centre[1] + dy, centre[2] + dz]);
                chamber.cell(cell).solid() && !passable.iter().any(|p| p.holds(cell))
            })
        })
    })
}

/// Where the feet of a player land, its centre at `centre` going at `velocity`, its keys held
/// along `walk` (a horizontal unit, or zero) at `speed`: in the air they add what the velocity
/// lacks of that speed along them, no more (`movement::apply_wished_direction`). None when it
/// falls under the chamber.
fn fly(
    chamber: &Chamber,
    mut centre: [f32; 3],
    mut velocity: [f32; 3],
    walk: [f32; 3],
    speed: f32,
    passable: &[Cuboid],
) -> Option<[f32; 3]> {
    let dt = 0.002;
    for _ in 0..10_000 {
        velocity[1] = (velocity[1] - GRAVITY * dt).max(-TERMINAL_VELOCITY);
        let along = (velocity[0] * walk[0] + velocity[2] * walk[2]).max(0.0);
        let wished = (speed - along).max(0.0);
        for axis in [0, 2] {
            let step = (velocity[axis] + wished * walk[axis]) * dt;
            if step == 0.0 {
                continue;
            }
            let mut moved = centre;
            moved[axis] += step;
            if collides(chamber, moved, passable) {
                velocity[axis] = 0.0;
            } else {
                centre = moved;
            }
        }
        let mut moved = centre;
        moved[1] += velocity[1] * dt;
        if collides(chamber, moved, passable) {
            if velocity[1] < 0.0 {
                return Some([centre[0], centre[1] - PLAYER_HEIGHT / 2.0, centre[2]]);
            }
            velocity[1] = 0.0;
        } else {
            centre = moved;
        }
        if centre[1] < chamber.fall_y as f32 {
            return None;
        }
    }
    None
}

/// The offsets from the middle of a panel's opening a player may come out at, across and along
/// its long side.
fn exits(along_play: f32) -> Vec<(f32, f32)> {
    let across = [-ACROSS_PLAY, 0.0, ACROSS_PLAY];
    let along = [-along_play, 0.0, along_play];
    across
        .into_iter()
        .flat_map(|a| along.into_iter().map(move |b| (a, b)))
        .collect()
}

/// The unit along `axis`.
fn unit(axis: usize) -> [f32; 3] {
    std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 })
}

/// The across of a panel: the axis that is neither its normal nor its long side.
fn across_axis(panel: &Panel) -> usize {
    3 - panel.axis() - panel.long_axis()
}

/// Where a player comes out of `panel`, `across` and `along` from the middle of its opening.
fn exit_centre(panel: &Panel, across: f32, along: f32) -> [f32; 3] {
    let depth = if panel.flat() {
        FLOOR_EXIT_DEPTH
    } else {
        WALL_EXIT_DEPTH
    };
    let centre = add(panel.face_centre(), float(panel.normal), depth);
    let centre = add(centre, unit(across_axis(panel)), across);
    add(centre, unit(panel.long_axis()), along)
}

/// The panels a move starts from and comes out of, and the speed it comes out at.
fn ends(chamber: &Chamber, act: &Move) -> (usize, usize, f32) {
    match *act {
        Move::Cross { into, out, .. } | Move::Drop { into, out, .. } => (into, out, 0.0),
        Move::Fling {
            from, floor, wall, ..
        } => (
            floor,
            wall,
            Move::plunge_speed(from, &chamber.panels[floor]),
        ),
        Move::Rise {
            from, floor, up, ..
        } => (floor, up, Move::plunge_speed(from, &chamber.panels[floor])),
    }
}

/// Every landing of `act`, from every point of the opening it comes out of, its keys let go and
/// held toward where it goes.
fn landings(chamber: &Chamber, act: &Move) -> Vec<Option<[f32; 3]>> {
    let (_, out, speed) = ends(chamber, act);
    let panel = chamber.panels[out];
    let normal = float(panel.normal);
    let (walks, along): (Vec<[f32; 3]>, f32) = match *act {
        Move::Rise { toward, .. } => (vec![float(toward)], ALONG_PLAY_FLOOR),
        Move::Drop { .. } => (vec![[0.0; 3]], ALONG_PLAY_FLOOR),
        _ => (vec![[0.0; 3], normal], ALONG_PLAY_WALL),
    };
    let mut landed = Vec::new();
    for (across, along) in exits(along) {
        for &walk in &walks {
            let centre = exit_centre(&panel, across, along);
            landed.push(fly(
                chamber,
                centre,
                add([0.0; 3], normal, speed),
                walk,
                SPEED,
                &[panel.cells],
            ));
        }
    }
    landed
}

#[test]
fn every_move_of_every_chamber_lands_on_its_floor() {
    let course = Course::new();
    for chamber in &course.chambers {
        for (line, act) in &chamber.moves {
            let land = act.land();
            for feet in landings(chamber, act) {
                let feet = feet.unwrap_or_else(|| panic!("{} {line:?} {act:?}: fell", chamber.key));
                assert!(
                    land.holds_feet(feet, 0.3),
                    "{} {line:?} {act:?}: landed at {feet:?}",
                    chamber.key
                );
            }
        }
    }
}

#[test]
fn a_chute_is_a_portal_wide_and_drops_straight_onto_its_panel() {
    let course = Course::new();
    for chamber in &course.chambers {
        for (_, act) in &chamber.moves {
            let (from, floor) = match *act {
                Move::Fling { from, floor, .. } | Move::Rise { from, floor, .. } => (from, floor),
                _ => continue,
            };
            let panel = chamber.panels[floor];
            assert!(panel.flat() && panel.normal[1] == 1, "{}", chamber.key);
            let cells = panel.cells;
            // walled from the lowest floor it is stepped into from: a door may open on a higher one
            let rim = chamber
                .moves
                .iter()
                .filter_map(|(_, other)| match *other {
                    Move::Fling { from, floor: f, .. } | Move::Rise { from, floor: f, .. }
                        if f == floor =>
                    {
                        Some(from)
                    }
                    _ => None,
                })
                .min()
                .unwrap_or(from);
            for y in panel.level()..rim {
                for x in cells.min[0] - 1..=cells.max[0] + 1 {
                    for z in cells.min[2] - 1..=cells.max[2] + 1 {
                        let inside = cells.holds([x, cells.min[1], z]);
                        let cell = chamber.cell([x, y, z]);
                        if inside {
                            assert_eq!(cell, Cell::Air, "{} {x} {y} {z}", chamber.key);
                        } else if y < rim - 1 {
                            assert!(cell.solid(), "{} {x} {y} {z}", chamber.key);
                        }
                    }
                }
            }
            // stepped into along its long side, the way the shot down it lays the portal
            assert_eq!(panel.long_axis(), 2, "{}", chamber.key);
        }
    }
}

#[test]
fn the_fling_and_the_rise_go_faster_than_a_walk_and_slower_than_the_terminal_velocity() {
    let course = Course::new();
    for chamber in &course.chambers {
        for (_, act) in &chamber.moves {
            let (_, _, speed) = ends(chamber, act);
            if matches!(act, Move::Fling { .. } | Move::Rise { .. }) {
                assert!(speed > 3.0 * SPRINT && speed < TERMINAL_VELOCITY, "{speed}");
            }
        }
    }
}

#[test]
fn the_first_fling_of_the_cascade_falls_short_of_the_far_floor() {
    let course = Course::new();
    let cascade = course
        .chambers
        .iter()
        .find(|chamber| chamber.key == "cascade")
        .unwrap();
    let flings: Vec<(i32, usize, usize, Cuboid)> = cascade
        .moves
        .iter()
        .filter_map(|(_, act)| match *act {
            Move::Fling {
                from,
                floor,
                wall,
                land,
            } => Some((from, floor, wall, land)),
            _ => None,
        })
        .collect();
    let [(low, floor, _, _), (high, _, far_wall, far)] = flings[..] else {
        panic!("two flings");
    };
    assert!(high > low);
    // from the floor of the door, out of the panel of the second fling: short
    let short = Move::Fling {
        from: low,
        floor,
        wall: far_wall,
        land: far,
    };
    for feet in landings(cascade, &short) {
        assert!(
            feet.is_none_or(|feet| !far.holds_feet(feet, 0.3)),
            "{feet:?}"
        );
    }
}

/// The feet a player may stand at on `floor`, its centre at most `PLAYER_WIDTH / 2` past its
/// edge, every `step` blocks: where its box is free and over a cell of the floor.
fn stands(chamber: &Chamber, floor: &Cuboid, step: f32) -> Vec<[f32; 3]> {
    let reach = PLAYER_WIDTH / 2.0 - 0.01;
    let range = |axis: usize| {
        let (lo, hi) = (
            floor.min[axis] as f32 - reach,
            (floor.max[axis] + 1) as f32 + reach,
        );
        let n = ((hi - lo) / step) as usize;
        (0..=n).map(move |i| lo + i as f32 * step)
    };
    let level = floor.level() as f32;
    range(0)
        .flat_map(|x| range(2).map(move |z| [x, level, z]))
        .filter(|&feet| {
            let centre = add(feet, UP, PLAYER_HEIGHT / 2.0 + 1e-3);
            !collides(chamber, centre, &[]) && collides(chamber, add(centre, UP, -0.01), &[])
        })
        .collect()
}

/// Whether the segment from `eye` to `target`, a point inside a cell of `aimed`, meets no solid
/// cell before it.
fn sees(chamber: &Chamber, eye: [f32; 3], target: [f32; 3], aimed: &Cuboid) -> bool {
    let d = add(target, eye, -1.0);
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let steps = (length / 0.02) as usize + 1;
    for i in 0..=steps {
        let cell = cell_of(add(eye, d, i as f32 / steps as f32));
        if aimed.holds(cell) {
            return true;
        }
        if chamber.cell(cell).solid() {
            return false;
        }
    }
    false
}

/// Whether a player standing on `floor` sees a point of `panel` with nothing between, and for a
/// panel on a floor or a ceiling, shoots it along its long side (`fit_portal` lays the long side
/// of the portal the way the shot goes most).
fn shot_from(chamber: &Chamber, panel: &Panel, floor: &Cuboid) -> bool {
    let long = panel.long_axis();
    let across = across_axis(panel);
    let targets: Vec<[f32; 3]> = (0..4)
        .flat_map(|a| (0..6).map(move |b| (a, b)))
        .map(|(a, b)| {
            let point = add(panel.face_centre(), float(panel.normal), -0.01);
            let point = add(point, unit(across), -0.75 + 0.5 * a as f32);
            add(point, unit(long), -1.25 + 0.5 * b as f32)
        })
        .collect();
    stands(chamber, floor, 0.25).into_iter().any(|feet| {
        let eye = add(feet, UP, EYES);
        targets.iter().any(|&target| {
            let d = add(target, eye, -1.0);
            let along_long = !panel.flat() || d[long].abs() > d[across].abs();
            along_long && sees(chamber, eye, target, &panel.cells)
        })
    })
}

#[test]
fn every_panel_is_seen_from_where_it_is_shot() {
    let course = Course::new();
    for chamber in &course.chambers {
        for (index, panel) in chamber.panels.iter().enumerate() {
            let floor = chamber.seen_from[index];
            assert!(
                shot_from(chamber, panel, &floor),
                "{} panel {index} not seen from {floor:?}",
                chamber.key
            );
        }
    }
}

#[test]
fn a_panel_walked_into_stands_on_the_floor_it_is_shot_from() {
    let course = Course::new();
    for chamber in &course.chambers {
        for (_, act) in &chamber.moves {
            if let Move::Cross { into, .. } | Move::Drop { into, .. } = *act {
                let panel = chamber.panels[into];
                assert!(!panel.flat());
                assert_eq!(panel.cells.min[1], chamber.seen_from[into].level());
            }
        }
    }
}

/// The floors of each line, as it goes: the entry, then where each move lands.
fn lines(chamber: &Chamber) -> Vec<Vec<Cuboid>> {
    [false, true]
        .into_iter()
        .map(|expert| {
            std::iter::once(chamber.entry)
                .chain(
                    chamber
                        .moves
                        .iter()
                        .filter(|(line, _)| line.on(expert))
                        .map(|(_, act)| act.land()),
                )
                .collect()
        })
        .collect()
}

#[test]
fn no_gap_a_move_crosses_is_jumped() {
    let course = Course::new();
    let ways: Vec<[f32; 3]> = (0..16)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 16.0;
            [angle.cos(), 0.0, angle.sin()]
        })
        .collect();
    for chamber in &course.chambers {
        for floors in lines(chamber) {
            for (i, from) in floors.iter().enumerate() {
                let later = &floors[i + 1..];
                // from the edge of the floor, a sprinted jump every way
                let edge: Vec<[f32; 3]> = stands(chamber, from, 0.5)
                    .into_iter()
                    .filter(|feet| {
                        let below = cell_of(add(*feet, UP, -0.5));
                        [[1, 0], [-1, 0], [0, 1], [0, -1]].iter().any(|[dx, dz]| {
                            !chamber
                                .cell([below[0] + dx, below[1], below[2] + dz])
                                .solid()
                        })
                    })
                    .collect();
                for feet in edge {
                    let centre = add(feet, UP, PLAYER_HEIGHT / 2.0 + 1e-3);
                    for &way in &ways {
                        let landed =
                            fly(chamber, centre, [0.0, JUMP_VELOCITY, 0.0], way, SPRINT, &[]);
                        if let Some(landed) = landed {
                            for to in later {
                                assert!(
                                    !to.holds_feet(landed, 0.3),
                                    "{}: jumped from {feet:?} onto {to:?}",
                                    chamber.key
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The placements of a portal on the faces of the cells of `chamber`: its six cells, and the way
/// it faces.
fn placements(chamber: &Chamber) -> Vec<(Cuboid, [i32; 3])> {
    let normals = [
        [1, 0, 0],
        [-1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
        [0, 0, 1],
        [0, 0, -1],
    ];
    let mut found = Vec::new();
    for x in X_MIN..=X_MAX {
        for y in chamber.bottom..=chamber.roof {
            for z in Z_MIN..=chamber.length {
                for normal in normals {
                    let axis = (0..3).find(|&a| normal[a] != 0).unwrap();
                    // the long side up on a wall, either way on a floor or a ceiling
                    let longs: Vec<usize> = if axis == 1 { vec![0, 2] } else { vec![1] };
                    for long in longs {
                        let across = 3 - axis - long;
                        let mut max = [x, y, z];
                        max[long] += PORTAL_HEIGHT - 1;
                        max[across] += PORTAL_WIDTH - 1;
                        let cells = Cuboid::new([x, y, z], max);
                        let every = |f: &dyn Fn([i32; 3]) -> bool| {
                            (cells.min[0]..=cells.max[0]).all(|cx| {
                                (cells.min[1]..=cells.max[1]).all(|cy| {
                                    (cells.min[2]..=cells.max[2]).all(|cz| f([cx, cy, cz]))
                                })
                            })
                        };
                        // in front of it, the inside of the chamber or of its airlock
                        let front = [x + normal[0], y + normal[1], z + normal[2]];
                        let inside = ((0..WIDTH).contains(&front[0])
                            && (0..chamber.length).contains(&front[2]))
                            || ((4..=6).contains(&front[0]) && (-4..=-2).contains(&front[2]));
                        let fits = inside
                            && every(&|c| chamber.cell(c).takes_portals())
                            && every(&|c| {
                                let front = [c[0] + normal[0], c[1] + normal[1], c[2] + normal[2]];
                                chamber.cell(front) == Cell::Air
                            });
                        if fits {
                            found.push((cells, normal));
                        }
                    }
                }
            }
        }
    }
    found
}

#[test]
fn a_portal_opens_on_the_panels_alone_each_of_a_portal_size() {
    let course = Course::new();
    for chamber in &course.chambers {
        let found = placements(chamber);
        for panel in &chamber.panels {
            let size: Vec<i32> = (0..3)
                .map(|a| panel.cells.max[a] - panel.cells.min[a] + 1)
                .collect();
            let mut sorted = size.clone();
            sorted.sort();
            assert_eq!(
                sorted,
                vec![1, PORTAL_WIDTH, PORTAL_HEIGHT],
                "{}",
                chamber.key
            );
            assert!(
                found.contains(&(panel.cells, panel.normal)),
                "{} {panel:?} takes no portal",
                chamber.key
            );
        }
        for (cells, normal) in found {
            let panel = chamber
                .panels
                .iter()
                .any(|p| p.cells == cells && p.normal == normal);
            let gold = (cells.min[1]..=cells.max[1]).all(|y| {
                (cells.min[0]..=cells.max[0]).all(|x| {
                    (cells.min[2]..=cells.max[2]).all(|z| chamber.cell([x, y, z]) == Cell::Gold)
                })
            });
            assert!(
                panel || gold,
                "{} a portal opens on {cells:?} {normal:?}",
                chamber.key
            );
        }
    }
}

#[test]
fn a_fall_is_under_every_floor_and_over_the_bottom_of_the_walls() {
    let course = Course::new();
    for chamber in &course.chambers {
        let lowest = chamber
            .panels
            .iter()
            .filter(|panel| panel.normal[1] == 1)
            .map(Panel::level)
            .chain(chamber.moves.iter().map(|(_, act)| act.land().level()))
            .chain(std::iter::once(chamber.entry.level()))
            .min()
            .unwrap();
        assert!(
            chamber.fall_y < lowest - PLAYER_HEIGHT as i32,
            "{}",
            chamber.key
        );
        assert!(chamber.bottom < chamber.fall_y - 1, "{}", chamber.key);
        // the bottom of a chute, where a player may be stuck, is no floor of a line
        for zone in &chamber.stuck {
            for floors in lines(chamber) {
                assert!(floors.iter().all(|floor| floor != zone), "{}", chamber.key);
            }
        }
    }
}

#[test]
fn the_doors_lead_from_airlock_to_airlock_at_one_height() {
    let course = Course::new();
    for (index, chamber) in course.chambers.iter().enumerate() {
        // the airlock, its door and the floor past it
        for x in 4..=6 {
            assert!(chamber.cell([x, -1, -3]).solid());
            assert!(chamber.cell([x, -1, 0]).solid(), "{} {x}", chamber.key);
            for y in 0..=1 {
                assert_eq!(chamber.cell([x, y, -1]), Cell::Air);
                assert_eq!(chamber.cell([x, y, -3]), Cell::Air);
            }
        }
        if let Some(level) = chamber.exit {
            let next = &course.chambers[index + 1];
            assert_eq!(next.origin[1], chamber.origin[1] + level);
            assert_eq!(
                next.origin[2] + Z_MIN + 1,
                chamber.origin[2] + chamber.length + 1
            );
            for x in 4..=6 {
                assert!(chamber.cell([x, level - 1, chamber.length - 1]).solid());
                assert!(chamber.cell([x, level - 1, chamber.length]).solid());
                assert_eq!(chamber.cell([x, level, chamber.length]), Cell::Air);
            }
        } else {
            assert_eq!(index, CHAMBERS - 1);
        }
    }
}

#[test]
fn each_player_has_a_lane_of_its_own_and_comes_back_to_its_airlock() {
    let course = Course::new();
    for lane in 0..LANES {
        for checkpoint in 0..=FINISH {
            let at = course.lane_respawn(lane, checkpoint);
            assert_eq!(
                course.checkpoint_at(at),
                Some(checkpoint),
                "{lane} {checkpoint}"
            );
            assert!(!course.fallen(at, checkpoint));
            assert!(!course.stuck_at(at));
            let below = cell_of(add(at, UP, -0.5));
            assert!(course.cell(below[0], below[1], below[2]).solid());
            let free = cell_of(add(at, UP, 0.5));
            assert_eq!(course.cell(free[0], free[1], free[2]), Cell::Air);
            // the lane is the one of the player, apart from the others
            let (got, _, _) = course.locate(at).unwrap();
            assert_eq!(got, lane);
        }
        let deep = add(course.lane_respawn(lane, 0), UP, -20.0);
        assert!(course.fallen(deep, 0));
    }
    let starts = course.start_positions(LANES);
    for (i, a) in starts.iter().enumerate() {
        for b in &starts[i + 1..] {
            assert!((a[0] - b[0]).abs() >= LANE_STRIDE as f32);
        }
    }
    // the lanes do not touch: a column of air between two
    const { assert!(LANE_STRIDE > X_MAX - X_MIN + 1) };
}

#[test]
fn the_map_lays_each_chamber_in_each_lane_and_the_box_apart() {
    let course = Course::new();
    assert_eq!(course.cell(0, BOX_Y, 0), Cell::Glass);
    assert_eq!(course.cell(BOX_HALF, BOX_Y + 1, 0), Cell::Glass);
    assert_eq!(course.cell(0, BOX_Y + 1, 0), Cell::Air);
    assert_eq!(course.surface(0, 0), Some(BOX_Y));
    let regions = course.regions();
    for lane in 0..LANES {
        for (index, chamber) in course.chambers.iter().enumerate() {
            for z in Z_MIN..=chamber.length {
                for x in X_MIN..=X_MAX {
                    for y in (chamber.bottom..=chamber.roof).step_by(3) {
                        let local = chamber.cell([x, y, z]);
                        let world = course.world(lane, index, float([x, y, z]));
                        let [wx, wy, wz] = world.map(|c| c as i32);
                        if local != Cell::Air {
                            assert_eq!(course.cell(wx, wy, wz), local, "{lane} {x} {y} {z}");
                            assert!(regions.iter().any(|(min, max)| {
                                (0..3)
                                    .all(|a| min[a] <= [wx, wy, wz][a] && [wx, wy, wz][a] <= max[a])
                            }));
                        }
                    }
                }
            }
        }
    }
    // nothing of a lane where the box is
    for (min, max) in &regions[1..] {
        assert!(min[0] > BOX_HALF + 1 || max[2] < -BOX_HALF - 1);
    }
}

#[test]
fn the_medals_ask_more_and_more_and_the_ember_the_expert_line() {
    let course = Course::new();
    let [normal, expert] = ideal_ms(&course);
    let Medals([ember, gold, silver, bronze]) = course.medals;
    assert!(
        expert < ember && ember < normal,
        "{expert} {ember} {normal}"
    );
    assert!(normal < gold && gold < silver && silver < bronze);
    assert!(bronze < TIME_LIMIT_SECS * 1000);
    assert_eq!(course.medals.of(expert), Some(Medal::Ember));
    assert_eq!(course.medals.of(normal), Some(Medal::Gold));
    assert_eq!(course.medals.of(bronze + 1), None);
}

#[test]
fn the_expert_line_is_faster_than_the_normal_one() {
    let course = Course::new();
    let finale = course.chambers.last().unwrap();
    assert!(finale.line_secs(true) < finale.line_secs(false));
    for chamber in &course.chambers[..CHAMBERS - 1] {
        assert_eq!(chamber.line_secs(true), chamber.line_secs(false));
    }
}

#[test]
fn a_player_at_the_bottom_of_a_chute_is_stuck_and_one_flying_through_is_not() {
    let course = Course::new();
    for (index, chamber) in course.chambers.iter().enumerate() {
        for zone in &chamber.stuck {
            let feet = [
                zone.min[0] as f32 + 1.0,
                (zone.min[1] + 1) as f32,
                zone.min[2] as f32 + 1.5,
            ];
            assert!(
                course.stuck_at(course.world(0, index, feet)),
                "{}",
                chamber.key
            );
            let above = [feet[0], feet[1] + 4.0, feet[2]];
            assert!(!course.stuck_at(course.world(0, index, above)));
        }
    }
}
