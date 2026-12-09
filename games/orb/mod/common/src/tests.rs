use super::*;

#[test]
fn a_pitch_of_grass_over_dirt_and_bedrock_walled_all_around() {
    assert_eq!(cell(10, FLOOR_Y, 5), Cell::Grass);
    assert_eq!(cell(10, FLOOR_Y - 1, 5), Cell::Dirt);
    assert_eq!(cell(10, BEDROCK_Y, 5), Cell::Bedrock);
    assert_eq!(cell(10, BEDROCK_Y - 1, 5), Cell::Air);
    assert_eq!(cell(10, FLOOR_Y + 1, 5), Cell::Air);
    // the centre line and the circle of rune stones about the centre
    assert_eq!(cell(0, FLOOR_Y, 9), Cell::Line);
    for (x, z) in RUNE_STONES {
        assert_eq!(cell(x, FLOOR_Y, z), Cell::Rune);
    }
    // the side walls: stone, then glass up to their top
    let w = HALF_WIDTH + 1;
    assert_eq!(cell(3, FLOOR_Y + 1, w), Cell::Wall);
    assert_eq!(cell(3, FLOOR_Y + SOLID_COURSES + 1, -w), Cell::Glass);
    assert_eq!(cell(3, FLOOR_Y + WALL_HEIGHT, -w), Cell::Glass);
    assert_eq!(cell(3, FLOOR_Y + WALL_HEIGHT + 1, -w), Cell::Air);
    // the end walls, of each side's colour, closed at the corners
    let l = HALF_LENGTH + 1;
    assert_eq!(cell(-l, FLOOR_Y + 2, 10), Cell::Side(0));
    assert_eq!(cell(l, FLOOR_Y + 2, 10), Cell::Side(1));
    assert_eq!(cell(l, FLOOR_Y + 2, w), Cell::Wall);
}

#[test]
fn each_end_has_its_goal_framed_with_gold_and_netted_with_its_glass() {
    let l = HALF_LENGTH + 1;
    for side in 0..2 {
        let x = |u: i32| u * toward(side);
        // the mouth
        for up in 1..=GOAL_HEIGHT {
            for z in -GOAL_HALF..=GOAL_HALF {
                assert_eq!(cell(x(l), FLOOR_Y + up, z), Cell::Air);
                // the box behind
                for u in l + 1..=l + GOAL_DEPTH {
                    assert_eq!(
                        cell(x(u), FLOOR_Y + up, z),
                        Cell::Air,
                        "{side} {u} {up} {z}"
                    );
                }
            }
        }
        assert_eq!(cell(x(l), FLOOR_Y + 1, GOAL_HALF + 1), Cell::Gold);
        assert_eq!(cell(x(l), FLOOR_Y + GOAL_HEIGHT + 1, 0), Cell::Gold);
        assert_eq!(cell(x(l + 2), FLOOR_Y, 0), Cell::Side(side), "its floor");
        assert_eq!(
            cell(x(l + GOAL_DEPTH + 1), FLOOR_Y + 2, 0),
            Cell::Net(side),
            "its back"
        );
        assert_eq!(
            cell(x(l + 2), FLOOR_Y + GOAL_HEIGHT + 1, 0),
            Cell::Net(side),
            "its roof"
        );
        assert_eq!(
            cell(x(l + 2), FLOOR_Y + 2, GOAL_HALF + 1),
            Cell::Net(side),
            "its side"
        );
        assert_eq!(cell(x(l + GOAL_DEPTH + 2), FLOOR_Y + 2, 0), Cell::Air);
    }
}

#[test]
fn the_stadium_mirrors_itself_across_the_centre_line_and_the_middle() {
    let ([x0, y0, _], [x1, y1, _]) = region();
    for x in x0 - 2..=x1 + 2 {
        for y in y0 - 2..=y1 + 2 {
            for z in -HALF_WIDTH - 2..=HALF_WIDTH + 2 {
                let mirrored = match cell(-x, y, z) {
                    Cell::Side(side) => Cell::Side(1 - side),
                    Cell::Net(side) => Cell::Net(1 - side),
                    other => other,
                };
                assert_eq!(cell(x, y, z), mirrored, "{x} {y} {z}");
                // the gallery stands on the north alone
                if y < GALLERY_Y {
                    assert_eq!(cell(x, y, z), cell(x, y, -z), "{x} {y} {z}");
                }
            }
        }
    }
}

#[test]
fn the_gallery_overlooks_the_pitch_over_its_wall() {
    let [x, y, z] = WAITING_SPAWN;
    let (x, y, z) = (x.floor() as i32, y as i32, z.floor() as i32);
    assert_eq!(cell(x, y - 1, z), Cell::Glass, "a floor under the feet");
    assert_eq!(cell(x, y, z), Cell::Air);
    assert_eq!(cell(x, y + 1, z), Cell::Air);
    assert!(y - 1 > FLOOR_Y + WALL_HEIGHT, "over the wall");
    assert!(z < -HALF_WIDTH - 1, "beyond the wall");
}

