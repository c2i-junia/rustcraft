use super::*;

/// The seeds the tests of the strata walk.
const SEEDS: u64 = 300;

#[test]
fn the_octagon_is_walled_all_around_and_the_gallery_is_outside_it() {
    for x in -HALF - WALL - 1..=HALF + WALL + 1 {
        for z in -HALF - WALL - 1..=HALF + WALL + 1 {
            if !inside(x, z) {
                continue;
            }
            for (dx, dz) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
            ] {
                let (nx, nz) = (x + dx, z + dz);
                assert!(
                    inside(nx, nz) || in_wall(nx, nz),
                    "({x}, {z}) opens on ({nx}, {nz})"
                );
            }
        }
    }
    // the corners are cut, the middle of each side is not
    assert!(inside(HALF, 0) && inside(0, -HALF));
    assert!(!inside(HALF, HALF));
    // the gallery stands out of the shaft, beside its walls
    for x in -GALLERY_HALF..=GALLERY_HALF {
        for z in GALLERY_Z - GALLERY_HALF..=GALLERY_Z + GALLERY_HALF {
            assert!(!inside(x, z) && !in_wall(x, z), "({x}, {z})");
            assert_eq!(cell(x, GALLERY_Y, z), Cell::Gallery);
        }
    }
    let [x, y, z] = WAITING_SPAWN;
    assert_eq!(
        cell(x.floor() as i32, y as i32 - 1, z.floor() as i32),
        Cell::Gallery
    );
    assert_eq!(
        cell(x.floor() as i32, y as i32, z.floor() as i32),
        Cell::Air
    );
}

#[test]
fn the_shaft_is_open_from_its_lid_to_its_glowing_bottom() {
    for (x, z) in Stratum::cells() {
        assert_eq!(cell(x, RIM_Y, z), Cell::Lid);
        assert!(matches!(cell(x, BOTTOM_Y, z), Cell::Glow | Cell::Core));
        assert_eq!(cell(x, BOTTOM_Y - 1, z), Cell::Wall, "under the bottom");
        for y in BOTTOM_Y + 1..RIM_Y {
            assert_eq!(cell(x, y, z), Cell::Air, "({x}, {y}, {z})");
        }
        // the server sees a well down to the bottom
        assert_eq!(surface(x, z), Some(BOTTOM_Y));
    }
    // the walls rise from under the bottom to over the lid, lit by rings all the way
    let lit: Vec<i32> = (BOTTOM_Y..=RIM_Y)
        .filter(|&y| cell(HALF + 1, y, 0) == Cell::Glow)
        .collect();
    assert!(lit.windows(2).all(|pair| pair[1] - pair[0] <= GLOW_EVERY));
    assert!(lit.first().is_some_and(|&y| y - BOTTOM_Y <= GLOW_EVERY));
    assert_eq!(cell(HALF + 1, RIM_Y + PARAPET, 0), Cell::Wall);
    assert_eq!(cell(HALF + 1, RIM_Y + PARAPET + 1, 0), Cell::Air);
    // the walls rise over the gallery's floor, a railing, so that it sees down the shaft
    assert_eq!(cell(0, GALLERY_Y + 1, HALF + 1), Cell::Wall);
    assert_eq!(cell(0, GALLERY_Y + 2, HALF + 1), Cell::Air);
    // the box of the worldgen holds the map
    let ([x0, y0, z0], [x1, y1, z1]) = region();
    for x in x0 - 2..=x1 + 2 {
        for z in z0 - 2..=z1 + 2 {
            for y in [y0 - 1, y1 + 1, RIM_Y, BOTTOM_Y, GALLERY_Y] {
                let within =
                    (x0..=x1).contains(&x) && (y0..=y1).contains(&y) && (z0..=z1).contains(&z);
                assert!(within || cell(x, y, z) == Cell::Air, "({x}, {y}, {z})");
            }
        }
    }
}

#[test]
fn the_boxes_of_the_inside_cover_it_exactly() {
    let mut covered = Vec::new();
    for ([x0, y0, z0], [x1, y1, z1]) in inside_boxes(5, 5) {
        assert_eq!((y0, y1), (5, 5));
        for x in x0..=x1 {
            for z in z0..=z1 {
                assert!(inside(x, z), "({x}, {z}) is a wall");
                assert!(!covered.contains(&(x, z)), "({x}, {z}) twice");
                covered.push((x, z));
            }
        }
    }
    assert_eq!(covered.len(), Stratum::cells().count());
}

