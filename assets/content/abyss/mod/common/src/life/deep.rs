//! The Green Deep as its creatures see it: the bands of the shaft under the Veil and in it, and
//! where a walker may appear there. The gameplay's shape (`Shape::for_life`) leaves out the
//! terraces, the islands and the roots, so the ground a walker appears on is found in the world
//! itself, through the two probes the gameplay gives (`Probe`): a column around a player is
//! looked down from `OVER` over its feet to `UNDER` under them for the first cell a walker may
//! stand on (`Footing`), and the spot is kept when it is in the band.

use std::f32::consts::TAU;

use super::{hash, polar, unit, wall_at, Seen, P3};
use crate::{Shape, FLOOR_Y, VEIL_BOTTOM, VEIL_TOP};

/// How far over a player's feet, and under them, a column is looked down for ground.
pub const OVER: i32 = 16;
pub const UNDER: i32 = 40;

/// Whether `at` is inside the shaft, its wall's radius at its height away from the centre.
pub fn inside(shape: &Shape, at: P3) -> bool {
    let (angle, r) = polar(shape, at);
    r < wall_at(shape, at[1], angle)
}

/// Whether `at` is in the Green Deep: inside the shaft, under the Veil, over the floor.
pub fn under_veil(shape: &Shape, at: P3) -> bool {
    (FLOOR_Y as f32..VEIL_BOTTOM as f32).contains(&at[1]) && inside(shape, at)
}

/// Whether `at` is in the Veil: inside the shaft, from its bottom to its top.
pub fn in_veil(shape: &Shape, at: P3) -> bool {
    (VEIL_BOTTOM as f32..=VEIL_TOP as f32 + 1.0).contains(&at[1]) && inside(shape, at)
}

/// What a walker needs to stand on: a cell of ground (`Probe::ground`) with `height` cells of
/// air over it, and the same of every cell within `half` of it along x and z (a square of side
/// `2 half + 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footing {
    pub half: i32,
    pub height: i32,
}

/// The world as a spawn looks at it: the cells a walker may stand on, and the cells of air.
pub struct Probe<G, A> {
    pub ground: G,
    pub air: A,
}

impl<G: Fn([i32; 3]) -> bool, A: Fn([i32; 3]) -> bool> Probe<G, A> {
    /// Whether a walker of `footing` may stand on the cell `[x, y, z]`.
    pub fn stands(&self, [x, y, z]: [i32; 3], footing: Footing) -> bool {
        let half = footing.half;
        (-half..=half).all(|dx| {
            (-half..=half).all(|dz| {
                let cell = [x + dx, y, z + dz];
                (self.ground)(cell)
                    && (1..=footing.height).all(|up| (self.air)([cell[0], y + up, cell[2]]))
            })
        })
    }

    /// The highest cell of the column `(x, z)`, from `top` down to `bottom`, that a walker of
    /// `footing` may stand on.
    pub fn footing(
        &self,
        (x, z): (i32, i32),
        (top, bottom): (i32, i32),
        footing: Footing,
    ) -> Option<[i32; 3]> {
        (bottom..=top)
            .rev()
            .map(|y| [x, y, z])
            .find(|&cell| self.stands(cell, footing))
    }
}

