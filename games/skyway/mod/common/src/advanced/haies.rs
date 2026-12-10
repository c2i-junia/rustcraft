//! 1 · Les Haies (lime): the body. Long jumps, walls a mantle climbs, a chimney of wall kicks, a
//! high step rolled, and a chute into a long jump. Solid, from the bottom up.

use super::{CRAMPONS, GLOVES, GREAVES, KNEES};
use crate::modules::{Jump, Line, Module};

/// What the stage lends: the accessories of the body.
pub(super) const LOADOUT: &[&str] = &[GLOVES, GREAVES, CRAMPONS, KNEES];
/// The mantles need the gloves, the chimney the crampons.
pub(super) const NEEDS: &[&str] = &[GLOVES, CRAMPONS];

/// The hurdles: the normal line runs, jumps, mantles and kicks up a chimney, then rolls down;
/// the expert line keeps high on pillars and slides down a chute into a long jump.
pub(super) fn build() -> Module {
    let mut build = super::start("haies", 0, true);
    let mut normal = build.walk(Line::Normal, 0);
    build.run(&mut normal, 5);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 4);
    build.up(&mut normal);
    build.run(&mut normal, 3);
    build.gap(&mut normal, 2, 2, Jump::Sprint);
    build.run(&mut normal, 3);
    build.chimney(&mut normal, &[4]);
    build.run(&mut normal, 5);
    build.rest(&normal, 5);
    build.down(&mut normal, 4);
    build.run(&mut normal, 6);
    build.gap(&mut normal, 4, 0, Jump::Long);
    build.run(&mut normal, 5);
    build.down(&mut normal, 4);
    build.run(&mut normal, 5);
    let mut expert = build.walk(Line::Expert, 0);
    build.up(&mut expert);
    build.run(&mut expert, 2);
    for _ in 0..3 {
        build.gap(&mut expert, 4, 0, Jump::Long);
        build.run(&mut expert, 2);
    }
    build.gap(&mut expert, 2, 2, Jump::Sprint);
    build.run(&mut expert, 2);
    build.up(&mut expert);
    build.run(&mut expert, 2);
    let jump = build.chute(&mut expert, 8);
    build.gap(&mut expert, 6, -2, jump);
    build.run(&mut expert, 3);
    build.end("adv-haies", [normal, expert])
}