#[test]
fn the_divers_start_apart_on_the_lid() {
    for divers in 1..=8 {
        let starts: Vec<[f32; 3]> = (0..divers).map(|index| start(index, divers)).collect();
        for (index, [x, y, z]) in starts.iter().enumerate() {
            assert_eq!(*y as i32, RIM_Y + 1);
            assert!(
                inside(x.floor() as i32, z.floor() as i32),
                "{divers}: {index}"
            );
            for [ox, _, oz] in &starts[index + 1..] {
                let apart = ((x - ox).powi(2) + (z - oz).powi(2)).sqrt();
                assert!(apart >= 2.0 * PLAYER_HALF_WIDTH, "{divers}: {apart}");
            }
        }
    }
}

#[test]
fn every_stratum_of_every_seed_lets_a_diver_through_with_room_to_slam_under_it() {
    for seed in 0..SEEDS {
        let layout = layout(seed);
        let strata = &layout.strata;
        assert!(strata.len() > 10, "{seed}: a shaft of a few strata");
        assert_eq!(
            strata[0].kind,
            Kind::Shatter,
            "{seed}: glass first, to learn the slam"
        );
        assert_eq!(strata[0].y, RIM_Y - FIRST_DROP);
        for pair in strata.windows(2) {
            let gap = pair[0].y - pair[1].y;
            assert!((GAP_MIN..=GAP_MAX).contains(&gap), "{seed}: a gap of {gap}");
            // a slam needs 3 blocks of air under the feet: room under each stratum
            assert!(gap > 4, "{seed}");
        }
        let last = strata.last().unwrap();
        assert!(last.y >= BOTTOM_Y + LAST_ROOM, "{seed}: {}", last.y);
        let cells = Stratum::cells().count();
        for stratum in strata {
            assert!(
                stratum.passable(),
                "{seed}: the stratum at {} is shut",
                stratum.y
            );
            let magma = stratum.count(|tile| tile == Tile::Magma);
            assert!(
                magma * 100 <= cells * MAGMA_MAX_PERCENT,
                "{seed}: {magma} magma"
            );
            for x in -HALF..=HALF {
                for z in -HALF..=HALF {
                    if !inside(x, z) {
                        let index = ((x + HALF) as usize) * SIDE + (z + HALF) as usize;
                        assert_eq!(stratum.tiles[index], Tile::Air, "{seed}: in the wall");
                    }
                }
            }
        }
    }
}

#[test]
fn a_seed_lays_the_same_shaft_and_another_seed_another() {
    assert_eq!(layout(42), layout(42));
    let different = (1..20).filter(|&seed| layout(seed) != layout(0)).count();
    assert_eq!(different, 19);
}

#[test]
fn the_open_strata_never_come_three_in_a_row_and_the_magma_grows_with_depth() {
    let (mut top, mut bottom) = (0, 0);
    for seed in 0..SEEDS {
        let kinds: Vec<Kind> = layout(seed).strata.iter().map(|s| s.kind).collect();
        for run in kinds.windows(3) {
            let open = run
                .iter()
                .all(|kind| matches!(kind, Kind::Ledges | Kind::Rings | Kind::Grate));
            assert!(!open, "{seed}: {run:?}");
        }
        for pair in kinds.windows(2) {
            assert!(pair != [Kind::Rings, Kind::Rings], "{seed}");
        }
        for stratum in layout(seed).strata {
            let magma = stratum.count(|tile| tile == Tile::Magma);
            if stratum.y > RIM_Y - DEPTH / 2 {
                top += magma;
            } else {
                bottom += magma;
            }
        }
    }
    assert!(bottom > top, "deeper is hotter: {top} then {bottom}");
}

#[test]
fn the_targets_stand_on_ledges_and_the_rings_have_a_hole_in_a_gold_frame() {
    let (mut targets, mut rings) = (0, 0);
    for seed in 0..SEEDS {
        let layout = layout(seed);
        for &[x, y, z] in &layout.targets {
            assert_eq!(
                layout.tile(x, y - 1, z),
                Tile::Ledge,
                "{seed}: under a target"
            );
            assert_eq!(layout.tile(x, y, z), Tile::Air);
            targets += 1;
        }
        for &[x, y, z] in &layout.rings {
            for dx in -2..=2i32 {
                for dz in -2..=2i32 {
                    let tile = layout.tile(x + dx, y, z + dz);
                    if dx.abs() <= 1 && dz.abs() <= 1 {
                        assert_eq!(tile, Tile::Air, "{seed}: the hole");
                    } else {
                        assert_eq!(tile, Tile::Gold, "{seed}: the frame");
                    }
                }
            }
            rings += 1;
        }
    }
    assert!(
        targets > 0 && rings > 0,
        "some shafts have targets and rings"
    );
}

