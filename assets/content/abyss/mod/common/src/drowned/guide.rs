//! The waymarks' plan: which way each form of the caves leads on to the door. The forms that
//! carve cells together (or a cell apart) are joined, and the shortest way from each to the dry
//! passage is found over them (a swim under water counted longer than one along an air); each
//! form then gets its way on (`Guide`): a line across its ceiling and floor, toward a form some
//! blocks on along that way, on which the cells (`Guide::marks`) lay a line of light with an
//! arrow's head every few blocks, pointing on.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::{bead_spans, blob_spans, path_spans, DrownedPlan, Form, Prim, Span, Zone};
use crate::Site;

/// How many blocks of a way between two arrows' heads, how far across a head reaches, how thick
/// its strokes are (from their middle line), and the line's (the arrows' shaft, unbroken: a
/// thread to follow where the water's haze hides the heads).
const PERIOD: f32 = 8.0;
const ARMS: f32 = 2.7;
const THICK: f32 = 0.75;
const LINE: f32 = 0.6;
/// How far on along its way a form's line points: a form at least so far (along x and z).
const AHEAD: f32 = 7.0;
/// A step of a swim with no air over it counts this many times its length.
const UNDER: f32 = 1.6;

/// A form's way on: its line through the point `q` (along x and z) in the direction `u` (the way
/// back: the door is toward `-u`), and the length of the way on from `q` to the passage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Guide {
    q: [f32; 2],
    u: [f32; 2],
    base: f32,
}

impl Guide {
    /// How far on the door is from the cell `(x, z)` along the line, and how far across it.
    fn local(&self, x: i32, z: i32) -> (f32, f32) {
        let (dx, dz) = (x as f32 + 0.5 - self.q[0], z as f32 + 0.5 - self.q[1]);
        (
            self.base + dx * self.u[0] + dz * self.u[1],
            dx * self.u[1] - dz * self.u[0],
        )
    }

    /// Whether the cell `(x, z)` of a ceiling or a floor is on the line or on an arrow's head
    /// (a `>` every `PERIOD` along it, its tip toward the door).
    pub(crate) fn marks(&self, x: i32, z: i32) -> bool {
        let (along, across) = self.local(x, z);
        if across.abs() < LINE {
            return true;
        }
        if across.abs() > ARMS {
            return false;
        }
        let behind = (along - across.abs()).rem_euclid(PERIOD);
        behind < THICK || behind > PERIOD - THICK
    }

    /// The length of the way on from its line's point to the passage.
    pub(crate) fn base(&self) -> f32 {
        self.base
    }

    /// The way on along x and z.
    #[cfg(test)]
    pub(crate) fn on(&self) -> [f32; 2] {
        [-self.u[0], -self.u[1]]
    }
}

/// A form's centre, and how far its carved cells reach from it along x and z, and down and up.
fn reach(prim: &Prim) -> Option<([f32; 3], f32, f32, f32)> {
    match &prim.form {
        Form::Blob(b) => Some((
            b.c,
            b.r * (1.0 + super::plan::WOBBLE_MOST),
            b.down.min(b.c[1] - b.floor + b.bumps),
            b.up.min(b.cap - b.c[1]),
        )),
        Form::Bead { c, r } => Some((*c, *r, *r, *r)),
        Form::Path(_) => None,
    }
}

/// The carved span of the form in the column `(x, z)`.
fn carved(site: &Site, prim: &Prim, x: f32, z: f32) -> Option<Span> {
    let spans = match &prim.form {
        Form::Blob(b) => blob_spans(site, b, x, z),
        Form::Bead { c, r } => bead_spans(*c, *r, x, z),
        Form::Path(p) => path_spans(p, x, z),
    }?;
    (spans[0].0 <= spans[0].1).then_some(spans[0])
}

/// Whether two forms carve the same cells, or cells a row apart, in a column of the line from
/// `a` to `b` within `ra` of `a` and `rb` of `b`.
fn meet(site: &Site, one: &Prim, two: &Prim, a: [f32; 2], b: [f32; 2], ra: f32, rb: f32) -> bool {
    let d = (b[0] - a[0]).hypot(b[1] - a[1]);
    let (from, to) = ((d - rb).max(0.0), ra.min(d));
    if from > to + 1.0 {
        return false;
    }
    let steps = ((to - from).max(0.0).ceil() as usize).max(1);
    (0..=steps).any(|i| {
        let s = if d < 1e-3 {
            0.0
        } else {
            (from + (to - from) * i as f32 / steps as f32) / d
        };
        let (x, z) = (
            (a[0] + s * (b[0] - a[0])).floor(),
            (a[1] + s * (b[1] - a[1])).floor(),
        );
        match (carved(site, one, x, z), carved(site, two, x, z)) {
            (Some(p), Some(q)) => p.0.max(q.0) <= p.1.min(q.1) + 1,
            _ => false,
        }
    })
}

#[derive(PartialEq)]
struct State(f32, usize);
impl Eq for State {}
impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for State {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0)
    }
}

