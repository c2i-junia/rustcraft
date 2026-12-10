//! 13 · La Couronne (green): the finale, the gear of the whole route at once. Long jumps out of
//! slides, one of them stretched by an air jump, mantles, a chimney of wall kicks, a swing on the
//! grapple hooked on to a second anchor and let go of into an air jump, a pull up a cliff, a
//! zipline down from its mast, and a last glide over the void, through a crown of ember, onto
//! the gold finish. The expert line hooks a purple anchor from the top of a mushroom's bounce
//! and flies off its swing on the wings over the first half. Islets over the void.

use super::{CRAMPONS, GLOVES, GREAVES};
use crate::modules::{
    Build, Feat, Jump, Line, Module, Walk, EXPERT, EXPERT_BLOCK, LAMP, MID, NORMAL, POST, RING,
    WIDTH,
};

/// What the stage lends: the active, the back, then the passives.
pub(super) const LOADOUT: &[&str] = &[
    "chain_grapple",
    "elytra",
    "gust_anklet",
    GLOVES,
    GREAVES,
    CRAMPONS,
];
/// The pieces of the loadout its line cannot be run without.
pub(super) const NEEDS: &[&str] = &[
    "chain_grapple",
    "elytra",
    "gust_anklet",
    GLOVES,
    GREAVES,
    CRAMPONS,
];

/// The level of the start, high up: the last glide goes down from the mast.
const BASE: i32 = 30;
/// The row of the cable, beside the centre one the runner walks along past the mast.
const ROW: i32 = NORMAL[0];

/// The crown: the normal line jumps out of slides, mantles, kicks up a chimney, swings on the
/// grapple from its deck and hooks on to a second anchor, lets go into an air jump onto an
/// islet, pulls itself up a cliff onto the mast's islet, rides the zipline down, lets go of it
/// and glides through the crown onto the gold finish. The expert line meets it on the islet.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("couronne", [240, 64, WIDTH], BASE, false);
    let mut normal = build.walk(Line::Normal, BASE);
    body(&mut build, &mut normal);
    let islet = hooks(&mut build, &mut normal);
    expert(&mut build, islet);
    cliff(&mut build, &mut normal);
    zipline(&mut build, &mut normal);
    flight(&mut build, &mut normal);
    build.end_alone("adv-couronne", normal)
}

/// An islet of the stage's colour from column `xs[0]` to `xs[1]` at `level` across `rows`.
fn islet(build: &mut Build, xs: [i32; 2], level: i32, rows: [i32; 2]) {
    build.floor(build.colour, xs, level, rows);
}

/// The body: two long jumps out of slides, a third stretched by an air jump, a wall a mantle
/// climbs, a jump into a mantle and a chimney of wall kicks, onto a deck.
fn body(build: &mut Build, normal: &mut Walk) {
    build.run(normal, 5);
    build.gap(normal, 4, 0, Jump::Long);
    build.run(normal, 4);
    build.gap(normal, 4, 0, Jump::Long);
    build.run(normal, 4);
    air_gap(build, normal, 6);
    build.run(normal, 4);
    build.up(normal);
    build.run(normal, 3);
    build.gap(normal, 2, 2, Jump::Sprint);
    build.run(normal, 3);
    build.chimney(normal, &[4]);
    build.run(normal, 4);
    build.rest(normal, 4);
}

/// `n` empty columns on the level, too wide for a long jump alone: the air jump at its top
/// stretches it. A post on each side of the landing, a lantern on it, marks it. No feat notes
/// it: a gap is noted for a jump alone.
fn air_gap(build: &mut Build, walk: &mut Walk, n: i32) {
    walk.x += n;
    let [r0, r1] = walk.rows;
    for z in [r0 - 1, r1 + 1] {
        build.floor(walk.block, [walk.x, walk.x], walk.level, [z, z]);
        build.map.set([walk.x, walk.level + 1, z], Some(LAMP));
    }
}