#[test]
fn a_slam_shatters_the_glass_about_where_it_lands_and_nowhere_else() {
    let cells = shatter_cells(0.5, 0.5, 100);
    assert!(cells.contains(&[0, 100, 0]), "under the feet");
    assert!(cells.contains(&[1, 100, 0]) && cells.contains(&[0, 100, -1]));
    for [x, y, z] in &cells {
        assert_eq!(*y, 100);
        let (dx, dz) = (*x as f32 + 0.5 - 0.5, *z as f32 + 0.5 - 0.5);
        assert!((dx * dx + dz * dz).sqrt() <= SHATTER_RADIUS);
    }
    // against a wall, only the inside
    let edge = shatter_cells(HALF as f32 + 0.5, 0.5, 100);
    assert!(edge.iter().all(|&[x, _, z]| inside(x, z)));
    assert!(edge.contains(&[HALF, 100, 0]));
    // a box over a crack between cells stands over each of them
    assert_eq!(under_box([1.0, 50.0, 1.0]).len(), 4);
    assert_eq!(under_box([0.5, 50.0, 0.5]), vec![(0, 0)]);
}

#[test]
fn a_slam_crushes_the_targets_near_where_it_lands_and_a_dive_counts_a_ring_once_through() {
    let target = [3.5, 100.0, 3.5];
    assert!(crushes([3.5, 100.0, 4.5], target));
    assert!(!crushes([3.5, 100.0, 7.5], target), "too far across");
    assert!(!crushes([3.5, 90.0, 3.5], target), "a ledge under it");
    let ring = [2, 100, -1];
    assert!(through_ring([2.5, 102.0, -0.5], [2.5, 100.0, -0.5], ring));
    assert!(
        through_ring([3.5, 101.0, 0.5], [3.4, 99.0, 0.4], ring),
        "edge of the hole"
    );
    assert!(
        !through_ring([2.5, 99.0, -0.5], [2.5, 97.0, -0.5], ring),
        "already under it"
    );
    assert!(
        !through_ring([6.5, 102.0, -0.5], [6.5, 99.0, -0.5], ring),
        "beside it"
    );
    assert!(
        !through_ring([2.5, 99.0, -0.5], [2.5, 102.0, -0.5], ring),
        "going up"
    );
}

#[test]
fn the_combo_multiplies_its_hits_and_ends_on_the_ground() {
    // the multiplier doubles, by steps, up to a ceiling of its own
    let multipliers: Vec<i64> = (1..30).map(multiplier).collect();
    assert!(multipliers
        .windows(2)
        .all(|pair| pair[1] == pair[0] || pair[1] == 2 * pair[0]));
    assert_eq!(multipliers[0], 1);
    assert!(multipliers.contains(&2) && multipliers.contains(&4) && multipliers.contains(&8));

    let mut diver = Diver::new();
    let first = diver.hit(Hit::Shatter { embers: 0 });
    let mut last = first;
    for _ in 0..10 {
        let gained = diver.hit(Hit::Shatter { embers: 0 });
        assert!(gained >= last, "a longer combo pays more");
        last = gained;
    }
    assert!(last > first);
    assert_eq!(diver.combo, 11);
    assert!(diver.hit(Hit::Shatter { embers: 2 }) > diver.hit(Hit::Shatter { embers: 0 }));
    // a slam that lands on glass stands a tick before it shatters: the combo goes on
    assert_eq!(diver.ground(true), None);
    assert_eq!(diver.ground(false), None);
    for _ in 1..COMBO_GROUND_TICKS {
        assert_eq!(diver.ground(true), None);
    }
    // standing on the ground ends it, once
    assert_eq!(diver.ground(true), Some(13));
    assert_eq!(diver.combo, 0);
    assert_eq!(diver.best_combo, 13);
    assert_eq!(diver.ground(true), None);
    // a new combo starts from the bottom of the multiplier
    assert_eq!(diver.hit(Hit::Shatter { embers: 0 }), first);
    // a burn alone ends the combo and costs points, never below none
    let before = diver.points;
    diver.burn();
    assert_eq!(diver.combo, 0);
    assert!(diver.points < before);
    for _ in 0..1000 {
        diver.burn();
    }
    assert_eq!(diver.points, 0);
}

