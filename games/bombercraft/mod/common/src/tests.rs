use super::*;

/// The arena of `size` with crates on `crates` only.
fn with_crates(size: i32, crates: &[Cell]) -> Arena {
    let mut arena = Arena::empty(size);
    for &cell in crates {
        let index = arena.index(cell).unwrap();
        assert_eq!(arena.tiles[index], Tile::Open, "{cell:?} is free");
        arena.tiles[index] = Tile::Crate;
    }
    arena
}

fn bomb(cell: Cell, owner: u64, range: i32) -> Bomb {
    Bomb {
        cell,
        owner,
        range,
        blows_at: 0,
    }
}

fn cells_of(blast: &Blast) -> Vec<Cell> {
    blast.flames.iter().map(|&(cell, _)| cell).collect()
}

/// The cells of `zone` that `from` reaches walking through `zone` alone.
fn reachable(zone: &[Cell], from: Cell) -> Vec<Cell> {
    let mut seen = vec![from];
    let mut next = 0;
    while next < seen.len() {
        let cell = seen[next];
        next += 1;
        for (di, dj) in AXES {
            let step = (cell.0 + di, cell.1 + dj);
            if zone.contains(&step) && !seen.contains(&step) {
                seen.push(step);
            }
        }
    }
    seen
}

#[test]
fn every_arena_is_walled_with_pillars_on_even_cells_and_crates_only_on_free_cells() {
    for size in SIZES {
        for seed in 0..8 {
            let starts = starts(size, 8);
            let arena = Arena::generate(size, &starts, &mut Rng(seed));
            for cell in arena.cells() {
                let (i, j) = cell;
                let border = i == 0 || j == 0 || i == size - 1 || j == size - 1;
                match arena.tile(cell) {
                    Tile::Wall => assert!(border, "{cell:?}"),
                    Tile::Pillar => assert!(!border && i % 2 == 0 && j % 2 == 0, "{cell:?}"),
                    Tile::Crate | Tile::Open => {
                        assert!(!border && (i % 2 == 1 || j % 2 == 1), "{cell:?}")
                    }
                }
                if arena.hidden(cell).is_some() {
                    assert_eq!(arena.tile(cell), Tile::Crate, "a power-up hides in a crate");
                }
            }
            assert!(arena.crates() > 0, "a maze of crates");
            assert_eq!(arena.tile((-1, 3)), Tile::Wall, "past the arena");
        }
    }
}

#[test]
fn every_start_is_free_and_its_safe_zone_has_no_crate() {
    for size in SIZES {
        for count in 1..=8 {
            let starts = starts(size, count);
            assert_eq!(starts.len(), count);
            for (k, start) in starts.iter().enumerate() {
                assert!(!starts[..k].contains(start), "{start:?} once");
            }
            for seed in 0..4 {
                let arena = Arena::generate(size, &starts, &mut Rng(seed));
                for &start in &starts {
                    let zone = safe_zone(size, start);
                    assert!(zone.len() >= 3, "an L or a T: {zone:?}");
                    for cell in zone {
                        assert_eq!(arena.tile(cell), Tile::Open, "{size} {start:?} {cell:?}");
                    }
                }
            }
        }
    }
}

/// A sapper who drops its first bomb where it starts, as a beginner does, can walk to a cell of
/// its safe zone the blast does not reach, whatever crates are about and whatever its kit's
/// range: no start is a trap.
#[test]
fn a_sapper_can_drop_its_first_bomb_where_it_starts_and_shelter_from_it() {
    for boosted in [false, true] {
        let range = Kit::start(boosted).range;
        for size in SIZES {
            let arena = Arena::generate(size, &starts(size, 8), &mut Rng(3));
            for start in spawns(size) {
                let zone = safe_zone(size, start);
                let burnt = cross(&arena, start, range);
                let shelters: Vec<Cell> = reachable(&zone, start)
                    .into_iter()
                    .filter(|cell| !burnt.contains(cell))
                    .collect();
                assert!(
                    !shelters.is_empty(),
                    "{size} {start:?} range {range}: {zone:?}"
                );
                // and so does a bomb of the longest range
                let burnt = cross(&arena, start, MAX_RANGE);
                assert!(shelters.iter().all(|cell| !burnt.contains(cell)));
            }
        }
    }
}

