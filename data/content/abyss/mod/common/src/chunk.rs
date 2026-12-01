//! The abyss written into a chunk of block numbers.

use crate::{column, regions, Box3, Cell, Material, Shape};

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
    /// The stones of the beds, in the order of `Stone`.
    pub stones: [u16; 6],
    pub moss: u16,
    pub grass: u16,
    pub dirt: u16,
    pub oak_leaves: u16,
    pub rootstone: u16,
    pub root: u16,
    pub leaves: u16,
    pub liana: u16,
    pub hanging_roots: u16,
    pub amber: u16,
    pub cascade: u16,
    pub oak_log: u16,
    pub jungle_log: u16,
    pub jungle_leaves: u16,
    pub hewn_stone: u16,
    pub polished_basalt: u16,
    pub basalt: u16,
    pub lantern: u16,
    pub glyph: u16,
    pub chain: u16,
    /// The engine's blocks that are not ground: logs, leaves and plants, which a face leaves as
    /// they are, so that no stone or moss hangs in a tree.
    pub soft: BlockSet,
    /// The engine's water plants (kelp, seagrass), which hold the water they stand in: the dam
    /// takes them for that water.
    pub submerged: BlockSet,
}

impl Palette {
    fn of(&self, material: Material) -> u16 {
        match material {
            Material::Limestone => self.limestone,
            Material::Stone(stone) => self.stones[stone as usize],
            Material::Moss => self.moss,
            Material::Grass => self.grass,
            Material::Dirt => self.dirt,
            Material::OakLeaves => self.oak_leaves,
            Material::Rootstone => self.rootstone,
            Material::Root => self.root,
            Material::Leaves => self.leaves,
            Material::Liana => self.liana,
            Material::HangingRoots => self.hanging_roots,
            Material::Amber => self.amber,
            Material::Water => self.water,
            Material::Cascade => self.cascade,
            Material::OakLog => self.oak_log,
            Material::JungleLog => self.jungle_log,
            Material::JungleLeaves => self.jungle_leaves,
            Material::HewnStone => self.hewn_stone,
            Material::PolishedBasalt => self.polished_basalt,
            Material::Basalt => self.basalt,
            Material::Lantern => self.lantern,
            Material::Glyph => self.glyph,
            Material::Chain => self.chain,
        }
    }
}

