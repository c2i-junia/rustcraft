//! The abyss written into a chunk of block numbers.

use crate::{column, regions, water_level, Box3, Cell, Column, Material, Shape};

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
    pub oak_log: u16,
    pub jungle_log: u16,
    pub jungle_leaves: u16,
    pub hewn_stone: u16,
    pub polished_basalt: u16,
    pub basalt: u16,
    pub lantern: u16,
    pub glyph: u16,
    pub chain: u16,
    pub bracket: u16,
    pub cliff_beard: u16,
    pub plume: u16,
    pub leaning_log: u16,
    pub leaning_leaves: u16,
    pub lantern_fruit: u16,
    pub nest: u16,
    pub wyvern_egg: u16,
    pub travertine: u16,
    pub glowcap: u16,
    pub reed: u16,
    pub tall_grass: u16,
    pub fern: u16,
    pub blossom: u16,
    pub gloomrock: u16,
    /// The light crystals, solid then in clusters: teal, amber, violet.
    pub crystals: [u16; 3],
    pub clusters: [u16; 3],
    pub gravity_crystal: u16,
    pub umbral_log: u16,
    pub umbral_leaves: u16,
    pub underturf: u16,
    pub hanging_grass: u16,
    pub hanging_fern: u16,
    pub glowmoss: u16,
    pub lake_light: u16,
    pub waymark: u16,
    /// The engine's blocks that are not ground: logs, leaves and plants, which a face leaves as
    /// they are, so that no stone or moss hangs in a tree.
    pub soft: BlockSet,
    /// The engine's water plants (kelp, seagrass), which hold the water they stand in: the dam
    /// takes them for that water.
    pub submerged: BlockSet,
    /// The engine's leaves and the vines on them, which a pruned cell clears.
    pub canopy: BlockSet,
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
            Material::Falls => self.water,
            Material::OakLog => self.oak_log,
            Material::JungleLog => self.jungle_log,
            Material::JungleLeaves => self.jungle_leaves,
            Material::HewnStone => self.hewn_stone,
            Material::PolishedBasalt => self.polished_basalt,
            Material::Basalt => self.basalt,
            Material::Lantern => self.lantern,
            Material::Glyph => self.glyph,
            Material::Chain => self.chain,
            Material::Bracket => self.bracket,
            Material::CliffBeard => self.cliff_beard,
            Material::Plume => self.plume,
            Material::LeaningLog => self.leaning_log,
            Material::LeaningLeaves => self.leaning_leaves,
            Material::LanternFruit => self.lantern_fruit,
            Material::Nest => self.nest,
            Material::WyvernEgg => self.wyvern_egg,
            Material::Travertine => self.travertine,
            Material::Glowcap => self.glowcap,
            Material::Reed => self.reed,
            Material::TallGrass => self.tall_grass,
            Material::Fern => self.fern,
            Material::Blossom => self.blossom,
            Material::Gloomrock => self.gloomrock,
            Material::CrystalTeal => self.crystals[0],
            Material::CrystalAmber => self.crystals[1],
            Material::CrystalViolet => self.crystals[2],
            Material::ClusterTeal => self.clusters[0],
            Material::ClusterAmber => self.clusters[1],
            Material::ClusterViolet => self.clusters[2],
            Material::GravityCrystal(_) => self.gravity_crystal,
            Material::UmbralLog => self.umbral_log,
            Material::UmbralLeaves => self.umbral_leaves,
            Material::Underturf => self.underturf,
            Material::HangingGrass => self.hanging_grass,
            Material::HangingFern => self.hanging_fern,
            Material::Glowmoss => self.glowmoss,
            Material::LakeLight => self.lake_light,
            Material::Waymark => self.waymark,
        }
    }
}

