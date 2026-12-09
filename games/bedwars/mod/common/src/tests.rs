use super::*;
use crate::maps::{build, cell, marks, saved_map, Style, DAIS};
use std::collections::{HashSet, VecDeque};

fn solid(map: &MapDef, at: [i32; 3]) -> bool {
    cell(map, at[0], at[1], at[2]).is_some()
}

/// The cells a player walks to from `from` (its feet) on `map`, on top of blocks, a block up or
/// down.
fn walkable(map: &MapDef, from: [i32; 3]) -> HashSet<[i32; 3]> {
    let mut seen = HashSet::from([from]);
    let mut open = VecDeque::from([from]);
    let stands = |[x, y, z]: [i32; 3]| {
        solid(map, [x, y - 1, z]) && !solid(map, [x, y, z]) && !solid(map, [x, y + 1, z])
    };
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

/// The quoted strings of `text`, each with what follows it.
fn quoted(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else {
            break;
        };
        out.push((&after[..end], &after[end + 1..]));
        rest = &after[end + 1..];
    }
    out
}

/// The blocks of the game, roughly: the names `assets/content/rustcraft/*.ron` defines (a string
/// followed by `: (`), those of its families written out for each word of their lists (`{c}`
/// for each colour), but those they leave out. Enough to catch a misspelt block.
fn blocks_of_the_game() -> HashSet<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../assets/content/rustcraft");
    let mut names = HashSet::new();
    for entry in std::fs::read_dir(dir).expect("assets/content/rustcraft") {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let strings = quoted(&text);
        // the lists of the families' words: `"c": ["white", ...]`
        let mut words: Vec<(String, Vec<String>)> = Vec::new();
        for (i, (name, after)) in strings.iter().enumerate() {
            if name.len() <= 2 && after.starts_with(": [") {
                let list_end = after.find(']').unwrap_or(0);
                let count = quoted(&after[..list_end]).len();
                let list = strings[i + 1..i + 1 + count]
                    .iter()
                    .map(|(w, _)| w.to_string())
                    .collect();
                words.push((format!("{{{name}}}"), list));
            }
        }
        let mut except = HashSet::new();
        if let Some(at) = text.find("except: [") {
            let list = &text[at..];
            let list = &list[..list.find(']').unwrap_or(0)];
            except.extend(quoted(list).into_iter().map(|(name, _)| name.to_string()));
        }
        for (name, after) in strings {
            if !after.starts_with(": (") {
                continue;
            }
            let mut made = vec![name.to_string()];
            for (key, list) in &words {
                made = made
                    .into_iter()
                    .flat_map(|name| {
                        if name.contains(key.as_str()) {
                            list.iter().map(|w| name.replace(key.as_str(), w)).collect()
                        } else {
                            vec![name]
                        }
                    })
                    .collect();
            }
            let family = name.contains('{');
            names.extend(
                made.into_iter()
                    .filter(|name| !name.contains('{') && !(family && except.contains(name))),
            );
        }
    }
    names
}

#[test]
fn the_saved_maps_of_the_pack_are_the_maps_of_common() {
    assert!(MAP_SIZE.iter().product::<i32>() <= 1 << 21);
    for map in &MAPS {
        let path = format!("{}/../../maps/{}.ron", env!("CARGO_MANIFEST_DIR"), map.name);
        let made = saved_map(map);
        if std::env::var_os("UPDATE_MAP").is_some() {
            std::fs::write(&path, &made).unwrap();
        }
        let saved = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("{path}: UPDATE_MAP=1 writes it"));
        assert!(
            saved == made,
            "maps/{}.ron is not the map of common: UPDATE_MAP=1 writes it",
            map.name
        );
        for (name, at) in marks(map) {
            for i in 0..3 {
                assert!((0..MAP_SIZE[i]).contains(&at[i]), "{} {name}", map.name);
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
                    assert!(!solid(map, [x, y, z]), "{} {x} {y} {z}", map.name);
                }
            }
        }
        for x in MAP_AT[0]..MAP_AT[0] + MAP_SIZE[0] {
            for z in MAP_AT[2]..MAP_AT[2] + MAP_SIZE[2] {
                assert!(
                    !solid(map, [x, MAP_AT[1], z]),
                    "the islands hang within the box"
                );
                assert!(!solid(map, [x, MAP_AT[1] + MAP_SIZE[1] - 1, z]));
            }
        }
    }
    // the box is within the chunks a network game keeps loaded about its spawn (eight)
    assert!(MAP_AT[0].abs().max(MAP_AT[0] + MAP_SIZE[0]) <= 8 * 16);
    assert_eq!(MAP_AT[0], MAP_AT[2]);
}

