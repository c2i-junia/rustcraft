use super::*;

fn spot_of(kind: Kind) -> Vec<Spot> {
    spots()
        .into_iter()
        .filter(|spot| spot.kind == kind)
        .collect()
}

fn inside_region(at: [i32; 3]) -> bool {
    let (low, high) = region();
    (0..3).all(|axis| low[axis] <= at[axis] && at[axis] <= high[axis])
}

#[test]
fn the_arena_floats_over_the_void_inside_its_region() {
    let map = map();
    assert!(map.cells().next().is_some());
    for (at, _) in map.cells() {
        assert!(inside_region(at), "{at:?} is out of the worldgen's region");
        assert!(at[1] as f32 > FALL_Y, "{at:?} is under the fall line");
    }
    // the box where the players wait has a floor and room over it
    let [x, y, z] = WAITING_SPAWN.map(|c| c.floor() as i32);
    assert!(map.get([x, y - 1, z]).is_some_and(Block::is_floor));
    assert_eq!(map.get([x, y, z]), None);
    assert_eq!(map.get([x, y + 1, z]), None);
}

#[test]
fn every_player_starts_on_the_hub_apart_from_the_others() {
    let map = map();
    for players in 1..=8 {
        let starts: Vec<[f32; 3]> = (0..players).map(|i| start(i, players).0).collect();
        for (i, feet) in starts.iter().enumerate() {
            let [x, y, z] = feet.map(|c| c.floor() as i32);
            assert_eq!(
                map.get([x, y - 1, z]),
                Some(Block::Hub),
                "{players} players: {i} stands on the hub"
            );
            assert_eq!(map.get([x, y, z]), None, "nothing at the feet");
            assert_eq!(map.get([x, y + 1, z]), None, "nothing at the head");
            for other in &starts[i + 1..] {
                let apart = (feet[0] - other[0]).hypot(feet[2] - other[2]);
                assert!(apart > 1.0, "{players} players stand apart: {apart}");
            }
        }
    }
}

#[test]
fn a_player_starts_facing_out_of_the_hub() {
    for index in 0..4 {
        let ([x, _, z], yaw) = start(index, 4);
        let yaw = yaw.to_radians();
        // 0 toward -z, 90 toward -x
        let facing = (-yaw.sin(), -yaw.cos());
        let out = (x - 0.5, z - 0.5);
        assert!(
            facing.0 * out.0 + facing.1 * out.1 > 0.0,
            "{index} faces out"
        );
    }
}

#[test]
fn every_crystal_floats_in_the_air_with_a_neighbour_of_each_kind() {
    let map = map();
    let spots = spots();
    for kind in Kind::ALL {
        assert!(spot_of(kind).len() >= 3, "{kind:?} has spots to move to");
    }
    for (index, spot) in spots.iter().enumerate() {
        assert!(inside_region(spot.at), "{spot:?}");
        assert_eq!(map.get(spot.at), None, "{spot:?} is in the air");
        assert!(
            spots[index + 1..].iter().all(|other| other.at != spot.at),
            "{spot:?} is a spot once"
        );
    }
}

#[test]
fn a_standard_crystal_is_a_jump_from_a_floor_and_an_overcharged_one_is_high_or_over_the_void() {
    let map = map();
    let height_over_floor = |spot: &Spot| {
        map.floor_under(spot.at[0], spot.at[1], spot.at[2])
            .map(|y| spot.at[1] - y)
    };
    for spot in spot_of(Kind::Standard) {
        let over = height_over_floor(&spot).expect("a floor under a standard crystal");
        assert!(over <= STANDARD_LIFT, "{spot:?} is {over} over its floor");
    }
    for spot in spot_of(Kind::Overcharged) {
        let high = spot.at[1] - HUB_Y >= 20;
        let over_void = height_over_floor(&spot).is_none_or(|over| over > STANDARD_LIFT + 3);
        assert!(high || over_void, "{spot:?} asks for a chain of moves");
    }
    let mean = |kind| {
        let of_kind = spot_of(kind);
        of_kind.iter().map(|spot| spot.at[1]).sum::<i32>() as f32 / of_kind.len() as f32
    };
    assert!(mean(Kind::Overcharged) > mean(Kind::Standard) + 5.0);
}