/// Changes the 4096 cells of the chunk `chunk` (in chunks), indexed `(x * 16 + y) * 16 + z`,
/// over the engine's ground `ground(x, z)`; returns whether any changed. The levels of the
/// water are left out (`fill_chunk_from`).
pub fn fill_chunk(
    shape: &Shape,
    chunk: [i32; 3],
    cells: &mut [u16; 4096],
    palette: &Palette,
    ground: &dyn Fn(i32, i32) -> i32,
) -> bool {
    if !chunk_in_regions(shape, chunk) {
        return false;
    }
    let columns = chunk_columns(shape, chunk[0], chunk[2], ground);
    fill_chunk_from(&columns, chunk[1], cells, &mut Vec::new(), palette)
}

/// Whether the chunk `chunk` (in chunks) meets the regions of the shape: those of no other
/// chunk change.
pub fn chunk_in_regions(shape: &Shape, chunk: [i32; 3]) -> bool {
    let min = chunk.map(|c| c * 16);
    let max = min.map(|m| m + 15);
    let meets = |(lo, hi): &Box3| (0..3).all(|k| min[k] <= hi[k] && lo[k] <= max[k]);
    regions(&shape.site).iter().any(meets)
}

/// The 256 columns of the chunk column `(cx, cz)` (in chunks), indexed `x * 16 + z`, over the
/// engine's ground `ground(x, z)`: what `fill_chunk_from` reads, the same for each chunk of
/// the column, which may keep them for the next (a column remembers what its cells asked, the
/// same whichever chunk asked first).
pub fn chunk_columns<'a>(
    shape: &'a Shape,
    cx: i32,
    cz: i32,
    ground: &dyn Fn(i32, i32) -> i32,
) -> Vec<Column<'a>> {
    let (x0, z0) = (cx * 16, cz * 16);
    (0..256)
        .map(|i| {
            let (wx, wz) = (x0 + i / 16, z0 + i % 16);
            column(shape, wx, wz, ground(wx, wz))
        })
        .collect()
}