#[test]
fn every_block_of_the_maps_is_a_block_of_the_game() {
    let known = blocks_of_the_game();
    assert!(known.contains("stone") && known.contains("white_banner"));
    for map in &MAPS {
        let used: HashSet<&str> = maps::cells(map).iter().map(|(_, b)| b.name).collect();
        let mut unknown: Vec<&&str> = used.iter().filter(|b| !known.contains(**b)).collect();
        unknown.sort();
        assert!(unknown.is_empty(), "{}: {unknown:?}", map.name);
        // and a good few of them: a map is not a slab of one stone
        assert!(used.len() >= 30, "{}: {} blocks", map.name, used.len());
    }
    for team in TEAMS {
        for block in [
            team.wool,
            team.clay,
            team.glass,
            team.concrete,
            team.bed,
            team.lantern,
            team.hanging,
            team.banner,
        ] {
            assert!(known.contains(block), "{block}");
        }
    }
}

#[test]
fn the_maps_differ_and_are_picked_by_name_or_at_random() {
    let names: HashSet<&str> = MAPS.iter().map(|map| map.name).collect();
    assert_eq!(names.len(), MAPS.len());
    let styles: HashSet<_> = MAPS.iter().map(|map| format!("{:?}", map.style)).collect();
    assert_eq!(styles.len(), MAPS.len());
    assert_eq!(MAPS[0].style, Style::Forge);
    for (i, map) in MAPS.iter().enumerate() {
        assert_eq!(maps::pick(map.name, 7, i), i, "a map chosen stays");
        assert!(map.key.starts_with("bedwars.map.") && map.goal.starts_with("bedwars.intro.goal."));
        assert_ne!(map.theme.top, MAPS[(i + 1) % MAPS.len()].theme.top);
    }
    // at random, each map but the last comes up
    for last in 0..MAPS.len() {
        let drawn: HashSet<usize> = (0..64)
            .map(|seed| maps::pick(RANDOM_MAP, seed, last))
            .collect();
        assert_eq!(drawn.len(), MAPS.len() - 1);
        assert!(!drawn.contains(&last));
    }
    assert_eq!(maps::pick(RANDOM_MAP, 5, 0), maps::pick(RANDOM_MAP, 5, 0));
}

#[test]
fn each_base_has_its_team_chest_and_an_ender_chest_reached_from_the_spawn_and_never_broken() {
    for map in &MAPS {
        for (t, base) in map.bases().iter().enumerate() {
            let walk = walkable(map, feet(base.spawn()));
            for (cell_at, name) in [
                (base.team_chest(), TEAM_CHEST),
                (base.ender_chest(), ENDER_CHEST),
            ] {
                let [x, y, z] = cell_at;
                assert_eq!(cell(map, x, y, z), Some(name), "{} base {t}", map.name);
                assert!(solid(map, [x, y - 1, z]), "on the island");
                // within reach of a cell the spawn walks to
                let near = walk.iter().any(|&[wx, wy, wz]| {
                    let d = [wx - x, wy - y, wz - z];
                    d.iter().map(|v| v * v).sum::<i32>() <= 4
                });
                assert!(near, "{} base {t}: {name} reached", map.name);
                // no player breaks it nor walls it in
                assert!(protected(map, cell_at), "{} base {t}: {name}", map.name);
                for other in [base.spawn(), base.forge()] {
                    assert_ne!(feet(other), cell_at, "{name} in the way");
                }
            }
        }
    }
}

