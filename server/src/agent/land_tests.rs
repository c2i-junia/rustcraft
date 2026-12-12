//! The tools that shape a landscape (`terraform`, `path`, `scatter`, `copy_style`), on a land of
//! hills built for each test.

use bevy::math::{IVec2, IVec3};
use serde_json::json;
use shared::world::biome::Biomes;
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

use super::land::{is_crown, is_wood, Land, Nature};
use super::terraform::{terraform, Terraform};
use crate::world_edit::CellEdit;

/// The loaded land: x and z from -48 to 47, y from -16 to 47.
const LOW: IVec3 = IVec3::new(-48, -16, -48);
const HIGH: IVec3 = IVec3::new(47, 47, 47);

pub fn block(name: &str) -> BlockData {
    BlockData::new(BlockId::from_name(name).expect(name), BlockDirection::Front)
}

/// The height of the hills at `x`, `z`: rolling, a few blocks up and down around 8.
pub fn hill(x: i32, z: i32) -> i32 {
    let (x, z) = (x as f32, z as f32);
    (8.0 + 3.0 * (x / 7.0).sin() + 2.0 * (z / 5.0).cos()).round() as i32
}

/// Hills of grass over dirt over stone, `hill` high, the air above loaded.
pub fn hills() -> ChunkMap {
    let mut chunks = ChunkMap::with_loaded_region(LOW, HIGH);
    for x in LOW.x..=HIGH.x {
        for z in LOW.z..=HIGH.z {
            let top = hill(x, z);
            chunks.fill_box(
                IVec3::new(x, LOW.y, z),
                IVec3::new(x, top - 3, z),
                BlockId::Stone,
            );
            chunks.fill_box(
                IVec3::new(x, top - 2, z),
                IVec3::new(x, top - 1, z),
                BlockId::Dirt,
            );
            chunks.set_block(IVec3::new(x, top, z), block("grass"));
        }
    }
    chunks.take_changed_blocks();
    chunks
}

/// A small tree on the ground of the column `at`: a trunk of 4 logs under leaves.
pub fn plant_tree(chunks: &mut ChunkMap, at: IVec2) -> IVec3 {
    let base = IVec3::new(at.x, hill(at.x, at.y) + 1, at.y);
    for dy in 0..4 {
        chunks.set_block(base + IVec3::Y * dy, block("oak_log"));
    }
    for dx in -2..=2 {
        for dz in -2..=2 {
            for dy in 3..=4 {
                let leaf = base + IVec3::new(dx, dy, dz);
                if chunks.get_block(leaf).is_none() {
                    chunks.set_block(leaf, block("oak_leaves"));
                }
            }
        }
    }
    base
}

pub fn nature() -> Nature {
    Nature::new(&Biomes::vanilla())
}

/// `chunks` once `edit` is done.
pub fn apply(chunks: &ChunkMap, edit: &CellEdit) -> ChunkMap {
    let mut after = chunks.clone();
    for (at, block) in edit.cells() {
        match block {
            Some(block) => after.set_block(at, block),
            None => {
                after.remove_block(at);
            }
        }
    }
    after
}

/// The top of the ground of the column `at`.
pub fn ground(chunks: &ChunkMap, at: IVec2) -> (i32, BlockId) {
    let ground = Land::new(chunks).ground(at).expect("a loaded column");
    (ground.y, ground.block.id)
}

fn order(value: serde_json::Value) -> Terraform {
    serde_json::from_value(value).expect("a terraform")
}

/// The land after `value`, a terraform worked from the origin, and its answer.
fn terraformed(chunks: &ChunkMap, value: serde_json::Value) -> (ChunkMap, serde_json::Value) {
    let mut land = Land::new(chunks);
    let (edit, told) = terraform(&mut land, &nature(), &order(value), IVec3::ZERO)
        .unwrap_or_else(|why| panic!("{why}"));
    (apply(chunks, &edit), told)
}

