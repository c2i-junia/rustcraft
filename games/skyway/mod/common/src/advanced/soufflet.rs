//! 8 · Le Soufflet (light gray): the Gust Bellows, whose gust throws the runner away from where
//! it looks, three in hand and one back a second on the ground, and the Gust Anklet's air jump.
//! A wall a gust down climbs, a gap a gust back crosses, a stair of steps one gust each, a tube
//! over the void two gusts back fly through, a long jump and a mantle, and a well three gusts
//! down shoot out of. The expert line climbs a tower on three gusts down at once and flies the
//! long gaps of a causeway on two gusts back each. Solid, from the bottom up.

use super::{GLOVES, GREAVES};
use crate::modules::{Build, Jump, Line, Module, Walk, LAMP, LANTERN, MID, WIDTH};
use crate::GLASS;

/// What the stage lends: the bellows, then the anklet, the gloves and the greaves. No crampons:
/// a jump pressed against the well's wall would kick off it.
pub(super) const LOADOUT: &[&str] = &["gust_bellows", "gust_anklet", GLOVES, GREAVES];
/// Every wall and gap of the stage is out of reach without the bellows.
pub(super) const NEEDS: &[&str] = &["gust_bellows"];

/// The gusts: the normal line climbs a wall on a gust down, crosses a gap on a gust back and
/// an air jump, climbs a stair of three steps a gust each, bounds over a gap onto a wall on a
/// gust back, a gust down and an air jump, flies through a tube on two gusts back and an air
/// jump, slides into a long jump and mantles, and drops into a well whose east wall three gusts
/// down and an air jump climb, onto the checkpoint. The expert line climbs a tower on the three
/// gusts at once, flies three gaps of twenty on two gusts back and an air jump each, resting
/// on the causeway between them for the bellows to fill again, bounds onto a wall and mantles
/// into the merge; glass keeps the lines apart.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("soufflet", [200, 48, WIDTH], 0, true);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 4);
    wall(&mut build, &mut normal, 6);
    build.run(&mut normal, 6);
    void(&mut build, &mut normal, 10, 0);
    build.run(&mut normal, 10);
    for _ in 0..3 {
        void(&mut build, &mut normal, 3, 4);
        build.run(&mut normal, 5);
    }
    build.run(&mut normal, 10);
    build.rest(&normal, 10);
    void(&mut build, &mut normal, 8, 0);
    wall(&mut build, &mut normal, 4);
    build.run(&mut normal, 14);
    tube(&mut build, &mut normal, 24, -6);
    build.run(&mut normal, 16);
    build.rest(&normal, 16);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 5);
    build.up(&mut normal);
    build.run(&mut normal, 10);
    well(&mut build, &mut normal, 8, 18);
    build.run(&mut normal, 3);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 1);
    wall(&mut build, &mut expert, 22);
    build.run(&mut expert, 18);
    for _ in 0..3 {
        void(&mut build, &mut expert, 20, 0);
        build.run(&mut expert, 20);
    }
    void(&mut build, &mut expert, 8, 0);
    wall(&mut build, &mut expert, 4);
    build.run(&mut expert, 4);
    build.up(&mut expert);
    screen(&mut build, 5, normal.x);
    build.end("adv-soufflet", [normal, expert])
}

/// A screen of glass between the lines from the column `from` to the column `to`, higher than
/// either: the expert line is no way round the normal line's moves, nor the normal line's floors
/// stepping stones onto the expert line.
fn screen(build: &mut Build, from: i32, to: i32) {
    let z = MID + 2;
    for x in from..to {
        for y in 0..32 {
            if build.map.get([x, y, z]).is_none() {
                build.map.set([x, y, z], Some(GLASS));
            }
        }
    }
}

/// Lanterns on posts on both sides of the column `x` of the line's floor: where a gust lands.
fn lamps(build: &mut Build, walk: &Walk, x: i32) {
    let [r0, r1] = walk.rows;
    for z in [r0 - 1, r1 + 1] {
        build.floor(walk.block, [x, x], walk.level, [z, z]);
        build.map.set([x, walk.level + 1, z], Some(LAMP));
    }
}

/// A wall `height` blocks high across the line's rows, more than an air jump and a mantle
/// climb: a gust down at the start of a jump lifts the runner to its top, where the next run
/// is, lanterns on its first column.
fn wall(build: &mut Build, walk: &mut Walk, height: i32) {
    build.map.fill(
        [walk.x, walk.level + 1, walk.rows[0]],
        [walk.x, walk.level + height, walk.rows[1]],
        walk.block,
    );
    walk.level += height;
    lamps(build, walk, walk.x);
}

/// `n` empty columns down to the bottom, to a floor `rise` blocks higher (lower when
/// negative), lanterns on its first column.
fn void(build: &mut Build, walk: &mut Walk, n: i32, rise: i32) {
    walk.x += n;
    walk.level += rise;
    lamps(build, walk, walk.x);
}

/// A tube over `n` empty columns, its floor missing: a roof six blocks over the line's floor and
/// walls on both sides, hanging lanterns under the roof. Its far floor is `rise` blocks higher
/// (lower when negative). Too long for a jump and an air jump, and too low for a gust down: two
/// gusts back and an air jump fly through it.
fn tube(build: &mut Build, walk: &mut Walk, n: i32, rise: i32) {
    let [r0, r1] = walk.rows;
    let (from, to) = (walk.x, walk.x + n - 1);
    let roof = walk.level + 6;
    build
        .map
        .fill([from, roof, r0 - 1], [to, roof, r1 + 1], walk.block);
    for z in [r0 - 1, r1 + 1] {
        build
            .map
            .fill([from, walk.level + 1, z], [to, roof - 1, z], walk.block);
    }
    for x in (from + 2..to).step_by(4) {
        build.map.set([x, roof - 1, walk.mid()], Some(LANTERN));
    }
    void(build, walk, n, rise);
}

/// A well `depth` blocks deep and three columns long, its east wall `height` blocks high from
/// its floor: a jump and three gusts down shoot the runner up it, an air jump at the top and a
/// mantle onto its top. Lanterns light its floor.
fn well(build: &mut Build, walk: &mut Walk, depth: i32, height: i32) {
    walk.level -= depth;
    build.run(walk, 3);
    lamps(build, walk, walk.x - 2);
    wall(build, walk, height);
}