#[test]
fn every_cell_of_the_stadium_is_in_its_region() {
    let ([x0, y0, z0], [x1, y1, z1]) = region();
    for x in x0 - 3..=x1 + 3 {
        for y in y0 - 3..=y1 + 3 {
            for z in z0 - 3..=z1 + 3 {
                let inside =
                    (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                if !inside {
                    assert_eq!(cell(x, y, z), Cell::Air, "{x} {y} {z}");
                }
            }
        }
    }
    assert_eq!(surface(5, 5), Some(FLOOR_Y));
    assert_eq!(surface(5, HALF_WIDTH + 1), Some(FLOOR_Y + WALL_HEIGHT));
}

#[test]
fn restoring_lays_the_pitch_as_the_worldgen_laid_it() {
    // a pitch dug, burnt and built over, then restored: every cell of the pitch and the goals
    // is the worldgen's again
    let mut world = std::collections::HashMap::new();
    for (([x0, y0, z0], [x1, y1, z1]), fill) in restore() {
        for x in x0..=x1 {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    world.insert((x, y, z), fill);
                }
            }
        }
    }
    for x in -HALF_LENGTH..=HALF_LENGTH {
        for y in BEDROCK_Y + 1..=FLOOR_Y + CLEAR_HEIGHT {
            for z in -HALF_WIDTH..=HALF_WIDTH {
                assert_eq!(world.get(&(x, y, z)), Some(&cell(x, y, z)), "{x} {y} {z}");
            }
        }
    }
    for (&(x, y, z), &fill) in &world {
        assert_eq!(fill, cell(x, y, z), "{x} {y} {z}");
    }
    // in boxes a mod may fill, all within the cells of one tick (the server's `CELLS_PER_TICK`)
    let size = |([x0, y0, z0], [x1, y1, z1]): Zone| {
        i64::from(x1 - x0 + 1) * i64::from(y1 - y0 + 1) * i64::from(z1 - z0 + 1)
    };
    assert!(restore().iter().all(|&(zone, _)| size(zone) <= FILL_CELLS));
    assert!(restore().iter().map(|&(zone, _)| size(zone)).sum::<i64>() <= 131_072);
    // nothing restored is shielded from the blasts, the walls are
    for (([x0, y0, z0], [x1, y1, z1]), _) in restore() {
        for &([a0, b0, c0], [a1, b1, c1]) in &shields() {
            let apart = x1 < a0 || x0 > a1 || y1 < b0 || y0 > b1 || z1 < c0 || z0 > c1;
            let goal = (x0.abs() > HALF_LENGTH) && y0 >= FLOOR_Y;
            assert!(apart || goal, "{x0} {y0} {z0} meets a shield");
        }
    }
}

#[test]
fn the_orb_scores_only_wholly_past_the_goal_line_in_the_mouth() {
    let low = (FLOOR_Y + 1) as f32 + ORB_RADIUS;
    let line = HALF_LENGTH as f32 + 0.5;
    // east, Givre's goal: x = 31 is its line
    assert_eq!(check_orb([31.0, low, 0.5]), OrbCheck::Play, "on the line");
    assert_eq!(
        check_orb([31.0 + ORB_RADIUS + 0.1, low, 0.5]),
        OrbCheck::Goal(1)
    );
    assert_eq!(check_orb([34.0, low + 3.0, -3.5]), OrbCheck::Goal(1));
    // west, Braise's: its line at x = -30
    assert_eq!(check_orb([-30.0, low, 0.5]), OrbCheck::Play);
    assert_eq!(
        check_orb([-30.0 - ORB_RADIUS - 0.1, low, 0.5]),
        OrbCheck::Goal(0)
    );
    assert_eq!(scoring_side(0), 1);
    assert_eq!(scoring_side(1), 0);
    // over the end wall, beside the mouth, or over a side wall: out
    assert_eq!(
        check_orb([line + 2.0, (FLOOR_Y + 14) as f32, 0.5]),
        OrbCheck::Out
    );
    assert_eq!(check_orb([0.5, low, 19.5]), OrbCheck::Out);
    // resting on a side wall's top
    let wall_top = (FLOOR_Y + WALL_HEIGHT + 1) as f32 + ORB_RADIUS;
    assert_eq!(check_orb([0.5, wall_top, 18.5]), OrbCheck::Out);
    assert_eq!(check_orb([0.5, wall_top, -17.6]), OrbCheck::Out);
    // against a side wall, inside
    assert_eq!(
        check_orb([0.5, low + 1.0, 17.5 - ORB_RADIUS]),
        OrbCheck::Play
    );
    assert_eq!(check_orb([0.5, low, -18.5]), OrbCheck::Out);
    assert_eq!(check_orb([0.5, (BEDROCK_Y - 5) as f32, 0.5]), OrbCheck::Out);
    // high over the pitch, it falls back in
    assert_eq!(check_orb([0.5, (FLOOR_Y + 60) as f32, 0.5]), OrbCheck::Play);
    // the goal's cells hold the scoring points
    let [x, y, z] = [33.2_f32, low, 2.5];
    assert_eq!(
        cell(x.floor() as i32, y.floor() as i32, z.floor() as i32),
        Cell::Air
    );
}