/// The bug caught: a flatten left steps, or laid its fill on top instead of the surface.
#[test]
fn a_flatten_leaves_its_zone_at_one_height_under_its_own_surface() {
    let chunks = hills();
    let (min, max) = (IVec2::new(-10, -6), IVec2::new(9, 12));
    let height = hill(0, 0);
    let (after, told) = terraformed(
        &chunks,
        json!({ "brush": "flatten", "min": min.to_array(), "max": max.to_array(), "height": height }),
    );
    for x in min.x..=max.x {
        for z in min.y..=max.y {
            let at = IVec2::new(x, z);
            assert_eq!(ground(&after, at), (height, BlockId::Grass), "{at}");
            // filled with what lay under the grass, never with grass
            let under = after.get_block(IVec3::new(x, height - 1, z)).map(|b| b.id);
            assert!(under.is_some_and(|under| under != BlockId::Grass), "{at}");
        }
    }
    // around it, nothing moved
    for at in [min - 1, max + 1, IVec2::new(min.x - 1, max.y)] {
        assert_eq!(ground(&after, at), ground(&chunks, at));
    }
    assert!(told["columns"].as_u64().unwrap() > 0);
}

/// The bug caught: a hill raised with a cliff at its edge, or past its zone.
#[test]
fn a_raised_hill_eases_down_to_its_edge_and_stops_there() {
    let chunks = hills();
    let radius = 10.0;
    let amount = 6;
    let (after, _) = terraformed(
        &chunks,
        json!({ "brush": "raise", "center": [0, 0], "radius": radius, "amount": amount }),
    );
    let rise = |at: IVec2| ground(&after, at).0 - ground(&chunks, at).0;
    assert_eq!(rise(IVec2::ZERO), amount, "the middle rises by the amount");
    // from the middle outward, it never rises more
    for step in 1..=12 {
        let (near, far) = (IVec2::new(step - 1, 0), IVec2::new(step, 0));
        assert!(rise(far) <= rise(near), "{near} {far}");
        assert!(rise(far) >= 0);
    }
    assert_eq!(rise(IVec2::new(11, 0)), 0, "outside the disc");
    assert_eq!(ground(&after, IVec2::ZERO).1, BlockId::Grass);
}

/// The bug caught: a tree left floating over a lowered ground, or buried in a raised one.
#[test]
fn a_tree_goes_down_and_up_with_its_ground() {
    for (brush, amount) in [("lower", 5), ("raise", 5)] {
        let mut chunks = hills();
        let base = plant_tree(&mut chunks, IVec2::new(2, 1));
        let (after, told) = terraformed(
            &chunks,
            json!({ "brush": brush, "center": [2, 1], "radius": 12.0, "amount": amount, "soft": 0 }),
        );
        assert_eq!(told["trees_moved"], 1, "{brush}: {told}");
        let (top, _) = ground(&after, IVec2::new(base.x, base.z));
        let log = after
            .get_block(IVec3::new(base.x, top + 1, base.z))
            .copied();
        assert!(
            log.is_some_and(|log| is_wood(log.id)),
            "{brush}: the trunk stands on the ground"
        );
        // nothing of a tree left in the air, nor wood under the ground
        for x in base.x - 3..=base.x + 3 {
            for z in base.z - 3..=base.z + 3 {
                let (top, _) = ground(&after, IVec2::new(x, z));
                for y in LOW.y..=HIGH.y {
                    let Some(there) = after.get_block(IVec3::new(x, y, z)) else {
                        continue;
                    };
                    if is_wood(there.id) || is_crown(there.id) {
                        assert!(y > top, "{brush}: {x} {y} {z} under the ground");
                        assert!(y <= top + 8, "{brush}: {x} {y} {z} floats");
                    }
                }
            }
        }
    }
}

/// The bug caught: a brush reshaped a floor a player laid, or what stood on it.
#[test]
fn ground_a_player_built_on_is_kept() {
    let mut chunks = hills();
    let floor = IVec2::new(3, 3);
    let y = hill(floor.x, floor.y);
    chunks.set_block(IVec3::new(floor.x, y, floor.y), block("oak_planks"));
    let torch = IVec2::new(-3, 2);
    let torch_y = hill(torch.x, torch.y) + 1;
    chunks.set_block(IVec3::new(torch.x, torch_y, torch.y), block("torch"));
    let (after, told) = terraformed(
        &chunks,
        json!({ "brush": "flatten", "center": [0, 0], "radius": 8.0, "height": 30 }),
    );
    assert_eq!(ground(&after, floor), ground(&chunks, floor));
    let torch_there = after
        .get_block(IVec3::new(torch.x, torch_y, torch.y))
        .map(|b| b.id);
    assert_eq!(torch_there, BlockId::from_name("torch"));
    assert!(told["kept"].as_u64().unwrap() >= 2, "{told}");
}