#[test]
fn each_thermal_rises_from_a_campfire_open_to_the_sky() {
    let map = map();
    let thermals: Vec<Island> = islands()
        .into_iter()
        .filter(|island| matches!(island.kind, IslandKind::Hub | IslandKind::Thermal))
        .collect();
    assert!(thermals.len() >= 2);
    for island in thermals {
        let [x, z] = island.centre;
        assert_eq!(map.get([x, island.top + 1, z]), Some(Block::Campfire));
        // a glider over the campfire meets nothing before it: the heat rises 24 blocks over it
        for y in island.top + 2..island.top + 24 {
            assert_eq!(map.get([x, y, z]), None, "{island:?}: the air at {y}");
        }
    }
}

#[test]
fn the_bridges_are_broken_by_jumpable_gaps_and_the_arches_whole() {
    let all = paths();
    assert!(all.iter().any(|path| path.broken));
    assert!(all.iter().any(|path| !path.broken));
    for path in all {
        let cells = path.cells();
        assert!(
            cells.first().unwrap().1 && cells.last().unwrap().1,
            "{path:?} meets its islands"
        );
        // two cells in a row are never more than a block apart: a walk, not a climb
        for pair in cells.windows(2) {
            let [a, b] = [pair[0].0, pair[1].0];
            assert!(
                (a[0] - b[0]).abs() <= 1 && (a[2] - b[2]).abs() <= 1,
                "{path:?}"
            );
            assert!((a[1] - b[1]).abs() <= 1, "{path:?} climbs a block at most");
        }
        let gaps: Vec<usize> = cells
            .split(|(_, laid)| *laid)
            .map(<[_]>::len)
            .filter(|&len| len > 0)
            .collect();
        if path.broken {
            assert!(!gaps.is_empty(), "{path:?} is broken");
            assert!(
                gaps.iter().all(|&len| len <= BRIDGE_GAP),
                "{path:?}: {gaps:?}"
            );
        } else {
            assert!(gaps.is_empty(), "{path:?} is whole");
            let middle = path.middle();
            assert!(middle[1] > path.from[1].max(path.to[1]), "{path:?} rises");
        }
    }
}

#[test]
fn a_chimney_has_two_walls_with_room_to_kick_up_between() {
    let map = map();
    let highs: Vec<Island> = islands()
        .into_iter()
        .filter(|island| island.kind == IslandKind::High)
        .collect();
    assert!(!highs.is_empty());
    for island in highs {
        let walls = chimney(&island);
        assert!(walls.iter().all(|&at| map.get(at) == Some(Block::Kick)));
        let [x, z] = island.centre;
        for y in island.top + 1..=island.top + CHIMNEY_HEIGHT {
            assert_eq!(map.get([x, y, z]), None, "{island:?}: room at {y}");
        }
        // a wall each side of the middle, each as high as the chimney
        let tops = |side: i32| {
            walls
                .iter()
                .filter(|at| (at[0] - x).signum() * (at[2] - z).signum() == 0)
                .filter(|at| (at[0] - x + at[2] - z).signum() == side)
                .map(|at| at[1])
                .max()
        };
        assert_eq!(tops(-1), Some(island.top + CHIMNEY_HEIGHT));
        assert_eq!(tops(1), Some(island.top + CHIMNEY_HEIGHT));
    }
}

#[test]
fn a_body_grabs_a_crystal_it_reaches_and_not_one_away() {
    let spot = Spot {
        at: [0, HUB_Y + STANDARD_LIFT, 0],
        kind: Kind::Standard,
    };
    let floor = HUB_Y as f32 + 1.0;
    // walking under it, the head goes through it
    assert!(touches(&spot, [0.5, floor, 0.5]));
    // flying by it, a block aside
    assert!(touches(&spot, [1.6, floor + 1.0, 0.5]));
    // jumping at it from beside
    assert!(!touches(&spot, [3.5, floor, 0.5]));
    assert!(!touches(&spot, [0.5, floor + 5.0, 0.5]));
}

