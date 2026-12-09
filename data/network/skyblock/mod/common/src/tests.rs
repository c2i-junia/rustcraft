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
    let rows = |mine: usize| -> Vec<Row> {
        TEAMS
            .iter()
            .enumerate()
            .map(|(t, team)| Row {
                name: team.name,
                tag: team.tag,
                points: t as u32 * 37,
                mine: t == mine,
            })
            .collect()
    };
    let mine = || Mine {
        points: 245,
        forge: 2,
        coins: 17,
        done: challenges::Done::default(),
    };
    let life = Life {
        order: Some(("skyblock.order.iron".to_string(), 75, None)),
        next: Some(("skyblock.event.starfall", 40)),
    };
    let islands = |lines: &[String]| -> Vec<String> {
        lines
            .iter()
            .filter(|l| l.contains("sidebar.island"))
            .cloned()
            .collect()
    };
    // four islands: every line of the viewer's, and its next challenges
    let mut four = rows(2);
    four.truncate(4);
    let lines = sidebar("12:00", Some(mine()), &life, &mut four);
    assert!(lines.len() <= SIDEBAR_LINES, "{}", lines.len());
    assert!(lines[2].contains("\u{1F}2\u{1F}45"), "level 2, 45 %");
    assert!(lines[3].contains("\u{1F}II\u{1F}17"), "forge II, 17 coins");
    assert!(lines[5].contains("skyblock.challenge.stonecutter"));
    assert_eq!(islands(&lines).len(), 4);
    // eight: the next challenges and two blank lines make room, every island ranked
    let lines = sidebar("12:00", Some(mine()), &life, &mut rows(2));
    assert_eq!(lines.len(), SIDEBAR_LINES);
    assert!(lines[1].contains("\u{1F}2\u{1F}45"), "level 2, 45 %");
    assert!(lines[2].contains("\u{1F}II\u{1F}17"), "forge II, 17 coins");
    assert!(!lines.iter().any(|l| l.contains("stonecutter")));
    assert!(
        lines.iter().any(|l| l.contains("\u{1F}1:15")),
        "the order's time"
    );
    assert!(lines.iter().any(|l| l.contains("starfall\u{1F}0:40")));
    // the best first, the viewer's island among them, even the lowest
    let ranked = islands(&lines);
    assert_eq!(ranked.len(), 8);
    assert!(ranked[0].contains(TEAMS[7].name));
    let lines = sidebar("12:00", Some(mine()), &life, &mut rows(0));
    assert!(lines.len() <= SIDEBAR_LINES, "{}", lines.len());
    assert!(lines.last().unwrap().contains(TEAMS[0].name));
    assert!(lines.last().unwrap().contains("\u{1F}>"));
    // a spectator sees every island
    let lines = sidebar("12:00", None, &Life::default(), &mut rows(9));
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.contains("sidebar.island"))
            .count(),
        8
    );
}

#[test]
fn the_challenges_open_tier_after_tier_each_once() {
    use challenges::{Done, Goal, Progress, Tier, CHALLENGES, FIRST_ID, TO_OPEN};
    // 24, six a tier, their ids following each other, no ware's id among them
    assert_eq!(CHALLENGES.len(), 24);
    for (i, c) in CHALLENGES.iter().enumerate() {
        assert_eq!(c.id, FIRST_ID + i as u32);
        assert_eq!(c.index(), i);
        assert_eq!(challenges::of(c.id), Some(c));
        assert!(Ware::of(c.id).is_none());
        assert!(c.reward.1 >= 1);
    }
    for tier in Tier::ALL {
        let n = CHALLENGES.iter().filter(|c| c.tier == tier).count();
        assert_eq!(n, 6, "{tier:?}");
        assert!(n > TO_OPEN, "a choice in each tier");
    }
    assert!(CHALLENGES.iter().any(|c| c.goal.is_delivery()));
    assert!(CHALLENGES.iter().any(|c| !c.goal.is_delivery()));
    // the rarer the tier, the more it is worth
    assert!(Tier::ALL.windows(2).all(|w| w[0].points() < w[1].points()));
    // the shop's tab of the challenges, with the order on top, fits its 27 offers
    assert!(CHALLENGES.len() < 27);

    // the Novice open alone; four of them open the Artisan, and so on
    let mut done = Done::default();
    assert_eq!(done.open_tiers(), 1);
    assert!(done.is_open(Tier::Novice) && !done.is_open(Tier::Artisan));
    let of_tier = |tier: Tier| CHALLENGES.iter().filter(move |c| c.tier == tier);
    for c in of_tier(Tier::Novice).take(3) {
        done.add(c);
    }
    assert_eq!(done.open_tiers(), 1, "three are not enough");
    // done twice counts once
    done.add(&CHALLENGES[0]);
    assert_eq!(done.count(), 3);
    done.add(&CHALLENGES[3]);
    assert_eq!(done.open_tiers(), 2);
    // the next ones: the Novice left first, then the Artisan
    let next: Vec<&str> = done.next().map(|c| c.name).collect();
    assert_eq!(&next[..3], ["first_forge", "homestead", "smith"]);
    // Artisan done does not open the Master before the Explorer
    for c in of_tier(Tier::Artisan).take(4) {
        done.add(c);
    }
    assert_eq!(done.open_tiers(), 3);
    for c in of_tier(Tier::Master) {
        done.add(c);
    }
    assert_eq!(done.open_tiers(), 3, "the Explorer stays to do");
    for c in of_tier(Tier::Explorer).take(4) {
        done.add(c);
    }
    assert_eq!(done.open_tiers(), 4);

    // the milestones read the island
    let placed = vec!["furnace".to_string()];
    let progress = Progress {
        level: 10,
        forge: 2,
        expansion: 0,
        animals: 1,
        placed: &placed,
    };
    assert!(Goal::Place("furnace").reached(&progress));
    assert!(!Goal::Place("chest").reached(&progress));
    assert!(Goal::Level(10).reached(&progress));
    assert!(Goal::Forge(2).reached(&progress) && !Goal::Forge(3).reached(&progress));
    assert!(!Goal::Expansion(1).reached(&progress));
    assert!(!Goal::Animals(2).reached(&progress));
    assert!(!Goal::Deliver("cobblestone", 1).reached(&progress));
    let goals: Vec<&str> = challenges::placed_goals().collect();
    assert_eq!(goals, ["furnace", "chest", "diamond_block"]);
}

