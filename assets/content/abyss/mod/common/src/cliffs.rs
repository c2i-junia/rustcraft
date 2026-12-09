//! The cliff trees of the Green Deep: trees growing out of the wall under the Veil, their trunk
//! leaving the rock level, then turning up into a crown, lianas under it.
//!
//! `CLIFF_TREES` are drawn by rejection over the wall, at heights in `HEIGHTS`, each from the
//! wall's face at its angle and height (`wall_radius`): a trunk of oak logs `OUT` out of the face
//! (from inside the rock, where none is put: it comes out of it), rising a block over its first
//! half, then `UP` straight up to a crown of the floor's kinds, broad oak or jungle, `CROWN`
//! wide. A tree keeps clear of the needles and their terraces, the islands, the rivers' curtains,
//! the basins, the cradles at the galleries' mouths, the roots and the other cliff trees, and its
//! crown stays under the Veil. Its cells are planted in `Shape::new` with the floor's trees (the
//! garden), put in the shaft's air only.

use std::f32::consts::TAU;

use crate::gardens::{clear_of_cradles, near_terrace};
use crate::lagoon::{self, FloorTree, TreeKind, LOG};
use crate::leaning::Planter;
use crate::rivers::SPILL;
use crate::site::{draw, mix};
use crate::{floor_ground, wall_radius, Material, Shape, Site, VEIL_BOTTOM, WATER_TOP};

/// How many cliff trees a site draws at most, out of how many tries.
const CLIFF_TREES: usize = 150;
const TRIES: u64 = 1500;
/// The rows of their roots in the wall.
const HEIGHTS: (f32, f32) = (-232.0, -100.0);
/// How far their trunk goes out of the face, then up, and their crown's radius.
const OUT: (f32, f32) = (3.0, 6.0);
const UP: (f32, f32) = (3.0, 7.0);
const CROWN: (f32, f32) = (3.5, 5.5);
/// How far apart two of their elbows are at least (across and up), and how far their crown
/// keeps from the needles,
/// the curtains, the basins and the roots.
const APART: f32 = 12.0;
const CLEAR: f32 = 2.0;
/// How many rows over the crown's top stay under the Veil's underside.
const UNDER_VEIL: i32 = 3;
/// The draws of the cliff trees.
const DRAWS: u64 = 7 << 32;

/// A number in `[lo, hi)` from the draw `n` of the site.
fn between(site: &Site, n: u64, (lo, hi): (f32, f32)) -> f32 {
    let u = (draw(site, DRAWS + n) >> 40) as f32 / (1u64 << 24) as f32;
    lo + u * (hi - lo)
}