#[test]
fn the_nearest_body_grabs_a_crystal_and_one_body_may_grab_two() {
    let spots = vec![
        Spot {
            at: [0, 70, 0],
            kind: Kind::Standard,
        },
        Spot {
            at: [1, 70, 0],
            kind: Kind::Overcharged,
        },
        Spot {
            at: [10, 70, 0],
            kind: Kind::Standard,
        },
    ];
    let active = [0, 1, 2];
    let near = Some([0.5, 69.5, 0.5]);
    let far = Some([1.9, 69.5, 0.5]);
    // both reach the first: the nearer takes it; the second only the farther reaches best
    let grabbed = captures(&spots, &active, &[far, near]);
    assert!(grabbed.contains(&(0, 1)), "{grabbed:?}");
    assert!(grabbed.contains(&(1, 0)), "{grabbed:?}");
    assert!(
        !grabbed.iter().any(|&(spot, _)| spot == 2),
        "nobody near the third"
    );
    // a tie goes to the first; a player not in play grabs nothing
    let grabbed = captures(&spots, &[0], &[None, near, near]);
    assert_eq!(grabbed, [(0, 1)]);
    // alone, one body grabs the two it touches at once
    let grabbed = captures(&spots, &active, &[Some([1.0, 69.5, 0.5])]);
    assert_eq!(grabbed.len(), 2);
}

#[test]
fn a_new_crystal_comes_back_elsewhere_than_where_it_was_taken_and_away_from_the_players() {
    let spots = spots();
    let standard: Vec<usize> = (0..spots.len())
        .filter(|&i| spots[i].kind == Kind::Standard)
        .collect();
    let taken = standard[0];
    let player = spots[standard[1]].centre();
    let feet = [player[0], player[1] - 1.0, player[2]];
    for roll in 0..64 {
        let picked = pick(
            &spots,
            Kind::Standard,
            &standard[2..4],
            &[taken],
            &[feet],
            roll,
        )
        .expect("a free spot");
        assert_eq!(spots[picked].kind, Kind::Standard);
        assert_ne!(picked, taken);
        assert_ne!(picked, standard[1], "not under the player");
        assert!(
            !standard[2..4].contains(&picked),
            "not on a crystal already there"
        );
    }
    // with every spot of the kind taken, none
    assert_eq!(pick(&spots, Kind::Standard, &standard, &[], &[], 3), None);
    // with the only free spots near a player, still one
    let one_free = &standard[1..];
    let near = spots[standard[0]].centre();
    assert_eq!(
        pick(&spots, Kind::Standard, one_free, &[], &[near], 0),
        Some(standard[0])
    );
}

#[test]
fn the_crystals_wanted_always_leave_spots_free_and_grow_with_the_round() {
    let spots = spots();
    for kind in Kind::ALL {
        let of_kind = spots.iter().filter(|spot| spot.kind == kind).count();
        let mut before = 0;
        for level in 1..=MAX_LEVEL {
            let wanted = wanted(kind, 4, level, &spots);
            assert!(
                wanted >= 1 && wanted < of_kind,
                "{kind:?} at {level}: {wanted}"
            );
            assert!(wanted >= before, "never fewer at a higher level");
            before = wanted;
        }
        assert!(wanted(kind, 8, 1, &spots) >= wanted(kind, 1, 1, &spots));
    }
    assert!(wanted(Kind::Standard, 8, 1, &spots) > wanted(Kind::Standard, 1, 1, &spots));
    assert!(
        wanted(Kind::Overcharged, 1, MAX_LEVEL, &spots) > wanted(Kind::Overcharged, 1, 1, &spots)
    );
}

#[test]
fn the_overload_climbs_a_level_at_a_time_and_drains_faster_each_level_and_pace() {
    assert_eq!(level(0), 1);
    let mut before = 1;
    for ticks in (0..2_000_000).step_by(97) {
        let now = level(ticks);
        assert!(now == before || now == before + 1, "one level at a time");
        before = now;
    }
    assert_eq!(before, MAX_LEVEL, "it stops at the top");
    for level in 1..MAX_LEVEL {
        assert!(drain_us(level + 1, Pace::Normal) > drain_us(level, Pace::Normal));
    }
    assert_eq!(
        drain_us(1, Pace::Normal),
        TICK_US,
        "the first level drains in real time"
    );
    assert!(drain_us(1, Pace::Calm) < drain_us(1, Pace::Normal));
    assert!(drain_us(1, Pace::Frantic) > drain_us(1, Pace::Normal));
}