/// Changes the 4096 cells of the chunk `chunk` (in chunks), indexed `(x * 16 + y) * 16 + z`,
/// over the engine's ground `ground(x, z)`; returns whether any changed.
pub fn fill_chunk(
    shape: &Shape,
    chunk: [i32; 3],
    cells: &mut [u16; 4096],
    palette: &Palette,
    ground: &dyn Fn(i32, i32) -> i32,
) -> bool {
    let min = chunk.map(|c| c * 16);
    let max = min.map(|m| m + 15);
    let meets = |(lo, hi): &Box3| (0..3).all(|k| min[k] <= hi[k] && lo[k] <= max[k]);
    if !regions(&shape.site).iter().any(meets) {
        return false;
    }
    let mut changed = false;
    for x in 0..16 {
        for z in 0..16 {
            let (wx, wz) = (min[0] + x as i32, min[2] + z as i32);
            let column = column(shape, wx, wz, ground(wx, wz));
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
    use std::f32::consts::TAU;

    use crate::*;

    /// The index of the cell `(x, y, z)` in its chunk, and its chunk.
    fn place(x: i32, y: i32, z: i32) -> (usize, [i32; 3]) {
        let [a, b, c] = [x, y, z].map(|v| v.rem_euclid(16) as usize);
        ((a * 16 + b) * 16 + c, [x, y, z].map(|v| v.div_euclid(16)))
    }

    /// The cells of the chunk `chunk` of `test_shape`, by index, as `column(..).cell` sees them.
    fn shaped(chunk: [i32; 3]) -> Vec<Cell> {
        let mut out = vec![Cell::Keep; 4096];
        for x in 0..16 {
            for z in 0..16 {
                let c = column(tested(), chunk[0] * 16 + x, chunk[2] * 16 + z, TEST_GROUND);
                for y in 0..16 {
                    out[((x * 16 + y) * 16 + z) as usize] = c.cell(chunk[1] * 16 + y);
                }
            }
        }
        out
    }

    /// The chunks of y 32..=47 on the ray of angle 0.3 through the wall, which hold its air,
    /// skin and dam, and the engine's beyond.
    fn wall_chunks() -> Vec<[i32; 3]> {
        let mut chunks: Vec<[i32; 3]> = Vec::new();
        for r in 170..290 {
            let (x, z) = (
                (r as f32 * 0.3f32.cos()) as i32,
                (r as f32 * 0.3f32.sin()) as i32,
            );
            let chunk = place(x, 40, z).1;
            if !chunks.contains(&chunk) {
                chunks.push(chunk);
            }
        }
        let cells: Vec<Cell> = chunks.iter().flat_map(|&c| shaped(c)).collect();
        for kind in [Cell::Air, Cell::Dam, Cell::Keep] {
            assert!(cells.contains(&kind), "no {kind:?} in {chunks:?}");
        }
        assert!(cells.iter().any(|c| matches!(c, Cell::Face(_))));
        chunks
    }

    fn fill(chunk: [i32; 3], engine: u16, palette: &Palette) -> ([u16; 4096], bool) {
        let mut c = [engine; 4096];
        let changed = fill_chunk(tested(), chunk, &mut c, palette, &|_, _| TEST_GROUND);
        (c, changed)
    }

    #[test]
    fn a_chunk_is_carved_faced_and_dammed() {
        for chunk in wall_chunks() {
            carved_faced_and_dammed(chunk);
        }
    }

    fn carved_faced_and_dammed(chunk: [i32; 3]) {
        let cells = shaped(chunk);
        let (stone, changed) = fill(chunk, 42, &PALETTE);
        // over stone, only the air, the skin and what is put change it
        let carved = cells.iter().any(|c| !matches!(c, Cell::Keep | Cell::Dam));
        assert_eq!(changed, carved, "{chunk:?}");
        let (water, _) = fill(chunk, PALETTE.water, &PALETTE);
        let (lava, _) = fill(chunk, PALETTE.lava, &PALETTE);
        // a water plant is dammed like its water
        let kelp = Palette {
            submerged: BlockSet::of([60]),
            ..PALETTE
        };
        let (plant, _) = fill(chunk, 60, &kelp);
        for (i, &cell) in cells.iter().enumerate() {
            let expected = match cell {
                Cell::Air => [0xFFFF; 4],
                Cell::Keep => [42, PALETTE.water, PALETTE.lava, 60],
                Cell::Dam => [42, 3, 3, 3],
                Cell::Face(m) | Cell::Put(m) => [PALETTE.of(m); 4],
            };
            assert_eq!(
                [stone[i], water[i], lava[i], plant[i]],
                expected,
                "{cell:?} at {i}"
            );
        }
    }

    #[test]
    fn a_face_leaves_the_leaves_the_logs_and_the_plants() {
        // a canopy through the wall: the skin and the dam leave it, the carved air does not
        let palette = Palette {
            soft: BlockSet::of([50]),
            ..PALETTE
        };
        for chunk in wall_chunks() {
            let cells = shaped(chunk);
            let (c, _) = fill(chunk, 50, &palette);
            for (i, &cell) in cells.iter().enumerate() {
                let expected = match cell {
                    Cell::Air => 0xFFFF,
                    Cell::Put(m) => PALETTE.of(m),
                    _ => 50,
                };
                assert_eq!(c[i], expected, "{cell:?} at {i} of {chunk:?}");
            }
        }
    }

    #[test]
    fn a_face_never_fills_the_air() {
        // on a slope, the engine's ground (grass on 3 of dirt on stone) and its air over it: at
        // the lip, all around, the air over the ground stays air, and the grass of the lip is
        // carved or kept, never faced; but in a river's band, where its water, its cascade and
        // the limestone that holds them are put, and in a trace's plan, where its stone is
        const STONE: u16 = 42;
        const DIRT: u16 = 43;
        const GRASS: u16 = 44;
        let shape = sloped_shape();
        let mut chunks = Vec::new();
        for k in 0..72 {
            let angle = k as f32 * TAU / 72.0;
            let r = outline(&shape, angle);
            let (x, z) = ((r * angle.cos()) as i32, (r * angle.sin()) as i32);
            let g = sloped_ground(x, z);
            for y in [g - 16, g, g + 16] {
                let chunk = place(x, y, z).1;
                if !chunks.contains(&chunk) {
                    chunks.push(chunk);
                }
            }
        }
        for chunk in chunks {
            let engine = |x: i32, y: i32, z: i32| {
                let g = sloped_ground(chunk[0] * 16 + x, chunk[2] * 16 + z);
                let y = chunk[1] * 16 + y;
                match g - y {
                    0 => GRASS,
                    1..=3 => DIRT,
                    d if d > 3 => STONE,
                    _ => 0xFFFF,
                }
            };
            let mut cells = [0; 4096];
            for x in 0..16 {
                for y in 0..16 {
                    for z in 0..16 {
                        cells[((x * 16 + y) * 16 + z) as usize] = engine(x, y, z);
                    }
                }
            }
            // whether the cell `i` of the chunk is in a river's band, or in a trace's plan
            let of = |i: usize| {
                let (x, z) = (
                    chunk[0] * 16 + (i / 256) as i32,
                    chunk[2] * 16 + (i % 16) as i32,
                );
                column(&shape, x, z, sloped_ground(x, z))
            };
            let river = |i: usize| crate::rivers::tests::in_band(&of(i));
            let trace = |i: usize| crate::traces::tests::in_a_trace(&of(i));
            let river_put = [PALETTE.water, PALETTE.cascade, PALETTE.limestone];
            let trace_put = [
                PALETTE.hewn_stone,
                PALETTE.polished_basalt,
                PALETTE.basalt,
                PALETTE.lantern,
                PALETTE.glyph,
                PALETTE.chain,
            ];
            let before = cells;
            fill_chunk(&shape, chunk, &mut cells, &PALETTE, &sloped_ground);
            for (i, (&was, &now)) in before.iter().zip(&cells).enumerate() {
                let what = format!("cell {i} of {chunk:?}: {was} then {now}");
                let put =
                    river_put.contains(&now) && river(i) || trace_put.contains(&now) && trace(i);
                match was {
                    0xFFFF => assert!(now == 0xFFFF || put, "{what}"),
                    GRASS => assert!(now == GRASS || now == 0xFFFF || put, "{what}"),
                    _ => {}
                }
            }
            // and an engine all air over the lip: only lianas and shrubs fill it, the rivers and
            // the traces
            let mut cells = [0xFFFF; 4096];
            fill_chunk(&shape, chunk, &mut cells, &PALETTE, &sloped_ground);
            for (i, &now) in cells.iter().enumerate() {
                assert!(
                    [0xFFFF, PALETTE.liana, PALETTE.oak_leaves].contains(&now)
                        || river_put.contains(&now) && river(i)
                        || trace_put.contains(&now) && trace(i),
                    "cell {i} of the air chunk {chunk:?}: {now}"
                );
            }
        }
        // and a chunk far from the abyss is left as it is
        let mut far = [42; 4096];
        assert!(!fill_chunk(
            &shape,
            [100, 0, 100],
            &mut far,
            &PALETTE,
            &sloped_ground
        ));
    }

    #[test]
    #[ignore = "a timing, for a quiet machine: $NATIVE -- --ignored wall_chunks"]
    fn filling_a_thousand_wall_chunks_takes_under_a_second() {
        // the worst case: 1000 chunks each across the wall, from the lip down past the Veil,
        // with their skin, moss, lianas and shrubs
        use std::time::{Duration, Instant};
        let shape = test_shape();
        let mut chunks = Vec::new();
        for k in 0..50 {
            let angle = k as f32 * TAU / 50.0;
            for cy in -15..5 {
                let y = cy * 16 + 8;
                let r = wall_radius(&shape, y.min(TEST_GROUND - 3), angle);
                chunks.push(place((r * angle.cos()) as i32, y, (r * angle.sin()) as i32).1);
            }
        }
        let (mut worst, start) = (Duration::ZERO, Instant::now());
        for &chunk in &chunks {
            let mut cells = [42; 4096];
            let one = Instant::now();
            fill_chunk(
                &shape,
                chunk,
                std::hint::black_box(&mut cells),
                &PALETTE,
                &|_, _| TEST_GROUND,
            );
            worst = worst.max(one.elapsed());
        }
        let took = start.elapsed();
        println!(
            "{} wall chunks in {took:?} ({:?} a chunk, the slowest {worst:?})",
            chunks.len(),
            took / chunks.len() as u32
        );
        assert!(took < Duration::from_secs(1) && worst < Duration::from_millis(100));
    }

    #[test]
    #[ignore = "a timing, for a quiet machine: $NATIVE -- --ignored filling_a_thousand_region"]
    fn filling_a_thousand_region_chunks_takes_under_two_seconds() {
        // 1000 chunks spread evenly over the region of `test_shape`, 10 by 10 by 10 from corner
        // to corner: the engine's far out and under the floor, the shaft's air, the wall, the
        // woods, the needles, the rivers and the traces, as they come
        use std::time::{Duration, Instant};
        let made = Instant::now();
        let shape = test_shape();
        let made = made.elapsed();
        let [(lo, hi)] = regions(&shape.site);
        let (lo, hi) = (lo.map(|v| v.div_euclid(16)), hi.map(|v| v.div_euclid(16)));
        let spread = |k: usize, i: i32| lo[k] + (hi[k] - lo[k]) * i / 9;
        let mut chunks = Vec::new();
        for i in 0..10 {
            for j in 0..10 {
                for k in 0..10 {
                    chunks.push([spread(0, i), spread(1, j), spread(2, k)]);
                }
            }
        }
        let (mut worst, mut changed, start) = (Duration::ZERO, 0, Instant::now());
        for &chunk in &chunks {
            let mut cells = [42; 4096];
            let one = Instant::now();
            changed += usize::from(fill_chunk(
                &shape,
                chunk,
                std::hint::black_box(&mut cells),
                &PALETTE,
                &|_, _| TEST_GROUND,
            ));
            worst = worst.max(one.elapsed());
        }
        let took = start.elapsed();
        println!(
            "{} chunks over the region in {took:?} ({:?} a chunk, the slowest {worst:?}, {changed} \
             changed); the shape made in {made:?}",
            chunks.len(),
            took / chunks.len() as u32
        );
        assert!(took < Duration::from_secs(2) && worst < Duration::from_millis(100));
    }
}