/// The hooks: a swing off the deck on a lit anchor, hooked on from the top of it to a second
/// one further on and higher, let go of on the way up: an air jump at the top of the flight
/// lands on an islet across both lines, whose west column and level are returned.
fn hooks(build: &mut Build, normal: &mut Walk) -> [i32; 2] {
    let from = normal.at(normal.x - 1, normal.level);
    let anchors = [
        [from[0] + 7, from[1] + 7, MID],
        [from[0] + 21, from[1] + 8, MID],
    ];
    let to = [from[0] + 37, from[1] + 3, MID];
    for anchor in anchors {
        build.anchor(anchor, build.colour);
    }
    build.note(
        normal,
        Feat::Swing {
            from,
            anchor: anchors[0],
            to,
        },
    );
    build.note(
        normal,
        Feat::Rehook {
            from: anchors[0],
            anchor: anchors[1],
        },
    );
    normal.x = to[0];
    normal.level = to[1];
    islet(build, [to[0], to[0] + 7], to[1], [NORMAL[0], EXPERT[1]]);
    build.rest_at([to[0] + 2, to[1], MID]);
    normal.x += 8;
    [to[0], to[1]]
}

/// The expert line, up to the islet where it meets the normal line at `islet` (its west column
/// and its level): off a purple strip by the start, two blocks down onto a mushroom, a hook at
/// the top of its bounce on a purple anchor ahead and up, a swing let go of on the way up into
/// an air jump and a glide, which a flap carries over the deck and the hooks of the normal line
/// onto a purple strip of the islet. No feat notes the glide: a glide is noted from a floor.
fn expert(build: &mut Build, islet: [i32; 2]) {
    let mut expert = build.walk(Line::Expert, BASE);
    build.run(&mut expert, 2);
    let from = expert.at(expert.x - 1, BASE);
    let cap = expert.at(expert.x + 2, BASE - 2);
    build.mushroom(cap);
    let anchor = expert.at(20, BASE + 18);
    build.anchor(anchor, EXPERT_BLOCK);
    build.note(&expert, Feat::Catch { from, cap, anchor });
    expert.x = islet[0];
    expert.level = islet[1];
    build.run(&mut expert, 8);
}

/// The cliff: across a gap of three, a cliff seven blocks high, its lip of iron: a pull from the
/// islet's edge vaults onto it, the mast's islet.
fn cliff(build: &mut Build, normal: &mut Walk) {
    let from = normal.at(normal.x - 1, normal.level);
    normal.x += 3;
    let x = normal.x;
    build.map.fill(
        [x, normal.level, NORMAL[0]],
        [x + 10, normal.level + 6, NORMAL[1]],
        build.colour,
    );
    normal.level += 7;
    build.run(normal, 11);
    build.lip(x, normal.level, NORMAL);
    build.rest_at([x + 4, normal.level, MID]);
    build.note(
        normal,
        Feat::Vault {
            from,
            lip: [x, normal.level, MID],
        },
    );
}

/// The zipline: a mast of three posts at the east end of the islet, its cable down to a post
/// floating over a ledge, where the rider may let go; letting go earlier, at speed, opens the
/// last glide.
fn zipline(build: &mut Build, normal: &mut Walk) {
    let x = normal.x - 2;
    build
        .map
        .fill([x, normal.level + 1, ROW], [x, normal.level + 3, ROW], POST);
    let top = [x, normal.level + 3, ROW];
    let bottom = [x + 44, top[1] - 12, ROW];
    build.map.set(bottom, Some(POST));
    build.map.mark("zip_top", top);
    build.map.mark("zip_bottom", bottom);
    build.note(normal, Feat::Zip { top, bottom });
    normal.x = bottom[0] - 7;
    normal.level = bottom[1] - 4;
    islet(build, [normal.x, normal.x + 8], normal.level, NORMAL);
    normal.x += 9;
}

/// The flight: a glide off the ledge over the void and a halo, through the crown, onto the
/// finish's islet.
fn flight(build: &mut Build, normal: &mut Walk) {
    let from = normal.at(normal.x - 1, normal.level);
    let to = [from[0] + 70, from[1] - 14, MID];
    build.note(normal, Feat::Glide { from, to, flaps: 0 });
    build.ring(normal, [from[0] + 30, from[1] - 9, MID]);
    crown(build, [to[0] - 10, to[1] + 5, MID]);
    normal.x = to[0];
    normal.level = to[1];
    build.run(normal, 6);
}

/// The crown: a wall of the stage's colour across the whole course in the column of `centre`,
/// a window five blocks square through it round `centre`, framed in ember: the last glide flies
/// through it. No feat notes it: the glide's line goes through the window.
fn crown(build: &mut Build, centre: [i32; 3]) {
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
