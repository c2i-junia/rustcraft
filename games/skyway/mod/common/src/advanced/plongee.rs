//! 9 · La Plongée (blue): the Down Cape, which holds a fall while jump is held and steers it at
//! a walk, and the Anvil Heels, whose slam drops the runner straight down and bounces it on a
//! press of jump. A float over a void, a curtain to drop under, needles slammed onto one after
//! the other, a mushroom whose bounce a float carries on, a high step rolled into a long jump
//! and a mantle, and a dive to the checkpoint. The expert line floats over a void, then rolls
//! down a stair of high steps. Floors one block thick, from the top down.

use super::{GLOVES, GREAVES, KNEES};
use crate::modules::{Build, Jump, Line, Module, Walk, LAMP, LANTERN, MID, WIDTH};
use crate::GLASS;

/// What the stage lends: the cape, the heels, and the body but the crampons.
pub(super) const LOADOUT: &[&str] = &["down_cape", "anvil_heels", GLOVES, GREAVES, KNEES];
/// The voids are out of reach without the cape. The heels make the needles, which a float over
/// them and a drop onto the ledge after them pass by.
pub(super) const NEEDS: &[&str] = &["down_cape"];

/// The dive: the normal line floats over a void, drops under a curtain and floats on, slams onto
/// three needles each lower than the one before, bouncing and floating from each, floats onto a
/// ledge and steps off it onto a mushroom whose bounce a float carries over a void, rolls down a
/// high step into a long jump and a mantle, and floats down to the checkpoint. The expert line,
/// behind glass, floats over a void at its start, then rolls down seven high steps, a long jump
/// on every other one.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("plongee", [220, 60, WIDTH], 52, false);
    let mut normal = build.walk(Line::Normal, 52);
    build.run(&mut normal, 6);
    void(&mut build, &mut normal, 10, 8);
    build.run(&mut normal, 8);
    curtain(&mut build, &normal, normal.x + 2);
    void(&mut build, &mut normal, 5, 11);
    build.run(&mut normal, 10);
    build.rest(&normal, 10);
    for _ in 0..3 {
        normal.x += 3;
        normal.level -= 5;
        needle(&mut build, &mut normal);
    }
    void(&mut build, &mut normal, 3, 2);
    build.run(&mut normal, 6);
    geyser(&mut build, &normal, 4, 8);
    void(&mut build, &mut normal, 21, 2);
    build.run(&mut normal, 12);
    build.rest(&normal, 12);
    build.down(&mut normal, 5);
    lamps(&mut build, &normal, normal.x);
    build.run(&mut normal, 12);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 5);
    build.up(&mut normal);
    build.run(&mut normal, 4);
    void(&mut build, &mut normal, 9, 6);
    let merge = normal.x;
    build.run(&mut normal, 4);
    let mut expert = build.walk(Line::Expert, 52);
    build.run(&mut expert, 6);
    void(&mut build, &mut expert, 9, 6);
    build.run(&mut expert, 4);
    for step in 0..6 {
        build.down(&mut expert, 6);
        lamps(&mut build, &expert, expert.x);
        if step % 2 == 0 {
            build.run(&mut expert, 17);
        } else {
            build.run(&mut expert, 8);
            build.gap(&mut expert, 4, 0, Jump::Long);
            build.run(&mut expert, 5);
        }
    }
    build.down(&mut expert, 5);
    build.run(&mut expert, 4);
    screen(&mut build, 5, merge);
    build.end("adv-plongee", [normal, expert])
}

/// A screen of glass between the lines from the column `from` to the column `to`, higher than
/// either: the cape steers across, and the expert line's steps would be a way round the normal
/// line's floats.
fn screen(build: &mut Build, from: i32, to: i32) {
    let z = MID + 2;
    for x in from..to {
        for y in 0..56 {
            if build.map.get([x, y, z]).is_none() {
                build.map.set([x, y, z], Some(GLASS));
            }
        }
    }
}

/// Lanterns on posts on both sides of the column `x` of the line's floor: where a float lands.
fn lamps(build: &mut Build, walk: &Walk, x: i32) {
    let [r0, r1] = walk.rows;
    for z in [r0 - 1, r1 + 1] {
        build.floor(walk.block, [x, x], walk.level, [z, z]);
        build.map.set([x, walk.level + 1, z], Some(LAMP));
    }
}

/// `n` empty columns to a floor `drop` blocks lower, lanterns on its first column: too far for
/// a jump, a float of the cape crosses them.
fn void(build: &mut Build, walk: &mut Walk, n: i32, drop: i32) {
    walk.x += n;
    walk.level -= drop;
    lamps(build, walk, walk.x);
}

/// A curtain hanging over the column `x` across the line's rows and one more each side, from
/// three blocks under the line's floor to six over it, out of a jump's reach, hanging lanterns
/// under its edges: a float from the floor runs into it and slides down it, a drop let go off
/// the edge passes under it and floats on.
fn curtain(build: &mut Build, walk: &Walk, x: i32) {
    let [r0, r1] = walk.rows;
    let bottom = walk.level - 3;
    build
        .map
        .fill([x, bottom, r0 - 1], [x, walk.level + 6, r1 + 1], walk.block);
    for z in [r0 - 1, r1 + 1] {
        build.map.set([x, bottom - 1, z], Some(LANTERN));
    }
}

/// A needle at the line's column and level: a pillar one column wide across the line's rows,
/// from the bottom up, lanterns on posts beside its top. A float passes over it, a slam lands
/// on it.
fn needle(build: &mut Build, walk: &mut Walk) {
    let [r0, r1] = walk.rows;
    build
        .map
        .fill([walk.x, 0, r0], [walk.x, walk.level, r1], walk.block);
    lamps(build, walk, walk.x);
    walk.x += 1;
}

/// A mushroom `k` columns past the line's column, `drop` blocks under its level: a step off the
/// edge falls onto its cap, whose bounce throws the runner high, and a float from the top of it
/// crosses the void after it.
fn geyser(build: &mut Build, walk: &Walk, k: i32, drop: i32) {
    build.mushroom([walk.x + k, walk.level - drop, MID]);
}
