//! The forest hanging from la Dalle's underside, and the small trees of the pillars' terraces.
//!
//! The giants stand on a grid 50 apart, in 3 cells of 5: trunks 3 by 3 (2 by 2 for one in 3),
//! 62 to 92 long, flared at the root with 5 to 7 buttress roots along the underside, 4 to 6
//! limbs out of their lower half, and a crown of 16 to 22 lumps 12 to 17 across. The other trees
//! stand on a grid 11 apart, one cell in 6 left a glade: one in 3 large (2 by 2, 38 to 62 long,
//! 8 to 11.5 across, with buttress roots for one in 2), the others medium (one log across, 18 to
//! 38 long, 5 to 7.5 across). Every crown is a dome of lumps (`lagoon::plant`'s, turned over):
//! the outer lumps nearer the ground, so that it rounds away from it. Lianas hang from the
//! ground down to the canopy, lantern fruits under the crowns, teal crystals out of the ground.
//!
//! The trees keep 34 out of la Fenêtre's column (its rising fall), clear of the pillars, and
//! within the cavern out of the wall's reach. Each is planted cell by cell in `plant`, its cells
//! merged into runs per column (`Planter`).

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use super::{hash, unit, Cavern, Pillar};
use crate::leaning::{Planted, Planter};
use crate::site::mix;
use crate::{Material, WINDOW_RADIUS};

/// The giants: their grid, how many cells of 5 hold one, their trunks' length, their crowns'
/// radius and lumps, their limbs (how many, how long in shares of the crown), their buttress
/// roots (how many, how long, how high in shares of the trunk).
const GIANT_GRID: i32 = 50;
const GIANT_IN_FIVE: u64 = 3;
const GIANT_LENGTH: (i32, i32) = (62, 92);
const GIANT_CROWN: (f32, f32) = (12.0, 17.0);
const GIANT_LUMPS: (u64, u64) = (16, 22);
const GIANT_LIMBS: (u64, u64) = (4, 6);
const LIMB_LENGTH: (f32, f32) = (0.8, 1.15);
const GIANT_FINS: (u64, u64) = (5, 7);
const GIANT_FIN_LENGTH: (f32, f32) = (9.0, 16.0);
const GIANT_FIN_HIGH: f32 = 0.2;
/// The other trees: their grid, one cell in so many a glade, one in so many large; each kind's
/// trunk, crown and lumps.
const GRID: i32 = 11;
const GLADE_ONE_IN: u64 = 6;
const LARGE_ONE_IN: u64 = 3;
const LARGE_LENGTH: (i32, i32) = (38, 62);
const LARGE_CROWN: (f32, f32) = (8.0, 11.5);
const LARGE_LUMPS: (u64, u64) = (10, 14);
const LARGE_FINS: (u64, u64) = (4, 5);
const LARGE_FIN_LENGTH: (f32, f32) = (5.0, 9.0);
const LARGE_FIN_HIGH: f32 = 0.14;
const MEDIUM_LENGTH: (i32, i32) = (18, 38);
const MEDIUM_CROWN: (f32, f32) = (5.0, 7.5);
const MEDIUM_LUMPS: (u64, u64) = (7, 10);
/// The terraces' small trees: how many on a terrace, their trunk, crown and lumps.
const SMALL_PER_TERRACE: (u64, u64) = (3, 6);
const SMALL_LENGTH: (i32, i32) = (3, 7);
const SMALL_CROWN: (f32, f32) = (2.5, 4.0);
const SMALL_LUMPS: (u64, u64) = (4, 6);
/// A crown: how flat its lumps are, how far out of its middle they stand and how wide, how
/// much the outer ones come back toward the ground, and its ragged rim.
const FLAT: f32 = 0.72;
const LUMP_OUT: f32 = 0.55;
const LUMP_RADIUS: (f32, f32) = (0.42, 0.6);
const FIRST_LUMP: f32 = 0.7;
const DOME: f32 = 0.4;
const RIM: f32 = 0.6;
const RAGGED_ONE_IN: u64 = 6;
/// How much a trunk bends, at most, at its end.
const BEND: f32 = 3.0;
/// How far the trees keep out of la Fenêtre's column, from the pillars, and from the wall's base.
const FROM_WINDOW: f32 = WINDOW_RADIUS as f32 + 4.0;
const FROM_PILLAR: f32 = 4.0;
const FROM_WALL: f32 = 42.0;
/// A liana under one column of a crown in so many, a lantern fruit under one in so many.
const LIANA_ONE_IN: u64 = 40;
const FRUIT_ONE_IN: u64 = 55;
const SMALL_FRUIT_ONE_IN: u64 = 12;
/// The crystals out of the underside: their grid, one cell in so many, how long.
const CRYSTAL_GRID: i32 = 17;
const CRYSTAL_ONE_IN: u64 = 3;
const CRYSTAL_LONG: (u64, u64) = (1, 4);
/// The ranks of the planted cells.
const LOG: u8 = 4;
const CRYSTAL: u8 = 3;
const LEAF: u8 = 2;
const HANGER: u8 = 1;
/// The salts of the forest's hashes.
const GIANT_SALT: u64 = 0x1001;
const TREE_SALT: u64 = 0x1002;
const LEAF_SALT: u64 = 0x1003;
const HANGER_SALT: u64 = 0x1004;
const CRYSTAL_SALT: u64 = 0x1005;
const SMALL_SALT: u64 = 0x1006;