#[test]
fn a_blast_is_a_cross_stopped_by_the_pillars_and_the_wall() {
    let arena = Arena::empty(15);
    // in a lane: as far as the range, both ways
    let mut bombs = vec![bomb((5, 1), 1, 3)];
    let blast = detonate(&arena, &mut bombs, 0, &[]);
    let cells = cells_of(&blast);
    for cell in [(5, 1), (2, 1), (8, 1), (5, 2), (5, 4)] {
        assert!(cells.contains(&cell), "{cell:?} in {cells:?}");
    }
    assert!(!cells.contains(&(9, 1)), "past the range");
    assert!(!cells.contains(&(5, 0)), "the wall stops it");
    assert!(bombs.is_empty(), "the bomb went");

    // between two pillars: nothing along the column
    let mut bombs = vec![bomb((4, 1), 1, 5)];
    let cells = cells_of(&detonate(&arena, &mut bombs, 0, &[]));
    assert!(cells.iter().all(|&(i, j)| j == 1 || i != 4), "{cells:?}");
    assert!(!cells.contains(&(4, 2)), "a pillar stops it");
    for cell in &cells {
        assert_eq!(arena.tile(*cell), Tile::Open, "never on a pillar or a wall");
    }
    // a long range runs along the lanes, never out of the arena
    let mut bombs = vec![bomb((1, 1), 1, 30)];
    let cells = cells_of(&detonate(&arena, &mut bombs, 0, &[]));
    assert!(cells.contains(&(13, 1)) && cells.contains(&(1, 13)));
    assert!(cells.iter().all(|&cell| arena.tile(cell) == Tile::Open));
}

#[test]
fn a_blast_breaks_only_the_first_crate_on_each_axis() {
    let arena = with_crates(15, &[(4, 1), (6, 1), (1, 3)]);
    let mut bombs = vec![bomb((1, 1), 1, 8)];
    let blast = detonate(&arena, &mut bombs, 0, &[]);
    assert_eq!(blast.crates.len(), 2, "{blast:?}");
    assert!(blast.crates.contains(&(4, 1)) && blast.crates.contains(&(1, 3)));
    let cells = cells_of(&blast);
    assert!(cells.contains(&(4, 1)), "the crate burns with its cell");
    assert!(!cells.contains(&(5, 1)) && !cells.contains(&(6, 1)));
    assert!(!cells.contains(&(1, 4)));
}

#[test]
fn a_bomb_reached_by_a_blast_goes_off_with_its_own_range_and_owner() {
    let arena = Arena::empty(15);
    let mut bombs = vec![bomb((1, 1), 1, 2), bomb((3, 1), 2, 6), bomb((13, 13), 3, 2)];
    let blast = detonate(&arena, &mut bombs, 0, &[]);
    let gone: Vec<u64> = blast.bombs.iter().map(|b| b.owner).collect();
    assert_eq!(gone, [1, 2], "the first, then the one it reached");
    assert_eq!(bombs.len(), 1, "a bomb out of reach stays");
    let owner_of = |cell: Cell| blast.flames.iter().find(|f| f.0 == cell).map(|f| f.1);
    assert_eq!(
        owner_of((3, 1)),
        Some(1),
        "the first blast reached it first"
    );
    assert_eq!(
        owner_of((9, 1)),
        Some(2),
        "past the first range: the second bomb's"
    );
    assert_eq!(owner_of((3, 7)), Some(2), "along the second bomb's column");
    let cells = cells_of(&blast);
    for (k, cell) in cells.iter().enumerate() {
        assert!(!cells[..k].contains(cell), "{cell:?} burns once");
    }
}

#[test]
fn a_crate_stops_the_chain_too() {
    // the second bomb stands past a crate: the first breaks the crate, never reaches the bomb
    let arena = with_crates(15, &[(3, 1)]);
    let mut bombs = vec![bomb((1, 1), 1, 6), bomb((5, 1), 2, 2)];
    let blast = detonate(&arena, &mut bombs, 0, &[]);
    assert_eq!(blast.bombs.len(), 1);
    assert_eq!(bombs.len(), 1);
    assert_eq!(blast.crates, [(3, 1)]);
}

#[test]
fn a_blast_burns_the_first_power_up_in_its_way_and_stops_there() {
    let arena = Arena::empty(15);
    let mut bombs = vec![bomb((1, 1), 1, 6)];
    let blast = detonate(&arena, &mut bombs, 0, &[(3, 1), (5, 1)]);
    assert_eq!(blast.burnt, [(3, 1)]);
    assert!(!cells_of(&blast).contains(&(4, 1)));
}

