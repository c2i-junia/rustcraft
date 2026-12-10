//! 7 · Les Fusées (pink): the Rocket Boots, whose thrust holds a jump's climb while jump is held
//! (a second of fuel, filled again on the ground), and the Gust Anklet's air jump. Far hops
//! between floating pads, walls the rockets climb into a mantle, a gap only an air jump at the
//! end of the fuel clears, and a dive to the checkpoint. Floors a block thick, over the void.

use super::{GLOVES, GREAVES};
use crate::modules::{Build, Line, Module, Walk, LAMP};

/// What the stage lends: the rockets and the air jump, then the gloves and the greaves.
pub(super) const LOADOUT: &[&str] = &["rocket_boots", "gust_anklet", GLOVES, GREAVES];
/// The hops need the rockets, the gap past their fuel the air jump, and the walls the mantle.
pub(super) const NEEDS: &[&str] = &["rocket_boots", "gust_anklet", GLOVES];

/// Lanterns on the outer rows of the column `x` of the line's floor: the far end of a pad.
fn lamps(build: &mut Build, walk: &Walk, x: i32) {
    for z in walk.rows {
        build.map.set([x, walk.level + 1, z], Some(LAMP));
    }
}

/// A floating pad `n` columns long across `gap` empty columns, `rise` blocks higher (lower when
/// negative), on a face as high when higher, which a runner coming in low mantles: a hop the
/// rockets carry. Lanterns light its far end.
fn pad(build: &mut Build, walk: &mut Walk, gap: i32, rise: i32, n: i32) {
    walk.x += gap;
    if rise > 0 {
        wall(build, walk, rise);
    } else {
        walk.level += rise;
    }
    build.run(walk, n);
    lamps(build, walk, walk.x - 1);
}

/// A wall `rise` blocks high, a column thick across the line's rows: the next run is on its top.
fn wall(build: &mut Build, walk: &mut Walk, rise: i32) {
    build.map.fill(
        [walk.x, walk.level + 1, walk.rows[0]],
        [walk.x, walk.level + rise, walk.rows[1]],
        walk.block,
    );
    walk.level += rise;
}

/// The rockets: the normal line hops to a pad, climbs two walls of five into mantles, hops
/// across floating pads (one on the level, one lower, one higher), crosses a gap of sixteen only
/// an air jump at the end of the fuel clears, mantles a step and dives eight blocks down to the
/// checkpoint. The expert line keeps low: five slides into long jumps the rockets carry across
/// gaps of sixteen onto purple pillars, the last one higher, and a step up to the merge.
pub(super) fn build() -> Module {
    let mut build = super::start("fusees", 6, false);
    let mut normal = build.walk(Line::Normal, 6);
    build.run(&mut normal, 4);
    pad(&mut build, &mut normal, 9, 0, 6);
    wall(&mut build, &mut normal, 5);
    build.run(&mut normal, 4);
    wall(&mut build, &mut normal, 5);
    build.run(&mut normal, 4);
    build.rest(&normal, 4);
    pad(&mut build, &mut normal, 9, 0, 4);
    pad(&mut build, &mut normal, 11, -3, 4);
    pad(&mut build, &mut normal, 8, 3, 4);
    build.rest(&normal, 4);
    pad(&mut build, &mut normal, 16, 0, 4);
    build.up(&mut normal);
    build.run(&mut normal, 3);
    pad(&mut build, &mut normal, 14, -8, 3);
    let mut expert = build.walk(Line::Expert, 6);
    build.run(&mut expert, 4);
    for _ in 0..4 {
        pad(&mut build, &mut expert, 16, 0, 4);
    }
    pad(&mut build, &mut expert, 16, 2, 4);
    build.up(&mut expert);
    build.end("adv-fusees", [normal, expert])
}