/// What a tree is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Giant,
    Large,
    Medium,
    /// On a pillar's terrace.
    Small,
}

/// A tree: its class, its trunk's corner column and side, its ground's row (the highest of its
/// trunk's under la Dalle, a terrace's), the y of its trunk's end, its crown's radius, and
/// whether it hangs.
#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Tree {
    pub(crate) class: Class,
    pub(crate) x: i32,
    pub(crate) z: i32,
    pub(crate) side: i32,
    pub(crate) ground: i32,
    pub(crate) end: i32,
    pub(crate) crown: f32,
    pub(crate) hanging: bool,
}

/// How a tree is grown.
struct Spec {
    class: Class,
    side: i32,
    length: i32,
    crown: f32,
    lumps: u64,
    limbs: u64,
    fins: u64,
    fin_length: (f32, f32),
    fin_high: f32,
    hanging: bool,
    fruit_one_in: u64,
}

fn lerp((a, b): (f32, f32), t: f32) -> f32 {
    a + (b - a) * t
}

fn pick((a, b): (u64, u64), h: u64) -> u64 {
    a + h % (b - a + 1)
}

fn pick_i((a, b): (i32, i32), t: f32) -> i32 {
    a + (t * (b - a + 1) as f32) as i32
}

/// The underside's lowest rock cell in the column `(x, z)`.
fn under(cavern: &Cavern, x: i32, z: i32) -> i32 {
    let (r, angle) = cavern.polar(x as f32, z as f32);
    cavern.underside(x, z, r, cavern.base(angle)).0
}

