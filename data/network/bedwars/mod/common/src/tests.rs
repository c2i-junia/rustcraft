use super::*;
use std::collections::{HashSet, VecDeque};

fn solid(at: [i32; 3]) -> bool {
    cell(at[0], at[1], at[2]).is_some()
}

/// The cells a player walks to from `from` (its feet), on top of blocks, a block up or down.
fn walkable(from: [i32; 3]) -> HashSet<[i32; 3]> {
    let mut seen = HashSet::from([from]);
    let mut open = VecDeque::from([from]);
    let stands =
        |[x, y, z]: [i32; 3]| solid([x, y - 1, z]) && !solid([x, y, z]) && !solid([x, y + 1, z]);
    while let Some([x, y, z]) = open.pop_front() {
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            for dy in [-1, 0, 1] {
                let next = [x + dx, y + dy, z + dz];
                if stands(next) && seen.insert(next) {
                    open.push_back(next);
                }
            }
        }
    }
    seen
}

fn feet([x, y, z]: [f32; 3]) -> [i32; 3] {
    [x.floor() as i32, y as i32, z.floor() as i32]
}

#[test]
fn the_saved_map_of_the_pack_is_the_map_of_common() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/bedwars.ron");
    let made = saved_map();
    if std::env::var_os("UPDATE_MAP").is_some() {
        std::fs::write(path, &made).unwrap();
    }
    let saved = std::fs::read_to_string(path).expect("maps/bedwars.ron, UPDATE_MAP=1 writes it");
    assert!(
        saved == made,
        "maps/bedwars.ron is not the map of common: UPDATE_MAP=1 writes it"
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
fn each_base_has_its_bed_its_forge_its_shopkeeper_and_looks_at_the_middle() {
    for (t, base) in BASES.iter().enumerate() {
        let team = &TEAMS[t];
        for [x, y, z] in base.bed() {
            assert_eq!(cell(x, y, z), Some(team.bed), "base {t}");
            assert!(solid([x, y - 1, z]), "the bed lies on the island");
        }
        let [fx, _, fz] = feet(base.forge());
        assert_eq!(cell(fx, SURFACE_Y, fz), Some(FORGE_PAD));
        assert!(!solid([fx, SURFACE_Y + 1, fz]), "the drops lie free");
        // the spawn stands free and reaches the bed, the forge and the counter
        let spawn = feet(base.spawn());
        let walk = walkable(spawn);
        assert!(
            walk.contains(&[fx, SURFACE_Y + 1, fz]),
            "base {t}: the forge"
        );
        let [head, foot] = base.bed();
        let beside = |[x, y, z]: [i32; 3]| {
            [[x + 1, y, z], [x - 1, y, z], [x, y, z + 1], [x, y, z - 1]]
                .iter()
                .any(|at| walk.contains(at))
        };
        assert!(beside(head) || beside(foot), "base {t}: the bed");
        // the shopkeeper is shut in his stall, and traded with over the counter
        let shop = base.shop();
        assert!(!solid(shop) && !solid([shop[0], shop[1] + 1, shop[2]]));
        assert!(solid([shop[0], shop[1] - 1, shop[2]]), "he stands");
        assert!(solid([shop[0], shop[1] + 2, shop[2]]), "his roof");
        assert_eq!(walkable(shop).len(), 1, "he cannot leave");
        let [cx, cz] = base.at(SHOP_AT[0], SHOP_AT[1] + 2);
        assert!(
            walk.contains(&[cx, SURFACE_Y + 1, cz]),
            "before the counter"
        );
        // the spawn's yaw looks at the middle
        let yaw = base.spawn_yaw().to_radians();
        let look = [-yaw.sin(), -yaw.cos()];
        let to_middle = [-base.out[0] as f32, -base.out[1] as f32];
        assert!((look[0] - to_middle[0]).abs() < 1e-4 && (look[1] - to_middle[1]).abs() < 1e-4);
        // a base reaches its own bed with its traps, not another's
        assert!(base.near(base.bed_centre()));
        for (u, other) in BASES.iter().enumerate() {
            if u != t {
                assert!(!base.near(other.spawn()), "{t} near {u}");
                assert!(!base.holds(other.centre[0], other.centre[1]));
            }
        }
        // the local frame turns back
        for a in -3..3 {
            for b in -3..3 {
                let [x, z] = base.at(a, b);
                assert_eq!(base.local(x, z), [a, b]);
            }
        }
    }
    for [x, z] in DIAMOND_ISLANDS {
        assert_eq!(cell(x, SURFACE_Y, z), Some(DIAMOND_PAD));
    }
    assert_eq!(cell(0, SURFACE_Y, 0), Some(CRYSTAL_PAD));
}

#[test]
fn no_island_touches_another_so_every_way_is_built() {
    let middle = walkable(feet(CRYSTAL_DROP));
    for base in BASES {
        assert!(!middle.contains(&feet(base.spawn())));
    }
    for drop in diamond_drops() {
        assert!(!middle.contains(&feet(drop)));
    }
    // a bridge from a base's front to the middle is short: a duel bridges in seconds
    let base = BASES[0];
    let front = base.at(BASE_FRONT, 0)[0].abs();
    let gap = front as f32 - MIDDLE_RADIUS;
    assert!((8.0..=14.0).contains(&gap), "{gap} blocks to bridge");
}

#[test]
fn the_map_turns_into_itself_but_for_the_colours_of_the_teams() {
    let colours: HashSet<&str> = TEAMS
        .iter()
        .flat_map(|team| [team.concrete, team.lantern, team.bed])
        .collect();
    let plain =
        |block: Option<&'static str>| block.map(|b| if colours.contains(b) { "colour" } else { b });
    // over the undersides, which are ragged: a quarter turn, (x, z) to (-z, x)
    for y in SURFACE_Y..=GALLERY_Y + 4 {
        for x in -36..=36 {
            for z in -36..=36 {
                assert_eq!(plain(cell(x, y, z)), plain(cell(-z, y, x)), "{x} {y} {z}");
            }
        }
    }
}

#[test]
fn the_gallery_holds_its_players_over_the_middle() {
    let spawn = feet(WAITING_SPAWN);
    let walk = walkable(spawn);
    assert!(walk.len() > 40);
    for [x, y, _] in &walk {
        // on its floor, or on a lantern of its corners
        assert!(x.abs() < GALLERY_HALF && (GALLERY_Y + 1..=GALLERY_Y + 2).contains(y));
    }
    // its glass roof over the walkers
    assert!(solid([0, GALLERY_Y + 4, 0]));
}

#[test]
fn nothing_is_placed_on_spawns_pads_or_stalls_but_the_bridges_are() {
    for base in BASES {
        assert!(protected(feet(base.spawn())));
        assert!(protected(feet(base.forge())));
        assert!(protected(base.shop()));
        let [x, z] = base.at(BASE_FRONT - 1, 0);
        assert!(!protected([x, SURFACE_Y, z]), "the bridge out of the base");
        assert!(!protected([x, SURFACE_Y + 1, z]));
        // defences around the bed
        let [hx, hy, hz] = base.bed()[0];
        assert!(!protected([hx, hy + 1, hz]));
        for [a, b] in [
            [BED_AT - 1, 0],
            [BED_AT, 1],
            [BED_AT + 1, -1],
            [BED_AT + 2, 0],
        ] {
            let [x, z] = base.at(a, b);
            assert!(!protected([x, SURFACE_Y + 1, z]), "around the bed");
        }
        // only the cell a player comes back in, and its head, stay free
        let [sx, sy, sz] = feet(base.spawn());
        assert!(protected([sx, sy + 1, sz]));
        assert!(!protected([sx, sy + 2, sz]));
        let [x, z] = base.at(1, 0);
        assert!(!protected([x, sy, z]), "beside the spawn");
        let [x, z] = base.at(FORGE_AT, 1);
        assert!(!protected([x, SURFACE_Y + 1, z]), "beside the forge");
        // the stall, whole, and the row in front of its counter
        for da in -1..=1 {
            for db in -1..=2 {
                let [x, z] = base.at(SHOP_AT[0] + da, SHOP_AT[1] + db);
                assert!(protected([x, SURFACE_Y + 1, z]));
                assert!(protected([x, SURFACE_Y + 2, z]));
            }
            let [x, z] = base.at(SHOP_AT[0] + da, SHOP_AT[1] + 3);
            assert!(
                !protected([x, SURFACE_Y + 1, z]),
                "past the row of the buyers"
            );
        }
    }
    for drop in diamond_drops() {
        assert!(protected(feet(drop)));
    }
    let (low, high) = build_zone();
    assert!(low[1] <= SURFACE_Y - 8 && high[1] >= SURFACE_Y + 12);
    assert!(high[1] < GALLERY_Y, "no tower into the gallery");
}

#[test]
fn a_blast_breaks_soft_blocks_and_spares_the_hard_ones() {
    for team in TEAMS {
        assert!(blast_breaks(team.wool));
        assert!(blast_breaks(team.clay));
        assert!(!blast_breaks(team.glass));
        assert!(!blast_breaks(team.bed));
    }
    assert!(blast_breaks("oak_planks") && blast_breaks("ladder"));
    assert!(!blast_breaks("copper_block") && !blast_breaks("obsidian"));
    assert!(!blast_breaks(ISLAND_TOP));
}

#[test]
fn the_modes_deal_the_players_into_teams_in_blocks() {
    let teams = |n: usize, per_team: usize| {
        let mode = Mode::of(n, per_team);
        let mut sizes = vec![0; mode.teams];
        let mut last = 0;
        for i in 0..n {
            let t = mode.team_of(i);
            assert!(t >= last, "in blocks of arrival");
            last = t;
            sizes[t] += 1;
        }
        sizes
    };
    // two a team
    assert_eq!(teams(2, 2), [1, 1]);
    assert!(Mode::of(2, 2).duel());
    assert_eq!(teams(3, 2), [2, 1]);
    assert_eq!(teams(4, 2), [2, 2]);
    assert!(!Mode::of(4, 2).duel());
    let five = teams(5, 2);
    assert_eq!(five.len(), 3);
    assert_eq!(five.iter().sum::<usize>(), 5);
    assert!(five.iter().all(|&n| (1..=2).contains(&n)));
    assert_eq!(teams(6, 2), [2, 2, 2]);
    assert_eq!(teams(7, 2).len(), 4);
    assert_eq!(teams(8, 2), [2, 2, 2, 2]);
    // one a team: each its base
    assert_eq!(teams(2, 1), [1, 1]);
    assert!(Mode::of(2, 1).duel());
    assert_eq!(teams(3, 1), [1, 1, 1]);
    assert_eq!(teams(4, 1), [1, 1, 1, 1]);
    assert!(!Mode::of(4, 1).duel());
}

#[test]
fn the_team_size_sets_the_players_a_round_takes() {
    assert_eq!(per_team("solo"), 1);
    assert_eq!(per_team("duo"), 2);
    // a round of the kit without the option plays two a team
    assert_eq!(per_team(""), 2);
    assert_eq!(max_players(1), 4);
    assert_eq!(max_players(2), 8);
    assert_eq!(max_players(per_team("solo")), BASES.len());
}

#[test]
fn the_timeline_rises_then_takes_the_beds_then_ends() {
    assert_eq!(tiers(0), (0, 0));
    assert_eq!(tiers(150), (1, 0));
    assert_eq!(tiers(300), (1, 1));
    assert_eq!(tiers(500), (2, 2));
    assert_eq!(next_event(0), Some((Event::DiamondsII, 150)));
    assert_eq!(next_event(539), Some((Event::BedsGone, 1)));
    assert_eq!(next_event(629), Some((Event::SuddenDeath, 1)));
    assert_eq!(next_event(780), None);
    // a round lasts thirteen minutes at most, the beds gone by the tenth
    let beds = TIMELINE
        .iter()
        .find(|(_, e)| *e == Event::BedsGone)
        .unwrap()
        .0;
    let end = TIMELINE.last().unwrap().0;
    assert!((480..=600).contains(&beds) && end == 780);
    // the generators give faster as they rise
    for ticks in [
        &IRON_TICKS[..],
        &GOLD_TICKS[..],
        &DIAMOND_TICKS[..],
        &CRYSTAL_TICKS[..],
    ] {
        assert!(ticks.windows(2).all(|w| w[0] > w[1]));
    }
}

#[test]
fn the_void_rises_in_the_sudden_death_over_the_islands_and_every_tower() {
    let start = TIMELINE
        .iter()
        .find(|(_, e)| *e == Event::SuddenDeath)
        .unwrap()
        .0;
    let end = TIMELINE.last().unwrap().0;
    assert_eq!(void_y(0), FALL_Y);
    assert_eq!(void_y(start - 1), FALL_Y);
    assert_eq!(void_y(start + VOID_RISE_SECS), FALL_Y + 1.0);
    // under every bridge until then, a few blocks under the lowest
    assert!(FALL_Y < BUILD_LOW as f32 && FALL_Y >= (BUILD_LOW - 8) as f32);
    // over the islands within about a minute and a half, over the highest tower before the end
    let islands = (start..end).find(|&s| void_y(s) > FEET_Y).unwrap();
    assert!(islands - start <= 100, "{}", islands - start);
    let towers = (start..end).find(|&s| void_y(s) >= VOID_TOP).unwrap();
    assert!(void_y(towers) > (BUILD_HIGH + 1) as f32 && towers < end);
}

#[test]
fn a_team_short_of_a_player_is_told_so() {
    let five = Mode::of(5, 2);
    let short: Vec<usize> = (0..five.teams).filter(|&t| five.short(t)).collect();
    assert_eq!(short.len(), 1);
    assert_eq!(five.size(short[0]), 1);
    for players in [2, 4, 6, 8] {
        let mode = Mode::of(players, 2);
        assert!((0..mode.teams).all(|t| !mode.short(t)), "{players}");
    }
    for players in 2..=4 {
        let mode = Mode::of(players, 1);
        assert!((0..mode.teams).all(|t| !mode.short(t)), "{players}");
    }
    // three two a team: the lone one is short
    let three = Mode::of(3, 2);
    assert!(three.short(1) && !three.short(0));
    let seven = Mode::of(7, 2);
    assert_eq!((0..seven.teams).filter(|&t| seven.short(t)).count(), 1);
}

#[test]
fn a_tower_rings_its_user_and_lifts_it_to_its_top() {
    let feet = [-20.5, FEET_Y, 3.5];
    let cells = tower_cells(feet);
    let [x, y, z] = [-21, SURFACE_Y + 1, 3];
    let lifts: Vec<[i32; 3]> = cells.iter().filter(|c| c.lift).map(|c| c.at).collect();
    assert_eq!(lifts.len(), (TOWER_HEIGHT - 1) as usize);
    assert!(lifts.iter().all(|&[lx, _, lz]| [lx, lz] == [x, z]));
    assert_eq!(lifts[0][1], y, "the first lift at the feet");
    // each lift comes after the ring of its level, so that the user rises inside walls
    for lift in &lifts {
        let at = cells.iter().position(|c| c.at == *lift).unwrap();
        let ring = cells[..at]
            .iter()
            .filter(|c| c.at[1] == lift[1] && !c.lift)
            .count();
        assert_eq!(ring, 8);
    }
    // the merlons over the corners, nothing over the user's head
    let top: Vec<[i32; 3]> = cells
        .iter()
        .filter(|c| c.at[1] == y + TOWER_HEIGHT)
        .map(|c| c.at)
        .collect();
    assert_eq!(top.len(), 4);
    assert!(top.iter().all(|&[tx, _, tz]| tx != x && tz != z));
    let unique: HashSet<[i32; 3]> = cells.iter().map(|c| c.at).collect();
    assert_eq!(unique.len(), cells.len());
    // its top stays under the highest a block may go from the islands
    assert!(y + TOWER_HEIGHT <= BUILD_HIGH);
}

#[test]
fn the_new_wares_sit_in_their_tabs_for_their_costs() {
    let holding = Holding::default();
    let cases = [
        (
            Ware::KnockbackSword,
            Tab::Melee,
            KNOCKBACK_SWORD,
            (Resource::Gold, 5),
        ),
        (
            Ware::GoldenApple,
            Tab::Utility,
            GOLDEN_APPLE,
            (Resource::Gold, 3),
        ),
        (Ware::Leap, Tab::Utility, LEAP, (Resource::Crystal, 1)),
        (Ware::Tower, Tab::Utility, TOWER, (Resource::Iron, 24)),
    ];
    for (ware, tab, goods, cost) in cases {
        let offer = ware.offer(&holding);
        assert_eq!(ware.tab(), tab, "{ware:?}");
        assert_eq!((offer.goods, offer.cost), (goods, cost), "{ware:?}");
        assert!(!offer.note.0.is_empty(), "{ware:?} says what it does");
    }
    // the ids of the shop never change: the old ones are where they were
    assert_eq!(Ware::Tnt.id(), 32);
    assert_eq!(Ware::Tower.id(), 36);
}

#[test]
fn the_shop_draws_enchanted_the_wares_that_enchant() {
    let enchanted: Vec<Ware> = WARES.into_iter().filter(|w| w.enchanted()).collect();
    assert_eq!(
        enchanted,
        [
            Ware::KnockbackSword,
            Ware::PowerBow,
            Ware::Sharpness,
            Ware::Protection,
            Ware::Haste,
        ]
    );
}

#[test]
fn every_ware_has_an_offer_and_a_tab_and_the_quick_buy_comes_first() {
    let holding = Holding::default();
    let mut ids = HashSet::new();
    for ware in WARES {
        assert!(ids.insert(ware.id()));
        assert_eq!(Ware::of(ware.id()), Some(ware));
        let offer = ware.offer(&holding);
        assert!(offer.count >= 1 && offer.cost.1 >= 1, "{ware:?}");
        assert!(offer.enabled, "{ware:?} at the start");
        assert_ne!(ware.tab(), Tab::Quick);
    }
    assert_eq!(Ware::of(0), None);
    assert_eq!(Tab::ALL[0], Tab::Quick);
    // a tab of the shop holds at most 27 offers, the quick buy's keys 1 to 9 its first nine
    for tab in Tab::ALL {
        let n = WARES.iter().filter(|w| w.tab() == tab).count();
        assert!(n <= 27);
    }
    assert!(QUICK.len() <= 27 && QUICK.len() >= 9);
    assert_eq!(QUICK[0], Ware::Wool, "the first key buys wool");
    // wool is of the buyer's colour
    for (t, team) in TEAMS.iter().enumerate() {
        let wool = Ware::Wool.offer(&Holding { team: t, ..holding });
        assert_eq!(wool.goods, team.wool);
    }
}

#[test]
fn the_tiers_rise_and_stop_greyed_at_their_top() {
    let mut holding = Holding::default();
    let mut costs = Vec::new();
    for tier in 0..4 {
        holding.pickaxe = tier;
        let offer = Ware::Pickaxe.offer(&holding);
        assert!(offer.enabled);
        assert_eq!(offer.goods, PICKAXES[tier as usize]);
        costs.push(offer.cost);
    }
    holding.pickaxe = 4;
    assert!(!Ware::Pickaxe.offer(&holding).enabled);
    assert_eq!(costs[0].0, Resource::Iron);
    assert_eq!(costs[3].0, Resource::Gold);
    // armour: bought once, kept, never bought back lower
    holding.armour = 2;
    assert!(!Ware::BronzeArmour.offer(&holding).enabled);
    assert!(!Ware::IronArmour.offer(&holding).enabled);
    assert!(Ware::DiamondArmour.offer(&holding).enabled);
    // the team's upgrades
    holding.upgrades.protection = 3;
    holding.upgrades.sharpness = true;
    holding.upgrades.forge = 2;
    assert!(!Ware::Protection.offer(&holding).enabled);
    assert!(!Ware::Sharpness.offer(&holding).enabled);
    let forge = Ware::Forge.offer(&holding);
    assert!(forge.enabled && forge.cost == (Resource::Diamond, 6));
    // the traps cost more as they wait, three at most
    let costs: Vec<u32> = (0..3)
        .map(|traps| Ware::Alarm.offer(&Holding { traps, ..holding }).cost.1)
        .collect();
    assert_eq!(costs, [1, 2, 3]);
    assert!(
        !Ware::Snare
            .offer(&Holding {
                traps: 3,
                ..holding
            })
            .enabled
    );
    // a death takes a tier of tools, never the first
    assert_eq!(tool_after_death(0), 0);
    assert_eq!(tool_after_death(1), 1);
    assert_eq!(tool_after_death(4), 3);
}

#[test]
fn a_flight_lands_on_the_first_block_in_its_way() {
    // a fireball thrown flat at a wall three blocks ahead
    let level = FEET_Y as i32;
    let wall = |[x, y, _]: [i32; 3]| x == 3 && y == level;
    let mut flight = Flight {
        at: [0.5, FEET_Y + 0.5, 0.5],
        velocity: [FIREBALL_SPEED, 0.0, 0.0],
    };
    let mut landing = Landing::Flying;
    for _ in 0..10 {
        landing = flight.step(0.0, wall);
        if landing != Landing::Flying {
            break;
        }
    }
    match landing {
        Landing::Hit { at, cell } => {
            assert_eq!(cell, [3, level, 0]);
            assert!(at[0] < 3.0 && at[0] > 2.5, "{at:?}");
        }
        other => panic!("{other:?}"),
    }
    // a pearl falls into the void
    let mut flight = Flight {
        at: [0.5, FEET_Y + 1.0, 0.5],
        velocity: [0.0, 0.0, 0.0],
    };
    let lost = (0..200).any(|_| flight.step(PEARL_GRAVITY, |_| false) == Landing::Lost);
    assert!(lost);
}

#[test]
fn a_blast_throws_away_and_up_less_from_farther() {
    let centre = [0.0, 65.0, 0.0];
    let (near, near_damage) = blast_push(centre, [1.0, 65.5, 0.0], false).unwrap();
    let (far, far_damage) = blast_push(centre, [3.5, 65.5, 0.0], false).unwrap();
    assert!(near[0] > far[0] && far[0] > 0.0, "away along +x");
    assert!(near[1] > far[1] && far[1] > 0.0, "and up");
    assert!(near_damage > far_damage && far_damage >= 1);
    assert!(blast_push(centre, [5.0, 65.0, 0.0], false).is_none());
    // a fireball under one's own feet lifts: a fireball jump, which hurts a little
    let (lift, own) = blast_push(centre, [0.0, 65.9, 0.0], true).unwrap();
    assert!(lift[1] > 5.0 && own == BLAST_SELF_DAMAGE);
}

#[test]
fn a_bridge_egg_lays_a_straight_path_under_the_feet() {
    let cells = egg_cells([0.5, FEET_Y, 0.5], [1.0, 0.0]);
    assert_eq!(cells.len(), EGG_LENGTH as usize);
    assert_eq!(cells[0], [1, SURFACE_Y, 0]);
    for w in cells.windows(2) {
        assert_eq!(w[1][0], w[0][0] + 1);
        assert_eq!(w[1][1], SURFACE_Y);
    }
    // a diagonal throw holds: each cell touches the one before by a face
    let cells = egg_cells([0.5, FEET_Y, 0.5], [1.0, 1.0]);
    for w in cells.windows(2) {
        let d = (w[1][0] - w[0][0]).abs() + (w[1][2] - w[0][2]).abs();
        assert_eq!(d, 1, "{cells:?}");
    }
    assert!(egg_cells([0.5, FEET_Y, 0.5], [0.0, 0.0]).is_empty());
}

#[test]
fn the_teams_are_ranked_by_standing_then_by_how_long_they_lasted() {
    let score = |standing, out_order, bed, finals| TeamScore {
        standing,
        out_order,
        bed,
        finals,
    };
    let scores = [
        score(false, 1, false, 0),
        score(true, 0, false, 2),
        score(false, 2, false, 1),
        score(true, 0, true, 0),
    ];
    assert_eq!(placements(&scores), [4, 2, 3, 1]);
    let tie = [score(true, 0, true, 1), score(true, 0, true, 1)];
    assert_eq!(placements(&tie), [1, 1]);
}

#[test]
fn the_side_panel_shows_the_next_event_the_beds_and_the_counts() {
    let rows = [
        Row {
            name: "bedwars.team.braise",
            tag: "ember",
            bed: true,
            players: 1,
            mine: true,
        },
        Row {
            name: "bedwars.team.givre",
            tag: "frost",
            bed: false,
            players: 0,
            mine: false,
        },
    ];
    let next = event_key(Event::DiamondsII);
    let lines = sidebar(Some((next, "2:30")), None, &rows, Some([3, 1, 1]));
    assert_eq!(
        lines[0],
        lang("bedwars.sidebar.next", &["bedwars.event.diamonds2", "2:30"])
    );
    assert_eq!(
        lines[2],
        lang(
            "bedwars.sidebar.team",
            &[
                ">",
                "{ember}",
                "bedwars.team.braise",
                "{green}\u{2665}{/} 1",
                "bedwars.sidebar.you"
            ]
        )
    );
    assert_eq!(
        lines[3],
        lang(
            "bedwars.sidebar.team",
            &[
                " ",
                "{frost}",
                "bedwars.team.givre",
                "bedwars.sidebar.out",
                ""
            ]
        )
    );
    assert_eq!(lines.last().unwrap(), &lang("bedwars.sidebar.beds", &["1"]));
    // once the void rises, its height under the next event
    let lines = sidebar(Some((event_key(Event::End), "1:00")), Some(60), &rows, None);
    assert_eq!(lines[1], lang("bedwars.sidebar.void", &["60"]));
    // the last stand, no event left
    assert_eq!(
        sidebar(None, None, &[], None)[0],
        lang("bedwars.sidebar.last_stand", &[])
    );
}

#[test]
fn each_bed_is_whole_and_turned_and_its_copy_hides_in_the_rock() {
    for (t, base) in BASES.iter().enumerate() {
        let [foot, head] = base.bed();
        assert_eq!(bed_part(foot), Some((base.bed_facing(), 0)));
        assert_eq!(bed_part(head), Some((base.bed_facing(), 1)));
        // the head one step out from the foot, away from the middle
        assert_eq!([head[0] - foot[0], head[2] - foot[2]], base.out);
        let vault = bed_vault(t);
        assert_eq!(
            [vault[1][0] - vault[0][0], vault[1][2] - vault[0][2]],
            base.out,
            "turned as the bed"
        );
        for (i, [x, y, z]) in vault.into_iter().enumerate() {
            assert_eq!(cell(x, y, z), Some(TEAMS[t].bed));
            assert_eq!(bed_part([x, y, z]), Some((base.bed_facing(), i as u8)));
            // shut in: nothing of it shows
            for [dx, dy, dz] in [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
                [0, 0, -1],
            ] {
                let next = [x + dx, y + dy, z + dz];
                assert!(solid(next), "{t}: {next:?} beside its copy");
            }
        }
    }
    assert_eq!(bed_part([0, SURFACE_Y, 0]), None);
}

#[test]
fn tnt_is_sold_in_the_utility_tab_for_gold() {
    let offer = Ware::Tnt.offer(&Holding::default());
    assert_eq!(Ware::Tnt.tab(), Tab::Utility);
    assert_eq!(offer.goods, TNT);
    assert_eq!((offer.count, offer.cost), (1, (Resource::Gold, 4)));
    assert_eq!(offer.name, "bedwars.ware.tnt");
    // a new ware takes a new id, after the others: an old /buy keeps its meaning
    assert_eq!(Ware::Tnt.id(), 32);
    assert!(TNT_FUSE_TICKS < 80, "shorter than the base game's 4 s");
}

#[test]
fn a_tnt_hurts_the_enemies_the_nearer_the_more_and_its_placer_a_little() {
    let centre = [0.5, 65.5, 0.5];
    let near = tnt_damage(centre, [1.5, 65.5, 0.5], false).unwrap();
    let far = tnt_damage(centre, [6.5, 65.5, 0.5], false).unwrap();
    assert!(near > far && far >= 1, "{near} {far}");
    assert!(near <= TNT_DAMAGE);
    assert_eq!(
        tnt_damage(centre, [1.5, 65.5, 0.5], true),
        Some(TNT_SELF_DAMAGE)
    );
    assert_eq!(tnt_damage(centre, [20.5, 65.5, 0.5], false), None);
    assert!(TNT_SELF_DAMAGE < near);
}