#[test]
fn the_timeline_scales_with_the_length_its_orders_never_overlap() {
    use timeline::{Event, LAST_ORDER, ORDERS_PER_ROUND, ORDER_SECS};
    for choice in ["short", "normal", "long"] {
        let length = length_secs(choice);
        let moments = timeline::timeline(length);
        assert_eq!(moments.len(), 8, "{choice}");
        // in order, within the round
        assert!(moments.windows(2).all(|w| w[0].at < w[1].at), "{choice}");
        assert!(moments.iter().all(|m| m.end() <= length && m.lasts > 0));
        let orders: Vec<_> = moments
            .iter()
            .filter(|m| matches!(m.event, Event::Order(_)))
            .collect();
        assert_eq!(orders.len(), ORDERS_PER_ROUND);
        for (slot, m) in orders.iter().enumerate() {
            assert_eq!(m.event, Event::Order(slot as u8));
            assert!(m.lasts <= ORDER_SECS);
        }
        // an order closes before the next opens
        assert!(orders.windows(2).all(|w| w[0].end() <= w[1].at), "{choice}");
        // each event comes once
        for event in [Event::Starfall, Event::Merchant, Event::Winds] {
            assert_eq!(moments.iter().filter(|m| m.event == event).count(), 1);
        }
    }
    // the 15 minutes of the design
    let normal = timeline::timeline(900);
    let at = |event| normal.iter().find(|m| m.event == event).unwrap().at;
    assert_eq!(at(Event::Order(0)), 120);
    assert_eq!(at(Event::Starfall), 240);
    assert_eq!(at(Event::Merchant), 450);
    assert_eq!(at(Event::Winds), 600);
    assert_eq!(at(Event::Order(LAST_ORDER)), 780);
    assert!(normal
        .iter()
        .all(|m| !matches!(m.event, Event::Order(_)) || m.lasts == 120));
    // a short round is two thirds of it: the first order at 1:20, the last at 8:40, closing
    // with the round
    let short = timeline::timeline(600);
    assert_eq!(short[0].at, 80);
    let last = short.last().unwrap();
    assert_eq!((last.at, last.end()), (520, 600));
    let long = timeline::timeline(1200);
    assert_eq!(long[0].at, 160);
    // the next moment and the seconds to it
    assert_eq!(
        timeline::next(&normal, 0).map(|(m, s)| (m.at, s)),
        Some((120, 120))
    );
    assert_eq!(timeline::next(&normal, 120).map(|(m, _)| m.at), Some(240));
    assert!(timeline::next(&normal, 780).is_none());
    assert!(normal[1].on(240) && normal[1].on(269) && !normal[1].on(270));
}

#[test]
fn the_orders_of_a_round_fit_their_time_and_the_last_is_worth_double() {
    use timeline::{draw_orders, order, order_points, stage, LAST_ORDER, ORDERS, ORDER_OFFER};
    let ids: HashSet<u8> = ORDERS.iter().map(|o| o.id).collect();
    assert_eq!(ids.len(), ORDERS.len(), "unique");
    for o in ORDERS {
        assert_eq!(order(o.id), Some(&o));
        assert!(o.count >= 1 && o.stage <= 3);
        assert!(ORDER_OFFER + u32::from(o.id) > challenges::CHALLENGES.last().unwrap().id);
    }
    // two at least for each stage, three for the last, which two slots share
    for s in 0..=3 {
        let n = ORDERS.iter().filter(|o| o.stage == s).count();
        assert!(n >= if s == 3 { 3 } else { 2 }, "stage {s}: {n}");
    }
    for seed in 0..200 {
        let drawn = draw_orders(&mut Draw(seed));
        for (slot, id) in drawn.iter().enumerate() {
            let o = order(*id).unwrap();
            assert_eq!(o.stage, stage(slot as u8), "seed {seed}");
        }
        let unique: HashSet<u8> = drawn.iter().copied().collect();
        assert_eq!(unique.len(), drawn.len(), "never one twice");
    }
    assert_eq!(draw_orders(&mut Draw(5)), draw_orders(&mut Draw(5)));
    assert!((0..LAST_ORDER).all(|s| order_points(s) < order_points(s + 1)));
    assert_eq!(order_points(LAST_ORDER), 2 * order_points(LAST_ORDER - 1));
}