/// Plants the forest under la Dalle and the terraces' trees.
pub(crate) fn plant(
    cavern: &Cavern,
    pillars: &[Pillar],
    w: (i32, i32),
) -> (Vec<Tree>, Option<Planted>) {
    let key = cavern.key;
    let mut planter = Planter::default();
    let mut trees: Vec<Tree> = Vec::new();
    let (sx, sz) = cavern.at(0.0, 0.0);
    let (sx, sz) = (sx as i32, sz as i32);
    // where a tree of extent `extent` (its crown's reach and its limbs') may hang from `(x, z)`
    let clear = |x: f32, z: f32, extent: f32| {
        let (r, angle) = cavern.polar(x, z);
        (x - w.0 as f32).hypot(z - w.1 as f32) - extent > FROM_WINDOW
            && r + extent < cavern.base(angle) - FROM_WALL
            && pillars.iter().all(|p| {
                let d = (x - p.x).hypot(z - p.z);
                d > p.flare_reach + extent * 0.5 + FROM_PILLAR
                    && d > p.body_reach + extent + FROM_PILLAR
            })
    };
    let ground = |x: i32, z: i32| under(cavern, x, z);
    // the giants
    let reach = 300 / GIANT_GRID + 1;
    for i in -reach..reach {
        for j in -reach..reach {
            let h = hash(key, GIANT_SALT, i, 0, j);
            if h % 5 >= GIANT_IN_FIVE {
                continue;
            }
            let x = sx + i * GIANT_GRID + (GIANT_GRID as f32 * (0.15 + 0.7 * unit(h, 8))) as i32;
            let z = sz + j * GIANT_GRID + (GIANT_GRID as f32 * (0.15 + 0.7 * unit(h, 32))) as i32;
            let k = mix(h);
            let crown = lerp(GIANT_CROWN, unit(k, 0));
            let side = if k.is_multiple_of(3) { 2 } else { 3 };
            let spec = Spec {
                class: Class::Giant,
                side,
                length: pick_i(GIANT_LENGTH, unit(k, 24)),
                crown,
                lumps: pick(GIANT_LUMPS, mix(k)),
                limbs: pick(GIANT_LIMBS, mix(k ^ 1)),
                fins: pick(GIANT_FINS, mix(k ^ 2)),
                fin_length: GIANT_FIN_LENGTH,
                fin_high: GIANT_FIN_HIGH,
                hanging: true,
                fruit_one_in: FRUIT_ONE_IN,
            };
            let extent = crown * (1.0 + LIMB_LENGTH.1) + 2.0;
            if !clear(x as f32, z as f32, extent) {
                continue;
            }
            trees.push(grow(key, &spec, (x, z), mix(k ^ 3), &ground, &mut planter));
        }
    }
    let giants: Vec<Tree> = trees.clone();
    // the other trees
    let reach = 300 / GRID + 1;
    for i in -reach..reach {
        for j in -reach..reach {
            let h = hash(key, TREE_SALT, i, 0, j);
            if h.is_multiple_of(GLADE_ONE_IN) {
                continue;
            }
            let x = sx + i * GRID + (GRID as f32 * (0.15 + 0.7 * unit(h, 8))) as i32;
            let z = sz + j * GRID + (GRID as f32 * (0.15 + 0.7 * unit(h, 32))) as i32;
            let k = mix(h);
            let large = k.is_multiple_of(LARGE_ONE_IN);
            let spec = if large {
                Spec {
                    class: Class::Large,
                    side: 2,
                    length: pick_i(LARGE_LENGTH, unit(k, 8)),
                    crown: lerp(LARGE_CROWN, unit(k, 32)),
                    lumps: pick(LARGE_LUMPS, mix(k)),
                    limbs: 0,
                    fins: if (k >> 4).is_multiple_of(2) {
                        pick(LARGE_FINS, mix(k ^ 2))
                    } else {
                        0
                    },
                    fin_length: LARGE_FIN_LENGTH,
                    fin_high: LARGE_FIN_HIGH,
                    hanging: true,
                    fruit_one_in: FRUIT_ONE_IN,
                }
            } else {
                Spec {
                    class: Class::Medium,
                    side: 1,
                    length: pick_i(MEDIUM_LENGTH, unit(k, 8)),
                    crown: lerp(MEDIUM_CROWN, unit(k, 32)),
                    lumps: pick(MEDIUM_LUMPS, mix(k)),
                    limbs: 0,
                    fins: 0,
                    fin_length: (0.0, 0.0),
                    fin_high: 0.0,
                    hanging: true,
                    fruit_one_in: FRUIT_ONE_IN,
                }
            };
            let extent = spec.crown * 1.1 + 1.0;
            let (cx, cz) = (x as f32 + 0.5, z as f32 + 0.5);
            let near_giant = giants.iter().any(|g| {
                let (gx, gz) = (
                    g.x as f32 + g.side as f32 / 2.0,
                    g.z as f32 + g.side as f32 / 2.0,
                );
                let d = (cx - gx).hypot(cz - gz);
                // no trunk through a giant's crown but a short one, no crowns in one another
                d < g.side as f32 + 4.0 || large && d < g.crown + spec.crown * 0.5
            });
            if near_giant || !clear(cx, cz, extent) {
                continue;
            }
            trees.push(grow(key, &spec, (x, z), mix(k ^ 3), &ground, &mut planter));
        }
    }
    // the terraces' small trees
    for (n, p) in pillars.iter().enumerate() {
        for (m, t) in p.terraces.iter().enumerate() {
            let h = hash(key, SMALL_SALT, n as i32, m as i32, 0);
            let count = pick(SMALL_PER_TERRACE, h);
            let mut placed: Vec<(i32, i32)> = Vec::new();
            for c in 0..count * 6 {
                if placed.len() as u64 == count {
                    break;
                }
                let k = hash(key, SMALL_SALT, n as i32, m as i32, 1 + c as i32);
                let angle = TAU * unit(k, 0);
                let out = p.reach * unit(k, 24);
                let (x, z) = (
                    (p.x + out * angle.cos()).floor() as i32,
                    (p.z + out * angle.sin()).floor() as i32,
                );
                if !p.on_terrace(t, x, z)
                    || placed
                        .iter()
                        .any(|&(a, b)| (a - x).abs() + (b - z).abs() < 6)
                {
                    continue;
                }
                placed.push((x, z));
                let k = mix(k);
                let spec = Spec {
                    class: Class::Small,
                    side: 1,
                    length: pick_i(SMALL_LENGTH, unit(k, 0)),
                    crown: lerp(SMALL_CROWN, unit(k, 24)),
                    lumps: pick(SMALL_LUMPS, mix(k)),
                    limbs: 0,
                    fins: 0,
                    fin_length: (0.0, 0.0),
                    fin_high: 0.0,
                    hanging: !t.upright,
                    fruit_one_in: SMALL_FRUIT_ONE_IN,
                };
                let y = t.ground();
                trees.push(grow(
                    key,
                    &spec,
                    (x, z),
                    mix(k ^ 3),
                    &|_, _| y,
                    &mut planter,
                ));
            }
        }
    }
    plant_crystals(cavern, pillars, w, &trees, &mut planter);
    (trees, planter.planted())
}

