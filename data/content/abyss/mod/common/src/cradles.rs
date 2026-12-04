//! The cradles: under each gallery's mouth, where its ledge stood, a bowl of roots and soil
//! hugging the wall (`docs/design/abyss-depths.md`, 2).
//!
//! Its top is a block under the gallery's floor; its plan a half-ellipse out of the wall, 7 to 10
//! along it either side of the ray of the mouth (where the gallery enters the rock) and 6 to 9
//! out of it (`u` across the ray, `v` in from
//! the wall's radius at its top, `e = (u / a)² + (max(v, 0) / b)²`), its depth `1 + 5 sqrt(1 -
//! e)`, 6 at the wall; a shell of roots under grass and dirt, a rim of roots a block high round
//! its edge, a small oak or a patch of glowcaps on it, and lianas under it. It runs into the
//! wall's skin, which holds it, and fills the steps of the beds under its top. Its cells are planted in `Shape::new` with the floor's trees.

use std::collections::BTreeSet;

use crate::lagoon::{HANGER, LEAF, LOG, SOIL};
use crate::leaning::Planter;
use crate::site::{draw, mix};
use crate::wall::WallAngle;
use crate::woods::bare_cell;
use crate::{centre_polar, column, wall_radius, Cell, Material, Shape, SKIN};

/// A cradle: the gallery it holds the mouth of, the column on the wall at the mouth's ray and
/// the y of its top, the mouth's ray, how far it reaches along the wall either side of the ray
/// and out of it, and whether a tree grows on it (or glowcaps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cradle {
    pub gallery: usize,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub angle: f32,
    pub along: f32,
    pub out: f32,
    pub tree: bool,
}

/// How far along the wall and out of it, at least and at most; its depth at the wall and at its
/// edge; how wide its rim is.
const ALONG: (f32, f32) = (7.0, 10.0);
const OUT: (f32, f32) = (6.0, 9.0);
const DEEPEST: f32 = 6.0;
const SHALLOWEST: f32 = 1.0;
const RIM: f32 = 1.5;
/// The small oak: its trunk and its leaves' radius, at least and at most; where it stands, as
/// shares of `along` and `out`; the glowcaps within `PATCH` of that point, one cell in two.
const TRUNK: (u64, u64) = (3, 5);
const LEAVES: (u64, u64) = (2, 3);
const TREE_AT: (f32, f32) = (0.4, 0.5);
const PATCH: f32 = 2.5;
/// A liana under one in `LIANA_ONE_IN` of its columns in front of the wall, 3 to 10 long, a
/// block short of what is under it.
const LIANA_ONE_IN: u64 = 3;
const LIANA: (u64, u64) = (3, 10);
/// The first number drawn for the cradles, clear of the leaning trees' (to 70 200) and the
/// nests' (from 90 000).
const DRAWS: u64 = 80_000;

impl Cradle {
    /// The lowest y of its cells, its lianas left out.
    pub(crate) fn lowest(&self) -> i32 {
        self.y + 1 - DEEPEST as i32
    }
}

/// The cradles of the shape, in the order of the galleries.
pub fn cradles(shape: &Shape) -> &[Cradle] {
    &shape.cradles
}