#[test]
fn a_clock_runs_out_in_its_time_and_a_crystal_gives_time_back_up_to_the_cap() {
    let mut clock = Clock::default();
    let mut ticks = 0;
    while !clock.tick(1, Pace::Normal) {
        ticks += 1;
        assert!(ticks < 10_000);
    }
    assert_eq!(
        (ticks + 1) * TICK_US,
        START_MS * 1000,
        "real time at the first level"
    );

    let mut clock = Clock::default();
    clock.extend(Kind::Standard.bonus_ms());
    let standard = clock.left_ms();
    let mut clock = Clock::default();
    clock.extend(Kind::Overcharged.bonus_ms());
    assert!(
        clock.left_ms() > standard,
        "an overcharged crystal gives more"
    );
    for _ in 0..20 {
        clock.extend(Kind::Overcharged.bonus_ms());
    }
    assert_eq!(clock.left_ms(), CAP_MS);
    const { assert!(START_MS < CAP_MS) };
}

#[test]
fn the_last_seconds_beep_once_each_and_redden() {
    let mut clock = Clock {
        left_us: (WARN_MS + 1500) * 1000,
    };
    let mut beeps = Vec::new();
    let mut tick = 0;
    loop {
        let before = clock.left_ms();
        let out = clock.tick(1, Pace::Normal);
        beeps.extend(beep(before, clock.left_ms()));
        tick += 1;
        if clock.urgent() {
            assert!(["red", "white"].contains(&clock_tint(&clock, tick)));
        } else {
            assert_ne!(clock_tint(&clock, tick), "red");
        }
        if out {
            break;
        }
    }
    let expected: Vec<u64> = (1..=WARN_MS / 1000).rev().collect();
    assert_eq!(beeps, expected, "each of the last seconds once");
    let pulse: Vec<&str> = (0..20).map(|tick| clock_tint(&clock, tick)).collect();
    assert!(
        pulse.contains(&"red") && pulse.contains(&"white"),
        "it pulses"
    );
}

#[test]
fn points_grow_with_the_kind_the_level_and_the_chain() {
    for level in 1..=MAX_LEVEL {
        for chain in 1..=CHAIN_MAX_BONUS + 3 {
            let standard = points(Kind::Standard, level, chain);
            assert!(points(Kind::Overcharged, level, chain) > standard);
            if level < MAX_LEVEL {
                assert!(points(Kind::Standard, level + 1, chain) > standard);
            }
            assert!(points(Kind::Standard, level, chain + 1) >= standard);
        }
    }
    assert_eq!(points(Kind::Standard, 1, 1), Kind::Standard.base_points());
    // the chain's bonus stops growing
    let top = points(Kind::Standard, 1, CHAIN_MAX_BONUS + 1);
    assert_eq!(points(Kind::Standard, 1, CHAIN_MAX_BONUS + 9), top);
    assert!(top > points(Kind::Standard, 1, 1));
}

#[test]
fn a_chain_goes_on_within_its_window_and_starts_again_after() {
    let mut runner = Runner::default();
    let first = runner.grab(Kind::Standard, 1, 100);
    assert_eq!(runner.chain, 1);
    let second = runner.grab(Kind::Standard, 1, 100 + CHAIN_WINDOW_TICKS);
    assert_eq!(runner.chain, 2);
    assert!(second > first, "the chain pays");
    assert_eq!(runner.chain_at(100 + CHAIN_WINDOW_TICKS), 2);
    let late = 100 + 3 * CHAIN_WINDOW_TICKS;
    assert_eq!(runner.chain_at(late), 0, "the window passed");
    runner.grab(Kind::Overcharged, 1, late);
    assert_eq!(runner.chain, 1);
    assert_eq!(runner.best_chain, 2);
    assert_eq!((runner.crystals, runner.overcharged), (3, 1));
    assert_eq!(
        runner.score,
        first + second + points(Kind::Overcharged, 1, 1)
    );
    assert!(runner.clock.left_ms() > START_MS);
}

fn runner(score: u64, out: Option<u64>) -> Runner {
    Runner {
        score,
        out: out.map(|tick| (tick, Out::Overload)),
        ..Runner::default()
    }
}

#[test]
fn alone_the_run_ends_once_out_and_wins_no_round() {
    assert!(!decided(Mode::Solo, 1, 100_000_000));
    assert!(decided(Mode::Solo, 0, 10));
    let runners = [runner(9_000, Some(400))];
    assert_eq!(placements(&runners), [1]);
    assert_eq!(winners(Mode::Solo, &runners), [false]);
    assert_eq!(Mode::of(1), Mode::Solo);
    assert_eq!(Mode::of(2), Mode::Versus);
}

