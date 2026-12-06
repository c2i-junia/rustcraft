//! The falls at rest: the water the shape lays where it falls (`Material::Falls`, levelled by
//! `water_level`) is what the game's flow would leave there, so that it stays as it is when a
//! block near it changes and the flow looks at it. Its rules, those of
//! `shared/src/world/liquid.rs` for water, are written again in the tests here, which check
//! every cell near the falls of a few sites against them.

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::{BTreeSet, HashMap};

    use crate::{column, water_level, Cell, Column, Material, Shape};

    /// The highest level of water that flows on the ground, and that of falling water.
    const MAX_FLOW: u8 = 7;
    const FALLING: u8 = 8;
    const SIDES: [(i32, i32, i32); 4] = [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)];

    /// What the flow sees in a cell.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub(crate) enum Flow {
        /// A block the water cannot take the place of.
        Solid,
        /// Air, or a plant the water washes away.
        Open,
        /// Water at its level, 0 for a source.
        Water(u8),
    }

    /// The cells of a shape as the flow sees them, the columns and the cells kept once worked
    /// out.
    pub(crate) struct World<'a> {
        shape: &'a Shape,
        ground: &'a dyn Fn(i32, i32) -> i32,
        columns: HashMap<(i32, i32), Column<'a>>,
        cells: HashMap<(i32, i32, i32), Cell>,
    }

    impl<'a> World<'a> {
        pub(crate) fn new(shape: &'a Shape, ground: &'a dyn Fn(i32, i32) -> i32) -> Self {
            Self {
                shape,
                ground,
                columns: HashMap::new(),
                cells: HashMap::new(),
            }
        }

        pub(crate) fn cell(&mut self, (x, y, z): (i32, i32, i32)) -> Cell {
            if let Some(&cell) = self.cells.get(&(x, y, z)) {
                return cell;
            }
            let (shape, ground) = (self.shape, self.ground);
            let c = self
                .columns
                .entry((x, z))
                .or_insert_with(|| column(shape, x, z, ground(x, z)));
            let cell = c.cell(y);
            self.cells.insert((x, y, z), cell);
            cell
        }

        pub(crate) fn flow(&mut self, (x, y, z): (i32, i32, i32)) -> Flow {
            use Material::*;
            let cell = self.cell((x, y, z));
            match cell {
                Cell::Put(Water | Falls) => {
                    let above = self.cell((x, y + 1, z));
                    Flow::Water(water_level(cell, || above).unwrap_or(0))
                }
                Cell::Air => Flow::Open,
                Cell::Put(m) | Cell::Face(m) | Cell::Fill(m)
                    if matches!(
                        m,
                        Liana
                            | HangingRoots
                            | Chain
                            | TallGrass
                            | Fern
                            | Reed
                            | Plume
                            | CliffBeard
                            | Glowcap
                            | LanternFruit
                    ) =>
                {
                    Flow::Open
                }
                _ => Flow::Solid,
            }
        }

        /// Whether the water may take the place of the cell: open, or water that is no source.
        fn floods(&mut self, at: (i32, i32, i32)) -> bool {
            match self.flow(at) {
                Flow::Open => true,
                Flow::Water(level) => level != 0,
                Flow::Solid => false,
            }
        }

        /// The level the cell gets from its neighbours, as `Liquid::fed_level` gives it.
        fn fed(&mut self, (x, y, z): (i32, i32, i32)) -> Option<u8> {
            if matches!(self.flow((x, y + 1, z)), Flow::Water(_)) {
                return Some(FALLING);
            }
            let mut fed: Option<u8> = None;
            for (dx, _, dz) in SIDES {
                let n = (x + dx, y, z + dz);
                let Flow::Water(level) = self.flow(n) else {
                    continue;
                };
                // it spreads only where it cannot go down
                if self.floods((n.0, y - 1, n.2)) {
                    continue;
                }
                let from = if level == FALLING { 0 } else { level };
                fed = Some(fed.map_or(from + 1, |f| f.min(from + 1)));
            }
            fed.filter(|&level| level <= MAX_FLOW)
        }

        /// What a step of the flow does to the cell: `None` where it stays, else what it is and
        /// what it would be.
        pub(crate) fn step(&mut self, at: (i32, i32, i32)) -> Option<(Flow, Option<u8>)> {
            if !self.floods(at) {
                return None;
            }
            let now = self.flow(at);
            let current = match now {
                Flow::Water(level) => Some(level),
                _ => None,
            };
            let fed = self.fed(at);
            (current != fed).then_some((now, fed))
        }
    }

    /// The cells of `Falls` in the columns `columns`, from `lo` to `hi`.
    pub(crate) fn falls_in(
        world: &mut World,
        columns: impl IntoIterator<Item = (i32, i32)>,
        (lo, hi): (i32, i32),
    ) -> Vec<(i32, i32, i32)> {
        let mut falls = Vec::new();
        for (x, z) in columns {
            for y in lo..=hi {
                if world.cell((x, y, z)) == Cell::Put(Material::Falls) {
                    falls.push((x, y, z));
                }
            }
        }
        falls
    }

    /// The cells within 2 steps (along x, y or z) of `falls` that a step of the flow changes:
    /// where the falls are not at rest.
    pub(crate) fn unrest(
        world: &mut World,
        falls: &[(i32, i32, i32)],
    ) -> Vec<((i32, i32, i32), Flow, Option<u8>)> {
        const SIX: [(i32, i32, i32); 6] = [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ];
        let mut near: BTreeSet<(i32, i32, i32)> = falls.iter().copied().collect();
        for _ in 0..2 {
            let ring: Vec<(i32, i32, i32)> = near.iter().copied().collect();
            for (x, y, z) in ring {
                near.extend(SIX.iter().map(|&(dx, dy, dz)| (x + dx, y + dy, z + dz)));
            }
        }
        near.into_iter()
            .filter_map(|at| world.step(at).map(|(now, fed)| (at, now, fed)))
            .collect()
    }

    /// The columns and rows of the falls of `shape`, by kind: the rivers' (their bands from
    /// inside the curtain out), the basins' (their boxes) and the needles' pools' (around the
    /// strip of their notch).
    pub(crate) fn falls_places(shape: &Shape) -> Vec<(&'static str, Vec<(i32, i32)>, (i32, i32))> {
        let mut places = Vec::new();
        for (n, p) in shape.rivers.plans.iter().enumerate() {
            let columns = crate::rivers::tests::footprint(shape, n, 4.0, p.river.curtain - 4.0);
            places.push(("river", columns, (p.stop - 1, p.river.level + 2)));
        }
        places.push((
            "basins",
            crate::basins::tests::basin_columns(shape),
            crate::basins::tests::basin_rows(shape),
        ));
        for p in shape.needles.plans.iter().filter(|p| p.needle.pool) {
            let columns = crate::needles::tests::strip_columns(p);
            places.push(("needle", columns, (crate::WATER_TOP - 1, p.top() + 1)));
        }
        places
    }

    #[test]
    fn the_falls_are_at_rest() {
        // on the six sites on flat ground and a site on the sloped one: every cell near a fall
        // of a river, a basin or a pool's chain is as a step of the flow leaves it, and each
        // kind of fall is there
        let mut jobs: Vec<(crate::Site, fn(i32, i32) -> i32)> = crate::SITES
            .iter()
            .map(|&site| (site, (|_, _| crate::TEST_GROUND) as fn(i32, i32) -> i32))
            .collect();
        jobs.push((crate::SITES[3], crate::sloped_ground));
        std::thread::scope(|scope| {
            for (site, ground) in jobs {
                scope.spawn(move || {
                    let shape = Shape::new(site, &ground);
                    let mut world = World::new(&shape, &ground);
                    for (kind, columns, rows) in falls_places(&shape) {
                        let falls = falls_in(&mut world, columns, rows);
                        assert!(falls.len() > 200, "{site:?}, {kind}: {} falls", falls.len());
                        let unrest = unrest(&mut world, &falls);
                        assert!(
                            unrest.is_empty(),
                            "{site:?}, {kind}: {} cells not at rest, as (cell, now, fed): {:?}",
                            unrest.len(),
                            &unrest[..unrest.len().min(8)]
                        );
                    }
                });
            }
        });
    }
}
