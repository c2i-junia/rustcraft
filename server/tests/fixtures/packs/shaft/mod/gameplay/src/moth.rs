//! The glass moths of the Glass. A nest's random tick makes one appear while fewer than three are
//! near. A moth flies to the nearest lit lamp it sees, settles on it, dims it after 10 s, then
//! looks for another; with none in sight, it wanders. Its flight is straight, so a moth that a
//! step of the stair holds back goes round by the axis of the shaft, whose column is air, at the
//! height of its lamp, from where its lamp lies straight ahead; out of the shaft, it wanders a
//! while before it tries again.

use common::Site;
use rustcraft_modapi::prelude::*;

/// How far a moth sees a lamp, in blocks.
pub const MOTH_SIGHT: u32 = 10;
/// The thinks, five a second, that a moth spends on a lamp before it dims it: 10 s.
pub const SETTLE_THINKS: u32 = 50;
/// How far from a nest the moths it keeps near are counted, in blocks.
pub const NEST_RADIUS: f32 = 24.0;
/// The moths a nest keeps near.
pub const NEST_MOTHS: u32 = 3;

/// How near the centre of its lamp a moth is settled on it, in blocks.
const ON_LAMP: f32 = 1.5;
/// The thinks a moth flies straight to its lamp before it takes itself to be held back: 10 s.
const FLIGHT_THINKS: u32 = 50;
/// The thinks a held back moth then spends going round, at most, before it flies straight to its
/// lamp again: 10 s.
const DETOUR_THINKS: u32 = 50;
/// How near the point it goes round by a moth has gone round, in blocks.
const ROUND: f32 = 0.75;

/// What a glass moth remembers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Moth {
    /// The lamp it flies to, or is settled on.
    pub light: Option<BlockPos>,
    /// The thinks it has spent on that lamp.
    pub settled: u32,
    /// The thinks it has spent flying to that lamp, its detours included.
    pub flying: u32,
    /// The lamps it dimmed.
    pub dimmed: u32,
}

/// The random tick of the nest at `pos`: a moth appears over it while fewer than `NEST_MOTHS`
/// are within `NEST_RADIUS` blocks.
pub fn tick_nest(pos: BlockPos) {
    let kind = mob("glass_moth");
    let centre = centre(pos);
    if mobs::count(kind, centre, NEST_RADIUS) < NEST_MOTHS {
        let over = Vec3 {
            y: pos.y as f32 + 1.0,
            ..centre
        };
        mobs::spawn(kind, over);
    }
}

/// What each of `mobs`, the glass moths whose ground is loaded, is to do, with what `moths`
/// remember of them. The moths no longer among `mobs` are forgotten.
/// `site` is the shaft's.
pub fn think(
    site: &Site,
    moths: &mut Vec<(MobId, Moth)>,
    mobs: &[MobView],
) -> Vec<(MobId, Intent)> {
    moths.retain(|(id, _)| mobs.iter().any(|view| same(view.id, *id)));
    let (lamp, dim) = (block("abyss_lamp"), block("abyss_lamp_dim"));
    mobs.iter()
        .map(|view| {
            let moth = match moths.iter().position(|(id, _)| same(*id, view.id)) {
                Some(index) => &mut moths[index].1,
                None => {
                    moths.push((view.id, Moth::default()));
                    &mut moths.last_mut().expect("pushed above").1
                }
            };
            (view.id, step(site, moth, view, (lamp, dim)))
        })
        .collect()
}

/// What the moth `moth`, seen as `view`, does this think, in the shaft of `site`, with the lit
/// and the dimmed lamps.
fn step(site: &Site, moth: &mut Moth, view: &MobView, (lamp, dim): (BlockId, BlockId)) -> Intent {
    // a lamp dimmed by another moth, or broken, is let go
    if moth
        .light
        .is_some_and(|light| world::get_block(light) != lamp)
    {
        moth.light = None;
    }
    if moth.light.is_none() {
        moth.settled = 0;
        moth.flying = 0;
        moth.light = world::find_nearest(view.position, MOTH_SIGHT, &[lamp]);
    }
    let Some(light) = moth.light else {
        return Intent::Wander;
    };
    let target = centre(light);
    if distance(view.position, target) > ON_LAMP {
        moth.settled = 0;
        moth.flying += 1;
        if moth.flying <= FLIGHT_THINKS {
            return Intent::FlyTo(target);
        }
        if moth.flying >= FLIGHT_THINKS + DETOUR_THINKS {
            moth.flying = 0;
        }
        // the axis of the shaft at the height of the lamp, for a lamp of its wall
        if common::stratum(site, light.x, light.y, light.z).is_none() {
            return Intent::Wander;
        }
        let axis = Vec3 {
            x: site.x as f32 + 0.5,
            y: target.y,
            z: site.z as f32 + 0.5,
        };
        if distance(view.position, axis) <= ROUND {
            moth.flying = 0;
        }
        return Intent::FlyTo(axis);
    }
    moth.flying = 0;
    moth.settled += 1;
    if moth.settled >= SETTLE_THINKS {
        world::set_block(light, dim);
        moth.dimmed += 1;
        moth.light = None;
        moth.settled = 0;
    }
    Intent::Stand
}

/// Whether `a` and `b` are the same mob.
fn same(a: MobId, b: MobId) -> bool {
    (a.hi, a.lo) == (b.hi, b.lo)
}

/// The centre of the cell `pos`.
fn centre(pos: BlockPos) -> Vec3 {
    Vec3 {
        x: pos.x as f32 + 0.5,
        y: pos.y as f32 + 0.5,
        z: pos.z as f32 + 0.5,
    }
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}
