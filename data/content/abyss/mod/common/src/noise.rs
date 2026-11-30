//! Value noise drawn from the site: lattice values from `draw`, eased (smoothstep) in between,
//! in [-1, 1]. Between two lattice points a noise is monotone, so its slope is at most 1.5 times
//! the gap of the two values (2 at most) over the spacing.

use std::f32::consts::TAU;

use crate::site::{draw, mix};
use crate::Site;

/// The value of the lattice point `(i, j)` of the noise `salt`, in [-1, 1).
fn lattice(site: &Site, salt: u64, i: i64, j: i64) -> f32 {
    let h = draw(site, mix(salt ^ mix(i as u64 ^ mix(j as u64))));
    (h >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// The lattice cell holding `t` and how far into it `t` is.
fn split(t: f32) -> (i64, f32) {
    let i = t.floor();
    (i as i64, t - i)
}

/// `N(angle; k)`: a periodic noise on the circle, `k` lattice values around.
pub fn circle(site: &Site, salt: u64, k: usize, angle: f32) -> f32 {
    let k = k as i64;
    let (i, f) = split((angle / TAU).rem_euclid(1.0) * k as f32);
    let (a, b) = (
        lattice(site, salt, i.rem_euclid(k), 0),
        lattice(site, salt, (i + 1).rem_euclid(k), 0),
    );
    a + (b - a) * ease(f)
}

/// `circle` of one salt, its lattice values drawn once.
pub(crate) struct Circle {
    pub(crate) salt: u64,
    values: Box<[f32]>,
}

impl Circle {
    pub(crate) fn new(site: &Site, salt: u64, k: usize) -> Self {
        let values = (0..k as i64).map(|i| lattice(site, salt, i, 0)).collect();
        Self { salt, values }
    }

    /// `circle(site, salt, k, angle)`, the same to the bit.
    pub(crate) fn at(&self, angle: f32) -> f32 {
        let k = self.values.len() as i64;
        let (i, f) = split((angle / TAU).rem_euclid(1.0) * k as f32);
        let (a, b) = (
            self.values[i.rem_euclid(k) as usize],
            self.values[(i + 1).rem_euclid(k) as usize],
        );
        a + (b - a) * ease(f)
    }
}

/// The noise over the lattice, `u` and `v` in lattice cells; `u` wraps every `period` cells when
/// there is a period.
fn grid(site: &Site, salt: u64, u: f32, v: f32, period: Option<i64>) -> f32 {
    let ((i, fu), (j, fv)) = (split(u), split(v));
    let column = |i: i64| period.map_or(i, |p| i.rem_euclid(p));
    let (i0, i1) = (column(i), column(i + 1));
    let row = |j: i64| {
        let (a, b) = (lattice(site, salt, i0, j), lattice(site, salt, i1, j));
        a + (b - a) * ease(fu)
    };
    let (near, far) = (row(j), row(j + 1));
    near + (far - near) * ease(fv)
}

/// `V(u, v; spacing)`: a noise on the plane, its lattice `spacing` blocks apart.
pub fn plane(site: &Site, salt: u64, spacing: f32, u: f32, v: f32) -> f32 {
    grid(site, salt, u / spacing, v / spacing, None)
}

/// A noise on a cylinder around the site: `cells` lattice cells around the angle, and its
/// lattice `spacing` blocks apart along `v`. It is `V(u, v; s)` for `u` the arc at a radius of
/// `cells * s / TAU`, with no seam where the angle turns.
pub(crate) fn ring(site: &Site, salt: u64, cells: i64, angle: f32, spacing: f32, v: f32) -> f32 {
    let u = (angle / TAU).rem_euclid(1.0) * cells as f32;
    grid(site, salt, u, v / spacing, Some(cells))
}

/// `ring` along one angle, for the many `v` of a column: its lattice cells around and how far
/// into them worked out once, and the last rows of the lattice it met kept, 4 of them.
pub(crate) struct RingAt {
    salt: u64,
    spacing: f32,
    i0: i64,
    i1: i64,
    eased: f32,
    rows: [std::cell::Cell<(i64, f32)>; 4],
}

impl RingAt {
    /// `ring(site, salt, cells, angle, spacing, v)` for every `v`, the same to the bit.
    pub(crate) fn new(salt: u64, cells: i64, angle: f32, spacing: f32) -> Self {
        let (i, fu) = split((angle / TAU).rem_euclid(1.0) * cells as f32);
        Self {
            salt,
            spacing,
            i0: i.rem_euclid(cells),
            i1: (i + 1).rem_euclid(cells),
            eased: ease(fu),
            rows: std::array::from_fn(|_| std::cell::Cell::new((i64::MIN, 0.0))),
        }
    }

    /// The noise at `v`.
    pub(crate) fn at(&self, site: &Site, v: f32) -> f32 {
        let (j, fv) = split(v / self.spacing);
        let (near, far) = (self.row(site, j), self.row(site, j + 1));
        near + (far - near) * ease(fv)
    }

    fn row(&self, site: &Site, j: i64) -> f32 {
        let slot = &self.rows[j.rem_euclid(4) as usize];
        match slot.get() {
            (at, value) if at == j => value,
            _ => {
                let (a, b) = (
                    lattice(site, self.salt, self.i0, j),
                    lattice(site, self.salt, self.i1, j),
                );
                let value = a + (b - a) * self.eased;
                slot.set((j, value));
                value
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEST_SITE;

    #[test]
    fn the_noises_are_in_range_and_periodic_where_they_turn() {
        for n in 0..2000 {
            let a = n as f32 * 0.0137 - 7.0;
            let c = circle(&TEST_SITE, 3, 9, a);
            assert!((-1.0..=1.0).contains(&c));
            assert!((c - circle(&TEST_SITE, 3, 9, a + TAU)).abs() < 1e-3);
            let p = plane(&TEST_SITE, 4, 9.0, a * 30.0, n as f32 * 0.7);
            assert!((-1.0..=1.0).contains(&p));
            let r = ring(&TEST_SITE, 5, 140, a, 9.0, n as f32);
            assert!((r - ring(&TEST_SITE, 5, 140, a + TAU, 9.0, n as f32)).abs() < 1e-3);
        }
        // no seam where the angle wraps from pi to -pi
        let (a, b) = (
            ring(&TEST_SITE, 5, 140, std::f32::consts::PI - 1e-4, 9.0, 3.0),
            ring(&TEST_SITE, 5, 140, -std::f32::consts::PI + 1e-4, 9.0, 3.0),
        );
        assert!((a - b).abs() < 0.01, "{a} {b}");
        // drawn once, the same to the bit
        let drawn = Circle::new(&TEST_SITE, 3, 9);
        for n in 0..2000 {
            let a = n as f32 * 0.0137 - 7.0;
            assert_eq!(drawn.at(a), circle(&TEST_SITE, 3, 9, a));
        }
        // along one angle, the same to the bit, in any order of `v`
        for a in [-3.0, -0.5, 0.0, 1.234, 3.1] {
            let at = RingAt::new(5, 140, a, 9.0);
            for n in [0, 40, -300, 7, 8, 9, 10, 400, -1, 41, 3] {
                let v = n as f32 * 0.5;
                assert_eq!(at.at(&TEST_SITE, v), ring(&TEST_SITE, 5, 140, a, 9.0, v));
            }
        }
    }
}