/// The bug caught: a river carved without its water, or water spilt beyond its bed.
#[test]
fn a_carved_river_holds_its_water_in_its_bed() {
    let chunks = hills();
    let (after, _) = terraformed(
        &chunks,
        json!({ "brush": "carve", "points": [[-30, 0], [30, 4]], "width": 5, "depth": 3,
                "water": true }),
    );
    let water = |x: i32, z: i32| {
        (LOW.y..=HIGH.y)
            .filter(|y| {
                after
                    .get_block(IVec3::new(x, *y, z))
                    .is_some_and(|b| b.id == BlockId::Water)
            })
            .count()
    };
    for x in -28..=28 {
        let z = (x as f32 * 4.0 / 60.0 + 2.0).round() as i32;
        assert!(water(x, z) > 0, "water along the line at {x} {z}");
        assert_eq!(water(x, z + 8), 0, "no water beside the bed at {x}");
    }
    // the bed is level: its water stands at one height
    let tops: Vec<i32> = (-28..=28)
        .filter_map(|x| {
            let z = (x as f32 * 4.0 / 60.0 + 2.0).round() as i32;
            (LOW.y..=HIGH.y).rev().find(|y| {
                after
                    .get_block(IVec3::new(x, *y, z))
                    .is_some_and(|b| b.id == BlockId::Water)
            })
        })
        .collect();
    assert!(tops.windows(2).all(|pair| pair[0] == pair[1]), "{tops:?}");
}

/// The bug caught: smoothing made the land rougher, or did nothing.
#[test]
fn smoothing_makes_the_land_less_rough() {
    let chunks = hills();
    let roughness = |chunks: &ChunkMap| -> i32 {
        let mut sum = 0;
        for x in -10..10 {
            for z in -10..10 {
                let here = ground(chunks, IVec2::new(x, z)).0;
                sum += (here - ground(chunks, IVec2::new(x + 1, z)).0).abs();
                sum += (here - ground(chunks, IVec2::new(x, z + 1)).0).abs();
            }
        }
        sum
    };
    let (after, _) = terraformed(
        &chunks,
        json!({ "brush": "smooth", "min": [-12, -12], "max": [12, 12], "amount": 3 }),
    );
    assert!(roughness(&after) < roughness(&chunks));
}

/// The bug caught: paint moved the ground, or left a column unpainted.
#[test]
fn paint_changes_the_surface_and_not_the_height() {
    let chunks = hills();
    let (after, _) = terraformed(
        &chunks,
        json!({ "brush": "paint", "min": [-4, -4], "max": [4, 4], "block": "sand" }),
    );
    for x in -4..=4 {
        for z in -4..=4 {
            let at = IVec2::new(x, z);
            assert_eq!(ground(&after, at), (ground(&chunks, at).0, BlockId::Sand));
        }
    }
}

/// The bug caught: a zone half out of the loaded world was reshaped in part.
#[test]
fn a_zone_not_loaded_whole_is_refused_whole() {
    let chunks = hills();
    let mut land = Land::new(&chunks);
    let out = order(json!({ "brush": "raise", "min": [30, 30], "max": [60, 40] }));
    assert!(terraform(&mut land, &nature(), &out, IVec3::ZERO).is_err());
    let none = order(json!({ "brush": "raise" }));
    assert!(
        terraform(&mut land, &nature(), &none, IVec3::ZERO).is_err(),
        "no zone"
    );
}

mod roads {
    use bevy::math::{IVec2, IVec3};
    use serde_json::{json, Value};
    use shared::world::{BlockId, ChunkMap};

    use super::super::land::{is_crown, is_wood, Land};
    use super::super::roads::{path, PathOrder};
    use super::{apply, block, ground, hill, hills, nature, plant_tree};