impl DrownedPlan {
    /// Gives each form of the way and of the dead ends its way on to the passage (`Guide`).
    pub(super) fn guide(&mut self, site: &Site) {
        let n = self.prims.len();
        let Some(exit) = self
            .prims
            .iter()
            .position(|p| matches!(p.form, Form::Path(_)))
        else {
            return;
        };
        let Form::Path(path) = &self.prims[exit].form else {
            unreachable!()
        };
        let path = path.clone();
        // the forms each one meets: through the grid, the near ones only, then their cells
        let mut next: Vec<Vec<(usize, f32)>> = vec![Vec::new(); n];
        let reaches: Vec<_> = self.prims.iter().map(reach).collect();
        let mut seen = vec![usize::MAX; n];
        for i in 0..n {
            let Some((ci, ri, di, ui)) = reaches[i] else {
                continue;
            };
            let (min, max) = (self.prims[i].min, self.prims[i].max);
            // (a point in each cell of the grid the box meets)
            let along = |lo: i32, hi: i32| {
                (lo..=hi)
                    .step_by(super::GRID as usize)
                    .chain(std::iter::once(hi))
                    .collect::<Vec<_>>()
            };
            let cells: Vec<(i32, i32)> = along(min.0, max.0)
                .into_iter()
                .flat_map(|x| along(min.1, max.1).into_iter().map(move |z| (x, z)))
                .collect();
            for (gx, gz) in cells {
                for &j in self.at(gx, gz) {
                    let j = j as usize;
                    if j <= i || j >= n || seen[j] == i {
                        continue;
                    }
                    seen[j] = i;
                    let Some((cj, rj, dj, uj)) = reaches[j] else {
                        continue;
                    };
                    let flat = (cj[0] - ci[0]).hypot(cj[2] - ci[2]);
                    if flat > ri + rj + 1.0
                        || ci[1] - di > cj[1] + uj + 1.0
                        || cj[1] - dj > ci[1] + ui + 1.0
                    {
                        continue;
                    }
                    let (one, two) = (&self.prims[i], &self.prims[j]);
                    if !meet(site, one, two, [ci[0], ci[2]], [cj[0], cj[2]], ri, rj) {
                        continue;
                    }
                    let under = one.wl == i32::MAX && two.wl == i32::MAX;
                    let d = (cj[0] - ci[0]).hypot(cj[2] - ci[2]).hypot(cj[1] - ci[1]);
                    let cost = if under { d * UNDER } else { d };
                    next[i].push((j, cost));
                    next[j].push((i, cost));
                }
            }
        }
        // the forms the passage meets: within its reach of its line, carving with it
        let mut starts = Vec::new();
        for (i, r) in reaches.iter().enumerate() {
            let Some((c, ri, _, _)) = r else {
                continue;
            };
            let (s, d) = path.nearest(c[0], c[2]);
            if d > ri + path.half + 1.0 {
                continue;
            }
            let at = point_at(&path.points, s);
            if meet(
                site,
                &self.prims[i],
                &self.prims[exit],
                [c[0], c[2]],
                at,
                *ri,
                path.half,
            ) {
                let floor = path.floor(s) as f32;
                starts.push((
                    i,
                    (c[0] - at[0]).hypot(c[2] - at[1]).hypot(c[1] - floor),
                    at,
                ));
            }
        }
        // the shortest ways to the passage
        let mut cost = vec![f32::MAX; n];
        let mut on: Vec<Option<usize>> = vec![None; n];
        let mut heap = BinaryHeap::new();
        for &(i, d, _) in &starts {
            if d < cost[i] {
                cost[i] = d;
                heap.push(State(d, i));
            }
        }
        while let Some(State(c, i)) = heap.pop() {
            if c > cost[i] {
                continue;
            }
            for &(j, w) in &next[i] {
                if c + w < cost[j] {
                    cost[j] = c + w;
                    on[j] = Some(i);
                    heap.push(State(c + w, j));
                }
            }
        }
        // the length along x and z of each one's way on, from the passage
        let mut order: Vec<usize> = (0..n).filter(|&i| cost[i] < f32::MAX).collect();
        order.sort_by(|&a, &b| cost[a].total_cmp(&cost[b]));
        let mut length = vec![0.0f32; n];
        let centre = |i: usize| reaches[i].map(|r| [r.0[0], r.0[2]]);
        let first: Vec<Option<[f32; 2]>> = {
            let mut at = vec![None; n];
            for &(i, _, p) in &starts {
                at[i] = Some(p);
            }
            at
        };
        for &i in &order {
            let c = centre(i).expect("a form with a centre");
            length[i] = match on[i] {
                Some(j) => {
                    let q = centre(j).expect("a form with a centre");
                    length[j] + (c[0] - q[0]).hypot(c[1] - q[1])
                }
                None => {
                    let p = first[i].expect("a start");
                    (c[0] - p[0]).hypot(c[1] - p[1])
                }
            };
        }
        // each one's line: toward the first form on its way `AHEAD` away at least
        for &i in &order {
            if !matches!(self.prims[i].zone, Zone::Way | Zone::DeadEnd) {
                continue;
            }
            let c = centre(i).expect("a form with a centre");
            let mut k = i;
            let (q, base) = loop {
                match on[k] {
                    Some(j) => {
                        k = j;
                        let q = centre(j).expect("a form with a centre");
                        if (c[0] - q[0]).hypot(c[1] - q[1]) >= AHEAD {
                            break (q, length[j]);
                        }
                    }
                    None => break (first[k].expect("a start"), 0.0),
                }
            };
            let (dx, dz) = (c[0] - q[0], c[1] - q[1]);
            let long = dx.hypot(dz);
            if long < 1.0 {
                continue;
            }
            self.prims[i].guide = Some(Guide {
                q,
                u: [dx / long, dz / long],
                base,
            });
        }
    }
}

/// The point at the length `s` along the line `points` `(x, z, s)`.
fn point_at(points: &[(f32, f32, f32)], s: f32) -> [f32; 2] {
    let last = points.len().saturating_sub(2);
    for (k, w) in points.windows(2).enumerate() {
        let ((ax, az, sa), (bx, bz, sb)) = (w[0], w[1]);
        if s <= sb || k == last {
            let t = ((s - sa) / (sb - sa).max(1e-6)).clamp(0.0, 1.0);
            return [ax + t * (bx - ax), az + t * (bz - az)];
        }
    }
    [points[0].0, points[0].1]
}
