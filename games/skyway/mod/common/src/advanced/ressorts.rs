//! 2 · Les Ressorts (yellow): the Spring Soles, whose charged jump (sneak held 0.6 s on the
//! ground, then jump) rises 3.5 blocks, and which throw 30 % higher off a mushroom. Steps and
//! towers only a sprung jump reaches, a hurdle, gaps too wide for a long jump, walls a sprung
//! jump mantles, and the body: a high step rolled into a long jump. Solid, from the bottom up.

use super::{GLOVES, GREAVES, KNEES};
use crate::modules::{Build, Feat, Jump, Line, Module, Walk, EXPERT, LAMP, MID, NORMAL};

/// What the stage lends: the soles, then the accessories of the body but the crampons.
pub(super) const LOADOUT: &[&str] = &["spring_soles", GLOVES, GREAVES, KNEES];
/// The sprung jumps need the soles, and the walls they rise to the gloves' mantle.
pub(super) const NEEDS: &[&str] = &["spring_soles", GLOVES];

/// Lamps on both ends of the column `x` of the line's floor: where a spring is charged.
fn lamps(build: &mut Build, walk: &Walk, x: i32) {
    for z in walk.rows {
        build.map.set([x, walk.level + 1, z], Some(LAMP));
    }
}

/// A sprung jump `rise` blocks up across `gap` empty columns from the line's last column, lamps
/// on it: three is too high for a jump and a mantle, four a sprung jump mantles, and a gap of six
/// on the level too wide for a long jump. The next run is on its far side.
fn spring(build: &mut Build, walk: &mut Walk, gap: i32, rise: i32) {
    lamps(build, walk, walk.x - 1);
    walk.x += gap;
    walk.level += rise;
}

/// A hurdle: a wall a column thick and `height` blocks high across the line's rows, which a
/// sprung jump clears, lamps on the column before it.
fn hurdle(build: &mut Build, walk: &mut Walk, height: i32) {
    lamps(build, walk, walk.x - 1);
    let x = walk.x;
    build.run(walk, 1);
    build.map.fill(
        [x, walk.level + 1, walk.rows[0]],
        [x, walk.level + height, walk.rows[1]],
        walk.block,
    );
}

/// A step off the line's last column, on the centre row, onto a mushroom `drop` blocks down and
/// `ahead` columns on, which throws the runner up to a floor `rise` blocks over the line,
/// `beyond` columns past the cap: the soles throw it higher still.
fn bounce(build: &mut Build, walk: &mut Walk, drop: i32, ahead: i32, beyond: i32, rise: i32) {
    let from = [walk.x - 1, walk.level, MID];
    let cap = [from[0] + ahead, walk.level - drop, MID];
    build.mushroom(cap);
    walk.x = cap[0] + beyond;
    walk.level += rise;
    let to = [walk.x, walk.level, MID];
    build.note(walk, Feat::Bounce { from, cap, to });
}

/// The expert line up to the tower where it meets the normal line, its walk there: a drop off
/// the fork onto a mushroom, which the soles throw over the whole climb onto a purple strip, a
/// hard landing rolled into a slide and a long jump over a gap only the roll's speed clears, then
/// two sprung jumps across gaps of six, onto a pillar of a column and onto the tower.
fn expert(build: &mut Build) -> Walk {
    let mut expert = build.walk(Line::Expert, 2);
    let from = expert.at(2, expert.level);
    let cap = expert.at(5, 0);
    build.mushroom(cap);
    expert.x = 11;
    expert.level = 12;
    let to = expert.at(expert.x, expert.level);
    build.note(&expert, Feat::Bounce { from, cap, to });
    build.run(&mut expert, 5);
    expert.x += 7;
    build.run(&mut expert, 4);
    spring(build, &mut expert, 6, 0);
    build.run(&mut expert, 1);
    spring(build, &mut expert, 6, 0);
    expert
}

/// The springs: the normal line springs up a step, over a hurdle, across a gap onto a tower, up
/// a wall into a mantle, and across two gaps of six, onto a pillar and onto the tower where the
/// expert line meets it. From there one line across both: a high step rolled into a slide and a
/// long jump, a sprung jump across a gap into a mantle, a step off onto a mushroom that throws
/// the runner up onto a long ledge, a sprung jump across a gap, and a last step only a sprung
/// jump climbs, onto the checkpoint.
pub(super) fn build() -> Module {
    let mut build = super::start("ressorts", 2, true);
    let mut normal = build.walk(Line::Normal, 2);
    build.run(&mut normal, 3);
    spring(&mut build, &mut normal, 0, 3);
    build.run(&mut normal, 4);
    hurdle(&mut build, &mut normal, 3);
    build.run(&mut normal, 5);
    spring(&mut build, &mut normal, 2, 3);
    build.run(&mut normal, 4);
    spring(&mut build, &mut normal, 0, 4);
    build.run(&mut normal, 4);
    build.rest(&normal, 4);
    spring(&mut build, &mut normal, 6, 0);
    build.run(&mut normal, 2);
    spring(&mut build, &mut normal, 6, 0);
    let expert = expert(&mut build);
    assert_eq!(
        [expert.x, expert.level],
        [normal.x, normal.level],
        "the lines meet"
    );
    let mut both = Walk {
        rows: [NORMAL[0], EXPERT[1]],
        ..normal
    };
    build.run(&mut both, 4);
    build.down(&mut both, 5);
    build.run(&mut both, 9);
    build.gap(&mut both, 4, 0, Jump::Long);
    build.run(&mut both, 8);
    build.rest_at([both.x - 5, both.level, MID]);
    spring(&mut build, &mut both, 3, 4);
    build.run(&mut both, 4);
    bounce(&mut build, &mut both, 6, 5, 4, 5);
    // long enough to catch the farthest bounce, so that none clears the gap after it
    build.run(&mut both, 14);
    spring(&mut build, &mut both, 6, 0);
    build.run(&mut both, 3);
    spring(&mut build, &mut both, 0, 3);
    build.end_alone("adv-ressorts", both)
}
