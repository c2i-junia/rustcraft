//! The abyss written into a chunk of block numbers.

use crate::{column, regions, Box3, Cell, Material, Site};

/// A set of block numbers, one bit for each of the 65536.
#[derive(Clone, Copy, PartialEq)]
pub struct BlockSet([u64; 1024]);

impl BlockSet {
    pub const EMPTY: Self = Self([0; 1024]);

    pub fn of(blocks: impl IntoIterator<Item = u16>) -> Self {
        let mut set = Self::EMPTY;
        for block in blocks {
            set.0[usize::from(block >> 6)] |= 1 << (block & 63);
        }
        set
    }

    pub fn contains(&self, block: u16) -> bool {
        self.0[usize::from(block >> 6)] & (1 << (block & 63)) != 0
    }
}

impl std::fmt::Debug for BlockSet {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_set()
            .entries((0..=u16::MAX).filter(|&block| self.contains(block)))
            .finish()
    }
}

/// The block numbers of the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub air: u16,
    pub water: u16,
    pub lava: u16,
    pub limestone: u16,
    pub turf: u16,
    pub rootstone: u16,
    pub root: u16,
    pub leaves: u16,
    pub liana: u16,
    pub hanging_roots: u16,
    pub amber: u16,
    /// The engine's blocks that are not ground: logs, leaves and plants, which a face leaves as
    /// they are, so that no turf, limestone or water hangs in a tree.
    pub soft: BlockSet,
    /// The engine's water plants (kelp, seagrass), which hold the water they stand in: the dam
    /// takes them for that water.
    pub submerged: BlockSet,
}

impl Palette {
    fn of(&self, material: Material) -> u16 {
        match material {
            Material::Limestone => self.limestone,
            Material::Turf => self.turf,
            Material::Rootstone => self.rootstone,
            Material::Root => self.root,
            Material::Leaves => self.leaves,
            Material::Liana => self.liana,
            Material::HangingRoots => self.hanging_roots,
            Material::Amber => self.amber,
            Material::Water => self.water,
        }
    }
}