#[test]
fn a_bomb_goes_off_when_its_fuse_ends_or_flames_reach_its_cell() {
    let bombs = [
        Bomb {
            blows_at: 100,
            ..bomb((1, 1), 1, 2)
        },
        Bomb {
            blows_at: 60,
            ..bomb((5, 1), 1, 2)
        },
    ];
    assert_eq!(due(&bombs, 59, &[]), None);
    assert_eq!(due(&bombs, 60, &[]), Some(1));
    assert_eq!(due(&bombs, 10, &[(1, 1)]), Some(0), "set off by the flames");
}

#[test]
fn a_broken_crate_gives_its_power_up_once_and_frees_its_cell() {
    let mut arena = with_crates(15, &[(3, 1)]);
    let index = arena.index((3, 1)).unwrap();
    arena.hidden[index] = Some(PowerUp::Range);
    assert_eq!(arena.break_crate((3, 1)), Some(PowerUp::Range));
    assert_eq!(arena.tile((3, 1)), Tile::Open);
    assert_eq!(arena.break_crate((3, 1)), None, "once");
    assert_eq!(arena.break_crate((2, 2)), None, "a pillar stands");
    assert_eq!(arena.tile((2, 2)), Tile::Pillar);
}

#[test]
fn the_kit_takes_power_ups_up_to_what_a_sapper_holds_at_most() {
    let classic = Kit::start(false);
    let boosted = Kit::start(true);
    assert!(boosted.bombs > classic.bombs && boosted.range > classic.range);
    assert!(boosted.speed > classic.speed);
    for power_up in PowerUp::ALL {
        let mut kit = classic;
        assert!(kit.take(power_up), "{power_up:?} gives something");
        let mut taken = 1;
        while kit.take(power_up) {
            taken += 1;
            assert!(taken < 100);
        }
        assert!(kit.bombs <= MAX_BOMBS && kit.range <= MAX_RANGE && kit.speed <= MAX_SPEED);
        assert_ne!(kit, classic);
    }
    let mut kit = classic;
    kit.take(PowerUp::Shield);
    assert!(kit.shield);
    assert!(!kit.take(PowerUp::Shield), "one shield at a time");
}

#[test]
fn every_power_up_is_drawn_and_the_bombs_and_range_the_most() {
    let mut rng = Rng(11);
    let mut counts = [0; 4];
    for _ in 0..4000 {
        let drawn = PowerUp::draw(&mut rng);
        counts[PowerUp::ALL.iter().position(|&p| p == drawn).unwrap()] += 1;
    }
    assert!(counts.iter().all(|&count| count > 0), "{counts:?}");
    assert!(counts[0] > counts[2] && counts[1] > counts[3], "{counts:?}");
    let pads: Vec<&str> = PowerUp::ALL.iter().map(|p| p.pad()).collect();
    for (k, pad) in pads.iter().enumerate() {
        assert!(!pads[..k].contains(pad), "each kind its colour");
        assert_ne!(*pad, WARNING_BLOCK);
    }
}

#[test]
fn the_arena_shrinks_from_the_wall_in_and_spares_its_middle() {
    for size in SIZES {
        let order = shrink_order(size);
        let mid = size / 2;
        let ring = |(i, j): Cell| i.min(j).min(size - 1 - i).min(size - 1 - j);
        for (k, &cell) in order.iter().enumerate() {
            assert_eq!(layout(size, cell), Tile::Open, "{cell:?}");
            assert!(!order[..k].contains(&cell), "{cell:?} once");
            if k > 0 {
                assert!(ring(order[k - 1]) <= ring(cell), "from the outside in");
            }
        }
        let spared: Vec<Cell> = Arena::empty(size)
            .cells()
            .filter(|&cell| layout(size, cell) == Tile::Open && !order.contains(&cell))
            .collect();
        assert!(!spared.is_empty());
        for (i, j) in spared {
            assert!((i - mid).abs() <= SHRINK_SPARED && (j - mid).abs() <= SHRINK_SPARED);
        }

        let cells = order.len();
        let from = SHRINK_FROM_SECS * TICKS_PER_SECOND;
        let end = Mode::Versus.round_ticks();
        assert_eq!(shrunk_by(cells, from - 1), 0, "not before the sudden death");
        assert!(shrunk_by(cells, from) >= 1);
        assert_eq!(
            shrunk_by(cells, end - TICKS_PER_SECOND),
            cells,
            "all closed in time"
        );
        let mut last = 0;
        for elapsed in from..end {
            let closed = shrunk_by(cells, elapsed);
            assert!(closed >= last && closed - last <= 1, "one at a time");
            last = closed;
        }
    }
}