#[test]
fn the_stars_fall_by_their_weights_and_the_traveller_sells_apart() {
    use timeline::{star, HALF_FORGE, STARS, TRAVELLER};
    let mut seen = [0u32; STARS.len()];
    let mut draw = Draw(9);
    for _ in 0..10_000 {
        seen[star(draw.below(1000))] += 1;
    }
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
    assert!(seen[0] > seen[9] * 3, "coins far more often than diamonds");
    let ids: HashSet<u32> = TRAVELLER.iter().map(|t| t.0).chain([HALF_FORGE]).collect();
    assert_eq!(ids.len(), TRAVELLER.len() + 1);
    for id in ids {
        assert!(Ware::of(id).is_none() && challenges::of(id).is_none());
    }
}

#[test]
fn a_bot_widens_its_island_from_its_middle_never_into_the_basin() {
    for t in 0..TEAMS.len() {
        let island = island_of(t);
        for expansion in 0..ZONE_RADII.len() {
            let cells = island.widen_cells(expansion);
            assert!(!cells.is_empty());
            for (i, (cell, stand)) in cells.iter().enumerate() {
                assert_eq!(block_at(*cell), None, "air before it is laid");
                assert!(island.in_zone(*cell, expansion), "{cell:?}");
                // its stand stands on the island, or on a cell laid before it
                let laid = cells[..i].iter().any(|(c, _)| c == stand);
                assert!(solid(*stand) || laid, "{t}: {cell:?} from {stand:?}");
                let [x, y, z] = *stand;
                assert!(!island.kept([x, y + 1, z]));
                // next to it
                assert_eq!((cell[0] - x).abs() + (cell[2] - z).abs(), 1);
            }
        }
        // the bot's places on the island, with room over them
        for at in [island.mine_stand(), island.shop_stand()] {
            assert!(solid(at), "{t}: {at:?}");
            let [x, y, z] = at;
            assert_eq!(block_at([x, y + 1, z]), None);
            assert_eq!(block_at([x, y + 2, z]), None);
        }
        let [gx, _, gz] = island.generator();
        let [sx, _, sz] = island.mine_stand();
        assert_eq!((gx - sx).abs() + (gz - sz).abs(), 1, "beside the generator");
        let [mx, _, mz] = island.shop_feet().map(|v| v.floor() as i32);
        let [px, _, pz] = island.shop_stand();
        assert!(((mx - px).pow(2) + (mz - pz).pow(2)) <= 9, "at the counter");
        for (spot, stand) in island
            .sapling_spots()
            .into_iter()
            .chain([island.furnace_spot()])
        {
            let [x, y, z] = spot;
            assert_eq!(block_at([x, y - 1, z]), Some(GRASS), "{t}: {spot:?}");
            assert_eq!(block_at(spot), None);
            assert!(island.in_zone(spot, 0));
            assert!(solid(stand));
            let [sx, sy, sz] = stand;
            assert_eq!(block_at([sx, sy + 1, sz]), None);
            assert_eq!((sx - x).abs() + (sz - z).abs(), 1);
        }
    }
    // the recipes take what a bot holds, and give it
    use bots::{FURNACE, HELD, IRON_PICKAXE, PICKAXES, SMELTING, STONE_PICKAXE};
    for r in SMELTING
        .iter()
        .chain(&[FURNACE, IRON_PICKAXE, STONE_PICKAXE])
    {
        assert!(HELD.contains(&r.takes) && HELD.contains(&r.gives), "{r:?}");
    }
    for p in PICKAXES {
        assert!(HELD.contains(&p));
    }
    for c in &challenges::CHALLENGES {
        assert!(HELD.contains(&c.reward.0), "{}", c.name);
    }
    for (item, ..) in timeline::STARS {
        assert!(HELD.contains(&item), "{item}");
    }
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

#[test]
fn the_generator_yields_what_the_content_drops_to_a_pickaxe_good_enough() {
    assert_eq!(generator_yield("cobblestone", 0), Some(("cobblestone", 1)));
    assert_eq!(generator_yield("coal_ore", 0), Some(("coal", 1)));
    assert_eq!(generator_yield("iron_ore", 0), None, "a wooden pickaxe");
    assert_eq!(generator_yield("iron_ore", 1), Some(("iron_ore", 1)));
    assert_eq!(generator_yield("diamond_ore", 1), None);
    assert_eq!(generator_yield("diamond_ore", 2), Some(("diamond", 1)));
    for ore in ORES {
        assert!(generator_yield(ore, 3).is_some(), "{ore}");
    }
    assert_eq!(pickaxe_level("stone_pickaxe"), Some(1));
    assert_eq!(pickaxe_level("stone_sword"), None);
}
