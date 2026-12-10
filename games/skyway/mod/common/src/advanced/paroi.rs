//! 6 · La Paroi (white): the ice axe. A first face, a traverse along a wall of ice over the void,
//! a leap at a face the axes catch in the air, a flue kicked up from wall to wall, a face under a
//! roof the axes go round; the expert line kicks up one tall flue. Floating, from the bottom up.

use super::{CRAMPONS, GLOVES};
use crate::modules::{Build, Line, Module, Walk, ICE, LAMP};

/// What the stage lends: the axe, the gloves for the tops, the crampons.
pub(super) const LOADOUT: &[&str] = &["ice_axe", GLOVES, CRAMPONS];
/// Every wall of the stage is climbed with the axe.
pub(super) const NEEDS: &[&str] = &["ice_axe"];

/// The level of the start, high enough for the leap's face under the floor.
const BASE: i32 = 2;

/// The wall: the normal line climbs a face, crosses a gap clinging to the wall of ice on its
/// north side, leaps at a face across a gap, kicks up a flue and climbs a face round the roof
/// over it; the expert line kicks up a flue as tall as all of it and runs along the top.
pub(super) fn build() -> Module {
    let mut build = super::start("paroi", BASE, false);
    let mut normal = build.walk(Line::Normal, BASE);
    build.run(&mut normal, 3);
    build.faces(&mut normal, ICE, &[4]);
    build.run(&mut normal, 4);
    traverse(&mut build, &mut normal, 5);
    build.run(&mut normal, 4);
    leap(&mut build, &mut normal, 5);
    build.run(&mut normal, 3);
    build.rest(&normal, 3);
    build.flue(&mut normal, 6);
    build.run(&mut normal, 3);
    overhung(&mut build, &mut normal, 4);
    build.run(&mut normal, 3);
    let mut expert = build.walk(Line::Expert, BASE);
    build.run(&mut expert, 2);
    build.flue(&mut expert, 14);
    build.end("adv-paroi", [normal, expert])
}

/// A leap: `gap` columns of void, too wide for a long jump, then a face of ice from four blocks
/// under the floor up to it, the floor going on on top of it: the runner jumps at it, the axes
/// catch it in the air, and it climbs the rest.
fn leap(build: &mut Build, walk: &mut Walk, gap: i32) {
    let (x, level) = (walk.x + gap, walk.level);
    let [r0, r1] = walk.rows;
    build.map.fill([x, level - 4, r0], [x, level - 1, r1], ICE);
    build.map.fill([x, level, r0], [x, level, r1], walk.block);
    walk.x = x + 1;
}

/// A traverse: `n` columns of void along the line, a wall of ice along its north side from three
/// blocks under the floor to six over it, too high for a jump to mantle onto, a column longer at
/// its east end, a lamp on its top at each end. The axes cling to it facing north and cross it
/// sideways; the floor goes on past it.
fn traverse(build: &mut Build, walk: &mut Walk, n: i32) {
    let z = walk.rows[0] - 1;
    let (from, to) = (walk.x, walk.x + n);
    build
        .map
        .fill([from, walk.level - 3, z], [to, walk.level + 6, z], ICE);
    for x in [from, to] {
        build.map.set([x, walk.level + 7, z], Some(LAMP));
    }
    walk.x += n;
}

/// A face of ice `height` high with a roof one block out from it, a block under its top, over all
/// its rows but the south one: the axes climb to the roof, go along the face to the open row and
/// on up.
fn overhung(build: &mut Build, walk: &mut Walk, height: i32) {
    let (x, floor) = (walk.x, walk.level);
    build.faces(walk, ICE, &[height]);
    let [r0, r1] = walk.rows;
    build.map.fill(
        [x - 1, floor + height - 1, r0],
        [x - 1, floor + height - 1, r1 - 1],
        ICE,
    );
}
