use super::shop::{Deal, Tab, Upgrades, Ware, COIN, WARES};
use super::*;
use std::collections::HashSet;

fn solid(at: [i32; 3]) -> bool {
    cell(at[0], at[1], at[2]).is_some()
}

fn block_at(at: [i32; 3]) -> Option<&'static str> {
    cell(at[0], at[1], at[2])
}

#[test]
fn the_saved_map_of_the_pack_is_the_map_of_common() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/skyblock.ron");
    let made = saved_map();
    if std::env::var_os("UPDATE_MAP").is_some() {
        std::fs::write(path, &made).unwrap();
    }
    let saved = std::fs::read_to_string(path).expect("maps/skyblock.ron, UPDATE_MAP=1 writes it");
    assert!(
        saved == made,
        "maps/skyblock.ron is not the map of common: UPDATE_MAP=1 writes it"
    );
    assert!(MAP_SIZE.iter().product::<i32>() <= 1 << 21);
    for (name, at) in marks() {
        for i in 0..3 {
            assert!((0..MAP_SIZE[i]).contains(&at[i]), "{name}");
        }
    }
    // nothing on the edge of the box, nothing under its floor or over its roof
    for y in MAP_AT[1] - 2..MAP_AT[1] + MAP_SIZE[1] + 2 {
        for i in -2..MAP_SIZE[0] + 2 {
            for [x, z] in [
                [MAP_AT[0] + i, MAP_AT[2]],
                [MAP_AT[0], MAP_AT[2] + i],
                [MAP_AT[0] + i, MAP_AT[2] + MAP_SIZE[2] - 1],
                [MAP_AT[0] + MAP_SIZE[0] - 1, MAP_AT[2] + i],
            ] {
                assert!(!solid([x, y, z]), "{x} {y} {z}");
            }
        }
    }
    for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
        for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
            assert!(!solid([x, MAP_AT[1], z]), "the islands hang within the box");
            assert!(!solid([x, MAP_AT[1] + MAP_SIZE[1] - 1, z]));
        }
    }
}

#[test]
fn eight_islands_on_the_ring_far_apart_each_its_own_cells() {
    let islands = islands();
    let centres: HashSet<[i32; 2]> = islands.iter().map(|i| i.centre).collect();
    assert_eq!(centres.len(), 8);
    for (i, a) in islands.iter().enumerate() {
        let d = ((a.centre[0].pow(2) + a.centre[1].pow(2)) as f32).sqrt();
        assert!((d - RING).abs() < 1.0, "{i} on the ring: {d}");
        for b in &islands[i + 1..] {
            let (dx, dz) = (a.centre[0] - b.centre[0], a.centre[1] - b.centre[1]);
            assert!(dx * dx + dz * dz >= 39 * 39, "{a:?} {b:?}");
        }
    }
    // the order of the teams takes each island once, the two first face to face
    let taken: HashSet<usize> = ISLAND_ORDER.iter().copied().collect();
    assert_eq!(taken.len(), 8);
    let (a, b) = (island_of(0).centre, island_of(1).centre);
    assert_eq!([a[0] + b[0], a[1] + b[1]], [0, 0]);
}