#[test]
fn the_waves_grow_and_bring_tougher_mobs_later() {
    let first = wave(1);
    assert!(first.iter().all(|&foe| foe == Foe::Gnawer), "{first:?}");
    assert!(!wave(2).contains(&Foe::Roller));
    assert!(wave(4).contains(&Foe::Roller) && wave(4).contains(&Foe::Stumpling));
    for number in 1..40 {
        assert!(wave(number + 1).len() >= wave(number).len());
        assert!(wave(number).len() <= MOST_FOES);
    }
    assert!(Foe::Roller.points() > Foe::Gnawer.points());
}

#[test]
fn the_mobs_of_a_wave_come_far_from_the_sappers() {
    for size in SIZES {
        let starts = starts(size, 2);
        let arena = Arena::generate(size, &starts, &mut Rng(5));
        let cells = foe_cells(&arena, &starts, 6, &mut Rng(9));
        assert_eq!(cells.len(), 6);
        for (k, &cell) in cells.iter().enumerate() {
            assert!(!arena.tile(cell).is_solid());
            assert!(!cells[..k].contains(&cell));
            for start in &starts {
                let distance = (start.0 - cell.0).abs() + (start.1 - cell.1).abs();
                assert!(distance >= FOE_DISTANCE, "{cell:?} near {start:?}");
            }
        }
    }
    // a sapper everywhere but in a corner: the farthest cells still, never its own
    let arena = Arena::empty(15);
    let everywhere: Vec<Cell> = arena
        .cells()
        .filter(|&cell| arena.tile(cell) == Tile::Open && cell.0 > 3)
        .collect();
    let cells = foe_cells(&arena, &everywhere, 3, &mut Rng(1));
    assert_eq!(cells.len(), 3);
    assert!(cells.iter().all(|cell| !everywhere.contains(cell)));
}

#[test]
fn a_versus_ends_with_one_standing_or_the_clock_and_an_arcade_with_the_clock() {
    let end = Mode::Versus.round_ticks();
    assert!(!is_over(Mode::Versus, 4, 2, 0));
    assert!(is_over(Mode::Versus, 4, 1, 0), "the last one standing");
    assert!(is_over(Mode::Versus, 4, 3, end), "the clock");
    assert!(
        !is_over(Mode::Versus, 1, 1, 0),
        "alone on the bench, it plays on"
    );
    assert!(is_over(Mode::Versus, 2, 0, 0), "nobody left");

    let end = Mode::Arcade.round_ticks();
    assert!(
        !is_over(Mode::Arcade, 1, 1, end - 1),
        "alone against the waves"
    );
    assert!(!is_over(Mode::Arcade, 3, 1, 0), "together, until the last");
    assert!(is_over(Mode::Arcade, 1, 1, end));
    assert!(is_over(Mode::Arcade, 1, 0, 10), "caught");
}

#[test]
fn the_versus_ranks_the_last_out_first_and_a_draw_has_no_winner() {
    let entry = |alive, out, kills| Entry {
        alive,
        out,
        kills,
        points: 0,
    };
    // the first out had the most kills: it still ranks last
    let places = versus_places(&[
        entry(false, Some(0), 3),
        entry(true, None, 0),
        entry(false, Some(1), 0),
    ]);
    assert_eq!(places, [(3, false), (1, true), (2, false)]);
    // two standing at the clock: they share the first place, and nobody wins
    let places = versus_places(&[
        entry(true, None, 1),
        entry(true, None, 0),
        entry(false, Some(0), 0),
    ]);
    assert_eq!(places, [(1, false), (1, false), (3, false)]);
    // the blow that ends the round: its sapper is not out yet, and is the last out
    let places = versus_places(&[
        entry(true, None, 1),
        entry(false, Some(0), 0),
        entry(false, None, 0),
    ]);
    assert_eq!(places, [(1, true), (3, false), (2, false)]);
}

#[test]
fn the_arcade_ranks_by_points_and_those_standing_at_the_clock_win() {
    let entry = |alive, points| Entry {
        alive,
        out: None,
        kills: 0,
        points,
    };
    let places = arcade_places(
        &[entry(true, 300), entry(false, 900), entry(true, 300)],
        true,
    );
    assert_eq!(places, [(2, true), (1, false), (2, true)]);
    let places = arcade_places(&[entry(false, 120)], false);
    assert_eq!(places, [(1, false)], "caught before the clock");
}