    fn laid(chunks: &ChunkMap, value: Value) -> Result<(ChunkMap, Value), String> {
        let order: PathOrder = serde_json::from_value(value).expect("a path");
        let mut land = Land::new(chunks);
        let (edit, told) = path(&mut land, &nature(), &order, IVec3::ZERO)?;
        Ok((apply(chunks, &edit), told))
    }

    fn route(told: &Value) -> Vec<IVec3> {
        serde_json::from_value(told["route"].clone()).expect("a route")
    }

    /// A river of water across the whole land, along x, between z = `z0` and `z1`, its top a
    /// block under the lowest ground.
    fn river(chunks: &mut ChunkMap, z0: i32, z1: i32) -> i32 {
        let top = 2;
        for x in -48..48 {
            for z in z0..=z1 {
                for y in top - 3..=hill(x, z) {
                    let at = IVec3::new(x, y, z);
                    match y <= top {
                        true => chunks.set_block(at, block("water")),
                        false => {
                            chunks.remove_block(at);
                        }
                    }
                }
            }
        }
        top
    }

    /// The bug caught: a road whose line skipped a cell, climbed a wall, or missed one of its
    /// ends, or whose surface was not laid along it.
    #[test]
    fn a_road_links_its_ends_by_side_by_side_cells_that_climb_a_block_at_most() {
        let chunks = hills();
        let (from, to) = (IVec2::new(-30, -20), IVec2::new(30, 25));
        let (after, told) = laid(
            &chunks,
            json!({ "points": [from.to_array(), to.to_array()], "width": 3 }),
        )
        .unwrap();
        let line = route(&told);
        assert_eq!(line.first().map(|at| IVec2::new(at.x, at.z)), Some(from));
        assert_eq!(line.last().map(|at| IVec2::new(at.x, at.z)), Some(to));
        for pair in line.windows(2) {
            let step = pair[1] - pair[0];
            assert_eq!(step.x.abs() + step.z.abs(), 1, "side by side: {pair:?}");
            assert!(step.y.abs() <= 1, "a block at most: {pair:?}");
        }
        let gravel = BlockId::from_name("gravel");
        for at in &line {
            assert_eq!(
                after.get_block(*at).map(|b| b.id),
                gravel,
                "the road at {at}"
            );
            // walkable: a stair or nothing over it
            let over = after.get_block(*at + IVec3::Y);
            assert!(over.is_none_or(|b| b.id.is_stairs()), "{at}: {over:?}");
            assert!(after.get_block(*at + IVec3::Y * 2).is_none(), "{at}");
        }
        assert!(
            told["stairs"].as_u64().unwrap() > 0,
            "the hills are climbed with stairs"
        );
    }

    /// The bug caught: a road went through water, or a bridge was not laid over it.
    #[test]
    fn a_road_goes_around_water_or_crosses_it_on_a_bridge() {
        let mut chunks = hills();
        let top = river(&mut chunks, -3, 3);
        let points = json!([[0, -20], [0, 20]]);
        assert!(
            laid(&chunks, json!({ "points": points })).is_err(),
            "no way around a river across the whole land"
        );
        let (after, told) = laid(&chunks, json!({ "points": points, "water": "bridge" })).unwrap();
        assert!(told["bridge"].as_u64().unwrap() > 0, "{told}");
        for at in route(&told) {
            if (-3..=3).contains(&at.z) {
                assert!(at.y > top, "over the water: {at}");
                assert!(after.get_block(at).is_some(), "a deck at {at}");
            }
        }
    }

    /// The bug caught: a tree on the way of a road was cut at its foot and left floating.
    #[test]
    fn a_tree_on_the_way_of_a_road_goes_whole() {
        let mut chunks = hills();
        let base = plant_tree(&mut chunks, IVec2::new(0, 0));
        let (after, _) = laid(
            &chunks,
            json!({ "points": [[-12, 0], [12, 0]], "width": 3 }),
        )
        .unwrap();
        for x in base.x - 3..=base.x + 3 {
            for z in base.z - 3..=base.z + 3 {
                for y in base.y..base.y + 8 {
                    let there = after.get_block(IVec3::new(x, y, z));
                    assert!(
                        there.is_none_or(|b| !is_wood(b.id) && !is_crown(b.id)),
                        "{x} {y} {z}"
                    );
                }
            }
        }
    }