#[test]
fn each_base_has_its_bed_its_forge_its_shopkeeper_and_looks_at_the_middle() {
    for map in &MAPS {
        let solid = |at| solid(map, at);
        let bases = map.bases();
        for (t, base) in bases.iter().enumerate() {
            let team = &TEAMS[t];
            for [x, y, z] in base.bed() {
                assert_eq!(cell(map, x, y, z), Some(team.bed), "{} base {t}", map.name);
                assert!(solid([x, y - 1, z]), "the bed lies on the island");
            }
            let [fx, _, fz] = feet(base.forge());
            assert_eq!(cell(map, fx, SURFACE_Y, fz), Some(FORGE_PAD));
            assert!(!solid([fx, SURFACE_Y + 1, fz]), "the drops lie free");
            // the spawn stands free and reaches the bed, the forge and the counter
            let spawn = feet(base.spawn());
            assert!(!solid(spawn) && !solid([spawn[0], spawn[1] + 1, spawn[2]]));
            let walk = walkable(map, spawn);
            assert!(
                walk.contains(&[fx, SURFACE_Y + 1, fz]),
                "{} base {t}: the forge",
                map.name
            );
            let [head, foot] = base.bed();
            let beside = |[x, y, z]: [i32; 3]| {
                [[x + 1, y, z], [x - 1, y, z], [x, y, z + 1], [x, y, z - 1]]
                    .iter()
                    .any(|at| walk.contains(at))
            };
            assert!(
                beside(head) && beside(foot),
                "{} base {t}: the bed",
                map.name
            );
            // the way out to the front is open
            let [ox, oz] = base.at(BASE_FRONT, 0);
            assert!(
                walk.contains(&[ox, SURFACE_Y + 1, oz]),
                "{} base {t}: the front",
                map.name
            );
            // the shopkeeper is shut in his stall, and traded with over the counter
            let shop = base.shop();
            assert!(!solid(shop) && !solid([shop[0], shop[1] + 1, shop[2]]));
            assert!(solid([shop[0], shop[1] - 1, shop[2]]), "he stands");
            assert!(solid([shop[0], shop[1] + 2, shop[2]]), "his roof");
            assert_eq!(walkable(map, shop).len(), 1, "he cannot leave");
            let [cx, cz] = base.at(SHOP_AT[0], SHOP_AT[1] + 2);
            assert!(
                walk.contains(&[cx, SURFACE_Y + 1, cz]),
                "{} base {t}: before the counter",
                map.name
            );
            // so is the keeper of the upgrades, across the spawn, his counter toward it
            let keeper = base.upgrades();
            assert!(!solid(keeper) && !solid([keeper[0], keeper[1] + 1, keeper[2]]));
            assert!(solid([keeper[0], keeper[1] - 1, keeper[2]]), "he stands");
            assert!(solid([keeper[0], keeper[1] + 2, keeper[2]]), "his roof");
            assert_eq!(walkable(map, keeper).len(), 1, "he cannot leave");
            let [cx, cz] = base.at(UPGRADES_AT[0], UPGRADES_AT[1] - 2);
            assert!(
                walk.contains(&[cx, SURFACE_Y + 1, cz]),
                "{} base {t}: before the upgrades' counter",
                map.name
            );
            // its colours: the rim of concrete, banners and lanterns
            let [rx, rz] = base.at(BASE_BACK, 0);
            assert_eq!(cell(map, rx, SURFACE_Y, rz), Some(team.concrete));
            let coloured = build(map);
            let mut banners = 0;
            for a in BASE_FRONT - 1..=BASE_BACK {
                for b in -BASE_HALF..=BASE_HALF {
                    let [x, z] = base.at(a, b);
                    for level in 1..=6 {
                        if coloured.name([x, SURFACE_Y + level, z]) == Some(team.banner) {
                            banners += 1;
                        }
                    }
                }
            }
            assert!(banners >= 4, "{} base {t}: {banners} banners", map.name);
            // the spawn's yaw looks at the middle
            let yaw = base.spawn_yaw().to_radians();
            let look = [-yaw.sin(), -yaw.cos()];
            let to_middle = [-base.out[0] as f32, -base.out[1] as f32];
            assert!((look[0] - to_middle[0]).abs() < 1e-4 && (look[1] - to_middle[1]).abs() < 1e-4);
            // a base reaches its own bed with its traps, not another's
            assert!(base.near(base.bed_centre()));
            for (u, other) in bases.iter().enumerate() {
                if u != t {
                    assert!(!base.near(other.spawn()), "{t} near {u}");
                    assert!(!base.near(other.bed_centre()), "{t} near the bed of {u}");
                    for a in BASE_FRONT..=BASE_BACK {
                        for b in -BASE_HALF..=BASE_HALF {
                            let [x, z] = other.at(a, b);
                            assert!(!(Base::holds_local(a, b) && base.holds(x, z)), "{t} on {u}");
                        }
                    }
                }
            }
            // the local frame turns back
            for a in -3..3 {
                for b in -3..3 {
                    let [x, z] = base.at(a, b);
                    assert_eq!(base.local(x, z), [a, b]);
                }
            }
            // its region holds all of it, in one fill
            let (low, high) = base.region();
            let cells: i32 = (0..3).map(|i| high[i] - low[i] + 1).product();
            assert!(cells <= REGION_CELLS);
            for a in BASE_FRONT - 1..=BASE_BACK {
                for b in -BASE_HALF..=BASE_HALF {
                    let [x, z] = base.at(a, b);
                    for y in MAP_AT[1]..SURFACE_Y + 12 {
                        let mine = Base::holds_local(a, b) || (a == BASE_FRONT - 1 && b.abs() <= 1);
                        if solid([x, y, z]) && mine {
                            let inside = (0..3).all(|i| (low[i]..=high[i]).contains(&[x, y, z][i]));
                            assert!(inside, "{} base {t}: {x} {y} {z} in its region", map.name);
                        }
                    }
                }
            }
        }
        for [x, z] in map.diamond_islands() {
            assert_eq!(cell(map, x, SURFACE_Y, z), Some(DIAMOND_PAD));
        }
        assert_eq!(cell(map, 0, SURFACE_Y + DAIS, 0), Some(CRYSTAL_PAD));
        assert!(!solid(feet(map.crystal_drop())));
    }
}

