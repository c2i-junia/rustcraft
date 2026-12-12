use bevy::math::bounding::Aabb3d;
use serde_json::{json, Value};

use super::*;

/// The box the tests draw in.
const LOW: IVec3 = IVec3::splat(-16);
const HIGH: IVec3 = IVec3::splat(15);

fn world() -> ChunkMap {
    ChunkMap::with_loaded_region(LOW, HIGH)
}

/// The edit of `shapes` over `chunks`.
fn drawn(chunks: &ChunkMap, shapes: Value) -> Result<CellEdit, String> {
    let shapes: Vec<ShapeOrder> = serde_json::from_value(shapes).expect("shapes");
    let mut edit = CellEdit::default();
    draw(&mut edit, chunks, &shapes).map(|()| edit)
}

/// The cells of the tests where `edit` lays a block.
fn laid(edit: &CellEdit) -> Vec<(IVec3, BlockData)> {
    let area = EditBox::new(LOW, HIGH);
    let cells = (LOW.y..=HIGH.y).flat_map(move |y| {
        (LOW.z..=HIGH.z).flat_map(move |z| (LOW.x..=HIGH.x).map(move |x| IVec3::new(x, y, z)))
    });
    cells
        .filter(|at| area.contains(*at))
        .filter_map(|at| Some((at, edit.at(at)??)))
        .collect()
}

/// A stair of the content.
fn stairs() -> &'static str {
    let stairs = BlockId::all().find(|id| id.is_stairs() && id.name().is_some());
    stairs.and_then(|id| id.name()).expect("a stair")
}

/// How high the top of the world is over `x`, `z`, to a quarter of a block.
fn top(chunks: &ChunkMap, x: f32, z: f32) -> f32 {
    let probe = |y: f32| Aabb3d::new(Vec3::new(x, y - 0.125, z), Vec3::splat(0.05));
    let heights = (1..=4 * HIGH.y).rev().map(|quarter| quarter as f32 / 4.0);
    heights
        .into_iter()
        .find(|y| chunks.check_collision_box(&probe(*y)))
        .expect("a roof")
}

#[test]
fn the_stairs_of_a_roof_climb_to_its_ridge_on_both_sides() {
    for (to, across) in [([8, 0, 6], Vec3::Z), ([6, 0, 8], Vec3::X)] {
        let mut chunks = world();
        let roof = json!([{ "shape": "roof", "from": [0, 0, 0], "to": to, "block": stairs() }]);
        for (at, block) in laid(&drawn(&chunks, roof).unwrap()) {
            chunks.set_block(at, block);
        }
        // over the middle of its length, from each eave to the ridge, half a cell at a time
        let width = 7;
        let height = |half: i32| {
            let aside = half as f32 * 0.5 + 0.25;
            let at = across * aside + (Vec3::X + Vec3::Z - across) * 4.5;
            top(&chunks, at.x, at.z)
        };
        for half in 0..width - 1 {
            assert!(
                height(half) < height(half + 1),
                "{across}: half cell {half}"
            );
            let back = 2 * width - 1 - half;
            assert!(
                height(back) < height(back - 1),
                "{across}: half cell {back}"
            );
        }
    }
}

#[test]
fn the_gables_of_a_roof_close_its_two_ends_only() {
    let roof = json!([{ "shape": "roof", "from": [0, 0, 0], "to": [8, 0, 6],
        "block": stairs(), "gable": "glass" }]);
    let edit = drawn(&world(), roof).unwrap();
    let glass = BlockId::from_name("glass").unwrap();
    let panes: Vec<IVec3> = laid(&edit)
        .into_iter()
        .filter(|(_, block)| block.id == glass)
        .map(|(at, _)| at)
        .collect();
    assert!(!panes.is_empty());
    assert!(panes.iter().all(|at| at.x == 0 || at.x == 8), "{panes:?}");
    let wall = json!([{ "shape": "box", "from": [0, 0, 0], "to": [1, 1, 1],
        "block": "stone", "gable": "glass" }]);
    assert!(drawn(&world(), wall).is_err(), "a box has no gable");
}