/// The cradles of `shape`, whose plan of the ledges and galleries, needles, rivers and traces
/// are planned, over the engine's ground `ground`; their cells planted in `planter`.
pub(crate) fn plan(
    shape: &Shape,
    ground: &dyn Fn(i32, i32) -> i32,
    planter: &mut Planter,
) -> Vec<Cradle> {
    let site = &shape.site;
    let mut cradles = Vec::new();
    for (n, plan) in shape.plan.ledges.iter().enumerate() {
        let h = draw(site, DRAWS + n as u64);
        let unit = |shift: u32| (h >> shift & 0xFFFF) as f32 / 65536.0;
        let (a, b) = (
            ALONG.0 + unit(0) * (ALONG.1 - ALONG.0),
            OUT.0 + unit(16) * (OUT.1 - OUT.0),
        );
        let (mx, mz) = shape.plan.galleries[n].mouth;
        let angle = (mz - site.z as f32).atan2(mx - site.x as f32);
        let top = plan.ledge.top - 1;
        let (c, s) = (angle.cos(), angle.sin());
        let wall = wall_radius(shape, top, angle);
        let (x, z) = (
            site.x + (wall * c).round() as i32,
            site.z + (wall * s).round() as i32,
        );
        let mut cradle = Cradle {
            gallery: n,
            x,
            y: top,
            z,
            angle,
            along: a,
            out: b,
            tree: (h >> 32).is_multiple_of(2),
        };
        // the bowl, column by column: its grass, and the bottom of the columns in front of the
        // wall
        let rim = (1.0 - RIM / a.min(b)).powi(2);
        let mut grass = BTreeSet::new();
        let mut bottoms = Vec::new();
        let span = (a + b) as i32 + SKIN + 12;
        for x in x - span..=x + span {
            for z in z - span..=z + span {
                let (r, column_angle) = centre_polar(site, x, z);
                let (dx, dz) = ((x - site.x) as f32, (z - site.z) as f32);
                let (along, u) = (dx * c + dz * s, dz * c - dx * s);
                // in from the wall at its top; and out of its skin at every row of the bowl,
                // where the beds step back under the top (the bowl fills the step)
                let at = WallAngle::new(shape, column_angle);
                let v = at.radius(shape, top) - r;
                let deepest = (top + 1 - DEEPEST as i32..=top)
                    .map(|y| at.radius(shape, y))
                    .fold(f32::NEG_INFINITY, f32::max);
                if along <= 0.0 || deepest - r < -SKIN as f32 {
                    continue;
                }
                let e = (u / a).powi(2) + (v.max(0.0) / b).powi(2);
                if e > 1.0 {
                    continue;
                }
                let depth = (SHALLOWEST + (DEEPEST - SHALLOWEST) * (1.0 - e).sqrt()).round() as i32;
                let edge = e >= rim;
                for y in top - depth + 1..=top {
                    let material = if y == top && !edge {
                        grass.insert((x, z));
                        Material::Grass
                    } else if y == top - depth + 1 || edge {
                        Material::Root
                    } else {
                        Material::Dirt
                    };
                    planter.put(x, y, z, SOIL, material);
                }
                if edge && v > 0.0 {
                    planter.put(x, top + 1, z, SOIL, Material::Root);
                }
                if v > 1.0 {
                    bottoms.push((x, z, top - depth + 1));
                }
            }
        }
        // a small oak, or glowcaps, to one side of the mouth
        let side = if (h >> 33).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let (u, v) = (side * TREE_AT.0 * a, TREE_AT.1 * b);
        let (px, pz) = (
            site.x as f32 + (wall - v) * c - u * s,
            site.z as f32 + (wall - v) * s + u * c,
        );
        let (tx, tz) = (px.floor() as i32, pz.floor() as i32);
        cradle.tree = cradle.tree && grass.contains(&(tx, tz));
        if cradle.tree {
            let k = mix(h);
            let trunk = (TRUNK.0 + k % (TRUNK.1 - TRUNK.0 + 1)) as i32;
            let leaves = (LEAVES.0 + (k >> 8) % (LEAVES.1 - LEAVES.0 + 1)) as i32;
            for y in top + 1..=top + trunk {
                planter.put(tx, y, tz, LOG, Material::OakLog);
            }
            let crown = top + trunk;
            for x in tx - leaves..=tx + leaves {
                for z in tz - leaves..=tz + leaves {
                    for y in crown - 1..=crown + leaves {
                        let d = (x - tx).pow(2) + (z - tz).pow(2) + (y - crown).pow(2);
                        if d <= leaves * leaves + 1 {
                            planter.put(x, y, z, LEAF, Material::OakLeaves);
                        }
                    }
                }
            }
        } else {
            for &(x, z) in &grass {
                let near = (x as f32 + 0.5 - px).hypot(z as f32 + 0.5 - pz) <= PATCH;
                if near
                    && mix(h ^ mix(u64::from(x as u32) << 32 | u64::from(z as u32)))
                        .is_multiple_of(2)
                {
                    planter.put(x, top + 1, z, HANGER, Material::Glowcap);
                }
            }
        }
        // the lianas under it, in the shaft's air
        for (x, z, bottom) in bottoms {
            let l = mix(h ^ 0x4C49_414E ^ mix(u64::from(x as u32) << 32 | u64::from(z as u32)));
            if !l.is_multiple_of(LIANA_ONE_IN) {
                continue;
            }
            let long = (LIANA.0 + (l >> 8) % (LIANA.1 - LIANA.0 + 1)) as i32;
            let c = column(shape, x, z, ground(x, z));
            let air = |y: i32| bare_cell(&c, y) == Cell::Air;
            for y in (bottom - long..bottom).rev() {
                if !air(y) || !air(y - 1) {
                    break;
                }
                planter.put(x, y, z, HANGER, Material::Liana);
            }
        }
        cradles.push(cradle);
    }
    cradles
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use crate::leaning::span_at;
    use crate::*;
    use {Cell::*, Material::*};

    #[test]
    fn a_cradle_of_roots_holds_each_gallery_s_mouth() {
        for site in SITES {
            let shape = Shape::new(site, &|_, _| TEST_GROUND);
            let all = cradles(&shape);
            assert_eq!(all.len(), 12, "{site:?}");
            assert!(Shape::for_life(site, &|_, _| TEST_GROUND)
                .cradles
                .is_empty());
            let (mut trees, mut glowcaps, mut lianas) = (0, 0, 0);
            for c in all {
                let what = format!("{site:?}: {c:?}");
                assert!((7.0..=10.0).contains(&c.along) && (6.0..=9.0).contains(&c.out));
                let (cos, sin) = (c.angle.cos(), c.angle.sin());
                let wall = wall_radius(&shape, c.y, c.angle);
                // halfway out on the ray: grass on its soil, the shaft's air or a plant over it
                let t = wall - c.out / 2.0;
                let (x, z) = ((t * cos).round() as i32, (t * sin).round() as i32);
                let col = column(&shape, x, z, TEST_GROUND);
                assert_eq!(col.cell(c.y), Put(Grass), "{what}");
                assert!(matches!(col.cell(c.y - 1), Put(Dirt | Root)), "{what}");
                assert!(
                    matches!(col.cell(c.y + 1), Air | Put(Glowcap | OakLog)),
                    "{what}: {:?}",
                    col.cell(c.y + 1)
                );
                // its soil, and what grows and hangs on it
                let span = (c.along + c.out) as i32 + 6;
                let mut cells: HashMap<(i32, i32, i32), Cell> = HashMap::new();
                let mut soil = Vec::new();
                for x in c.x - span..=c.x + span {
                    for z in c.z - span..=c.z + span {
                        let col = column(&shape, x, z, TEST_GROUND);
                        for y in c.y - 12..=c.y + 8 {
                            let here = col.cell(y);
                            cells.insert((x, y, z), here);
                            if span_at(col.garden, y).is_none() {
                                continue;
                            }
                            match here {
                                Put(Root | Dirt | Grass) => soil.push((x, y, z)),
                                Put(OakLog) => trees += 1,
                                Put(Glowcap) => glowcaps += 1,
                                Put(Liana) => {
                                    lianas += 1;
                                    assert!(
                                        matches!(col.cell(y - 1), Air | Put(Liana)),
                                        "{what}: a liana at ({x}, {y}, {z}) on {:?}",
                                        col.cell(y - 1)
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                }
                // every cell of its soil is held by the wall: joined to its rock through the
                // soil, face to face
                let sides = |(x, y, z): (i32, i32, i32)| {
                    [
                        (1, 0, 0),
                        (-1, 0, 0),
                        (0, 1, 0),
                        (0, -1, 0),
                        (0, 0, 1),
                        (0, 0, -1),
                    ]
                    .map(|(dx, dy, dz)| (x + dx, y + dy, z + dz))
                };
                let rock = |p| {
                    matches!(
                        cells.get(&p),
                        Some(Face(_) | Keep | Dam | Put(Stone(_) | Moss | Rootstone))
                    )
                };
                let mut held: HashSet<(i32, i32, i32)> = soil
                    .iter()
                    .copied()
                    .filter(|&p| sides(p).into_iter().any(rock))
                    .collect();
                let mut queue: Vec<_> = held.iter().copied().collect();
                let all: HashSet<_> = soil.iter().copied().collect();
                while let Some(p) = queue.pop() {
                    for q in sides(p) {
                        if all.contains(&q) && held.insert(q) {
                            queue.push(q);
                        }
                    }
                }
                let loose: Vec<_> = soil.iter().filter(|p| !held.contains(p)).collect();
                assert!(loose.is_empty(), "{what}: loose soil {loose:?}");
                let soil = soil.len();
                assert!(soil >= 150, "{what}: {soil} cells of soil");
            }
            assert!(
                trees > 0 && glowcaps > 0 && lianas >= 12,
                "{site:?}: {trees} logs, {glowcaps} glowcaps, {lianas} lianas"
            );
        }
    }
}