#[test]
fn alone_plays_the_arcade_and_together_the_versus_in_an_arena_that_grows_with_them() {
    assert_eq!(Mode::of("auto", 1), Mode::Arcade);
    assert_eq!(Mode::of("auto", 2), Mode::Versus);
    assert_eq!(Mode::of("arcade", 5), Mode::Arcade);
    assert_eq!(Mode::of("versus", 1), Mode::Versus);
    assert!(size_of("auto", 8) > size_of("auto", 2));
    for players in 1..=8 {
        let size = size_of("auto", players);
        assert!(SIZES.contains(&size));
        assert!(size <= MAX_SIZE);
    }
    for choice in ["small", "medium", "large"] {
        assert!(SIZES.contains(&size_of(choice, 3)));
    }
}

#[test]
fn every_cell_is_found_again_from_its_feet() {
    for size in SIZES {
        let arena = Arena::empty(size);
        for cell in arena.cells() {
            let [x, y, z] = arena.feet(cell);
            assert_eq!(arena.cell_at(x, z), Some(cell));
            assert_eq!(y, (FLOOR_Y + 1) as f32);
            let (bx, bz) = arena.block_of(cell);
            assert!(
                bx.abs() <= HALF && bz.abs() <= HALF,
                "inside the worldgen's box"
            );
        }
        let middle = arena.cell_at(0.5, 0.5).unwrap();
        assert_eq!(middle, (size / 2, size / 2), "centred on the origin");
        assert_eq!(arena.cell_at(100.0, 0.0), None);
    }
}

#[test]
fn the_side_panel_fits_its_lines() {
    let rows: Vec<Row> = (0..8)
        .map(|k| Row {
            name: format!("A sapper with a very long name {k}"),
            alive: k % 2 == 0,
            kills: k,
            points: 1000 * k,
        })
        .collect();
    for mode in [Mode::Versus, Mode::Arcade] {
        let panel = Panel {
            mode,
            left: 1234,
            shrinking: true,
            wave: 12,
            foes: 7,
        };
        for viewer in [None, Some(Kit::start(true))] {
            let lines = sidebar(panel, &rows, viewer);
            assert!(lines.len() <= 15, "{lines:?}");
            let shown = |line: &str| {
                ["{grey}", "{/}"]
                    .iter()
                    .fold(line.to_string(), |text, tag| text.replace(tag, ""))
                    .chars()
                    .count()
            };
            assert!(
                lines
                    .iter()
                    .filter(|line| !line.starts_with('\u{1F}'))
                    .all(|line| shown(line) <= 40),
                "{lines:?}"
            );
        }
    }
}

#[test]
fn the_worldgen_lays_the_largest_arena_and_a_gallery_to_wait_on() {
    let arena = Arena::empty(MAX_SIZE);
    for cell in arena.cells() {
        let (x, z) = arena.block_of(cell);
        assert!(FLOOR_BLOCKS.contains(&world_block(x, FLOOR_Y, z).unwrap()));
        let feet = world_block(x, FLOOR_Y + 1, z);
        match arena.tile(cell) {
            Tile::Wall => assert_eq!(feet, Some(WALL_BLOCK)),
            Tile::Pillar => assert_eq!(feet, Some(PILLAR_BLOCK)),
            _ => assert_eq!(feet, None, "{cell:?} is free"),
        }
        assert_eq!(world_block(x, FLOOR_Y + WALL_HEIGHT + 1, z), None);
    }
    // two cells side by side differ under the feet
    assert_ne!(world_block(0, FLOOR_Y, 0), world_block(1, FLOOR_Y, 0));
    let [x, y, z] = WAITING_SPAWN;
    let (x, y, z) = (x.floor() as i32, y as i32, z.floor() as i32);
    assert_eq!(
        world_block(x, y - 1, z),
        Some(GLASS_BLOCK),
        "the gallery under the feet"
    );
    assert_eq!(world_block(x, y, z), None);
    assert!(y - 1 > FLOOR_Y + WALL_HEIGHT, "over the arena");
    let ([x0, y0, z0], [x1, y1, z1]) = region();
    for (x, y, z) in [(x0, y0, z0), (x1, y1, z1)] {
        assert!(
            world_block(x, y, z).is_some() || y == y1,
            "the box holds what is laid"
        );
    }
    assert!(world_block(x0 - 1, FLOOR_Y, 0).is_none() && world_block(0, y1 + 1, 0).is_none());
}