#[test]
fn the_slots_of_the_bases_spread_the_teams_around_the_middle() {
    for map in &MAPS {
        let bases = map.bases();
        let angle = |t: usize| {
            let [x, z] = bases[t].centre;
            (z as f32).atan2(x as f32).to_degrees()
        };
        let apart = |t: usize, u: usize| {
            let d = (angle(t) - angle(u)).rem_euclid(360.0);
            d.min(360.0 - d)
        };
        // a duel face to face, four teams in a square, every slot its own way out
        assert!((apart(0, 1) - 180.0).abs() < 1.0);
        // the first six (six teams of three) turn into themselves by a half turn
        for t in 0..6 {
            let [x, z] = bases[t].centre;
            assert!(
                (0..6).any(|u| bases[u].centre == [-x, -z]),
                "{} {t}",
                map.name
            );
        }
        for t in 0..4 {
            let nearest = (0..4)
                .filter(|&u| u != t)
                .map(|u| apart(t, u))
                .fold(f32::MAX, f32::min);
            assert!((nearest - 90.0).abs() < 1.0, "{t}: {nearest}");
        }
        for t in 0..8 {
            for u in 0..8 {
                if t != u {
                    assert!(apart(t, u) > 20.0, "{} {t} {u}", map.name);
                }
            }
            let [x, z] = bases[t].centre;
            let out = bases[t].out;
            assert!(x * out[0] + z * out[1] > 0, "{t} faces the middle");
        }
    }
}

