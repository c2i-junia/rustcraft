//! 12 · L'Envol (magenta): the Ember Wings, and the Rocket Boots that push a glide. A jump off a
//! pier into a first glide, a step only the rockets' jump mantles, a hearth of campfires whose
//! heat gives the flaps back and lifts the glider onto a terrace higher than where it took off,
//! three windows of ember to fly through down a dive, and a field of mushrooms that launches the
//! runner into a last long glide onto the checkpoint. The expert line launches off a mushroom by
//! the start and flaps over the first half. Islets over the void, from the top down.

use super::{GLOVES, GREAVES};
use crate::modules::{
    Build, Feat, Line, Module, Walk, BRAZIER, CAP, EXPERT, LAMP, MID, NORMAL, RING, STEM, WIDTH,
};

/// What the stage lends: the wings on the back, the rockets, the gloves and the greaves.
pub(super) const LOADOUT: &[&str] = &["elytra", "rocket_boots", GLOVES, GREAVES];
/// The voids need the wings, the high step the rockets' jump and the gloves' mantle.
pub(super) const NEEDS: &[&str] = &["elytra", "rocket_boots", GLOVES];

/// The level of the start, high up: the stage goes down from it.
const TOP: i32 = 44;

/// The flights: the normal line glides off a pier, jumps on the rockets up the high step of the
/// landing into a mantle, flaps and pushes on the rockets in the heat of a hearth up onto a high
/// terrace, dives through three windows down to a pad, and rolls off it onto mushrooms whose
/// bounce opens the last glide, over a brazier and a halo, onto the checkpoint. The expert line
/// drops onto a mushroom by the start and glides from the top of its bounce over the pier, the
/// pad and the hearth onto its strip of the terrace, where it meets the normal line.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("envol", [320, 64, WIDTH], TOP, false);
    let mut normal = build.walk(Line::Normal, TOP);
    pier(&mut build, &mut normal);
    let terrace = hearth_climb(&mut build, &mut normal);
    expert(&mut build, terrace);
    gates(&mut build, &mut normal);
    launch(&mut build, &mut normal);
    build.end_alone("adv-envol", normal)
}

/// Lanterns on the outer rows of the column `x` of the line's floor: an edge to jump off.
fn lamps(build: &mut Build, walk: &Walk, x: i32) {
    for z in walk.rows {
        build.map.set([x, walk.level + 1, z], Some(LAMP));
    }
}

/// An islet of the stage's colour from column `xs[0]` to `xs[1]` at `level` across `rows`.
fn islet(build: &mut Build, xs: [i32; 2], level: i32, rows: [i32; 2]) {
    build.floor(build.colour, xs, level, rows);
}

/// The pier: a run to its lit end, a jump off it and a first glide, over a halo, onto a long pad
/// eleven blocks lower, which steps up a wall of four to the next lit edge.
fn pier(build: &mut Build, normal: &mut Walk) {
    build.run(normal, 8);
    lamps(build, normal, normal.x - 1);
    let from = [normal.x - 1, normal.level, MID];
    let to = [26, TOP - 11, MID];
    build.note(normal, Feat::Glide { from, to, flaps: 0 });
    build.ring(normal, [17, TOP - 9, MID]);
    normal.x = to[0];
    normal.level = to[1];
    build.run(normal, 22);
    // where the glide lands
    build.rest(normal, 7);
    wall(build, normal, 4);
    build.run(normal, 4);
    lamps(build, normal, normal.x - 1);
}

/// A wall `rise` blocks high, a column thick across the line's rows: the next run is on its top.
/// Four is too high for a jump and a mantle: the rockets carry the jump up into the mantle. No
/// feat notes it: a mantle is two high, and a rocket jump into one is no move of `Feat`.
fn wall(build: &mut Build, walk: &mut Walk, rise: i32) {
    build.map.fill(
        [walk.x, walk.level + 1, walk.rows[0]],
        [walk.x, walk.level + rise, walk.rows[1]],
        walk.block,
    );
    walk.level += rise;
}