/// The teal crystals out of the underside, out of la Fenêtre's ring and the curve to the wall.
fn plant_crystals(
    cavern: &Cavern,
    pillars: &[Pillar],
    w: (i32, i32),
    trees: &[Tree],
    planter: &mut Planter,
) {
    let key = cavern.key;
    let (sx, sz) = cavern.at(0.0, 0.0);
    let (sx, sz) = (sx as i32, sz as i32);
    let reach = 300 / CRYSTAL_GRID + 1;
    for i in -reach..reach {
        for j in -reach..reach {
            let h = hash(key, CRYSTAL_SALT, i, 0, j);
            if !h.is_multiple_of(CRYSTAL_ONE_IN) {
                continue;
            }
            let x = sx + i * CRYSTAL_GRID + (CRYSTAL_GRID as f32 * unit(h, 8)) as i32;
            let z = sz + j * CRYSTAL_GRID + (CRYSTAL_GRID as f32 * unit(h, 32)) as i32;
            let (r, angle) = cavern.polar(x as f32, z as f32);
            let near_trunk = trees.iter().any(|t| {
                t.hanging && (t.x - x).abs() <= t.side + 1 && (t.z - z).abs() <= t.side + 1
            });
            if ((x - w.0) as f32).hypot((z - w.1) as f32) < FROM_WINDOW + 8.0
                || r > cavern.base(angle) - FROM_WALL
                || pillars.iter().any(|p| p.holds(x, z))
                || near_trunk
            {
                continue;
            }
            let long = pick(CRYSTAL_LONG, mix(h)) as i32;
            for (dx, dz, less) in [(0, 0, 0), (1, 0, 1), (0, 1, 2)] {
                let long = long - less;
                if long < 1 {
                    continue;
                }
                let g = under(cavern, x + dx, z + dz);
                planter.put_run(
                    x + dx,
                    z + dz,
                    (g - long, g - 1),
                    CRYSTAL,
                    Material::CrystalTeal,
                );
            }
        }
    }
}