    /// The bug caught: a tunnel dug a cut open to the sky, or left no room to walk.
    #[test]
    fn a_tunnel_goes_straight_under_a_hill_with_room_to_walk() {
        let mut chunks = hills();
        // a high ridge across the way
        for x in -6..=6 {
            for z in -40..40 {
                chunks.fill_box(
                    IVec3::new(x, hill(x, z), z),
                    IVec3::new(x, 30, z),
                    BlockId::Stone,
                );
            }
        }
        let (from, to) = (IVec2::new(-20, 0), IVec2::new(20, 0));
        let (after, told) = laid(
            &chunks,
            json!({ "points": [from.to_array(), to.to_array()], "tunnel": true, "width": 1 }),
        )
        .unwrap();
        let line = route(&told);
        for at in &line {
            assert_eq!(at.z, 0, "straight: {at}");
            // a stair where it climbs, then room
            let over = after.get_block(*at + IVec3::Y);
            assert!(over.is_none_or(|b| b.id.is_stairs()), "room at {at}");
            assert!(
                after.get_block(*at + IVec3::Y * 2).is_none(),
                "room at {at}"
            );
        }
        // under the ridge, its roof stands
        let middle = line.iter().find(|at| at.x == 0).unwrap();
        assert_eq!(ground(&after, IVec2::new(0, 0)).0, 30, "{middle}");
    }
}

mod scatter {
    use bevy::math::{IVec2, IVec3};
    use serde_json::{json, Value};
    use shared::world::{BlockId, ChunkMap};

    use super::super::land::{is_crown, is_wood, Land};
    use super::super::scatter::{scatter, ScatterOrder};
    use super::{apply, block, hill, hills, nature};

    fn grown(chunks: &ChunkMap, value: Value) -> (ChunkMap, Value) {
        let order: ScatterOrder = serde_json::from_value(value).expect("a scatter");
        let mut land = Land::new(chunks);
        let (edit, told) = scatter(&mut land, &nature(), &order, IVec3::ZERO)
            .unwrap_or_else(|why| panic!("{why}"));
        (apply(chunks, &edit), told)
    }

    fn placed(told: &Value) -> Vec<(String, IVec3)> {
        told["placed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| {
                let at: IVec3 = serde_json::from_value(one["at"].clone()).unwrap();
                (one["kind"].as_str().unwrap().to_string(), at)
            })
            .collect()
    }

    /// The bug caught: trees grown into each other, closer than the spacing asked.
    #[test]
    fn trees_scattered_keep_their_spacing_and_stand_on_the_ground() {
        let chunks = hills();
        let spacing = 6.0;
        let (after, told) = grown(
            &chunks,
            json!({ "min": [-30, -30], "max": [30, 30], "kinds": ["oak", "spruce", "rock"],
                    "density": 0.3, "spacing": spacing }),
        );
        let placed = placed(&told);
        assert!(placed.len() > 3, "{told}");
        for (index, (_, a)) in placed.iter().enumerate() {
            for (_, b) in &placed[index + 1..] {
                let flat = IVec2::new(a.x - b.x, a.z - b.z).as_vec2().length();
                assert!(flat >= spacing, "{a} {b}: {flat}");
            }
        }
        for (kind, at) in &placed {
            // rooted on the ground of its column
            assert_eq!(at.y, hill(at.x, at.z) + 1, "{kind} at {at}");
            let there = after.get_block(*at).map(|b| b.id);
            assert!(there.is_some(), "{kind} at {at}");
            if kind != "rock" {
                assert!(
                    there.is_some_and(|id| is_wood(id)),
                    "the trunk of {kind} at {at}"
                );
                let crown = (1..12).any(|dy| {
                    after
                        .get_block(*at + IVec3::Y * dy)
                        .is_some_and(|b| is_crown(b.id))
                });
                assert!(crown, "{kind} at {at} has its crown");
            }
        }
    }

    /// The bug caught: a plant grew on a floor a player laid, or in place of what stood there.
    #[test]
    fn nothing_grows_on_a_built_block_nor_into_what_stands() {
        let mut chunks = hills();
        let floor: Vec<IVec3> = (-5..=5)
            .flat_map(|x| (-5..=5).map(move |z| IVec3::new(x, hill(x, z), z)))
            .collect();
        for at in &floor {
            chunks.set_block(*at, block("oak_planks"));
        }
        let lamp = IVec3::new(8, hill(8, 8) + 1, 8);
        chunks.set_block(lamp, block("lantern"));
        let (after, told) = grown(
            &chunks,
            json!({ "center": [0, 0], "radius": 12.0, "kinds": ["poppy", "rock"],
                    "density": 1.0, "spacing": 0 }),
        );
        assert!(!placed(&told).is_empty());
        for at in &floor {
            assert_eq!(
                after.get_block(*at + IVec3::Y),
                None,
                "on the floor at {at}"
            );
        }
        assert_eq!(
            after.get_block(lamp).map(|b| b.id),
            BlockId::from_name("lantern")
        );
    }

    /// The bug caught: a kind that is no plant (a wall) was scattered.
    #[test]
    fn only_plants_trees_and_rocks_are_scattered() {
        let chunks = hills();
        let order: ScatterOrder =
            serde_json::from_value(json!({ "radius": 4.0, "kinds": ["oak_planks"] })).unwrap();
        let mut land = Land::new(&chunks);
        assert!(scatter(&mut land, &nature(), &order, IVec3::ZERO).is_err());
    }
}

