//! The Lagoon's bodies of water (its pools, its channels, the plunge pool): the floor's wet
//! columns that no needle's rock or basin hides, joined side by side, each with how far its
//! columns lie from its shore. Every body big enough gets an eye down into the caves (`plan`).

use std::collections::VecDeque;
use std::f32::consts::TAU;

use crate::lagoon::{floor_ground, TALUS_Y};
use crate::{centre_polar, wall_radius, Shape, REACH, WATER_TOP};

/// A body of water: its columns' count, and its columns with their distance from the shore (to
/// the nearest dry column, in blocks, about), the farthest first.
#[derive(Clone, Debug)]
pub(crate) struct Body {
    pub(crate) cells: usize,
    pub(crate) inner: Vec<(i32, i32, f32)>,
}

/// How many angles round the wall's radius is looked up at.
const ANGLES: usize = 1440;
/// The chamfer distance's steps, side and diagonal, in tenths of a block.
const SIDE: u16 = 10;
const DIAGONAL: u16 = 14;

/// The bodies of the Lagoon's water of the shape planned so far (no eye yet), the biggest first.
pub(crate) fn bodies(shape: &Shape) -> Vec<Body> {
    let site = shape.site;
    let walls: Vec<f32> = (0..ANGLES)
        .map(|k| wall_radius(shape, TALUS_Y, k as f32 / ANGLES as f32 * TAU - TAU / 2.0))
        .collect();
    let side = 2 * REACH + 1;
    let (x0, z0) = (site.x - REACH, site.z - REACH);
    let index = |i: i32, j: i32| (i * side + j) as usize;
    let mut wet = vec![false; (side * side) as usize];
    for i in 0..side {
        for j in 0..side {
            let (x, z) = (x0 + i, z0 + j);
            let (r, angle) = centre_polar(&site, x, z);
            let k = (((angle + TAU / 2.0) / TAU * ANGLES as f32) as usize).min(ANGLES - 1);
            if r < walls[k] - 2.0 && floor_ground(shape, x, z) < WATER_TOP {
                wet[index(i, j)] = true;
            }
        }
    }
    // the needles' rock and the basins' over the water hide it: not of a body
    for p in &shape.needles.plans {
        let (ax, az) = p.axis(WATER_TOP);
        let most = p.most(WATER_TOP).ceil() as i32 + 1;
        let (ci, cj) = (ax.floor() as i32 - x0, az.floor() as i32 - z0);
        for i in (ci - most).max(0)..=(ci + most).min(side - 1) {
            for j in (cj - most).max(0)..=(cj + most).min(side - 1) {
                let n = index(i, j);
                if wet[n]
                    && crate::needles::solid(&shape.needles, shape, p, x0 + i, WATER_TOP, z0 + j)
                {
                    wet[n] = false;
                }
            }
        }
    }
    for i in 0..side {
        for j in 0..side {
            let n = index(i, j);
            let at = ((x0 + i) as f32 + 0.5, (z0 + j) as f32 + 0.5);
            if wet[n] && crate::basins::near(shape, at, (WATER_TOP, WATER_TOP), 0.0) {
                wet[n] = false;
            }
        }
    }
    // the distance to the shore: two passes of a chamfer
    let mut far = vec![0u16; wet.len()];
    for (n, w) in wet.iter().enumerate() {
        far[n] = if *w { u16::MAX / 2 } else { 0 };
    }
    let near = |far: &[u16], i: i32, j: i32| -> u16 {
        if (0..side).contains(&i) && (0..side).contains(&j) {
            far[index(i, j)]
        } else {
            0
        }
    };
    for i in 0..side {
        for j in 0..side {
            let n = index(i, j);
            if far[n] == 0 {
                continue;
            }
            let best = [
                near(&far, i - 1, j) + SIDE,
                near(&far, i, j - 1) + SIDE,
                near(&far, i - 1, j - 1) + DIAGONAL,
                near(&far, i - 1, j + 1) + DIAGONAL,
            ]
            .into_iter()
            .fold(far[n], u16::min);
            far[n] = best;
        }
    }
    for i in (0..side).rev() {
        for j in (0..side).rev() {
            let n = index(i, j);
            if far[n] == 0 {
                continue;
            }
            let best = [
                near(&far, i + 1, j) + SIDE,
                near(&far, i, j + 1) + SIDE,
                near(&far, i + 1, j + 1) + DIAGONAL,
                near(&far, i + 1, j - 1) + DIAGONAL,
            ]
            .into_iter()
            .fold(far[n], u16::min);
            far[n] = best;
        }
    }
    // the bodies: wet columns joined along x or z, as the water flows
    let mut seen = vec![false; wet.len()];
    let mut bodies = Vec::new();
    let mut queue = VecDeque::new();
    for i in 0..side {
        for j in 0..side {
            let n = index(i, j);
            if !wet[n] || seen[n] {
                continue;
            }
            seen[n] = true;
            queue.push_back((i, j));
            let mut inner = Vec::new();
            while let Some((i, j)) = queue.pop_front() {
                inner.push((
                    x0 + i,
                    z0 + j,
                    f32::from(far[index(i, j)]) / f32::from(SIDE),
                ));
                for (a, b) in [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)] {
                    if !(0..side).contains(&a) || !(0..side).contains(&b) {
                        continue;
                    }
                    let m = index(a, b);
                    if wet[m] && !seen[m] {
                        seen[m] = true;
                        queue.push_back((a, b));
                    }
                }
            }
            inner.sort_by(|a, b| b.2.total_cmp(&a.2).then((a.0, a.1).cmp(&(b.0, b.1))));
            bodies.push(Body {
                cells: inner.len(),
                inner,
            });
        }
    }
    bodies.sort_by(|a, b| b.cells.cmp(&a.cells).then(a.inner[0].0.cmp(&b.inner[0].0)));
    bodies
}
