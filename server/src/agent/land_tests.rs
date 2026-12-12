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
