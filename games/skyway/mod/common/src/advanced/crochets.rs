//! 5 · Les Crochets (red): the chain grapple, every verb of it. A first swing, a pull up a cliff
//! onto its lip, a pull let go in flight (the slingshot), a chain of four anchors hooked one
//! from the top of the swing on the other, a release on the way up and an air jump onto a high
//! islet, a swing steered aside onto an islet off the line, and a swing let out low under an
//! overhang, onto the checkpoint. Islets over the void.

use super::{GLOVES, GREAVES, KNEES};
use crate::modules::{Build, Feat, Line, Module, Walk, LANTERN, MID, NORMAL, WIDTH};

/// What the stage lends: the active, the back, then the passives.
pub(super) const LOADOUT: &[&str] = &["chain_grapple", "gust_anklet", GLOVES, GREAVES, KNEES];
/// The grapple for every move, the anklet for the air jump onto the high islet.
pub(super) const NEEDS: &[&str] = &["chain_grapple", "gust_anklet"];

/// An islet of the stage's colour from column `xs[0]` to `xs[1]` at `level` across `rows`.
fn islet(build: &mut Build, xs: [i32; 2], level: i32, rows: [i32; 2]) {
    build.floor(build.colour, xs, level, rows);
}

/// The hooks: the normal line swings, pulls itself up a cliff, slings itself across a void,
/// swings along a chain of four anchors, flies off the last onto a high islet with an air jump,
/// steers a swing aside, and lets a last one out to fly low under an overhang.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("crochets", [240, 48, WIDTH], 12, false);
    let mut normal = build.walk(Line::Normal, 12);
    first_hook(&mut build, &normal);
    cliff(&mut build, &normal);
    slingshot(&mut build, &normal);
    chain(&mut build, &normal);
    aside(&mut build, &normal);
    overhang(&mut build, &mut normal);
    build.end_alone("adv-crochets", normal)
}

/// The first hook: a swing from the start's islet over the void to a long islet.
fn first_hook(build: &mut Build, normal: &Walk) {
    islet(build, [3, 8], 12, NORMAL);
    build.anchor([14, 19, MID], build.colour);
    build.note(
        normal,
        Feat::Swing {
            from: [8, 12, MID],
            anchor: [14, 19, MID],
            to: [20, 12, MID],
        },
    );
    islet(build, [20, 28], 12, NORMAL);
}

/// A cliff seven blocks high across a gap, its lip of iron: a pull from the islet vaults onto
/// it.
fn cliff(build: &mut Build, normal: &Walk) {
    build
        .map
        .fill([32, 12, NORMAL[0]], [38, 18, NORMAL[1]], build.colour);
    islet(build, [32, 38], 19, NORMAL);
    build.lip(32, 19, NORMAL);
    build.note(
        normal,
        Feat::Vault {
            from: [28, 12, MID],
            lip: [32, 19, MID],
        },
    );
}

/// The slingshot: an anchor far over the void, a little higher than the cliff, pulled toward
/// and let go of on the way, which throws the runner under it onto a long, lower strip.
fn slingshot(build: &mut Build, normal: &Walk) {
    build.anchor([52, 24, MID], build.colour);
    build.note(
        normal,
        Feat::Swing {
            from: [38, 19, MID],
            anchor: [52, 24, MID],
            to: [60, 15, MID],
        },
    );
    islet(build, [60, 76], 15, NORMAL);
    build.rest_at([62, 15, MID]);
}

/// The chain: four anchors sixteen apart, each hooked from the top of the swing on the one
/// before, a little higher each time as the swings grow; let go on the way up off the last one,
/// the runner flies over a gap too long for the release alone, which an air jump at the top of
/// the flight clears, onto a high islet.
fn chain(build: &mut Build, normal: &Walk) {
    let anchors = [[83, 22, MID], [99, 22, MID], [115, 23, MID], [131, 24, MID]];
    build.anchor(anchors[0], build.colour);
    build.note(
        normal,
        Feat::Swing {
            from: [76, 15, MID],
            anchor: anchors[0],
            to: [156, 24, MID],
        },
    );
    for pair in anchors.windows(2) {
        build.anchor(pair[1], build.colour);
        build.note(
            normal,
            Feat::Rehook {
                from: pair[0],
                anchor: pair[1],
            },
        );
    }
    islet(build, [156, 163], 24, NORMAL);
    build.rest_at([157, 24, MID]);
}

/// A swing steered aside: the anchor hangs over the line, the islet past it lies off to the
/// left (south), which only a swing pushed that way (the left key) reaches.
fn aside(build: &mut Build, normal: &Walk) {
    build.anchor([169, 31, MID], build.colour);
    build.note(
        normal,
        Feat::Swing {
            from: [163, 24, MID],
            anchor: [169, 31, MID],
            to: [175, 23, 3],
        },
    );
    islet(build, [175, 183], 23, [2, 4]);
}

/// The overhang: a wall of the stage's colour from the sky down to five blocks over the
/// checkpoint's terrace, across the whole course, and an anchor before it. Swung on as it is
/// caught, the swing passes too high for the gap under the wall: let out low (sneak), and let go
/// at the bottom, the runner flies under it onto the terrace.
fn overhang(build: &mut Build, normal: &mut Walk) {
    let anchor = [192, 30, 3];
    build.anchor(anchor, build.colour);
    build.note(
        normal,
        Feat::Swing {
            from: [183, 23, 3],
            anchor,
            to: [200, 13, 3],
        },
    );
    let [x, level] = [200, 13];
    let end = 212;
    build.map.fill(
        [x, level + 6, 0],
        [end, level + 19, WIDTH - 1],
        build.colour,
    );
    for z in [0, WIDTH - 1] {
        build.map.set([x, level + 5, z], Some(LANTERN));
    }
    islet(build, [x, end - 5], level, [1, NORMAL[1]]);
    normal.x = end - 4;
    normal.level = level;
}