/// Grows the tree of `spec` from the corner column `(x, z)` of its trunk, its ground in each
/// column being `ground`, drawn from `h`: its trunk, its buttress roots and its limbs, its crown
/// of lumps, the fruits under it and the lianas down to it.
fn grow(
    key: u64,
    spec: &Spec,
    (x, z): (i32, i32),
    h: u64,
    ground: &dyn Fn(i32, i32) -> i32,
    planter: &mut Planter,
) -> Tree {
    let dir = if spec.hanging { -1 } else { 1 };
    let side = spec.side;
    let roots: Vec<(i32, i32, i32)> = (0..side)
        .flat_map(|a| (0..side).map(move |b| (x + a, z + b)))
        .map(|(x, z)| (x, z, ground(x, z)))
        .collect();
    // the ground nearest la Dalle's top (or the terrace's lowest): the trunk starts at it
    let top = if spec.hanging {
        roots.iter().map(|c| c.2).max()
    } else {
        roots.iter().map(|c| c.2).min()
    }
    .expect("a column");
    let length = spec.length;
    let (log, leaves) = materials(h);
    let (cx, cz) = (x as f32 + side as f32 / 2.0, z as f32 + side as f32 / 2.0);
    let bend_angle = TAU * unit(mix(h ^ 5), 0);
    let bend = BEND * unit(mix(h ^ 5), 24) * (length as f32 / 92.0).sqrt();
    let axis = |v: f32| {
        let t = (v / length as f32).clamp(0.0, 1.0);
        (
            cx + bend * t * t * bend_angle.cos(),
            cz + bend * t * t * bend_angle.sin(),
        )
    };
    let at = |v: i32| top + dir * v;
    // the trunk, flared out by a ring at its root on the big trees
    let flare = if side >= 2 { length / 6 } else { 0 };
    for v in 0..=length {
        let (ax, az) = axis(v as f32);
        let (x0, z0) = (
            (ax - side as f32 / 2.0).round() as i32,
            (az - side as f32 / 2.0).round() as i32,
        );
        let ring = if v < flare { 1 } else { 0 };
        for a in -ring..side + ring {
            for b in -ring..side + ring {
                let corner = (a < 0 || a >= side) && (b < 0 || b >= side);
                if !corner {
                    planter.put(x0 + a, at(v), z0 + b, LOG, log);
                }
            }
        }
    }
    // the buttress roots along the ground
    for f in 0..spec.fins {
        let k = mix(h ^ (0x200 + f));
        let angle = (f as f32 + 0.6 * unit(k, 0)) * TAU / spec.fins as f32;
        let long = lerp(spec.fin_length, unit(k, 24));
        let high = spec.fin_high * length as f32 * (0.7 + 0.3 * unit(mix(k), 0));
        let (ux, uz) = (angle.cos(), angle.sin());
        let mut s = side as f32 / 2.0;
        while s < long {
            let rise = (high * (1.0 - s / long).powf(1.6)).max(1.0).round() as i32;
            let (px, pz) = (cx + s * ux, cz + s * uz);
            let thick: &[f32] = if s < long / 3.0 { &[0.0, 0.7] } else { &[0.0] };
            for &o in thick {
                let (fx, fz) = ((px - uz * o).floor() as i32, (pz + ux * o).floor() as i32);
                let g = ground(fx, fz);
                let run = if spec.hanging {
                    (g - rise, g - 1)
                } else {
                    (g + 1, g + rise)
                };
                planter.put_run(fx, fz, run, LOG, log);
            }
            s += 0.5;
        }
    }
    // the crown's lumps, each `(x, y, z, radius, half height)`, round the trunk's end and at the
    // limbs' ends
    let crown = spec.crown;
    let mut lumps: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
    let (ex, ez) = axis(length as f32);
    let lump = |k: u64, centre: (f32, f32, f32), crown: f32, first: bool| {
        let (out, around, radius) = if first {
            (0.0, 0.0, FIRST_LUMP * crown)
        } else {
            (
                LUMP_OUT * crown * unit(k, 0).sqrt(),
                TAU * unit(k, 24),
                crown * lerp(LUMP_RADIUS, unit(mix(k), 0)),
            )
        };
        let high = (radius * FLAT).max(1.5);
        let v = crown * FLAT * (unit(mix(k), 24) * 0.4 - 0.1 - DOME * out / (LUMP_OUT * crown));
        (
            centre.0 + out * around.cos(),
            centre.1 + dir as f32 * v,
            centre.2 + out * around.sin(),
            radius,
            high,
        )
    };
    let end = (ex, at(length) as f32 + 0.5, ez);
    for l in 0..spec.lumps {
        lumps.push(lump(mix(h ^ (0x100 + l)), end, crown, l == 0));
    }
    // the limbs, out and down from the lower half of the trunk, each with lumps at its end
    for l in 0..spec.limbs {
        let k = mix(h ^ (0x300 + l));
        let angle = (l as f32 + 0.7 * unit(k, 0)) * TAU / spec.limbs as f32;
        let from = (length as f32 * (0.5 + 0.25 * unit(k, 24))) as i32;
        let long = crown * lerp(LIMB_LENGTH, unit(mix(k), 0));
        let (fx, fz) = axis(from as f32);
        let (ux, uz) = (angle.cos(), angle.sin());
        let mut s = 0.0;
        let mut tip = (fx, at(from) as f32, fz);
        while s <= long {
            let (px, pz) = (fx + s * ux, fz + s * uz);
            let y = at(from) + dir * (s * 0.6).round() as i32;
            for a in 0..2 {
                for b in 0..2 {
                    planter.put(
                        (px - 0.5).floor() as i32 + a,
                        y,
                        (pz - 0.5).floor() as i32 + b,
                        LOG,
                        log,
                    );
                }
            }
            tip = (px, y as f32 + 0.5, pz);
            s += 0.4;
        }
        let small = crown * 0.6;
        for m in 0..4 {
            lumps.push(lump(mix(k ^ (0x10 + m)), tip, small, m == 0));
        }
    }
    let leaf_cells = voxelise(key, &lumps);
    let trunk_columns: Vec<(i32, i32)> = roots.iter().map(|c| (c.0, c.1)).collect();
    for (&(lx, lz), runs) in &leaf_cells {
        for &(lo, hi) in runs {
            planter.put_run(lx, lz, (lo, hi), LEAF, leaves);
        }
        let lowest = runs.first().expect("a run").0;
        let highest = runs.last().expect("a run").1;
        let near_trunk = trunk_columns
            .iter()
            .any(|&(tx, tz)| (tx - lx).abs() <= 1 && (tz - lz).abs() <= 1);
        let k = hash(key, HANGER_SALT, lx, top, lz);
        if near_trunk {
            continue;
        }
        if k.is_multiple_of(spec.fruit_one_in) {
            planter.put(lx, lowest - 1, lz, HANGER, Material::LanternFruit);
        } else if spec.hanging
            && spec.class != Class::Small
            && (k >> 8).is_multiple_of(LIANA_ONE_IN)
        {
            // from the ground down to the canopy, or short of it
            let g = ground(lx, lz);
            let short = ((g - highest) as f32 * 0.4 * unit(k, 24)) as i32;
            let low = highest + 1 + short;
            if g - 1 - low >= 2 {
                planter.put_run(lx, lz, (low, g - 1), HANGER, Material::Liana);
            }
        }
    }
    Tree {
        class: spec.class,
        x,
        z,
        side,
        ground: top,
        end: at(length),
        crown,
        hanging: spec.hanging,
    }
}