#[test]
fn no_island_touches_another_so_every_way_is_built() {
    for map in &MAPS {
        let middle = walkable(map, feet(map.crystal_drop()));
        assert!(middle.len() > 300, "{} {}", map.name, middle.len());
        for base in map.bases() {
            assert!(!middle.contains(&feet(base.spawn())));
        }
        for drop in map.diamond_drops() {
            assert!(!middle.contains(&feet(drop)));
            // an island of diamonds is a small one, about its pad
            let island = walkable(map, feet(drop));
            assert!(
                (40..=140).contains(&island.len()),
                "{} {}",
                map.name,
                island.len()
            );
        }
        // a base walks to its own island only
        let base = map.base(0);
        let own = walkable(map, feet(base.spawn()));
        for other in map.bases().iter().skip(1) {
            assert!(!own.contains(&feet(other.spawn())));
        }
        assert!(own.iter().all(|&[x, _, z]| base.holds(x, z)));
    }
}

#[test]
fn a_map_turns_into_itself_but_for_the_colours_of_the_teams() {
    let colours: HashSet<&str> = TEAMS
        .iter()
        .flat_map(|team| {
            [
                team.concrete,
                team.lantern,
                team.hanging,
                team.banner,
                team.bed,
                team.glass,
            ]
        })
        .collect();
    let plain =
        |block: Option<&'static str>| block.map(|b| if colours.contains(b) { "colour" } else { b });
    for map in &MAPS {
        // a quarter turn, (x, z) to (-z, x), the undersides included
        let reach = MAP_SIZE[0] / 2;
        for y in MAP_AT[1]..=GALLERY_Y + 4 {
            for x in -reach..=reach {
                for z in -reach..=reach {
                    assert_eq!(
                        plain(cell(map, x, y, z)),
                        plain(cell(map, -z, y, x)),
                        "{} {x} {y} {z}",
                        map.name
                    );
                }
            }
        }
    }
}

#[test]
fn the_gallery_holds_its_players_over_the_middle() {
    for map in &MAPS {
        let spawn = feet(WAITING_SPAWN);
        let walk = walkable(map, spawn);
        assert!(walk.len() > 40);
        for [x, y, _] in &walk {
            // on its floor, within its rail
            assert!(x.abs() < GALLERY_HALF && *y == GALLERY_Y + 1);
        }
        // a rail of three, too high to jump over, and its window over the middle
        for level in 1..=3 {
            assert!(solid(map, [GALLERY_HALF, GALLERY_Y + level, 2]));
        }
        assert_eq!(cell(map, 0, GALLERY_Y, 0), Some(map.theme.glass));
    }
}

#[test]
fn nothing_is_placed_on_spawns_pads_or_stalls_but_the_bridges_are() {
    for map in &MAPS {
        let protected = |cell| protected(map, cell);
        for base in map.bases() {
            assert!(protected(feet(base.spawn())));
            assert!(protected(feet(base.forge())));
            assert!(protected(base.shop()));
            assert!(protected(base.upgrades()));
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
                // the stall of the upgrades the same, mirrored
                for db in -1..=2 {
                    let [x, z] = base.at(UPGRADES_AT[0] + da, UPGRADES_AT[1] - db);
                    assert!(protected([x, SURFACE_Y + 1, z]));
                    assert!(protected([x, SURFACE_Y + 2, z]));
                }
                let [x, z] = base.at(UPGRADES_AT[0] + da, UPGRADES_AT[1] - 3);
                assert!(!protected([x, SURFACE_Y + 1, z]), "past its buyers");
            }
        }
        for drop in map.diamond_drops() {
            assert!(protected(feet(drop)));
        }
        assert!(protected(feet(map.crystal_drop())));
        assert!(!protected([0, SURFACE_Y + 1, 0]), "the dais is no drop");
    }
    let (low, high) = build_zone();
    assert!(low[1] <= SURFACE_Y - 8 && high[1] >= SURFACE_Y + 12);
    assert!(high[1] < GALLERY_Y, "no tower into the gallery");
}