/// Where a walker of `footing` is to appear around `player`, the `n`th of the players at
/// `now`, by the probe `probe`: the first of `attempts` columns drawn `ring` from it
/// horizontally (salted by `salt`) with a cell it may stand on, in the band `band`. The point
/// is the walker's feet, on the middle of the cell's top.
#[allow(clippy::too_many_arguments)]
pub fn spot(
    shape: &Shape,
    now: u64,
    (n, player): (usize, &Seen),
    ring: (f32, f32),
    attempts: u64,
    salt: u64,
    footing: Footing,
    band: impl Fn(&Shape, P3) -> bool,
    probe: &Probe<impl Fn([i32; 3]) -> bool, impl Fn([i32; 3]) -> bool>,
) -> Option<P3> {
    let [px, py, pz] = player.at;
    let feet = py.floor() as i32;
    let rows = (feet + OVER, (feet - UNDER).max(FLOOR_Y));
    (0..attempts).find_map(|k| {
        let h = hash(n as u128, salt + k, now);
        let (far, turn) = (ring.0 + unit(h) * (ring.1 - ring.0), unit(h << 24) * TAU);
        let x = (px + far * turn.cos()).floor() as i32;
        let z = (pz + far * turn.sin()).floor() as i32;
        let [x, y, z] = probe.footing((x, z), rows, footing)?;
        let at = [x as f32 + 0.5, (y + 1) as f32, z as f32 + 0.5];
        band(shape, at).then_some(at)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::*;

    /// A world for the spawns: a floor of grass at `FLOOR`, under air, and a ledge of grass
    /// 5 wide along x from z 0 to 4 at `LEDGE`.
    pub const FLOOR: i32 = -250;
    pub const LEDGE: i32 = -150;

    pub fn grass([_, y, z]: [i32; 3]) -> bool {
        y == FLOOR || (y == LEDGE && (0..5).contains(&z))
    }

    pub fn air(cell: [i32; 3]) -> bool {
        cell[1] > FLOOR && !grass(cell)
    }

    #[test]
    fn the_bands_are_inside_the_shaft_under_the_veil_and_in_it() {
        let shape = tested();
        for y in [-250.0, -120.0, VEIL_BOTTOM as f32 - 0.5] {
            assert!(under_veil(shape, [20.5, y, 0.5]) && !in_veil(shape, [20.5, y, 0.5]));
        }
        for y in [VEIL_BOTTOM as f32, -60.0, VEIL_TOP as f32] {
            assert!(in_veil(shape, [20.5, y, 0.5]) && !under_veil(shape, [20.5, y, 0.5]));
        }
        for at in [
            [20.5, -20.0, 0.5],
            [20.5, -260.0, 0.5],
            [900.5, -150.0, 0.5],
        ] {
            assert!(!under_veil(shape, at) && !in_veil(shape, at), "{at:?}");
        }
    }

    #[test]
    fn a_walker_stands_on_ground_wide_and_free_enough() {
        let probe = Probe { ground: grass, air };
        let wide = Footing { half: 2, height: 3 };
        // the ledge is 5 wide: only its middle row holds a footing 2 each side
        assert!(probe.stands([7, LEDGE, 2], wide));
        assert!(!probe.stands([7, LEDGE, 1], wide));
        assert!(probe.stands([7, LEDGE, 0], Footing { half: 0, height: 3 }));
        // the column is looked down from the top: the ledge first, then the floor
        assert_eq!(
            probe.footing((7, 2), (LEDGE + 10, FLOOR), wide),
            Some([7, LEDGE, 2])
        );
        assert_eq!(
            probe.footing((7, 9), (LEDGE + 10, FLOOR), wide),
            Some([7, FLOOR, 9])
        );
        assert_eq!(probe.footing((7, 9), (LEDGE + 10, LEDGE - 10), wide), None);
        // no room over the floor under the ledge for a walker 3 tall... but for one of 1, yes
        let low = |cell: [i32; 3]| air(cell) && cell[1] < LEDGE;
        let under = Probe {
            ground: grass,
            air: low,
        };
        assert_eq!(
            under.footing((7, 2), (LEDGE + 10, FLOOR), wide).unwrap()[1],
            FLOOR
        );
    }

    #[test]
    fn a_walker_appears_in_its_ring_in_its_band() {
        let shape = tested();
        let probe = Probe { ground: grass, air };
        let wide = Footing { half: 2, height: 3 };
        let player = Seen {
            at: [10.5, (FLOOR + 1) as f32, 10.5],
            prey: true,
        };
        let mut found = 0;
        for now in (0..2000).step_by(20) {
            if let Some(at) = spot(
                shape,
                now,
                (0, &player),
                (24.0, 56.0),
                8,
                3,
                wide,
                under_veil,
                &probe,
            ) {
                found += 1;
                assert_eq!(at[1], (FLOOR + 1) as f32);
                let aside = (at[0] - player.at[0]).hypot(at[2] - player.at[2]);
                assert!((23.0..=57.0).contains(&aside), "{aside}");
                assert!(under_veil(shape, at));
            }
        }
        assert_eq!(found, 100);
        // none where the band refuses it
        let never = |_: &Shape, _: P3| false;
        assert!(spot(
            shape,
            20,
            (0, &player),
            (24.0, 56.0),
            8,
            3,
            wide,
            never,
            &probe
        )
        .is_none());
    }
}
