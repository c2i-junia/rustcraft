//! 11 · Les Tyroliennes (brown): three ziplines down the sky, and the grapple at the bottom. A
//! first cable from a mast to a post floating over a relay islet, let go of over it; a second
//! from a mast on the relay, which ends over the third: let go of at its end, the third is caught
//! in the air under it (or, let go of early over the perch of the third's mast, caught standing);
//! the third ends over a ledge, from which a swing on a lit anchor flies to the landing. The
//! expert line lets go of the third on its way and hooks a purple anchor up and across, whose
//! swing flings it onto its strip of the landing. Floating, from the top down.

use super::{GLOVES, GREAVES, KNEES};
use crate::modules::{
    Build, Feat, Line, Module, Walk, EXPERT, EXPERT_BLOCK, LAMP, MID, NORMAL, POST,
};

/// What the stage lends: the grapple, the anklet for a missed catch, the body's gear.
pub(super) const LOADOUT: &[&str] = &["chain_grapple", "gust_anklet", GLOVES, GREAVES, KNEES];
/// The last cable ends over the void: only the grapple goes on from it.
pub(super) const NEEDS: &[&str] = &["chain_grapple"];

/// The level of the start, high up: the stage goes down from it.
const TOP: i32 = 34;
/// The row of the cables, beside the centre one the runner walks along past the masts.
const ROW: i32 = NORMAL[0];

/// The ziplines down, then the swing to the landing.
pub(super) fn build() -> Module {
    let mut build = super::start("tyroliennes", TOP, false);
    let mut normal = build.walk(Line::Normal, TOP);
    build.run(&mut normal, 6);
    // 1. the first cable, from a mast on the start's islet, the rider east of it, down to a post
    // floating two blocks over the relay islet, which it walks under
    let first = mast(&mut build, 7, TOP);
    let floating = [41, 29, ROW];
    build.map.set(floating, Some(POST));
    zip(&mut build, &normal, "", first, floating);
    // 2. the relay: the second cable from a mast at its east end, over a perch
    islet(&mut build, [34, 45], 26);
    build.rest_at([36, 26, MID]);
    let relay = mast(&mut build, 44, 26);
    let end = [70, 21, ROW];
    build.map.set(end, Some(POST));
    zip(&mut build, &normal, "_2", relay, end);
    // 3. the perch under the second cable, lit at its corners, the third cable's mast on it;
    // the end of the second is over the third, a drop and a catch in the air
    islet(&mut build, [49, 53], 19);
    for z in NORMAL {
        build.map.set([49, 20, z], Some(LAMP));
    }
    let perch = mast(&mut build, 52, 19);
    let last = [82, 14, ROW];
    build.map.set(last, Some(POST));
    zip(&mut build, &normal, "_3", perch, last);
    // 4. a ledge under the end of the third, then a swing from its edge on a lit anchor to the
    // landing; the expert line lets go of the third on its way and hooks a purple anchor up and
    // across, which flings it onto its strip of the landing
    islet(&mut build, [77, 82], 11);
    build.rest_at([78, 11, MID]);
    let anchor = [90, 20, MID];
    build.anchor(anchor, build.colour);
    build.note(
        &normal,
        Feat::Swing {
            from: [82, 11, MID],
            anchor,
            to: [95, 9, MID],
        },
    );
    islet(&mut build, [95, 106], 9);
    normal.x = 107;
    normal.level = 9;
    let mut expert = build.walk(Line::Expert, 9);
    let across = [86, 21, EXPERT[0] - 1];
    build.anchor(across, EXPERT_BLOCK);
    build.note(
        &expert,
        Feat::ZipHook {
            top: perch,
            bottom: last,
            anchor: across,
            to: [93, 9, expert.mid()],
        },
    );
    expert.x = 93;
    build.end("adv-tyroliennes", [normal, expert])
}

/// An islet of the stage's colour on the normal rows, from column `xs[0]` to `xs[1]` at `level`.
fn islet(build: &mut Build, xs: [i32; 2], level: i32) {
    build.floor(build.colour, xs, level, NORMAL);
}

/// A mast of three posts on the floor at `level` in the column `x`, on the cables' row: its top
/// post, where a cable is tied, is caught from the cells east of it.
fn mast(build: &mut Build, x: i32, level: i32) -> [i32; 3] {
    build
        .map
        .fill([x, level + 1, ROW], [x, level + 3, ROW], POST);
    [x, level + 3, ROW]
}

/// The zipline from the post `top` down to the post `bottom`, its marks named with `suffix`.
fn zip(build: &mut Build, walk: &Walk, suffix: &str, top: [i32; 3], bottom: [i32; 3]) {
    build.map.mark(&format!("zip_top{suffix}"), top);
    build.map.mark(&format!("zip_bottom{suffix}"), bottom);
    build.note(walk, Feat::Zip { top, bottom });
}