#[test]
fn the_ceiling_comes_down_faster_and_faster_and_spares_the_bottom() {
    for pace in [Pace::Calm, Pace::Normal, Pace::Fierce] {
        assert_eq!(ceiling(0, pace), CEILING_START);
        assert_eq!(
            ceiling(CEILING_GRACE_TICKS, pace),
            CEILING_START,
            "it waits"
        );
        assert!(
            CEILING_START > (RIM_Y + 1) as f32 + PLAYER_HEIGHT,
            "over the lid"
        );
        let heights: Vec<f32> = (0..ROUND_CAP_SECS * 20)
            .map(|tick| ceiling(tick, pace))
            .collect();
        assert!(
            heights.windows(2).all(|pair| pair[1] <= pair[0]),
            "it never goes up"
        );
        // a second of its fall later on is longer than one early
        let fall = |from: u64| ceiling(from, pace) - ceiling(from + 20, pace);
        assert!(fall(CEILING_GRACE_TICKS + 20 * 30) > fall(CEILING_GRACE_TICKS + 20));
        // it comes down to its stop within the round, never under it
        assert_eq!(*heights.last().unwrap(), CEILING_STOP);
        assert!(heights.iter().all(|&height| height >= CEILING_STOP));
    }
    // a diver standing at the bottom is never burnt
    assert!(!burnt_by_ceiling((BOTTOM_Y + 1) as f32, CEILING_STOP));
    // a fiercer pace is lower at any time after the grace
    for tick in [100, 400, 800] {
        assert!(ceiling(tick, Pace::Fierce) < ceiling(tick, Pace::Normal));
        assert!(ceiling(tick, Pace::Normal) < ceiling(tick, Pace::Calm));
    }
    assert_eq!(Pace::of("fierce"), Pace::Fierce);
    assert_eq!(Pace::of("anything"), Pace::Normal);
}

#[test]
fn a_race_is_won_by_the_first_at_the_bottom_and_a_round_of_points_by_the_points() {
    let diver = |arrived: Option<u64>, deepest: i32, points: i64| Diver {
        arrived,
        deepest,
        points,
        ..Diver::new()
    };
    let divers = [
        diver(Some(900), BOTTOM_Y, 100),
        diver(Some(700), BOTTOM_Y, 10),
        diver(None, 50, 900),
        diver(None, 20, 0),
    ];
    let race = Mode::Multi(Goal::Race);
    assert_eq!(placements(race, &divers), [2, 1, 4, 3]);
    assert!(won(race, &divers[1], 1) && !won(race, &divers[0], 2));
    let score = Mode::Multi(Goal::Score);
    assert_eq!(placements(score, &divers), [2, 3, 1, 4]);
    assert!(won(score, &divers[2], 1));
    // a race nobody finished is won by no one; ties share a place
    let none = [diver(None, 30, 0), diver(None, 30, 0)];
    assert_eq!(placements(race, &none), [1, 1]);
    assert!(!won(race, &none[0], 1));
    // alone, the bottom wins
    assert!(won(Mode::Solo, &divers[0], 1) && !won(Mode::Solo, &divers[2], 1));
    assert_eq!(Mode::of(1, Goal::Score), Mode::Solo);
    assert_eq!(Mode::of(3, Goal::Score), score);
    // the bottom pays more the sooner
    assert!((0..10).all(|order| arrival_bonus(order) >= arrival_bonus(order + 1)));
    assert!(time_bonus(20 * 30) > time_bonus(20 * 50));
    assert_eq!(time_bonus(20 * PAR_SECS * 2), 0);
}

#[test]
fn a_medal_needs_the_bottom_and_rises_with_the_points() {
    assert_eq!(medal(false, i64::MAX), Medal::None);
    assert_eq!(medal(true, 0), Medal::Bronze);
    let medals: Vec<Medal> = (0..3000)
        .step_by(50)
        .map(|points| medal(true, points))
        .collect();
    assert!(medals.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(medals.last(), Some(&Medal::Braise));
    assert!(MEDAL_POINTS
        .windows(2)
        .all(|pair| pair[0].1 < pair[1].1 && pair[0].0 < pair[1].0));
}

#[test]
fn the_side_panel_fits_its_15_lines_whatever_the_divers() {
    let rows: Vec<Row> = (0..8)
        .map(|index| Row {
            name: format!("a_long_name_of_diver_{index}"),
            diver: Diver {
                points: 12_345,
                arrived: (index == 0).then_some(1000),
                out: (index == 1).then_some(true),
                ..Diver::new()
            },
            depth: 192,
        })
        .collect();
    for mode in [
        Mode::Solo,
        Mode::Multi(Goal::Race),
        Mode::Multi(Goal::Score),
    ] {
        for viewer in [Some(3), None] {
            let lines = sidebar(mode, 100.0, &rows, viewer);
            assert!(lines.len() <= 15, "{mode:?}: {}", lines.len());
            for line in lines.iter().filter(|line| !line.starts_with('\u{1F}')) {
                assert!(line.chars().count() <= 40, "{line}");
            }
        }
    }
    assert_eq!(depth((RIM_Y + 1) as f32), 0);
    assert_eq!(depth((BOTTOM_Y + 1) as f32), DEPTH);
    assert!(at_bottom([0.5, (BOTTOM_Y + 1) as f32, 0.5]));
    assert!(!at_bottom([0.5, (BOTTOM_Y + 3) as f32, 0.5]));
    assert_eq!(clock(20 * 75 + 10), "1:15.5");
}
