//! 10 · La Lumière (gray): the light tether, the hooks too far for the chain. A great arc on a
//! light high over the void, a long pull up a cliff twenty-two blocks high, a fall off its top
//! caught by a light hidden behind a curtain of rock, a slingshot across a wide void, two lights
//! hooked one from the top of the swing on the other, and a high step down onto the
//! checkpoint. Islets over the void; every light is more than eighteen blocks from where it is
//! hooked.

use super::{GLOVES, GREAVES, KNEES};
use crate::modules::{Build, Line, Module, Walk, LANTERN, MID, NORMAL, WIDTH};

/// What the stage lends: the active, the back, then the passives.
pub(super) const LOADOUT: &[&str] = &["light_tether", "gust_anklet", GLOVES, GREAVES, KNEES];
/// The tether for every hook: none of them is in the chain's reach.
pub(super) const NEEDS: &[&str] = &["light_tether"];

/// The block of the lights, the far targets of the tether, and of the cliff's lip.
const GLOW: &str = "glowcrystal";

/// An islet of the stage's colour from column `xs[0]` to `xs[1]` at `level` across `rows`.
fn islet(build: &mut Build, xs: [i32; 2], level: i32, rows: [i32; 2]) {
    build.floor(build.colour, xs, level, rows);
}

/// A light at `at`: a glowing crystal under a small slab of the stage's colour, hanging
/// lanterns on both sides of it. Iron would ask for a swing within the chain's reach, so the
/// tether's targets glow instead.
fn light(build: &mut Build, at: [i32; 3]) {
    let [x, y, z] = at;
    build
        .map
        .fill([x - 2, y + 1, z - 1], [x + 2, y + 1, z + 1], build.colour);
    build.map.set(at, Some(GLOW));
    build.map.set([x, y, z - 1], Some(LANTERN));
    build.map.set([x, y, z + 1], Some(LANTERN));
}

/// The far hooks: the normal line swings on a light from the start, pulls itself up a tall
/// cliff, drops off it and catches a hidden light in the fall, slings itself across a wide
/// void, swings from one light to the next, and steps down onto the checkpoint.
pub(super) fn build() -> Module {
    let mut build = super::start_sized("lumiere", [280, 64, WIDTH], 20, false);
    let mut normal = build.walk(Line::Normal, 20);
    great_arc(&mut build);
    tall_cliff(&mut build);
    curtain(&mut build);
    slingshot(&mut build);
    two_lights(&mut build);
    step_down(&mut build, &mut normal);
    build.end_alone("adv-lumiere", normal)
}

/// The great arc: a light twenty blocks from the start's islet, high over the void, hooked on
/// a jump off its edge; the swing climbs the far side and lets go over a lower islet.
fn great_arc(build: &mut Build) {
    islet(build, [3, 10], 20, NORMAL);
    light(build, [24, 37, MID]);
    islet(build, [44, 52], 24, NORMAL);
}

/// A cliff twenty-two blocks high across a gap, its lip of glowing crystal: a pull from the
/// islet, too long for the chain, climbs onto its top.
fn tall_cliff(build: &mut Build) {
    build
        .map
        .fill([60, 24, NORMAL[0]], [66, 45, NORMAL[1]], build.colour);
    islet(build, [60, 66], 46, NORMAL);
    build
        .map
        .fill([60, 46, NORMAL[0]], [60, 46, NORMAL[1]], GLOW);
    build.rest_at([62, 46, MID]);
}

/// The curtain: a wall of rock hanging in the void past the cliff, out of the chain's reach,
/// a light behind it. From the top the light is hidden; dropping off the edge, it shows under
/// the curtain, and the hook caught in the fall swings the runner up to the height it fell
/// from, onto an islet past the far end of the arc.
fn curtain(build: &mut Build) {
    build
        .map
        .fill([86, 45, MID - 2], [87, 50, MID + 2], build.colour);
    light(build, [90, 46, MID]);
    islet(build, [113, 127], 45, NORMAL);
    build.rest_at([115, 45, MID]);
}

/// The slingshot: a light twenty-five blocks off, pulled toward from the end of the islet and
/// let go of on the way, which throws the runner across a void of twenty-two onto a long,
/// lower islet.
fn slingshot(build: &mut Build) {
    light(build, [150, 56, MID]);
    islet(build, [150, 166], 38, NORMAL);
    build.rest_at([154, 38, MID]);
}

/// Two lights over the widest void: the first hooked on a jump off the islet, the second
/// hooked from the top of that swing, at its level, twenty-one blocks on. The rope falls
/// slack, catches the fall, and the swing lets go over the last islet.
fn two_lights(build: &mut Build) {
    light(build, [186, 56, MID]);
    light(build, [232, 54, MID]);
    islet(build, [252, 263], 44, NORMAL);
}

/// A high step of five off the last islet, rolled, onto the checkpoint.
fn step_down(build: &mut Build, normal: &mut Walk) {
    normal.x = 264;
    normal.level = 44;
    build.down(normal, 5);
}