#[test]
fn a_blast_breaks_soft_blocks_and_spares_the_hard_ones() {
    for team in TEAMS {
        assert!(blast_breaks(team.wool), "{}", team.wool);
        assert!(blast_breaks(team.clay));
        assert!(!blast_breaks(team.glass));
        assert!(!blast_breaks(team.bed));
    }
    assert!(blast_breaks("oak_planks") && blast_breaks("ladder"));
    assert!(!blast_breaks("copper_block") && !blast_breaks("obsidian"));
    for map in &MAPS {
        assert!(!blast_breaks(map.theme.top));
    }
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
    assert_eq!(teams(16, 2), [2; 8]);
    assert_eq!(teams(15, 2).len(), 8);
    // one a team: each its base, up to eight
    assert_eq!(teams(2, 1), [1, 1]);
    assert!(Mode::of(2, 1).duel());
    assert_eq!(teams(3, 1), [1, 1, 1]);
    assert_eq!(teams(4, 1), [1, 1, 1, 1]);
    assert!(!Mode::of(4, 1).duel());
    assert_eq!(teams(8, 1), [1; 8]);
    // three a team, four a team: a team more for each three or four
    assert_eq!(teams(12, 3), [3, 3, 3, 3]);
    assert_eq!(teams(6, 3), [3, 3]);
    assert_eq!(teams(7, 3).len(), 3);
    assert_eq!(teams(16, 4), [4, 4, 4, 4]);
    assert_eq!(teams(8, 4), [4, 4]);
    assert_eq!(teams(9, 4).len(), 3);
    assert_eq!(teams(2, 4), [1, 1], "two players still play");
    // the table of docs/MINIGAMES.md: the teams for each count
    for players in 2..=(1..=4).map(max_players).max().unwrap_or(2) {
        for per_team in 1..=4 {
            if players > max_players(per_team) {
                continue;
            }
            let mode = Mode::of(players, per_team);
            assert!((2..=max_teams(per_team)).contains(&mode.teams));
            assert!(
                (0..mode.teams).all(|t| (1..=per_team.max(players / 2)).contains(&mode.size(t)))
            );
        }
    }
}

#[test]
fn the_team_size_sets_the_players_a_round_takes() {
    assert_eq!(per_team("solo"), 1);
    assert_eq!(per_team("duo"), 2);
    assert_eq!(per_team("trio"), 3);
    assert_eq!(per_team("squad"), 4);
    // a round of the kit without the option plays two a team
    assert_eq!(per_team(""), 2);
    assert_eq!(max_players(per_team("solo")), TEAMS.len());
}