/// `fill_chunk` for the chunk at the height `cy` (in chunks) of the chunk column whose columns
/// are `columns` (`chunk_columns`), which meets the regions (`chunk_in_regions`). The levels of
/// the water that is not a source (`water_level`) are pushed to `levels`, by index.
pub fn fill_chunk_from(
    columns: &[Column],
    cy: i32,
    cells: &mut [u16; 4096],
    levels: &mut Vec<(usize, u8)>,
    palette: &Palette,
) -> bool {
    assert_eq!(columns.len(), 256, "the columns of a chunk column");
    let min_y = cy * 16;
    let mut changed = false;
    // where the engine left air or a liquid (a fill writes there)
    let open = |engine: u16| {
        engine == palette.air
            || engine == palette.water
            || engine == palette.lava
            || palette.submerged.contains(engine)
    };
    for x in 0..16 {
        for z in 0..16 {
            let column = &columns[x * 16 + z];
            let shaped: [Cell; 16] = std::array::from_fn(|y| column.cell(min_y + y as i32));
            for y in 0..16 {
                let index = (x * 16 + y) * 16 + z;
                let engine = cells[index];
                let cell = shaped[y];
                let above = || match shaped.get(y + 1) {
                    Some(&above) => above,
                    None => column.cell(min_y + 16),
                };
                if let Some(level) = water_level(cell, above) {
                    levels.push((index, level));
                }
                let new = match cell {
                    Cell::Keep => engine,
                    Cell::Dam
                        if engine == palette.water
                            || engine == palette.lava
                            || palette.submerged.contains(engine) =>
                    {
                        palette.limestone
                    }
                    Cell::Dam => engine,
                    Cell::Pruned if palette.canopy.contains(engine) => palette.air,
                    Cell::Pruned
                        if engine == palette.water
                            || engine == palette.lava
                            || palette.submerged.contains(engine) =>
                    {
                        palette.limestone
                    }
                    Cell::Pruned => engine,
                    Cell::Air => palette.air,
                    Cell::Face(_) if engine == palette.air || palette.soft.contains(engine) => {
                        engine
                    }
                    // no grass under a block of the engine's ground (its top over `ground`): the
                    // block over it, not yet written (none known over the chunk's top)
                    Cell::Fill(Material::Grass)
                        if open(engine)
                            && y < 15
                            && !open(cells[index + 16])
                            && !palette.soft.contains(cells[index + 16]) =>
                    {
                        palette.dirt
                    }
                    Cell::Fill(material) if open(engine) => palette.of(material),
                    Cell::Fill(_) => engine,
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
                Cell::Dam | Cell::Pruned => [42, 3, 3, 3],
                Cell::Face(m) | Cell::Put(m) => [PALETTE.of(m); 4],
                Cell::Fill(m) => [42, PALETTE.of(m), PALETTE.of(m), PALETTE.of(m)],
            };
            assert_eq!(
                [stone[i], water[i], lava[i], plant[i]],
                expected,
                "{cell:?} at {i}"
            );
        }
    }

    #[test]
    fn a_cave_under_the_lip_is_plugged() {
        // the engine's ground, grass on stone, with a cave right under it (its 6 rows under the
        // grass all air): around the lip, out of the rivers and the traces, no
        // cell the engine kept in the lip's band stands over air joined to the shaft's
        use std::collections::{HashMap, HashSet};
        const STONE: u16 = 42;
        const GRASS: u16 = 44;
        let g = TEST_GROUND;
        let engine = |y: i32| match g - y {
            0 => GRASS,
            1..=6 => 0xFFFF,
            d if d > 6 => STONE,
            _ => 0xFFFF,
        };
        let mut looked = 0;
        for k in 0..48 {
            let angle = 0.05 + k as f32 * TAU / 48.0;
            let at = |t: i32| {
                (
                    (t as f32 * angle.cos()).round() as i32,
                    (t as f32 * angle.sin()).round() as i32,
                )
            };
            let (lx, lz) = (150..300)
                .map(at)
                .find(|&(x, z)| {
                    crate::wall::wall_cell(&column(tested(), x, z, g), g - 3) != Cell::Air
                })
                .expect("the lip");
            let (xs, ys, zs) = (lx - 8..=lx + 8, g - 12..=g + 2, lz - 8..=lz + 8);
            let columns: HashMap<(i32, i32), Column> = xs
                .clone()
                .flat_map(|x| zs.clone().map(move |z| (x, z)))
                .map(|(x, z)| ((x, z), column(tested(), x, z, g)))
                .collect();
            if columns
                .values()
                .any(|c| crate::rivers::tests::in_band(c) || crate::traces::tests::in_a_trace(c))
            {
                continue;
            }
            looked += 1;
            // the box written by the chunks that hold it
            let mut chunks: HashMap<[i32; 3], [u16; 4096]> = HashMap::new();
            for &(x, z) in columns.keys() {
                for y in ys.clone() {
                    let chunk = place(x, y, z).1;
                    chunks.entry(chunk).or_insert_with(|| {
                        let mut cells = [0; 4096];
                        for (j, cell) in cells.iter_mut().enumerate() {
                            *cell = engine(chunk[1] * 16 + (j / 16 % 16) as i32);
                        }
                        fill_chunk(tested(), chunk, &mut cells, &PALETTE, &|_, _| g);
                        cells
                    });
                }
            }
            let block = |x: i32, y: i32, z: i32| {
                let (i, chunk) = place(x, y, z);
                chunks[&chunk][i]
            };
            let inside =
                |x: i32, y: i32, z: i32| xs.contains(&x) && ys.contains(&y) && zs.contains(&z);
            // the air joined to the shaft's, from its carved cells
            let mut joined = HashSet::new();
            let mut todo: Vec<(i32, i32, i32)> = Vec::new();
            for (&(x, z), c) in &columns {
                for y in ys.clone() {
                    if c.cell(y) == Cell::Air {
                        todo.push((x, y, z));
                    }
                }
            }
            while let Some((x, y, z)) = todo.pop() {
                if !inside(x, y, z) || block(x, y, z) != 0xFFFF || !joined.insert((x, y, z)) {
                    continue;
                }
                for (dx, dy, dz) in [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ] {
                    todo.push((x + dx, y + dy, z + dz));
                }
            }
            // a block the engine made (kept, or left by the band's fill) over the engine's own
            // air joined to the shaft's; over the shaft's carved air, it is the lip's overhang
            for (&(x, z), c) in &columns {
                for y in g - crate::wall::LIP_BAND..=g {
                    let kept = matches!(
                        c.cell(y),
                        Cell::Keep | Cell::Dam | Cell::Pruned | Cell::Fill(_)
                    );
                    let cave_under = c.cell(y - 1) != Cell::Air && joined.contains(&(x, y - 1, z));
                    assert!(
                        !(kept && block(x, y, z) != 0xFFFF && cave_under),
                        "angle {angle}: ({x}, {y}, {z}) kept over a cave open to the shaft"
                    );
                }
            }
        }
        assert!(looked >= 12, "{looked} places looked at");
    }

    /// The chunks across the lip, at its ground.
    fn lip_chunks() -> Vec<[i32; 3]> {
        let mut chunks: Vec<[i32; 3]> = Vec::new();
        for k in 0..24 {
            let angle = 0.1 + k as f32 * TAU / 24.0;
            for r in 150..260 {
                let (x, z) = (
                    (r as f32 * angle.cos()) as i32,
                    (r as f32 * angle.sin()) as i32,
                );
                let chunk = place(x, TEST_GROUND - 4, z).1;
                if !chunks.contains(&chunk) {
                    chunks.push(chunk);
                }
            }
        }
        chunks
    }

    #[test]
    fn the_lips_band_fills_the_air_and_the_liquids_and_keeps_the_solids() {
        // stone, ores and the engine's dirt stay; its air, water, lava and water plants are
        // filled
        let chunks = lip_chunks();
        let kelp = Palette {
            submerged: BlockSet::of([60]),
            ..PALETTE
        };
        let mut filled = 0;
        for chunk in chunks {
            let cells = shaped(chunk);
            let engines = [42, 43, 0xFFFF, PALETTE.water, PALETTE.lava, 60];
            let after = engines.map(|engine| fill(chunk, engine, &kelp).0);
            for (i, &cell) in cells.iter().enumerate() {
                let Cell::Fill(m) = cell else {
                    continue;
                };
                filled += 1;
                let m = PALETTE.of(m);
                assert_eq!(
                    after.map(|c| c[i]),
                    [42, 43, m, m, m, m],
                    "{cell:?} at {i} of {chunk:?}"
                );
            }
        }
        assert!(filled > 1000, "{filled} filled cells");
    }

    #[test]
    fn the_lips_grass_is_dirt_under_a_block_of_the_engine() {
        // the engine's air with, or without, a block over the ground (its top over `ground`, an
        // overhang): no grass under it, grass in the open
        let palette = Palette {
            soft: BlockSet::of([50]),
            ..PALETTE
        };
        let mut grassed = 0;
        for chunk in lip_chunks() {
            let cells = shaped(chunk);
            for over in [None, Some(42), Some(50)] {
                let mut c = [0xFFFF; 4096];
                if let Some(block) = over {
                    for i in 0..4096 {
                        if chunk[1] * 16 + (i / 16 % 16) as i32 == TEST_GROUND + 1 {
                            c[i] = block;
                        }
                    }
                }
                fill_chunk(tested(), chunk, &mut c, &palette, &|_, _| TEST_GROUND);
                for (i, &cell) in cells.iter().enumerate() {
                    if cell != Cell::Fill(Material::Grass) {
                        continue;
                    }
                    grassed += 1;
                    let expected = match over {
                        Some(42) => PALETTE.dirt,
                        _ => PALETTE.grass,
                    };
                    assert_eq!(c[i], expected, "under {over:?} at {i} of {chunk:?}");
                }
            }
        }
        assert!(grassed > 300, "{grassed} grassed cells");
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
            let river_put = [PALETTE.water, PALETTE.limestone];
            let trace_put = [
                PALETTE.hewn_stone,
                PALETTE.polished_basalt,
                PALETTE.basalt,
                PALETTE.lantern,
                PALETTE.glyph,
                PALETTE.chain,
            ];
            // whether `now` fills the cell `i` of the chunk as the lip's band does, where the
            // engine left air: in its rows (the ground and the `LIP_BAND` under it), out of the
            // shaft's air and in its skin (near that air, or beside a column's), grass on the
            // ground, dirt under it, the skin's stone or moss under them
            let lip = |i: usize, now: u16| {
                let (c, y) = (of(i), chunk[1] * 16 + (i / 16 % 16) as i32);
                let site = &shape.site;
                let (dx, dz) = (i64::from(c.x - site.x), i64::from(c.z - site.z));
                let filled = match c.ground - y {
                    0 => now == PALETTE.grass,
                    d if d < crate::wall::LIP_ROWS => now == PALETTE.dirt,
                    _ => now == PALETTE.moss || PALETTE.stones.contains(&now),
                };
                (0..=crate::wall::LIP_BAND).contains(&(c.ground - y))
                    && !crate::wall::in_shaft_air(&shape, dx, dz, y, c.ground)
                    && crate::wall::in_skin(&c, y)
                    && filled
            };
            // whether `now` is a shelf, a beard, a plume or a leaning tree's log or leaf the
            // shape put or filled in the cell `i`: the staircases, the plumes and the leaning
            // trees fill the air
            let grown = |i: usize, now: u16| {
                let y = chunk[1] * 16 + (i / 16 % 16) as i32;
                match of(i).cell(y) {
                    Cell::Put(m) | Cell::Fill(m) => {
                        matches!(
                            m,
                            Material::Bracket
                                | Material::CliffBeard
                                | Material::Plume
                                | Material::LeaningLog
                                | Material::LeaningLeaves
                        ) && now == PALETTE.of(m)
                    }
                    _ => false,
                }
            };
            let before = cells;
            fill_chunk(&shape, chunk, &mut cells, &PALETTE, &sloped_ground);
            for (i, (&was, &now)) in before.iter().zip(&cells).enumerate() {
                let what = format!("cell {i} of {chunk:?}: {was} then {now}");
                let put = river_put.contains(&now) && river(i)
                    || trace_put.contains(&now) && trace(i)
                    || lip(i, now)
                    || grown(i, now);
                match was {
                    0xFFFF => assert!(now == 0xFFFF || put, "{what}"),
                    GRASS => assert!(now == GRASS || now == 0xFFFF || put, "{what}"),
                    _ => {}
                }
            }
            // and an engine all air over the lip: only lianas and shrubs fill it, the rivers, the
            // traces, the lip's band, the staircases, the plumes and the leaning trees
            let mut cells = [0xFFFF; 4096];
            fill_chunk(&shape, chunk, &mut cells, &PALETTE, &sloped_ground);
            for (i, &now) in cells.iter().enumerate() {
                assert!(
                    [0xFFFF, PALETTE.liana, PALETTE.oak_leaves].contains(&now)
                        || river_put.contains(&now) && river(i)
                        || trace_put.contains(&now) && trace(i)
                        || lip(i, now)
                        || grown(i, now),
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
    fn filling_a_thousand_wall_chunks_takes_under_a_second_and_a_half() {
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
        // 1.5 s, not 1: the precipice's wall (its beds, flutes, skin, moss, lianas and shrubs)
        // fills these 1000 chunks in 0.94 to 0.99 s, too near a second to hold on a machine
        // that is not quite quiet (a chunk takes about 1 ms, and the slowest is still held
        // under the engine's 100 ms)
        assert!(took < Duration::from_millis(1500) && worst < Duration::from_millis(100));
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