/// The log and leaves of a tree: mostly umbral, some jungle logs, jungle leaves and leaves.
fn materials(h: u64) -> (Material, Material) {
    let k = mix(h ^ 0x0BAD);
    let log = if k.is_multiple_of(7) {
        Material::JungleLog
    } else {
        Material::UmbralLog
    };
    let leaves = match (k >> 8) % 100 {
        0..=69 => Material::UmbralLeaves,
        70..=87 => Material::JungleLeaves,
        _ => Material::Leaves,
    };
    (log, leaves)
}

/// The cells of the lumps, ragged at their rims, as the runs of each column from the bottom up.
fn voxelise(
    key: u64,
    lumps: &[(f32, f32, f32, f32, f32)],
) -> BTreeMap<(i32, i32), Vec<(i32, i32)>> {
    let (mut x0, mut x1, mut y0, mut y1, mut z0, mut z1) =
        (i32::MAX, i32::MIN, i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for &(lx, ly, lz, radius, high) in lumps {
        x0 = x0.min((lx - radius).floor() as i32);
        x1 = x1.max((lx + radius).ceil() as i32);
        y0 = y0.min((ly - high).floor() as i32);
        y1 = y1.max((ly + high).ceil() as i32);
        z0 = z0.min((lz - radius).floor() as i32);
        z1 = z1.max((lz + radius).ceil() as i32);
    }
    let (deep, tall) = ((z1 - z0 + 1) as usize, (y1 - y0 + 1) as usize);
    let mut leaves = vec![false; (x1 - x0 + 1) as usize * deep * tall];
    let at = |x: i32, y: i32, z: i32| {
        ((x - x0) as usize * deep + (z - z0) as usize) * tall + (y - y0) as usize
    };
    for &(lx, ly, lz, radius, high) in lumps {
        for x in (lx - radius).floor() as i32..=(lx + radius).ceil() as i32 {
            let ex = x as f32 + 0.5 - lx;
            for z in (lz - radius).floor() as i32..=(lz + radius).ceil() as i32 {
                let ez = z as f32 + 0.5 - lz;
                let across = (ex * ex + ez * ez) / (radius * radius);
                if across > 1.0 {
                    continue;
                }
                for y in (ly - high).floor() as i32..=(ly + high).ceil() as i32 {
                    let ey = y as f32 + 0.5 - ly;
                    let e = across + (ey / high).powi(2);
                    let cell = at(x, y, z);
                    if leaves[cell]
                        || e > 1.0
                        || e > RIM && hash(key, LEAF_SALT, x, y, z).is_multiple_of(RAGGED_ONE_IN)
                    {
                        continue;
                    }
                    leaves[cell] = true;
                }
            }
        }
    }
    let mut columns: BTreeMap<(i32, i32), Vec<(i32, i32)>> = BTreeMap::new();
    for x in x0..=x1 {
        for z in z0..=z1 {
            let mut run: Option<(i32, i32)> = None;
            for y in y0..=y1 + 1 {
                let leaf = y <= y1 && leaves[at(x, y, z)];
                match (&mut run, leaf) {
                    (Some(r), true) => r.1 = y,
                    (None, true) => run = Some((y, y)),
                    (Some(r), false) => {
                        columns.entry((x, z)).or_default().push(*r);
                        run = None;
                    }
                    (None, false) => {}
                }
            }
        }
    }
    columns
}