#[test]
fn a_hollow_dome_is_open_underneath_and_shut_above() {
    for shape in ["dome", "cone", "pyramid"] {
        let order = json!([{ "shape": shape, "from": [0, 0, 0], "to": [10, 5, 10],
            "block": "stone", "fill": "hollow" }]);
        let edit = drawn(&world(), order).unwrap();
        let middle = IVec3::new(5, 0, 5);
        assert_eq!(edit.at(middle), None, "{shape}: no floor");
        let roofed = (1..=5).any(|y| edit.at(middle + IVec3::Y * y).is_some());
        assert!(roofed, "{shape}");
    }
}

#[test]
fn a_round_shape_stays_in_its_box_and_touches_its_sides() {
    for shape in ["cylinder", "sphere", "dome", "cone"] {
        let (from, to) = (IVec3::new(-3, 0, -3), IVec3::new(3, 6, 3));
        let order = json!([{ "shape": shape, "from": from.to_array(), "to": to.to_array(),
            "block": "stone" }]);
        let cells = laid(&drawn(&world(), order).unwrap());
        let area = EditBox::new(from, to);
        assert!(cells.iter().all(|(at, _)| area.contains(*at)), "{shape}");
        for side in [from.x, to.x] {
            assert!(cells.iter().any(|(at, _)| at.x == side), "{shape}");
            assert!(cells.iter().any(|(at, _)| at.z == side), "{shape}");
        }
        assert!((cells.len() as u64) < area.volume(), "{shape} is no box");
    }
}

#[test]
fn only_air_leaves_what_stands_and_what_was_laid_before() {
    let mut chunks = world();
    chunks.fill_box(IVec3::ZERO, IVec3::ZERO, BlockId::Stone);
    let shapes = json!([
        { "shape": "box", "from": [1, 0, 0], "to": [1, 0, 0], "block": "sand" },
        { "shape": "box", "from": [0, 0, 0], "to": [2, 0, 0], "block": "glass", "only": "air" },
    ]);
    let edit = drawn(&chunks, shapes).unwrap();
    let named = |x| {
        let block = edit.at(IVec3::new(x, 0, 0)).flatten();
        block.and_then(|block| block.id.name())
    };
    assert_eq!(
        [named(0), named(1), named(2)],
        [None, Some("sand"), Some("glass")]
    );
}

#[test]
fn a_repeated_shape_is_drawn_a_step_further_each_time() {
    let pillars = json!([{ "shape": "line", "from": [0, 0, 0], "to": [0, 3, 0],
        "block": "stone", "repeat": [4, 0, 0, 3] }]);
    let cells = laid(&drawn(&world(), pillars).unwrap());
    let mut feet: Vec<i32> = cells
        .iter()
        .filter(|(at, _)| at.y == 0)
        .map(|(at, _)| at.x)
        .collect();
    feet.sort();
    assert_eq!(feet, [0, 4, 8]);
    assert_eq!(cells.len(), 3 * 4);
}

#[test]
fn shapes_too_large_or_of_an_unknown_block_are_refused_before_they_are_drawn() {
    let side = (MAX_SHAPE_CELLS as f64).cbrt() as i32 + 1;
    let too_large = [
        json!([{ "shape": "box", "from": [0, 0, 0], "to": [side, side, side], "block": "stone" }]),
        json!([{ "shape": "box", "from": [0, 0, 0], "to": [63, 63, 63], "block": "stone",
            "repeat": [64, 0, 0, 200] }]),
        json!([{ "shape": "box", "from": [i32::MIN, 0, 0], "to": [i32::MAX, 0, 0],
            "block": "stone" }]),
        json!([{ "shape": "line", "from": [0, 0, 0], "to": [1, 0, 0], "block": "stone",
            "repeat": [1, 0, 0, i32::MAX] }]),
    ];
    for shapes in too_large {
        assert!(drawn(&world(), shapes.clone()).is_err(), "{shapes}");
    }
    // the shape at fault is told
    let wrong = json!([
        { "shape": "line", "from": [0, 0, 0], "to": [1, 0, 0], "block": "stone" },
        { "shape": "line", "from": [0, 0, 0], "to": [1, 0, 0], "block": "no_such_block" },
    ]);
    let why = drawn(&world(), wrong).map(|_| ()).expect_err("refused");
    assert!(why.contains('2') && why.contains("no_such_block"), "{why}");
}