#[test]
fn the_build_zones_never_touch_even_at_the_widest_and_fit_the_server() {
    let widest = ZONE_RADII.len() - 1;
    for t in 0..TEAMS.len() {
        let island = island_of(t);
        for expansion in 0..ZONE_RADII.len() {
            let zones = island.build_zones(expansion);
            assert!(zones.len() <= 32, "{} boxes", zones.len());
            // the boxes do not overlap, and cover the whole box but the kept ones
            let r = ZONE_RADII[expansion];
            let mut seen = 0;
            for (lo, hi) in &zones {
                seen += (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product::<i64>();
            }
            let side = (2 * r + 1) as i64;
            let whole = side * side * (ZONE_BELOW + ZONE_ABOVE + 1) as i64;
            let kept: i64 = 3 * 3 * 2 + 3 * 2 * 2 + 3 * 3 * 4;
            assert_eq!(seen, whole - kept, "team {t} at {expansion}");
        }
        // the generator's cell is mined; its water, its lava and the stall are kept
        assert!(island.in_zone(island.generator(), 0));
        for (at, _) in island.basin() {
            assert!(!island.in_zone(at, widest), "{at:?}");
        }
        assert!(!island.in_zone(island.shop(), widest));
        let spawn = island.spawn().map(|v| v.floor() as i32);
        assert!(island.in_zone(spawn, 0));
        for other in (0..TEAMS.len()).filter(|&o| o != t) {
            for (lo, hi) in island.build_zones(widest) {
                for (olo, ohi) in island_of(other).build_zones(widest) {
                    let overlap = (0..3).all(|i| lo[i] <= ohi[i] && olo[i] <= hi[i]);
                    assert!(!overlap, "the zones of {t} and {other} touch");
                }
            }
        }
    }
}

#[test]
fn a_box_less_a_box_is_cut_into_boxes_that_fill_the_rest() {
    let whole = ([0, 0, 0], [9, 9, 9]);
    for hole in [
        ([2, 3, 4], [5, 6, 7]),
        ([0, 0, 0], [9, 9, 0]),
        ([-5, 2, 2], [3, 3, 3]),
        ([20, 20, 20], [21, 21, 21]),
    ] {
        let parts = subtract(whole, hole);
        for x in 0..10 {
            for y in 0..10 {
                for z in 0..10 {
                    let p = [x, y, z];
                    let inside = |(lo, hi): &([i32; 3], [i32; 3])| {
                        (0..3).all(|i| lo[i] <= p[i] && p[i] <= hi[i])
                    };
                    let n = parts.iter().filter(|b| inside(b)).count();
                    let expected = usize::from(!inside(&hole));
                    assert_eq!(n, expected, "{p:?} less {hole:?}");
                }
            }
        }
    }
}

/// The cells beside `at`, on its six sides.
fn six(at: [i32; 3]) -> [[i32; 3]; 6] {
    [
        [at[0] + 1, at[1], at[2]],
        [at[0] - 1, at[1], at[2]],
        [at[0], at[1] + 1, at[2]],
        [at[0], at[1] - 1, at[2]],
        [at[0], at[1], at[2] + 1],
        [at[0], at[1], at[2] - 1],
    ]
}

#[test]
fn the_generator_is_a_cobblestone_generator_not_an_obsidian_one() {
    for t in 0..TEAMS.len() {
        let island = island_of(t);
        let gen = island.generator();
        assert_eq!(block_at(gen), Some(COBBLESTONE), "laid as cobblestone");
        let basin = island.basin();
        let part = |at| basin.iter().find(|(c, _)| *c == at).map(|(_, p)| *p);
        // the water under the cell, the lava beside it
        assert_eq!(part([gen[0], gen[1] - 1, gen[2]]), Some(BasinPart::Water));
        let lava: Vec<[i32; 3]> = six(gen)
            .into_iter()
            .filter(|&c| part(c) == Some(BasinPart::Lava))
            .collect();
        assert_eq!(lava.len(), 1, "one lava source flows into the cell");
        let lava = lava[0];
        assert_eq!(lava[1], gen[1], "beside it, so that it flows in");
        // the lava source never touches water (it would turn into obsidian), and has nowhere
        // to flow but the cell: solid all round
        for c in six(lava) {
            if c == gen {
                continue;
            }
            let block = block_at(c).expect("walled");
            assert!(block != WATER && block != LAVA, "{c:?}");
        }
        // the water is held in its pocket: solid under it and on its four sides
        let water = [gen[0], gen[1] - 1, gen[2]];
        for c in six(water) {
            if c == gen {
                continue;
            }
            let block = block_at(c).expect("held");
            assert!(block != WATER && block != LAVA, "{c:?}");
        }
        // every block of the basin is the map's
        for (at, part) in &basin {
            assert_eq!(block_at(*at), Some(part.block()), "{at:?}");
        }
        // the cell is open to its miner on its three other sides and over it
        let open = six(gen)
            .into_iter()
            .filter(|&c| c != lava && c[1] >= gen[1])
            .filter(|&c| block_at(c).is_none())
            .count();
        assert_eq!(open, 4);
    }
}

#[test]
fn each_island_its_spawn_on_grass_its_tree_its_merchant_and_its_colour() {
    for t in 0..TEAMS.len() {
        let island = island_of(t);
        let feet = island.spawn().map(|v| v.floor() as i32);
        assert!(
            block_at([feet[0], feet[1] - 1, feet[2]]).is_some(),
            "ground"
        );
        assert!(!solid(feet) && !solid([feet[0], feet[1] + 1, feet[2]]));
        let shop = island.shop();
        assert!(!solid(shop) && !solid([shop[0], shop[1] + 1, shop[2]]));
        assert!(solid([shop[0], shop[1] - 1, shop[2]]));
        let cells = map();
        let near = |name: &str| {
            cells.iter().any(|(at, block)| {
                *block == name && island.holds(at[0], at[2]) && at[1] > SURFACE_Y
            })
        };
        assert!(near("oak_log") && near("oak_leaves"), "a tree on {t}");
        let wool = cells
            .iter()
            .filter(|(at, block)| *block == TEAMS[t].wool && island.holds(at[0], at[2]))
            .count();
        assert!(wool >= 10, "the edge of {t} in its colour: {wool}");
        // it faces the middle
        let yaw = island.spawn_yaw().to_radians();
        let look = [-yaw.sin(), -yaw.cos()];
        let to_middle = [-island.centre[0] as f32, -island.centre[1] as f32];
        assert!(look[0] * to_middle[0] + look[1] * to_middle[1] > 0.0, "{t}");
    }
    // the waiting room stands at the middle
    let feet = WAITING_SPAWN.map(|v| v.floor() as i32);
    assert!(solid([feet[0], feet[1] - 1, feet[2]]) && !solid(feet));
}

#[test]
fn the_rows_of_the_forge_sum_to_a_hundred_and_rise_with_its_tier() {
    for (tier, row) in FORGE.iter().enumerate() {
        assert_eq!(row.iter().sum::<u32>(), 100, "tier {tier}");
        let rolled: Vec<usize> = (0..100).map(|roll| forged(tier, roll)).collect();
        for (i, &chance) in row.iter().enumerate() {
            let n = rolled.iter().filter(|&&o| o == i).count() as u32;
            assert_eq!(n, chance, "tier {tier}, {}", ORES[i]);
        }
    }
    for tier in 1..FORGE.len() {
        assert!(
            FORGE[tier][0] < FORGE[tier - 1][0],
            "less cobblestone at {tier}"
        );
    }
    assert_eq!(
        FORGE[0][0], 100,
        "nothing but cobblestone without the upgrade"
    );
}

#[test]
fn the_draw_of_a_round_is_the_same_for_the_same_seed() {
    let (mut a, mut b, mut c) = (Draw(7), Draw(7), Draw(8));
    let first: Vec<u32> = (0..32).map(|_| a.below(100)).collect();
    let again: Vec<u32> = (0..32).map(|_| b.below(100)).collect();
    let other: Vec<u32> = (0..32).map(|_| c.below(100)).collect();
    assert_eq!(first, again);
    assert_ne!(first, other);
    assert!(first.iter().all(|&n| n < 100));
    // over many rolls the forge of tier IV gives about its share of diamonds
    let mut draw = Draw(1);
    let diamonds = (0..10_000)
        .filter(|_| forged(4, draw.below(100)) == 6)
        .count();
    assert!((550..850).contains(&diamonds), "{diamonds}");
}

#[test]
fn the_level_counts_points_by_the_hundred() {
    assert_eq!(level(0), (0, 0));
    assert_eq!(level(245), (2, 45));
    assert_eq!(points("cobblestone"), 1);
    assert_eq!(points("diamond_block"), 400);
    assert!(points("iron_block") > points("furnace"));
    assert_eq!(points("oak_sapling"), 0);
    assert_eq!(points("rye_sprout"), 0);
    assert_eq!(points("torch"), 0);
    assert_eq!(points("oak_log"), 2);
    assert_eq!(points("some_new_block"), DEFAULT_POINTS);
}

#[test]
fn the_players_are_dealt_into_islands() {
    assert_eq!(Mode::of(1, 1).teams, 1);
    assert_eq!(Mode::of(8, 1).teams, 8);
    assert_eq!(Mode::of(9, 1).teams, 8);
    assert_eq!(Mode::of(3, 2).teams, 2);
    let mode = Mode::of(4, 2);
    let teams: Vec<usize> = (0..4).map(|i| mode.team_of(i)).collect();
    assert_eq!(teams, [0, 0, 1, 1]);
    assert_eq!(per_team("solo"), 1);
    assert_eq!(per_team("duo"), 2);
    assert_eq!(length_secs("short"), 600);
    assert_eq!(length_secs("normal"), 900);
    assert_eq!(length_secs("long"), 1200);
    assert_eq!(placements(&[30, 120, 30]), [2, 1, 2]);
}

#[test]
fn the_shop_fits_the_screen_and_each_offer_has_its_id() {
    let ids: HashSet<u32> = WARES.iter().map(|w| w.id()).collect();
    assert_eq!(ids.len(), WARES.len(), "unique");
    for ware in WARES {
        assert_eq!(Ware::of(ware.id()), Some(ware));
        assert!(ware.key().starts_with("skyblock.ware."));
    }
    assert!(Tab::ALL.len() < 8, "room for the tab of the challenges");
    for tab in Tab::ALL {
        let n = WARES.iter().filter(|w| w.tab() == tab).count();
        assert!((1..=27).contains(&n), "{tab:?}: {n}");
    }
    let none = Upgrades::default();
    // a sale takes goods and gives coins, a purchase the other way
    let sale = Ware::SellCobblestone.offer(&none);
    assert_eq!((sale.goods, sale.cost), (COIN, ("cobblestone", 16)));
    let buy = Ware::Dirt.offer(&none);
    assert_eq!((buy.goods, buy.count, buy.cost.0), ("dirt", 8, COIN));
    assert!(matches!(Ware::Cow.offer(&none).deal, Deal::Animal(_)));
    // the upgrades rise, then grey out at their top
    let forge = Ware::Forge.offer(&none);
    assert_eq!((forge.enabled, forge.cost.1), (true, shop::FORGE_COSTS[0]));
    assert_eq!(forge.deal, Deal::Upgrade);
    let top = Upgrades {
        forge: MAX_FORGE as u8,
        expansion: 2,
        winds: 2,
    };
    for ware in [Ware::Forge, Ware::Expansion, Ware::Winds] {
        assert!(!ware.offer(&top).enabled, "{ware:?} at its top");
    }
    // nothing is bought back dearer than it sells: no loop of coins
    for ware in WARES {
        let Some((item, count, coins)) = ware.sale() else {
            continue;
        };
        for other in WARES {
            if let Some((goods, n, price)) = other.purchase() {
                if goods == item {
                    let sold = coins as f32 / count as f32;
                    let bought = price as f32 / n as f32;
                    assert!(bought >= sold, "{item}: {bought} < {sold}");
                }
            }
        }
    }
}

#[test]
fn the_side_panel_fits_fifteen_lines() {
    let mut rows: Vec<Row> = TEAMS
        .iter()
        .enumerate()
        .map(|(t, team)| Row {
            name: team.name,
            tag: team.tag,
            points: t as u32 * 37,
            mine: t == 2,
        })
        .collect();
    let mine = Mine {
        points: 245,
        forge: 2,
        coins: 17,
    };
    let lines = sidebar("12:00", Some(mine), &mut rows);
    assert!(lines.len() <= 15, "{}", lines.len());
    assert!(lines[2].contains("\u{1F}2\u{1F}45"), "level 2, 45 %");
    // the best first
    assert!(lines[6].contains(TEAMS[7].name));
}

#[test]
fn the_winds_grow_every_crop_to_its_ripe_stage_and_every_sapling_into_its_tree() {
    for crop in GROWING {
        let mut stage = crop;
        let mut steps = 0;
        while let Some(next) = next_stage(stage) {
            stage = next;
            steps += 1;
            assert!(steps < 5);
        }
        assert!(stage.starts_with("ripe_"), "{crop} ripens: {stage}");
    }
    for sapling in SAPLINGS {
        assert!(sapling_tree(sapling).is_some());
    }
    let cells = tree_cells([0, 0, 0]);
    assert_eq!(
        cells[0],
        ([0, 0, 0], TreePart::Log),
        "the trunk where the sapling was"
    );
    assert!(cells.iter().filter(|(_, p)| *p == TreePart::Log).count() == 5);
}
