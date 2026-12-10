//! 3 · Les Rafales (cyan): the Gust Anklet, one more jump in the air, which a wall kick, a mantle
//! or a bounce gives back. Gaps too wide for any jump, walls too high for a mantle, a wall kicked
//! off sideways or kicked off and jumped back into, a drop saved by the air jump, and a geyser.

use super::{CRAMPONS, GLOVES, GREAVES};
use crate::modules::{Build, Jump, Line, Module, Walk, LAMP, MID, WIDTH};
use crate::GLASS;

/// What the stage lends: the anklet, and the body but the knee pads: no roll, the air jump
/// saves the falls.
pub(super) const LOADOUT: &[&str] = &["gust_anklet", GLOVES, GREAVES, CRAMPONS];
/// The gaps and the high walls need the anklet.
pub(super) const NEEDS: &[&str] = &["gust_anklet"];

/// The gusts: the normal line crosses a gap of double jumps, climbs a wall too high for a
/// mantle, steps up across three gaps, stretches a long jump with the air jump, kicks off a side
/// wall in the middle of a gap, kicks off a high wall and jumps back into it, drops far down saved
/// by the air jump, and rides a geyser up. The expert line mantles onto narrow islets kept low,
/// seven long double jumps (one along a side wall), and bounces off a mushroom up to the merge.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("rafales", [200, 48, WIDTH], 0, true);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 6);
    air_gap(&mut build, &mut normal, 6, 0);
    build.run(&mut normal, 4);
    wall(&mut build, &mut normal, 3);
    build.run(&mut normal, 4);
    for _ in 0..2 {
        air_gap(&mut build, &mut normal, 5, 1);
        build.run(&mut normal, 3);
    }
    air_gap(&mut build, &mut normal, 5, 1);
    build.run(&mut normal, 6);
    build.rest(&normal, 6);
    air_gap(&mut build, &mut normal, 8, 0);
    build.run(&mut normal, 4);
    side_wall(&mut build, &mut normal, 9);
    build.run(&mut normal, 5);
    wall(&mut build, &mut normal, 4);
    build.run(&mut normal, 4);
    build.rest(&normal, 4);
    air_gap(&mut build, &mut normal, 9, -6);
    build.run(&mut normal, 4);
    geyser(&mut build, &mut normal, 7, 19, 11);
    build.run(&mut normal, 5);
    build.gap(&mut normal, 2, 2, Jump::Sprint);
    build.run(&mut normal, 3);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 3);
    build.up(&mut expert);
    build.run(&mut expert, 3);
    for n in [7, 8, 8, 9] {
        air_gap(&mut build, &mut expert, n, 0);
        build.run(&mut expert, 3);
    }
    side_wall(&mut build, &mut expert, 11);
    build.run(&mut expert, 3);
    for n in [8, 9] {
        air_gap(&mut build, &mut expert, n, 0);
        build.run(&mut expert, 3);
    }
    // a cap a block down past the last islet: its bounce and the air jump at its top reach a
    // strip fifteen higher, far enough that the bounce does not rise into its side
    build.mushroom(expert.at(expert.x + 3, expert.level - 1));
    expert.x += 11;
    expert.level += 15;
    build.run(&mut expert, 4);
    // a glass screen between the lines, higher than any climb of the normal line: the expert
    // islets are no stepping stones across its gaps, and its cap no way round the geyser
    build.map.fill([10, 0, MID + 2], [118, 22, MID + 2], GLASS);
    build.end("adv-rafales", [normal, expert])
}

/// `n` empty columns to a floor `rise` higher (lower when negative), too wide for a jump alone:
/// a jump and an air jump cross them. A post on each side of the landing, a lantern on it,
/// marks it.
fn air_gap(build: &mut Build, walk: &mut Walk, n: i32, rise: i32) {
    walk.x += n;
    walk.level += rise;
    let [r0, r1] = walk.rows;
    for z in [r0 - 1, r1 + 1] {
        build.floor(walk.block, [walk.x, walk.x], walk.level, [z, z]);
        build.map.set([walk.x, walk.level + 1, z], Some(LAMP));
    }
}

/// A wall `height` high, more than a mantle climbs from a jump: an air jump at the top of the
/// jump and a mantle climb three, a wall kick off it and an air jump back into it four. The next
/// run is on its top.
fn wall(build: &mut Build, walk: &mut Walk, height: i32) {
    build.map.fill(
        [walk.x, walk.level + 1, walk.rows[0]],
        [walk.x, walk.level + height, walk.rows[1]],
        walk.block,
    );
    walk.level += height;
}

/// `n` empty columns along a wall on the first row of the line and the row outside it, five
/// blocks over the floor, from the fourth column to the last but one: too wide for a jump and an
/// air jump, but a kick off the wall gives the air jump back, and the air jump turns the kick's
/// push forward.
fn side_wall(build: &mut Build, walk: &mut Walk, n: i32) {
    let [r0, _] = walk.rows;
    build.map.fill(
        [walk.x + 3, 0, r0 - 1],
        [walk.x + n - 2, walk.level + 5, r0],
        walk.block,
    );
    air_gap(build, walk, n, 0);
}

/// A pit `n` columns wide down to the bottom, a bounce mushroom on its floor centred `cap`
/// columns past its west edge, and the far floor `rise` blocks higher: an air jump reaches the
/// cap, its bounce gives the air jump back, and the air jump at the top of the bounce reaches the
/// far floor.
fn geyser(build: &mut Build, walk: &mut Walk, cap: i32, n: i32, rise: i32) {
    build.mushroom([walk.x + cap, 1, walk.mid()]);
    air_gap(build, walk, n, rise);
}