#[test]
fn together_the_last_in_the_air_wins_then_the_last_out() {
    assert!(!decided(Mode::Versus, 2, 10));
    assert!(decided(Mode::Versus, 1, 10));
    assert!(decided(Mode::Versus, 0, 10));
    // in the air with few points beats out with many; out later beats out sooner
    let runners = [
        runner(5_000, Some(300)),
        runner(100, None),
        runner(9_000, Some(200)),
        runner(4_000, Some(300)),
    ];
    assert_eq!(placements(&runners), [2, 1, 4, 3]);
    assert_eq!(winners(Mode::Versus, &runners), [false, true, false, false]);
    // out at the same tick with the same points: a shared place
    let runners = [runner(700, Some(50)), runner(700, Some(50))];
    assert_eq!(placements(&runners), [1, 1]);
    assert_eq!(winners(Mode::Versus, &runners), [true, true]);
}

#[test]
fn at_the_time_limit_the_best_score_of_those_left_wins() {
    let cap = ROUND_CAP_SECS * TICKS_PER_SECOND;
    assert!(!decided(Mode::Versus, 3, cap - 1));
    assert!(decided(Mode::Versus, 3, cap));
    let runners = [
        runner(2_000, None),
        runner(6_000, None),
        runner(9_999, Some(cap - 1)),
    ];
    assert_eq!(placements(&runners), [2, 1, 3]);
    assert_eq!(winners(Mode::Versus, &runners), [false, true, false]);
}

#[test]
fn each_medal_asks_for_more_points_than_the_one_before() {
    assert_eq!(medal(0), None);
    assert_eq!(next_medal(0), Some(Medal::Bronze));
    for pair in Medal::ALL.windows(2) {
        assert!(pair[1].points() > pair[0].points());
        assert!(pair[1] > pair[0]);
    }
    for medal_now in Medal::ALL {
        assert_eq!(medal(medal_now.points()), Some(medal_now));
        assert!(medal(medal_now.points() - 1) < Some(medal_now));
        assert_ne!(next_medal(medal_now.points()), Some(medal_now));
    }
    let top = Medal::ALL[Medal::ALL.len() - 1];
    assert_eq!(next_medal(top.points()), None);
}

#[test]
fn the_options_read_back_their_choices() {
    for pace in Pace::ALL {
        assert_eq!(Pace::of(pace.id()), pace);
    }
    for gear in Gear::ALL {
        assert_eq!(Gear::of(gear.id()), gear);
    }
    assert_eq!(Pace::of("?"), Pace::Normal);
    assert_eq!(Gear::of(""), Gear::Bellows);
}

#[test]
fn the_loadout_lends_one_active_accessory_and_four_passive_ones_at_most() {
    let actives: Vec<&str> = Gear::ALL.iter().map(|gear| gear.item()).collect();
    for gear in Gear::ALL {
        let loadout = loadout(gear);
        assert!(loadout.contains(&gear.item()));
        assert_eq!(
            loadout.iter().filter(|item| actives.contains(item)).count(),
            1,
            "one active accessory"
        );
        let mut unique = loadout.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), loadout.len(), "nothing twice");
        // the wings on the back, the rest in the four passive slots
        assert!(loadout.len() - 2 <= 4);
    }
}

#[test]
fn the_side_panel_lists_every_runner_and_tells_the_viewer_its_next_medal() {
    let rows: Vec<Row> = (0..8)
        .map(|index| Row {
            name: format!("p{index}"),
            runner: runner(index * 100, (index % 3 == 0).then_some(index * 10)),
        })
        .collect();
    let lines = sidebar(Mode::Versus, 3, Pace::Normal, 600, &rows, Some(2));
    assert!(lines.len() <= 15);
    for row in &rows {
        assert!(
            lines.iter().any(|line| line.contains(&row.name)),
            "{}",
            row.name
        );
    }
    assert!(lines
        .iter()
        .any(|line| line.contains("overload.sidebar.you")));
    assert!(!lines.iter().any(|line| line.contains("next_medal")));
    let alone = sidebar(Mode::Solo, 1, Pace::Normal, 60, &rows[..1], Some(0));
    assert!(alone
        .iter()
        .any(|line| line.contains("overload.sidebar.next_medal")));
    // a spectator has no line of its own
    let watching = sidebar(Mode::Versus, 1, Pace::Normal, 60, &rows, None);
    assert!(!watching
        .iter()
        .any(|line| line.contains("overload.sidebar.you")));
}