/// Changes the 4096 cells of the chunk `chunk` (in chunks), indexed `(x * 16 + y) * 16 + z`;
/// returns whether any changed.
pub fn fill_chunk(
    site: &Site,
    chunk: [i32; 3],
    cells: &mut [u16; 4096],
    palette: &Palette,
) -> bool {
    let min = chunk.map(|c| c * 16);
    let max = min.map(|m| m + 15);
    let meets = |(lo, hi): &Box3| (0..3).all(|k| min[k] <= hi[k] && lo[k] <= max[k]);
    if !regions(site).iter().any(meets) {
        return false;
    }
    let mut changed = false;
    for x in 0..16 {
        for z in 0..16 {
            let column = column(site, min[0] + x as i32, min[2] + z as i32);
            for y in 0..16 {
                let index = (x * 16 + y) * 16 + z;
                let engine = cells[index];
                let new = match column.cell(min[1] + y as i32) {
                    Cell::Keep => engine,
                    Cell::Dam
                        if engine == palette.water
                            || engine == palette.lava
                            || palette.submerged.contains(engine) =>
                    {
                        palette.limestone
                    }
                    Cell::Dam => engine,
                    Cell::Air => palette.air,
                    Cell::Face(_) if engine == palette.air || palette.soft.contains(engine) => {
                        engine
                    }
                    Cell::Face(material) | Cell::Put(material) => palette.of(material),
                };
                changed |= new != engine;
                cells[index] = new;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn a_chunk_is_carved_faced_and_dammed() {
        // the chunk of x 192..=207, y 64..=79, z 0..=15
        let fill = |engine: u16| {
            let mut c = [engine; 4096];
            let changed = fill_chunk(&TEST, [12, 4, 0], &mut c, &PALETTE);
            (c, changed)
        };
        let i = |x: usize, y: usize| ((x - 192) * 16 + (y - 64)) * 16;
        let (stone, changed) = fill(42);
        assert!(changed);
        assert_eq!(
            [
                stone[i(199, 70)],
                stone[i(200, 70)],
                stone[i(200, 71)],
                stone[i(201, 70)],
                stone[i(204, 70)]
            ],
            [0xFFFF, 3, 4, 42, 42]
        );
        for liquid in [PALETTE.water, PALETTE.lava] {
            let (wet, _) = fill(liquid);
            assert_eq!(
                [wet[i(201, 70)], wet[i(207, 70)], wet[i(204, 64)]],
                [3, 3, liquid]
            );
        }
        // a water plant is dammed like its water
        let palette = Palette {
            submerged: BlockSet::of([60]),
            ..PALETTE
        };
        let mut wet = [60; 4096];
        fill_chunk(&TEST, [12, 4, 0], &mut wet, &palette);
        assert_eq!(
            [wet[i(201, 70)], wet[i(207, 70)], wet[i(204, 64)]],
            [3, 3, 60]
        );
    }

    #[test]
    fn a_face_leaves_the_leaves_the_logs_and_the_plants() {
        // a canopy over the tread of y 70: the riser's limestone, the tread's turf and the
        // dam leave it, the carved air does not
        let palette = Palette {
            soft: BlockSet::of([50]),
            ..PALETTE
        };
        let mut c = [50; 4096];
        assert!(fill_chunk(&TEST, [12, 4, 0], &mut c, &palette));
        let i = |x: usize, y: usize| ((x - 192) * 16 + (y - 64)) * 16;
        assert_eq!(
            [c[i(199, 70)], c[i(200, 70)], c[i(200, 71)], c[i(203, 70)]],
            [0xFFFF, 50, 50, 50]
        );
    }

    #[test]
    fn a_fall_leaves_the_leaves_and_the_logs_over_the_air() {
        // a leaf on the ring of a fall's riser at y 70, a log on its groove at y 71, each over
        // the engine's air: neither becomes water, and no water rests on air
        let ray = around(fall_angle(&TEST, 0));
        let ring = ray
            .iter()
            .find(|&&(x, z)| cell(&TEST, x, 70, z) == Cell::Face(Material::Water))
            .map(|&(x, z)| (x, 70, z));
        let groove = ray
            .iter()
            .find(|&&(x, z)| {
                cell(&TEST, x, 71, z) == Cell::Face(Material::Water)
                    && cell(&TEST, x, 70, z) == Cell::Face(Material::Limestone)
            })
            .map(|&(x, z)| (x, 71, z));
        let palette = Palette {
            soft: BlockSet::of([50, 51]),
            ..PALETTE
        };
        for ((x, y, z), block) in [(ring.unwrap(), 50), (groove.unwrap(), 51)] {
            let chunk = [x, y, z].map(|c| c.div_euclid(16));
            let i = |x: i32, y: i32, z: i32| {
                let [a, b, c] = [x, y, z].map(|c| c.rem_euclid(16) as usize);
                (a * 16 + b) * 16 + c
            };
            let mut c = [0xFFFF; 4096];
            c[i(x, y, z)] = block;
            fill_chunk(&TEST, chunk, &mut c, &palette);
            assert_eq!(c[i(x, y, z)], block, "({x}, {y}, {z})");
            for (index, &b) in c.iter().enumerate() {
                assert!(
                    b != PALETTE.water || index % 256 >= 16 && c[index - 16] != 0xFFFF,
                    "water over air at cell {index} of {chunk:?}"
                );
            }
        }
    }

    /// The columns of the waterfall on the ray of `angle`, 150 to 240 blocks out.
    fn around(angle: f32) -> Vec<(i32, i32)> {
        let mut columns = Vec::new();
        for x in -240..=240 {
            for z in -240..=240 {
                let c = column(&TEST, x, z);
                if c.on_fall && (150.0..240.0).contains(&c.r) && (c.angle - angle).cos() > 0.9 {
                    columns.push((x, z));
                }
            }
        }
        columns
    }

    #[test]
    fn a_face_never_fills_the_air() {
        let mut c = [0xFFFF; 4096];
        assert!(!fill_chunk(&TEST, [12, 4, 0], &mut c, &PALETTE));
        assert!(!fill_chunk(&TEST, [100, 0, 100], &mut [42; 4096], &PALETTE));
        // no water and no step over land lower than the tiers
        for angle in [fall_angle(&TEST, 0), ramp_angle(&TEST, 0)] {
            let (x, z) = (
                (190.0 * angle.cos()).round() as i32,
                (190.0 * angle.sin()).round() as i32,
            );
            let chunk = [x.div_euclid(16), 60 / 16, z.div_euclid(16)];
            let mut c = [0xFFFF; 4096];
            assert!(!fill_chunk(&TEST, chunk, &mut c, &PALETTE), "{chunk:?}");
        }
    }
}