mod style {
    use bevy::math::IVec3;
    use serde_json::Value;
    use shared::world::ChunkMap;

    use super::super::style::copy_style;
    use super::{block, hill, hills, nature};

    /// The most used block of `usage` in the answer of `copy_style`.
    fn first(style: &Value, usage: &str) -> Option<String> {
        style[usage][0][0].as_str().map(str::to_string)
    }

    /// A house on the hills at x, z from 0 to 6: a floor, walls 4 high with a glass window and
    /// a door, a roof of stairs. Its box.
    fn house(chunks: &mut ChunkMap) -> (IVec3, IVec3) {
        let base = (0..=6)
            .flat_map(|x| (0..=6).map(move |z| hill(x, z)))
            .max()
            .unwrap()
            + 1;
        for x in 0..=6 {
            for z in 0..=6 {
                chunks.set_block(IVec3::new(x, base, z), block("oak_planks"));
                let edge = x == 0 || x == 6 || z == 0 || z == 6;
                for y in base + 1..=base + 4 {
                    let at = IVec3::new(x, y, z);
                    match edge {
                        true => chunks.set_block(at, block("cobblestone")),
                        false => {
                            chunks.remove_block(at);
                        }
                    }
                }
                chunks.set_block(IVec3::new(x, base + 5, z), block("oak_stairs"));
            }
        }
        chunks.set_block(IVec3::new(3, base + 2, 0), block("glass"));
        chunks.set_block(IVec3::new(0, base + 2, 3), block("glass"));
        (IVec3::new(-1, base - 2, -1), IVec3::new(7, base + 7, 7))
    }

    /// The bug caught: the palette of a house mixed its uses: its walls told as its roof, its
    /// floor as its walls, the land under it as part of it.
    #[test]
    fn the_style_of_a_house_tells_its_walls_floor_roof_and_windows_apart() {
        let mut chunks = hills();
        let (min, max) = house(&mut chunks);
        let style = copy_style(&chunks, &nature(), min.to_array(), max.to_array());
        assert_eq!(style["ok"], true, "{style}");
        assert_eq!(
            first(&style, "walls").as_deref(),
            Some("cobblestone"),
            "{style}"
        );
        assert_eq!(
            first(&style, "floor").as_deref(),
            Some("oak_planks"),
            "{style}"
        );
        assert_eq!(
            first(&style, "roof").as_deref(),
            Some("oak_stairs"),
            "{style}"
        );
        assert_eq!(
            first(&style, "openings").as_deref(),
            Some("glass"),
            "{style}"
        );
        // the land under it is no part of it
        let told = style.to_string();
        assert!(
            !told.contains("\"grass\"") && !told.contains("\"dirt\""),
            "{style}"
        );
        // the shares of a use add up to one at most
        for usage in ["walls", "floor", "roof", "frames", "openings"] {
            let sum: f64 = style[usage]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|pair| pair[1].as_f64())
                .sum();
            assert!(sum <= 1.01, "{usage}: {sum}");
        }
    }
}