#[test]
fn the_kick_off_places_each_side_in_its_half_facing_the_other_goal() {
    for side in 0..2 {
        for count in 1..=6 {
            let mut seen = Vec::new();
            for index in 0..count {
                let ([x, y, z], yaw) = kickoff(side, index, count);
                let (cx, cz) = (x.floor() as i32, z.floor() as i32);
                assert_eq!(side_of_x(cx), side, "in its half");
                assert!(cx != 0);
                assert_eq!(cell(cx, y as i32 - 1, cz), Cell::Grass, "on the grass");
                assert!(!seen.contains(&(cx, cz)), "each its own place");
                seen.push((cx, cz));
                assert_eq!(yaw, if side == 0 { 270.0 } else { 90.0 });
            }
        }
        let [x, _, _] = comeback(side, 0);
        assert_eq!(side_of_x(x.floor() as i32), side);
    }
    let [x, y, z] = orb_spawn(KICKOFF_DROP);
    assert_eq!(
        cell(x.floor() as i32, FLOOR_Y, z.floor() as i32),
        Cell::Line
    );
    assert!(y > (FLOOR_Y + 1) as f32);
}

#[test]
fn a_match_ends_at_the_goals_needed_or_after_its_time_and_golden_goal() {
    let second = TICKS_PER_SECOND;
    assert!(!decided([4, 2], 5, 10 * second));
    assert!(decided([5, 2], 5, 10 * second));
    assert!(decided([1, 3], 3, 10 * second));
    // the time is up: the side ahead wins, a tie plays a golden goal
    let end = TIME_SECS * second;
    assert!(decided([2, 1], 5, end));
    assert!(!decided([2, 2], 5, end));
    assert!(golden_goal([2, 2], end));
    assert!(!golden_goal([2, 2], end - 1));
    assert!(decided([3, 2], 5, end + 5 * second), "the golden goal");
    assert!(decided([2, 2], 5, end + OVERTIME_SECS * second), "a draw");
    assert_eq!(goals_needed("3"), 3);
    assert_eq!(goals_needed("7"), 7);
    assert_eq!(goals_needed("4"), GOALS_DEFAULT);
    assert_eq!(placements([3, 1]), [1, 2]);
    assert_eq!(placements([2, 2]), [1, 1]);
    assert!(won(1, [1, 2]));
    assert!(!won(1, [1, 1]));
    assert_eq!(sceptre_side([1, 2]), Some(0));
    assert_eq!(sceptre_side([3, 2]), Some(1));
    assert_eq!(sceptre_side([2, 2]), None);
}

#[test]
fn the_last_toucher_scores_and_its_team_mate_before_assists() {
    let touch = |player, side, tick| Touch { player, side, tick };
    let window = ASSIST_SECS * TICKS_PER_SECOND;
    // 1 passes to 2, who scores against Givre
    let touches = [touch(5, 1, 0), touch(1, 0, 100), touch(2, 0, 150)];
    let (last, assist) = scorer(&touches, 1).unwrap();
    assert_eq!(last.player, 2);
    assert_eq!(assist.map(|a| a.player), Some(1));
    // a touch of the other side between them does not take the assist away; too long ago does
    let touches = [touch(1, 0, 0), touch(5, 1, 10), touch(2, 0, window + 1)];
    assert_eq!(scorer(&touches, 1).unwrap().1, None);
    let touches = [touch(1, 0, 0), touch(5, 1, 10), touch(2, 0, 50)];
    assert_eq!(scorer(&touches, 1).unwrap().1.map(|a| a.player), Some(1));
    // the scorer's own touches are no assist
    let touches = [touch(2, 0, 0), touch(2, 0, 10)];
    assert_eq!(scorer(&touches, 1).unwrap().1, None);
    // an own goal: the last toucher defends the goal it went into
    let touches = [touch(1, 0, 0), touch(5, 1, 10)];
    let (last, assist) = scorer(&touches, 1).unwrap();
    assert_eq!((last.player, assist), (5, None));
    assert_eq!(scorer(&[], 0), None);
}

#[test]
fn the_side_panel_fits_and_lists_each_side() {
    let rows = vec![
        Row {
            name: "a wizard with a very long name".into(),
            side: 1,
            goals: 12,
            assists: 3,
            knockouts: 7,
        },
        Row {
            name: "Ann".into(),
            side: 0,
            goals: 1,
            assists: 0,
            knockouts: 0,
        },
    ];
    let lines = sidebar([1, 12], 5, 0, &rows, Some(1));
    assert!(lines[5].contains("Ann"), "Braise first");
    for line in &lines {
        let plain: String = line
            .replace("{ember}", "")
            .replace("{frost}", "")
            .replace("{/}", "");
        assert!(plain.chars().count() <= 40, "{plain}");
    }
    assert!(lines.last().unwrap().contains("orb.sidebar.you"));
    let lines = sidebar([2, 2], 5, TIME_SECS * TICKS_PER_SECOND, &rows, None);
    assert!(lines[2].contains("orb.sidebar.golden_goal"));
    assert!(lines.last().unwrap().contains("minigame.spectating"));
}
