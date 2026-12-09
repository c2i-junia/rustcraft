use super::*;

fn centre(cell: [i32; 3]) -> [f32; 3] {
    cell.map(|c| c as f32 + 0.5)
}

fn plus(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// The walls by their gravity, each with the cell of air against it at `along`, row `y`.
fn wall_cell(dir: Dir, along: i32, y: i32) -> [i32; 3] {
    match dir {
        Dir::East => [HALF, y, along],
        Dir::West => [-HALF, y, along],
        Dir::South => [along, y, HALF],
        Dir::North => [along, y, -HALF],
        _ => unreachable!("not a wall"),
    }
}

const WALLS: [Dir; 4] = [Dir::East, Dir::West, Dir::South, Dir::North];

/// The centre of a body standing on the face a `dir` away from the cell of air `cell`, its feet
/// against the face, shifted `side` along the face.
fn standing(cell: [i32; 3], dir: Dir) -> [f32; 3] {
    let up = dir.up();
    let c = centre(cell);
    [0, 1, 2].map(|i| c[i] + up[i] as f32 * (HALF_HEIGHT - 0.5 - 0.001))
}

#[test]
fn the_cube_is_shut_on_every_side_so_that_nobody_falls_out() {
    for a in -SHELL..=SHELL {
        for b in -SHELL..=SHELL {
            for (x, y, z) in [
                (a, FLOOR_Y - 1, b),
                (a, CEILING_Y + 1, b),
                (SHELL, FLOOR_Y + (a + SHELL).min(2 * HALF), b),
                (-SHELL, FLOOR_Y + (a + SHELL).min(2 * HALF), b),
                (b, FLOOR_Y + (a + SHELL).min(2 * HALF), SHELL),
                (b, FLOOR_Y + (a + SHELL).min(2 * HALF), -SHELL),
            ] {
                assert!(cell(x, y, z).is_solid(), "a hole at {x} {y} {z}");
            }
        }
    }
    // and nothing outside it
    assert_eq!(cell(SHELL + 1, FLOOR_Y + 3, 0), Cell::Air);
    assert_eq!(cell(0, CEILING_Y + 2, 0), Cell::Air);
    assert_eq!(cell(0, FLOOR_Y - 2, 0), Cell::Air);
}

#[test]
fn inside_the_cube_only_the_prism_and_the_crystals_are_not_air() {
    for x in -HALF..=HALF {
        for z in -HALF..=HALF {
            for y in FLOOR_Y..=CEILING_Y {
                let c = cell(x, y, z);
                match c {
                    Cell::Air | Cell::Crystal(_) => assert!(!in_prism(x, y, z)),
                    Cell::Prism | Cell::PrismEdge => assert!(in_prism(x, y, z)),
                    other => panic!("{other:?} at {x} {y} {z}"),
                }
            }
        }
    }
}

#[test]
fn each_wall_has_its_colour_and_dark_lanes_at_its_corners() {
    for dir in WALLS {
        let pull = dir.pull();
        let face = |along, y| plus(wall_cell(dir, along, y), pull);
        let [x, y, z] = face(0, FLOOR_Y + 1);
        assert_eq!(cell(x, y, z), Cell::Wall(dir), "{dir:?}");
        for along in [WALL_REACH + 1, HALF, -WALL_REACH - 1, -HALF] {
            let [x, y, z] = face(along, FLOOR_Y + 5);
            assert_eq!(cell(x, y, z), Cell::Lane, "{dir:?} {along}");
        }
    }
    assert_eq!(cell(0, CEILING_Y + 1, 0), Cell::Skylight);
    assert_eq!(cell(HALF, CEILING_Y + 1, 0), Cell::Ceiling);
    assert_eq!(cell(0, FLOOR_Y - 1, 1), Cell::Floor);
    assert_eq!(cell(3, FLOOR_Y - 1, -9), Cell::Light);
}

#[test]
fn every_crystal_sits_in_the_air_of_the_cube_held_by_a_solid_block() {
    let all = crystals();
    for crystal in &all {
        let [x, y, z] = crystal.cell;
        assert_eq!(cell(x, y, z), Cell::Crystal(crystal.pull));
        let [hx, hy, hz] = plus(crystal.cell, crystal.pull.pull());
        assert!(cell(hx, hy, hz).is_solid(), "{crystal:?} held by nothing");
    }
    let mut cells: Vec<[i32; 3]> = all.iter().map(|c| c.cell).collect();
    cells.sort();
    cells.dedup();
    assert_eq!(cells.len(), all.len(), "two crystals in a cell");
}

#[test]
fn a_crystal_holds_nine_by_nine_cells_four_deep_as_the_engine() {
    let crystal = Crystal {
        cell: [16, 22, 12],
        pull: Dir::East,
    };
    assert!(crystal.holds([16.5, 22.5, 12.5]));
    assert!(crystal.holds([13.2, 18.1, 16.9]), "corner");
    assert!(!crystal.holds([12.9, 22.5, 12.5]), "too deep");
    assert!(!crystal.holds([17.5, 22.5, 12.5]), "behind");
    assert!(!crystal.holds([15.5, 27.2, 12.5]), "too far");
}

#[test]
fn the_sticky_rule_keeps_a_gravity_its_field_holds_and_else_takes_the_nearest() {
    let all = [
        Crystal {
            cell: [9, 5, 5],
            pull: Dir::East,
        },
        Crystal {
            cell: [5, 9, 5],
            pull: Dir::Up,
        },
    ];
    let both = [8.5, 7.5, 5.5];
    assert_eq!(gravity_at(&all, both, Dir::East), Dir::East);
    assert_eq!(gravity_at(&all, both, Dir::Up), Dir::Up);
    assert_eq!(gravity_at(&all, both, Dir::Down), Dir::East, "nearer");
    assert_eq!(gravity_at(&all, [1.5, 1.5, 1.5], Dir::East), Dir::Down);
}

#[test]
fn a_player_standing_anywhere_on_a_wall_between_its_lanes_keeps_its_gravity() {
    let all = crystals();
    for dir in WALLS {
        for along in -WALL_REACH..=WALL_REACH {
            for y in FLOOR_Y..=WALL_TOP {
                let body = standing(wall_cell(dir, along, y), dir);
                assert_eq!(gravity_at(&all, body, dir), dir, "{dir:?} {along} {y}");
            }
        }
    }
}

#[test]
fn walking_along_a_wall_into_a_lane_takes_its_gravity_away_and_drops_the_player() {
    let all = crystals();
    for dir in WALLS {
        for along in [WALL_REACH + 1, -WALL_REACH - 1] {
            // under the ceiling's reach: down to the floor
            for y in FLOOR_Y..CEILING_Y - FIELD_DEPTH + 1 {
                let body = standing(wall_cell(dir, along, y), dir);
                assert_eq!(gravity_at(&all, body, dir), Dir::Down, "{dir:?} {y}");
            }
            // falling down the lane, nothing turns it before the floor
            for y in FLOOR_Y..=CEILING_Y - FIELD_DEPTH {
                let falling = centre(wall_cell(dir, along, y));
                assert_eq!(gravity_at(&all, falling, Dir::Down), Dir::Down);
            }
        }
    }
}

#[test]
fn walking_up_a_wall_past_its_fields_stands_the_player_on_the_ceiling() {
    let all = crystals();
    for dir in WALLS {
        for along in -WALL_REACH..=WALL_REACH {
            // just past the walls' last row, the ceiling's field takes the body...
            let body = standing(wall_cell(dir, along, WALL_TOP + 1), dir);
            assert_eq!(gravity_at(&all, body, dir), Dir::Up, "{dir:?} {along}");
            // ...and keeps it where its feet turn it (`shared::world::crystals::reanchor`): lying
            // under the ceiling 0.9 lower, nudged 0.3 off the wall
            let up = dir.up();
            let turned = [0, 1, 2].map(|i| body[i] - up[i] as f32 * 0.6 - [0.0, 0.9, 0.0][i]);
            assert_eq!(gravity_at(&all, turned, Dir::Up), Dir::Up, "{dir:?}");
        }
    }
}

#[test]
fn the_ceiling_holds_its_ring_and_its_skylight_drops_onto_the_prism() {
    let all = crystals();
    for x in -HALF..=HALF {
        for z in -HALF..=HALF {
            let body = standing([x, CEILING_Y, z], Dir::Up);
            let sky = x.abs() <= SKYLIGHT && z.abs() <= SKYLIGHT;
            let expected = if sky { Dir::Down } else { Dir::Up };
            assert_eq!(gravity_at(&all, body, Dir::Up), expected, "{x} {z}");
            if sky {
                // the fall goes straight onto the Prism's top
                for y in PRISM_TOP + 1..=CEILING_Y {
                    assert_eq!(gravity_at(&all, centre([x, y, z]), Dir::Down), Dir::Down);
                }
                assert!(in_prism(x, PRISM_TOP, z), "{x} {z} misses the Prism");
            }
        }
    }
}

#[test]
fn the_floor_is_down_away_from_the_walls_and_walking_to_a_wall_stands_the_player_on_it() {
    let all = crystals();
    let inner = HALF - FIELD_DEPTH;
    for x in -inner..=inner {
        for z in -inner..=inner {
            // standing, and jumping but under the Prism, whose bottom a jump reaches
            let under = x.abs() <= PRISM_HALF && z.abs() <= PRISM_HALF;
            let rows = if under { 1 } else { 3 };
            for y in FLOOR_Y..FLOOR_Y + rows {
                assert_eq!(gravity_at(&all, centre([x, y, z]), Dir::Down), Dir::Down);
            }
        }
    }
    for dir in WALLS {
        for along in -WALL_REACH..=WALL_REACH {
            // 2 cells from the wall, on the floor: the wall's field takes the body, and keeps it
            // where its feet turn it, lying 0.9 nearer the middle
            let [x, _, z] = plus(wall_cell(dir, along, FLOOR_Y), dir.up());
            let body = [x as f32 + 0.5, FLOOR_Y as f32 + HALF_HEIGHT, z as f32 + 0.5];
            assert_eq!(gravity_at(&all, body, Dir::Down), dir, "{dir:?} {along}");
            // its feet kept, nudged 0.3 off the floor
            let up = dir.up();
            let lying = [0, 1, 2].map(|i| body[i] + up[i] as f32 * 0.9 - [0.0, 0.6, 0.0][i]);
            assert_eq!(gravity_at(&all, lying, dir), dir, "{dir:?} {along}");
        }
    }
}

#[test]
fn walking_off_the_top_of_the_prism_stands_the_player_on_its_side() {
    let all = crystals();
    let p = PRISM_HALF + 1;
    let reach = PRISM_HALF - 1;
    for (dir, side) in [
        (Dir::East, [-p, 0, 0]),
        (Dir::West, [p, 0, 0]),
        (Dir::South, [0, 0, -p]),
        (Dir::North, [0, 0, p]),
    ] {
        for a in -reach..=reach {
            let cell = |y: i32| match dir {
                Dir::East | Dir::West => [side[0], y, a],
                _ => [a, y, side[2]],
            };
            // past the top's edge, as the body falls off it
            let off = centre(cell(PRISM_TOP + 1));
            assert_eq!(gravity_at(&all, off, Dir::Down), dir, "{dir:?} {a}");
            // down the side, its gravity holds to the bottom row...
            for y in PRISM_BOTTOM..=PRISM_TOP {
                let body = standing(cell(y), dir);
                assert_eq!(gravity_at(&all, body, dir), dir, "{dir:?} {a} {y}");
            }
            // ...but not past it: walked down past its bottom row, the body drops, and nothing
            // turns its fall to the floor (the bottom's field is not beside the side)
            for y in FLOOR_Y..PRISM_BOTTOM {
                let body = centre(cell(y));
                assert_eq!(gravity_at(&all, body, dir), Dir::Down, "{dir:?} {a} {y}");
            }
        }
    }
}

#[test]
fn a_jump_from_the_floor_under_the_prism_stands_the_player_on_its_bottom() {
    let all = crystals();
    // a jump lifts the body's centre this much above where it stands (`shared::players`)
    let apex = 1.25;
    let reach = PRISM_HALF - 1;
    for x in -reach..=reach {
        for z in -reach..=reach {
            let body = centre([x, FLOOR_Y, z]);
            let stands = [body[0], FLOOR_Y as f32 + HALF_HEIGHT, body[2]];
            assert_eq!(gravity_at(&all, stands, Dir::Down), Dir::Down, "{x} {z}");
            let jumped = [stands[0], stands[1] + apex, stands[2]];
            assert_eq!(gravity_at(&all, jumped, Dir::Down), Dir::Up, "{x} {z}");
            // and the bottom holds it, standing upside down against it
            let hangs = standing([x, PRISM_BOTTOM - 1, z], Dir::Up);
            assert_eq!(gravity_at(&all, hangs, Dir::Up), Dir::Up, "{x} {z}");
        }
    }
}

#[test]
fn the_dark_edges_of_the_prism_drop_the_player_to_the_floor() {
    let all = crystals();
    let p = PRISM_HALF + 1;
    // beside a vertical edge, on a side
    for y in PRISM_BOTTOM..=PRISM_TOP {
        let body = standing([-p, y, PRISM_HALF], Dir::East);
        assert_eq!(gravity_at(&all, body, Dir::East), Dir::Down, "{y}");
    }
    // under the rim of the bottom
    for a in -PRISM_HALF..=PRISM_HALF {
        for cell in [
            [PRISM_HALF, PRISM_BOTTOM - 1, a],
            [a, PRISM_BOTTOM - 1, -PRISM_HALF],
        ] {
            let body = standing(cell, Dir::Up);
            assert_eq!(gravity_at(&all, body, Dir::Up), Dir::Down, "{cell:?}");
        }
    }
    // and nothing turns the fall from there to the floor
    for y in FLOOR_Y..PRISM_BOTTOM {
        assert_eq!(
            gravity_at(&all, centre([-p, y, PRISM_HALF]), Dir::Down),
            Dir::Down
        );
        assert_eq!(
            gravity_at(&all, centre([PRISM_HALF, y, 0]), Dir::Down),
            Dir::Down
        );
    }
}

#[test]
fn every_spot_lies_in_the_air_against_a_solid_face_where_a_player_stands_its_gravity() {
    let all = crystals();
    let spots = spots();
    for spot in &spots {
        let [x, y, z] = spot.cell;
        assert_eq!(cell(x, y, z), Cell::Air, "{spot:?}");
        let [fx, fy, fz] = spot.face();
        assert!(cell(fx, fy, fz).is_solid(), "{spot:?} on nothing");
        // room for a body standing there
        let [hx, hy, hz] = plus(spot.cell, spot.surface.gravity().up());
        assert!(!cell(hx, hy, hz).is_solid(), "{spot:?} has no room");
        let gravity = spot.surface.gravity();
        assert_eq!(gravity_at(&all, spot.stand(), gravity), gravity, "{spot:?}");
        // the floor and the Prism's top keep the world's gravity, field or not
        if gravity == Dir::Down {
            assert_eq!(gravity_at(&all, spot.stand(), Dir::Down), Dir::Down);
        }
    }
    let mut cells: Vec<[i32; 3]> = spots.iter().map(|s| s.cell).collect();
    cells.sort();
    cells.dedup();
    assert_eq!(cells.len(), spots.len(), "a spot twice");
}

#[test]
fn every_face_of_the_cube_and_of_the_prism_has_spots() {
    let spots = spots();
    let mut faces = vec![
        Surface::Floor,
        Surface::Ceiling,
        Surface::PrismTop,
        Surface::PrismBottom,
    ];
    for dir in WALLS {
        faces.push(Surface::Wall(dir));
        faces.push(Surface::PrismSide(dir));
    }
    for face in faces {
        assert!(
            spots.iter().any(|spot| spot.surface == face),
            "{face:?} has none"
        );
    }
    // every gravity has some
    for dir in Dir::ALL {
        assert!(spots.iter().any(|spot| spot.surface.gravity() == dir));
    }
}

#[test]
fn the_players_start_apart_on_the_floor_facing_the_middle() {
    let all = crystals();
    for of in 1..=8 {
        let places: Vec<([f32; 3], f32)> = (0..of).map(|i| start(i, of)).collect();
        for (i, (feet, yaw)) in places.iter().enumerate() {
            assert_eq!(feet[1], FLOOR_Y as f32);
            let body = [feet[0], feet[1] + HALF_HEIGHT, feet[2]];
            assert_eq!(gravity_at(&all, body, Dir::Down), Dir::Down);
            assert!(inside(body));
            // facing the middle: its look points back toward it
            let rad = yaw.to_radians();
            let look = [-rad.sin(), -rad.cos()];
            let to_middle = [MIDDLE[0] - feet[0], MIDDLE[2] - feet[2]];
            assert!(
                look[0] * to_middle[0] + look[1] * to_middle[1] > 0.0,
                "{i}/{of}"
            );
            for (other, _) in &places[..i] {
                assert!(other != feet, "{i}/{of} on another");
            }
        }
    }
    let waiting = [
        WAITING_SPAWN[0],
        WAITING_SPAWN[1] + HALF_HEIGHT,
        WAITING_SPAWN[2],
    ];
    assert_eq!(gravity_at(&all, waiting, Dir::Down), Dir::Down);
}

#[test]
fn a_body_out_of_the_shell_is_not_inside() {
    assert!(inside(MIDDLE));
    assert!(inside([HALF as f32, CEILING_Y as f32, -(HALF as f32)]));
    assert!(!inside([0.5, (FLOOR_Y - 10) as f32, 0.5]));
    assert!(!inside([40.0, MIDDLE[1], 0.5]));
}

#[test]
fn the_combo_climbs_from_face_to_face_and_falls_on_one_face_or_when_late() {
    let second = TICKS_PER_SECOND;
    let mut combo = Combo::default();
    assert_eq!(combo.catch(Dir::Down, 0), MULTIPLIERS[0]);
    // quick, from face to face: up to the top, and it stays there
    let mut now = 0;
    let mut seen = vec![combo.multiplier()];
    for dir in [Dir::East, Dir::Up, Dir::West, Dir::North, Dir::South] {
        now += 2 * second;
        seen.push(combo.catch(dir, now));
    }
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
    assert_eq!(combo.multiplier(), *MULTIPLIERS.last().unwrap());
    // on the same face: a step down
    let before = combo.multiplier();
    now += second;
    assert!(combo.catch(Dir::South, now) < before);
    // too late: back to the first step, whatever the face
    now += (COMBO_SECS + 1) * second;
    assert_eq!(combo.catch(Dir::Down, now), MULTIPLIERS[0]);
    assert_eq!(combo.best(), *MULTIPLIERS.last().unwrap(), "the best kept");
}

#[test]
fn a_combo_runs_out_once_when_no_shard_follows_in_time() {
    let mut combo = Combo::default();
    combo.catch(Dir::Down, 0);
    combo.catch(Dir::Up, 10);
    assert!(combo.multiplier() > MULTIPLIERS[0]);
    assert!(!combo.expire(10 + COMBO_SECS * TICKS_PER_SECOND));
    assert!(combo.expire(11 + COMBO_SECS * TICKS_PER_SECOND));
    assert_eq!(combo.multiplier(), MULTIPLIERS[0]);
    assert!(!combo.expire(1000), "once");
    assert!(!Combo::default().expire(1000), "nothing to lose");
}

#[test]
fn rarer_shards_are_worth_more_and_an_overcharge_doubles_them() {
    assert!(Kind::Gold.value() > Kind::Spark.value());
    assert!(Kind::Ember.value() > Kind::Gold.value());
    for kind in [Kind::Spark, Kind::Gold, Kind::Ember] {
        assert_eq!(points(kind, 1, false), kind.value());
        assert_eq!(points(kind, 3, false), 3 * kind.value());
        assert_eq!(points(kind, 3, true), 2 * points(kind, 3, false));
    }
}

#[test]
fn the_medals_climb_in_order_and_ask_more_of_a_longer_round() {
    for minutes in MINUTES_CHOICES {
        let needs: Vec<u32> = Medal::ALL.iter().map(|m| m.needs(minutes)).collect();
        assert!(needs.windows(2).all(|w| w[0] < w[1]), "{needs:?}");
        assert_eq!(medal(0, minutes), None);
        assert_eq!(medal(needs[0] - 1, minutes), None);
        for (i, &need) in needs.iter().enumerate() {
            assert_eq!(medal(need, minutes), Some(Medal::ALL[i]));
            assert_eq!(next_medal(need - 1, minutes), Some((Medal::ALL[i], need)));
        }
        assert_eq!(next_medal(u32::MAX, minutes), None);
    }
    for medal in Medal::ALL {
        assert!(medal.needs(2) < medal.needs(3));
        assert!(medal.needs(3) < medal.needs(5));
    }
}

#[test]
fn players_level_on_points_share_a_place_and_a_player_alone_wins_by_a_medal() {
    assert_eq!(placements(&[30, 50, 30, 10]), [2, 1, 2, 4]);
    assert_eq!(placements(&[0, 0]), [1, 1]);
    // among others: the first with points
    assert!(won(1, 40, false, 3));
    assert!(!won(2, 40, false, 3));
    assert!(!won(1, 0, false, 3), "nobody caught anything");
    // alone: a medal
    let bronze = Medal::Bronze.needs(3);
    assert!(won(1, bronze, true, 3));
    assert!(!won(1, bronze - 1, true, 3));
}

#[test]
fn a_round_ends_at_the_end_of_its_time_and_not_before() {
    for minutes in MINUTES_CHOICES {
        let end = round_ticks(minutes);
        assert!(!over(end - 1, minutes));
        assert!(over(end, minutes));
        assert_eq!(left_ticks(end - 20, minutes), 20);
        assert_eq!(left_ticks(end + 5, minutes), 0);
    }
    assert!(round_ticks(2) < round_ticks(3));
    assert_eq!(minutes("5"), 5);
    assert_eq!(minutes("nonsense"), MINUTES_DEFAULT);
    assert_eq!(minutes("7"), MINUTES_DEFAULT, "not a choice");
}

#[test]
fn surges_come_regularly_but_never_at_the_start_or_the_end() {
    let every = SURGE_SECS * TICKS_PER_SECOND;
    assert!(!surge_due(0, 3));
    assert!(surge_due(every, 3));
    assert!(!surge_due(every + 1, 3));
    assert!(surge_due(2 * every, 3));
    assert!(!surge_due(round_ticks(3), 3));
    let count = (0..round_ticks(3)).filter(|&t| surge_due(t, 3)).count() as u64;
    assert_eq!(count, round_ticks(3) / every - 1);
}

#[test]
fn a_new_shard_never_lands_on_another_and_goes_to_another_face_and_gravity() {
    let spots = spots();
    let mut rng = Rng::new(7);
    let mut seen = Vec::new();
    for round in 0..400 {
        let taken: Vec<Spot> = (0..3)
            .map(|i| spots[(round * 37 + i * 101) % spots.len()])
            .collect();
        let avoid = Some(Dir::ALL[round % 6]);
        let spot = pick_spot(&mut rng, &spots, &taken, avoid, &[]).unwrap();
        assert!(taken.iter().all(|t| t.cell != spot.cell));
        assert_ne!(Some(spot.surface.gravity()), avoid);
        assert!(taken.iter().all(|t| t.surface != spot.surface));
        seen.push(spot.surface);
    }
    // every face comes up
    seen.sort();
    seen.dedup();
    let mut faces: Vec<Surface> = spots.iter().map(|s| s.surface).collect();
    faces.sort();
    faces.dedup();
    assert_eq!(seen, faces);
}

#[test]
fn a_new_shard_keeps_clear_of_the_players_when_it_can() {
    let spots = spots();
    let mut rng = Rng::new(3);
    let floor_players: Vec<[f32; 3]> = (-1..=1)
        .map(|x| [x as f32 * 3.0, FLOOR_Y as f32 + 0.9, 0.5])
        .collect();
    for _ in 0..200 {
        let spot = pick_spot(&mut rng, &spots, &[], None, &floor_players).unwrap();
        for p in &floor_players {
            let d: f32 = (0..3).map(|i| (spot.centre()[i] - p[i]).powi(2)).sum();
            assert!(d >= SPAWN_CLEARANCE.powi(2), "{spot:?} next to {p:?}");
        }
    }
    // with only taken spots left, none
    assert_eq!(
        pick_spot(&mut rng, &spots[..1], &spots[..1], None, &[]),
        None
    );
}

#[test]
fn the_nearest_player_within_reach_catches_a_shard() {
    let spot = Spot {
        cell: [0, FLOOR_Y, 0],
        surface: Surface::Floor,
    };
    let near = spot.stand();
    let nearer = spot.centre();
    let far = [5.0, FLOOR_Y as f32, 5.0];
    assert_eq!(catcher(&spot, &[far]), None);
    assert_eq!(catcher(&spot, &[far, near]), Some(1));
    assert_eq!(catcher(&spot, &[near, nearer]), Some(1));
    assert_eq!(catcher(&spot, &[near, near]), Some(0), "the first as near");
}

#[test]
fn more_players_have_more_shards_out_within_bounds() {
    let counts: Vec<usize> = (1..=8).map(shard_count).collect();
    assert!(counts.windows(2).all(|w| w[0] <= w[1]));
    assert!(counts[0] >= 2, "a player alone has a choice");
    assert!(counts[7] < spots().len());
}

/// The length of a plain line of the side panel as the kit counts it: its colour tags not
/// counted.
fn visible(line: &str) -> usize {
    let mut plain = String::new();
    let mut tag = false;
    for c in line.chars() {
        match c {
            '{' => tag = true,
            '}' if tag => tag = false,
            _ if !tag => plain.push(c),
            _ => {}
        }
    }
    plain.chars().count()
}

#[test]
fn the_side_panel_lists_the_points_and_tells_a_player_alone_its_next_medal() {
    let row = |name: &str, score| Row {
        name: name.to_string(),
        score,
        shards: score / 10,
    };
    let rows = [row("Ann", 40), row("Bob-with-a-very-long-name", 120)];
    let lines = sidebar(1234, &rows, Some((0, 2)), Some(Dir::Up), 3);
    for line in lines.iter().filter(|l| !l.starts_with('\u{1F}')) {
        assert!(visible(line) <= 40, "{line}");
    }
    // the best first, the viewer marked
    let bob = lines.iter().position(|l| l.contains("Bob")).unwrap();
    let ann = lines.iter().position(|l| l.contains("Ann")).unwrap();
    assert!(bob < ann);
    assert!(lines[ann].starts_with("{ember}"));
    assert!(lines
        .iter()
        .any(|l| l.contains("vertigo.sidebar.overcharged")));
    assert!(!lines
        .iter()
        .any(|l| l.contains("vertigo.sidebar.next_medal")));
    // alone: the next medal
    let alone = sidebar(1234, &rows[..1], Some((0, 1)), None, 3);
    assert!(alone
        .iter()
        .any(|l| l.contains("vertigo.sidebar.next_medal")));
    // watching
    let watching = sidebar(1234, &rows, None, None, 3);
    assert!(watching.iter().any(|l| l.contains("minigame.spectating")));
}