/// The hearth: a long trough of campfires across the course, ten blocks under the edge, whose
/// heat lifts a glider over it and gives its flaps back; past it a terrace nine blocks higher
/// than the edge, on a wall across the whole course: the glider flaps and pushes on the rockets
/// in the heat to climb over it. Its west column and its level are returned. No feat notes the
/// climb: a noted glide ends lower than it took off, and a noted thermal lies under one.
fn hearth_climb(build: &mut Build, normal: &mut Walk) -> [i32; 2] {
    let level = normal.level - 10;
    let [x0, x1] = [normal.x + 6, normal.x + 20];
    build.map.fill(
        [x0, level - 1, MID - 3],
        [x1, level - 1, MID + 3],
        build.colour,
    );
    build
        .map
        .fill([x0, level, MID - 2], [x1, level, MID + 2], BRAZIER);
    for z in [MID - 3, MID + 3] {
        build.map.fill([x0, level, z], [x1, level, z], build.colour);
    }
    normal.x = x1 + 10;
    normal.level += 9;
    build.map.fill(
        [normal.x, level + 3, 0],
        [normal.x, normal.level - 1, WIDTH - 1],
        build.colour,
    );
    let terrace = [normal.x, normal.level];
    islet(
        build,
        [normal.x, normal.x + 15],
        normal.level,
        [NORMAL[0], EXPERT[1]],
    );
    build.rest_at([normal.x + 1, normal.level, MID]);
    normal.x += 16;
    lamps(build, normal, normal.x - 1);
    terrace
}

/// The expert line, up to the terrace where it meets the normal line at `terrace` (its west
/// column and its level): off a purple strip by the start, two blocks down onto a mushroom,
/// whose bounce opens a glide that flaps over the pier, the pad and the hearth onto a purple
/// strip of the terrace.
fn expert(build: &mut Build, terrace: [i32; 2]) {
    let mut expert = build.walk(Line::Expert, TOP);
    build.run(&mut expert, 2);
    let cap = expert.at(expert.x + 2, TOP - 2);
    build.mushroom(cap);
    build.note(&expert, Feat::Launch { cap });
    let to = expert.at(terrace[0], terrace[1]);
    build.note(
        &expert,
        Feat::Glide {
            from: cap,
            to,
            flaps: 2,
        },
    );
    expert.x = to[0];
    expert.level = to[1];
    build.run(&mut expert, 10);
}

/// A gate: a wall of the stage's colour across the whole course in the column of `centre`, a
/// window five blocks square through it round `centre`, framed in ember: a glider flies
/// through it.
fn gate(build: &mut Build, centre: [i32; 3]) {
    let [x, y, z] = centre;
    build
        .map
        .fill([x, y - 6, 0], [x, y + 8, WIDTH - 1], build.colour);
    for dy in -3..=3i32 {
        for dz in -3..=3i32 {
            let block = (dy.abs() == 3 || dz.abs() == 3).then_some(RING);
            build.map.set([x, y + dy, z + dz], block);
        }
    }
}

/// The gates: three windows down a dive off the lit end of the terrace, a little aside each,
/// onto a pad seventeen blocks lower.
fn gates(build: &mut Build, normal: &mut Walk) {
    let from = [normal.x - 1, normal.level, MID];
    let to = [from[0] + 52, from[1] - 17, MID];
    build.note(normal, Feat::Glide { from, to, flaps: 0 });
    let [x, y, _] = from;
    gate(build, [x + 12, y - 4, MID]);
    gate(build, [x + 26, y - 8, MID - 2]);
    gate(build, [x + 40, y - 11, MID + 2]);
    normal.x = to[0];
    normal.level = to[1];
    build.run(normal, 12);
    build.rest(normal, 12);
}

/// The launch: off the end of the pad, four blocks down, a long field of mushroom caps, which
/// a runner rolling off at any speed lands on and which throw it up with that speed; the wings
/// open at the top of the bounce, and the last glide dives over a brazier and a halo onto an
/// islet before the checkpoint.
fn launch(build: &mut Build, normal: &mut Walk) {
    let level = normal.level - 4;
    let [x0, x1] = [normal.x + 2, normal.x + 16];
    build
        .map
        .fill([x0, level, MID - 2], [x1, level, MID + 2], CAP);
    for x in (x0 + 1..x1).step_by(3) {
        build.map.fill([x, 0, MID], [x, level - 1, MID], STEM);
    }
    let cap = [(x0 + x1) / 2, level, MID];
    build.note(normal, Feat::Launch { cap });
    let to = [cap[0] + 78, level - 3, MID];
    build.note(
        normal,
        Feat::Glide {
            from: cap,
            to,
            flaps: 0,
        },
    );
    build.brazier(normal, [cap[0] + 50, level - 10, MID], 2);
    build.ring(normal, [cap[0] + 70, level - 4, MID]);
    normal.x = to[0];
    normal.level = to[1];
    build.run(normal, 10);
}