/// Plants the cliff trees of `shape`, whose needles, islands, terraces, rivers, basins, cradles
/// and roots are planned, in `planter`.
pub(crate) fn plant(shape: &Shape, planter: &mut Planter) {
    let site = &shape.site;
    let mut placed: Vec<(f32, f32, i32)> = Vec::new();
    for t in 0..TRIES {
        if placed.len() >= CLIFF_TREES {
            break;
        }
        let n = t * 8;
        let angle = between(site, n, (0.0, TAU));
        let y = between(site, n + 1, HEIGHTS).round() as i32;
        let out = between(site, n + 2, OUT);
        let up = between(site, n + 3, UP).round() as i32;
        let crown = between(site, n + 4, CROWN);
        let kind = if draw(site, DRAWS + n + 5).is_multiple_of(3) {
            TreeKind::Jungle
        } else {
            TreeKind::BroadOak
        };
        let face = wall_radius(shape, y, angle);
        let (cos, sin) = (angle.cos(), angle.sin());
        let at = |r: f32| (site.x as f32 + r * cos + 0.5, site.z as f32 + r * sin + 0.5);
        // the trunk's foot in the rock, its elbow out of the face, the crown over the elbow
        let foot = at(face + 1.5);
        let elbow = at(face - out);
        let top = y + 1 + up;
        let highest = top + crown.ceil() as i32 + 2;
        let lowest = y - 12;
        if highest >= VEIL_BOTTOM - UNDER_VEIL
            || y <= floor_ground(shape, elbow.0 as i32, elbow.1 as i32).max(WATER_TOP) + 4
            || placed
                .iter()
                .any(|&(x, z, py)| (x - elbow.0).hypot(z - elbow.1).hypot((py - y) as f32) < APART)
        {
            continue;
        }
        // the face must hold the trunk: no room at the elbow's height is the rock's
        if wall_radius(shape, top, angle) < face - out + 1.0
            || wall_radius(shape, y + 1, angle) < face - out + 1.0
        {
            continue;
        }
        let reach = crown + 1.0 + CLEAR;
        let disc: Vec<(f32, f32)> = (0..12)
            .map(|k| k as f32 * TAU / 12.0)
            .map(|a| (elbow.0 + reach * a.cos(), elbow.1 + reach * a.sin()))
            .chain([elbow, foot])
            .collect();
        let near_needle = shape.needles.plans.iter().any(|p| {
            disc.iter().any(|&(x, z)| {
                (lowest..=highest.min(p.top())).step_by(3).any(|yy| {
                    let (ax, az) = p.axis(yy);
                    (x - ax).hypot(z - az) < p.most(yy) + CLEAR
                })
            }) || near_terrace(p, elbow, (lowest, highest), reach)
        });
        let near_curtain = shape.rivers.plans.iter().any(|p| {
            let (curtain, a) = (p.river.curtain, p.river.angle);
            let (cx, cz) = (
                site.x as f32 + curtain * a.cos(),
                site.z as f32 + curtain * a.sin(),
            );
            (elbow.0 - cx).hypot(elbow.1 - cz) < reach + p.half + SPILL + 3.0
        });
        let near_basin = crate::basins::near(shape, elbow, (lowest, highest), reach);
        let near_root = disc.iter().any(|&(x, z)| {
            let (x, z) = (x.floor() as i32, z.floor() as i32);
            (lowest..=highest).any(|yy| crate::roots::holds(shape, x, yy, z))
        }) || crate::roots::near_aerial(shape, elbow, reach);
        if near_needle
            || near_curtain
            || near_basin
            || near_root
            || !clear_of_cradles(shape, &disc, (lowest, highest), 0.0)
        {
            continue;
        }
        // the trunk out of the face, a block a step, rising a block over its first half
        let steps = (face + 1.5 - (face - out)).ceil() as i32;
        for s in 0..=steps {
            let r = face + 1.5 - s as f32 * (1.5 + out) / steps as f32;
            let (x, z) = at(r);
            let rise = i32::from(2 * s > steps);
            planter.put(
                x.floor() as i32,
                y + rise,
                z.floor() as i32,
                LOG,
                Material::OakLog,
            );
        }
        let (ex, ez) = (elbow.0.floor() as i32, elbow.1.floor() as i32);
        let tree = FloorTree {
            kind,
            x: ex,
            z: ez,
            base: y + 2,
            trunk: up,
            crown,
        };
        let under = |x: i32, z: i32, _| floor_ground(shape, x, z).max(WATER_TOP);
        lagoon::plant(
            shape,
            &tree,
            &[(ex, ez, y + 1)],
            mix(draw(site, DRAWS + n + 6)),
            &under,
            planter,
        );
        placed.push((elbow.0, elbow.1, y));
    }
}

#[cfg(test)]
mod tests {
    use crate::*;
    use {Cell::*, Material::*};

    #[test]
    fn cliff_trees_grow_out_of_the_wall_under_the_veil() {
        // oak logs in the shaft's air a few blocks off the wall under the Veil, by the dozen, a
        // crown of leaves over each
        let shape = tested();
        let (mut logs, mut columns) = (0, 0);
        for k in 0..720 {
            let angle = k as f32 * std::f32::consts::TAU / 720.0;
            let mut found = false;
            for y in (-232..-100).step_by(2) {
                let rw = wall_radius(shape, y, angle);
                for d in 1..=6 {
                    let t = rw - d as f32;
                    let (x, z) = (
                        (t * angle.cos()).floor() as i32,
                        (t * angle.sin()).floor() as i32,
                    );
                    let c = column(shape, x, z, TEST_GROUND);
                    if c.cell(y) == Put(OakLog)
                        && c.needles.is_empty()
                        && crate::lagoon::floor_ground(shape, x, z) < y - 4
                    {
                        logs += 1;
                        found = true;
                        assert!(y < VEIL_BOTTOM, "({x}, {y}, {z})");
                    }
                }
            }
            columns += usize::from(found);
        }
        println!("{logs} logs of cliff trees on {columns} of 720 angles");
        assert!(columns >= 40, "{columns}");
    }
}