#[test]
fn every_mode_has_an_island_for_each_team_it_can_hold() {
    for choice in ["solo", "duo", "trio", "squad"] {
        let per_team = per_team(choice);
        let (least, most) = (min_players(per_team), max_players(per_team));
        assert!(least >= 2 && least < most, "{choice}: {least} to {most}");
        // a team a base: never more teams than a map has islands
        assert!(max_teams(per_team) <= TEAMS.len(), "{choice}");
        for map in &MAPS {
            assert!(
                max_teams(per_team) <= map.bases().len(),
                "{choice} {}",
                map.name
            );
        }
        // full, every island holds a whole team; at the least, two whole teams face each other
        let full = Mode::of(most, per_team);
        assert_eq!(full.teams, max_teams(per_team), "{choice} full");
        assert!(
            (0..full.teams).all(|t| full.size(t) == per_team),
            "{choice} full"
        );
        let fewest = Mode::of(least, per_team);
        assert_eq!(fewest.teams, 2, "{choice} at the least");
        assert!((0..2).all(|t| fewest.size(t) == per_team), "{choice}");
    }
    // the more a team holds, the fewer islands: never more players than solo's islands allow
    assert!(max_teams(per_team("trio")) < max_teams(per_team("duo")));
    assert!(max_teams(per_team("squad")) < max_teams(per_team("trio")));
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
        .0
        + VOID_DELAY_SECS;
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
fn a_lone_player_stays_alone() {
    // two a team, an odd count leaves one player alone (and no forge a level up: the gameplay
    // starts every side with the same upgrades)
    let sizes = |players| {
        let mode = Mode::of(players, 2);
        (0..mode.teams).map(|t| mode.size(t)).collect::<Vec<_>>()
    };
    assert_eq!(sizes(3), [2, 1]);
    assert_eq!(sizes(5), [2, 2, 1]);
    assert_eq!(sizes(7), [2, 2, 2, 1]);
    for players in [2, 4, 6, 8] {
        let mode = Mode::of(players, 2);
        let first = mode.size(0);
        assert!((0..mode.teams).all(|t| mode.size(t) == first), "{players}");
    }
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

fn row(
    name: &'static str,
    tag: &'static str,
    bed: bool,
    players: usize,
    mine: bool,
) -> Row<'static> {
    Row {
        name,
        tag,
        bed,
        players,
        mine,
    }
}

#[test]
fn the_side_panel_shows_the_next_event_the_map_the_beds_and_the_counts() {
    let rows = [
        row("bedwars.team.braise", "ember", true, 1, true),
        row("bedwars.team.givre", "frost", false, 0, false),
    ];
    let next = event_key(Event::DiamondsII);
    let lines = sidebar(
        Some((next, "2:30")),
        None,
        "bedwars.map.forge",
        &rows,
        Some([3, 1, 1]),
    );
    assert_eq!(
        lines[0],
        lang("bedwars.sidebar.next", &["bedwars.event.diamonds2", "2:30"])
    );
    assert_eq!(
        lines[1],
        lang("bedwars.sidebar.map", &["bedwars.map.forge"])
    );
    assert_eq!(
        lines[3],
        lang(
            "bedwars.sidebar.team",
            &[
                ">",
                "{ember}",
                "bedwars.team.braise",
                "{green}\u{221a}{/}",
                "bedwars.sidebar.you"
            ]
        )
    );
    assert_eq!(
        lines[4],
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
    // once the void rises, its height in place of the map
    let lines = sidebar(
        Some((event_key(Event::End), "1:00")),
        Some(60),
        "m",
        &rows,
        None,
    );
    assert_eq!(lines[1], lang("bedwars.sidebar.void", &["60"]));
    // the last stand, no event left
    assert_eq!(
        sidebar(None, None, "m", &[], None)[0],
        lang("bedwars.sidebar.last_stand", &[])
    );
    // eight teams and the counts fit the fifteen lines of the panel
    let rows: Vec<Row> = TEAMS
        .iter()
        .map(|team| row(team.name, team.tag, true, 2, false))
        .collect();
    let lines = sidebar(Some((next, "2:30")), None, "m", &rows, Some([0, 0, 0]));
    assert!(lines.len() <= 15, "{}", lines.len());
}

#[test]
fn the_bar_at_the_top_sums_up_past_six_teams() {
    let team = |players, bed, mine| HudTeam { players, bed, mine };
    // six teams or fewer: each
    let six = vec![team(2, true, false); 6];
    assert_eq!(hud_chips(&six), (0..6).map(Chip::Team).collect::<Vec<_>>());
    // eight, all in: mine and the counts
    let mut eight = vec![team(2, true, false); 8];
    eight[5].mine = true;
    eight[2].bed = false;
    assert_eq!(
        hud_chips(&eight),
        [
            Chip::Team(5),
            Chip::TeamsLeft { left: 8, of: 8 },
            Chip::BedsLeft { left: 7, of: 8 }
        ]
    );
    // eight, three out: mine and the four others still in
    for t in [0, 3, 7] {
        eight[t].players = 0;
    }
    assert_eq!(
        hud_chips(&eight),
        [1, 2, 4, 6]
            .iter()
            .fold(vec![Chip::Team(5)], |mut chips, &t| {
                chips.push(Chip::Team(t));
                chips
            })
    );
    // a spectator sees no team of his own
    let watching = vec![team(1, true, false); 8];
    assert_eq!(hud_chips(&watching).len(), 2);
    for chips in [hud_chips(&eight), hud_chips(&watching)] {
        assert!(chips.len() <= HUD_ENTRIES);
    }
}

#[test]
fn each_bed_is_whole_and_turned_and_its_copy_hides_in_the_rock() {
    for map in &MAPS {
        let built = build(map);
        for (t, base) in map.bases().iter().enumerate() {
            let [foot, head] = base.bed();
            let facing = base.bed_facing();
            assert_eq!(
                built.get(foot).map(|b| (b.facing, b.level)),
                Some((facing, 0))
            );
            assert_eq!(
                built.get(head).map(|b| (b.facing, b.level)),
                Some((facing, 1))
            );
            // the head one step out from the foot, away from the middle
            assert_eq!([head[0] - foot[0], head[2] - foot[2]], base.out);
            let vault = base.vault();
            assert_eq!(
                [vault[1][0] - vault[0][0], vault[1][2] - vault[0][2]],
                base.out,
                "turned as the bed"
            );
            for (i, [x, y, z]) in vault.into_iter().enumerate() {
                let block = built.get([x, y, z]).unwrap();
                assert_eq!(block.name, TEAMS[t].bed);
                assert_eq!((block.facing, block.level), (facing, i as u8));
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
                    assert!(
                        solid(map, next),
                        "{} {t}: {next:?} beside its copy",
                        map.name
                    );
                }
            }
        }
    }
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

#[test]
fn the_region_of_a_base_holds_nothing_of_another_island() {
    for map in &MAPS {
        for (t, base) in map.bases().iter().enumerate() {
            let (low, high) = base.region();
            for x in low[0]..=high[0] {
                for z in low[2]..=high[2] {
                    let foreign = map.ground(x, z) && !base.holds(x, z);
                    for y in low[1]..=high[1] {
                        assert!(
                            !(foreign && solid(map, [x, y, z])),
                            "{} base {t}: {x} {y} {z} is another island's",
                            map.name
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_zones_of_a_player_are_the_build_zone_but_the_protected_cells() {
    let within = |[x, y, z]: [i32; 3], (low, high): CellBox| {
        (low[0]..=high[0]).contains(&x)
            && (low[1]..=high[1]).contains(&y)
            && (low[2]..=high[2]).contains(&z)
    };
    let (low, high) = build_zone();
    for map in &MAPS {
        let zones = allowed_zones(map);
        // Every cell of the levels the protected ones are on, and those around them
        for y in SURFACE_Y..=SURFACE_Y + 4 {
            for x in low[0]..=high[0] {
                for z in low[2]..=high[2] {
                    let cell = [x, y, z];
                    let allowed = zones.iter().filter(|zone| within(cell, **zone)).count();
                    let free = usize::from(!protected(map, cell));
                    assert_eq!(allowed, free, "{} {cell:?}", map.name);
                }
            }
        }
        // The corners of the build zone, and out of it
        assert!(zones.iter().any(|zone| within(low, *zone)));
        assert!(zones.iter().any(|zone| within(high, *zone)));
        assert!(!zones
            .iter()
            .any(|zone| within([low[0] - 1, low[1], low[2]], *zone)));
        assert!(!zones
            .iter()
            .any(|zone| within([high[0], high[1] + 1, high[2]], *zone)));
        // as many as the host takes at most (`server::mods::host::BUILD_ZONES`)
        assert!(zones.len() <= 128, "{}: {} zones", map.name, zones.len());
    }
}
