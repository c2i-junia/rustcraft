//! 4 · La Ruée (orange): the Dash Bracer, five blocks level in a fifth of a second, toward the keys
//! or where the look points, once in the air and once in 1.2 s, with the Gust Anklet. Gaps only a
//! dash crosses, a dash into a cliff and a mantle up it, islets aslant across the width, a jump,
//! a dash and an air jump in one flight, a kick off a wall between two moves, a dash off a
//! geyser's top, and a far drop.

use super::{CRAMPONS, GLOVES, GREAVES};
use crate::modules::{Build, Line, Module, Walk, EXPERT, LAMP, MID, NORMAL, WIDTH};
use crate::GLASS;

/// What the stage lends: the bracer, the anklet, and the body but the knee pads.
pub(super) const LOADOUT: &[&str] = &["dash_bracer", "gust_anklet", GLOVES, GREAVES, CRAMPONS];
/// The gaps need the bracer, the longest of them the anklet too.
pub(super) const NEEDS: &[&str] = &["dash_bracer", "gust_anklet"];

/// The rows north of the normal line's, where its islets aslant lie.
const NORTH: [i32; 2] = [1, 3];

/// The rush: the normal line dashes over a gap, into a cliff it mantles up, aslant across the
/// width four times, over a gap that wants the air jump too, along a wall it kicks off, up a
/// higher cliff, off a geyser's top to a far ledge, and off a far drop; the expert line keeps low
/// and straight over longer gaps, two of them along a wall that holds two dashes in one flight,
/// and dashes up two cliffs to the merge.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("ruee", [200, 48, WIDTH], 0, true);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 6);
    dash_gap(&mut build, &mut normal, 8, 0);
    build.run(&mut normal, 5);
    dash_gap(&mut build, &mut normal, 7, 2);
    build.run(&mut normal, 7);
    for rows in [NORTH, NORMAL, NORTH, NORMAL] {
        aslant(&mut build, &mut normal, 7, rows);
    }
    build.run(&mut normal, 2);
    // on the last islet aslant too
    build.rest(&normal, 7);
    dash_gap(&mut build, &mut normal, 11, 0);
    build.run(&mut normal, 5);
    side_wall(&mut build, &mut normal, 13, 2, [NORMAL[0] - 1, NORMAL[0]]);
    build.run(&mut normal, 5);
    dash_gap(&mut build, &mut normal, 9, 3);
    build.run(&mut normal, 5);
    build.rest(&normal, 5);
    geyser(&mut build, &mut normal, 3, 18, 7);
    build.run(&mut normal, 5);
    dash_gap(&mut build, &mut normal, 11, -7);
    build.run(&mut normal, 6);
    build.up(&mut normal);
    build.run(&mut normal, 3);
    let mut expert = build.walk(Line::Expert, 0);
    build.run(&mut expert, 6);
    for _ in 0..2 {
        for _ in 0..2 {
            dash_gap(&mut build, &mut expert, 12, 0);
            build.run(&mut expert, 3);
        }
        side_wall(&mut build, &mut expert, 25, 6, [EXPERT[1], EXPERT[1] + 1]);
        build.run(&mut expert, 6);
    }
    dash_gap(&mut build, &mut expert, 11, 3);
    build.run(&mut expert, 3);
    dash_gap(&mut build, &mut expert, 9, 2);
    build.run(&mut expert, 3);
    build.up(&mut expert);
    // a glass screen between the lines, higher than any climb or bounce of the normal line: the
    // expert islets are no stepping stones across its gaps, nor its strip a way round the geyser
    let x = normal.x.max(expert.x) - 4;
    build.map.fill([10, 0, MID + 2], [x, 22, MID + 2], GLASS);
    build.end("adv-ruee", [normal, expert])
}

/// `n` empty columns to a floor `rise` higher (lower when negative): too wide for a jump and an
/// air jump, a dash crosses them; to a floor higher, the dash ends on its face and a mantle
/// climbs it. A post on each side of the landing, a lantern on it, marks it.
fn dash_gap(build: &mut Build, walk: &mut Walk, n: i32, rise: i32) {
    walk.x += n;
    walk.level += rise;
    posts(build, walk, walk.rows);
}

/// `n` empty columns to an islet five columns long on `rows`, aslant of the line: the dash that
/// reaches it goes where the look points, and the run across it lasts the bracer's cooldown.
fn aslant(build: &mut Build, walk: &mut Walk, n: i32, rows: [i32; 2]) {
    walk.x += n;
    build.floor(walk.block, [walk.x, walk.x + 4], walk.level, rows);
    posts(build, walk, rows);
    walk.x += 5;
}

/// `n` empty columns along a wall on `rows`, beside the line's, five blocks over the floor, from
/// the column `from` of the gap to its last but one: a kick off the wall gives the air jump and
/// the air dash back, the cooldown of the bracer allowing.
fn side_wall(build: &mut Build, walk: &mut Walk, n: i32, from: i32, rows: [i32; 2]) {
    build.map.fill(
        [walk.x + from, 0, rows[0]],
        [walk.x + n - 2, walk.level + 5, rows[1]],
        walk.block,
    );
    dash_gap(build, walk, n, 0);
}

/// A pit `n` columns wide down to the bottom, a bounce mushroom on its floor centred `cap`
/// columns past its west edge, and the far floor `rise` blocks higher: the bounce gives the air
/// dash back, and a dash at its top reaches the far floor.
fn geyser(build: &mut Build, walk: &mut Walk, cap: i32, n: i32, rise: i32) {
    build.mushroom([walk.x + cap, 1, walk.mid()]);
    dash_gap(build, walk, n, rise);
}

/// A post of the line's block on each side of `rows` at the column `walk.x`, a lantern on it.
fn posts(build: &mut Build, walk: &Walk, rows: [i32; 2]) {
    for z in [rows[0] - 1, rows[1] + 1] {
        build.floor(walk.block, [walk.x, walk.x], walk.level, [z, z]);
        build.map.set([walk.x, walk.level + 1, z], Some(LAMP));
    }
}
