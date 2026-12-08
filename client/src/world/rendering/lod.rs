//! The coarse levels of detail of the far groups (`Shading::Half`, `Shading::Quarter`): a group
//! is meshed from its blocks downsampled `k` times along each axis, `k` = 2 or 4, with the
//! game's own mesher, then drawn `k` times larger. Built from the chunks the player holds, so a
//! cliff, an overhang or the wall of a shaft keeps its shape, which a height map would not.
//!
//! A coarse cell `c` holds the blocks from `k·c` to `k·c + k − 1`. It is filled when at least
//! half of them fill their cell (`fills`), with the block most common in its highest layer that
//! holds one: the grass of a meadow, the sand of a beach, the stone of a wall. Else it holds a
//! liquid when most of the rest is that liquid, else air. Decorations (grass, flowers) and blocks
//! thinner than a cell are dropped.
//!
//! Seams: a group coarser than a neighbour draws its faces against it as if it were air (a
//! skirt, bit `side` of `skirts`, `side` as `meshing::bucket_side`), so that nothing of the finer
//! group's ground is left open where the coarse ground is lower. The finer group is meshed as
//! ever: the near view is unchanged. The camera stands on the side of the finer groups, the
//! nearer: from there the coarse ground is closed.

use bevy::math::IVec3;
use shared::{
    world::{BlockData, BlockDirection, BlockId, BlockTransparency, Chunk, ChunkMap},
    CHUNK_SIZE,
};

use crate::world::GROUP_WIDTH;

use super::lighting::LightVolume;

/// How many blocks wide a group is.
const GROUP_BLOCKS: i32 = GROUP_WIDTH * CHUNK_SIZE;

/// The cells a group of coarseness `k` is meshed from, in coarse coordinates (a coarse cell is
/// `k` blocks wide, a coarse chunk `CHUNK_SIZE` coarse cells).
pub(crate) struct CoarseGroup {
    /// The coarse chunks of the group's cells and of one cell around them.
    pub map: ChunkMap,
    /// The coarse chunk that holds the group's cells.
    pub chunk: IVec3,
    /// The group's cells in `chunk`, local, from the first to past the last.
    pub region: (IVec3, IVec3),
    /// The light of the coarse cells, from that of the blocks.
    pub light: LightVolume,
    /// Where `chunk` starts, in blocks, from the origin of the group.
    pub offset: IVec3,
}

/// Whether a block fills its cell for the coarse levels: the whole blocks, drawn as cubes or
/// cut out (leaves).
fn fills(block: &BlockData) -> bool {
    matches!(
        block.id.get_visibility(),
        BlockTransparency::Solid | BlockTransparency::Transparent
    )
}

fn is_liquid(block: &BlockData) -> bool {
    block.id.get_visibility() == BlockTransparency::Liquid
}

/// The block of the coarse cell `cell` of coarseness `k`, from the blocks of `fine`: see the
/// module. `None` for air.
pub(crate) fn coarse_cell(fine: &ChunkMap, cell: IVec3, k: i32) -> Option<BlockData> {
    let base = cell * k;
    let chunk_pos = base.div_euclid(IVec3::splat(CHUNK_SIZE));
    let chunk = fine.chunk(chunk_pos)?;
    let cell_block = |block: &BlockData| BlockData::new(block.id, BlockDirection::Front);
    if let Some(uniform) = chunk.uniform() {
        return uniform
            .filter(|block| fills(block) || is_liquid(block))
            .map(cell_block);
    }
    let local = base - chunk_pos * CHUNK_SIZE;
    let blocks = (k * k * k) as usize;
    let mut filled = 0;
    let mut top: Option<BlockId> = None;
    let mut layer: Vec<(BlockId, u32)> = Vec::new();
    let mut liquid: Option<(BlockId, usize)> = None;
    for dy in (0..k).rev() {
        layer.clear();
        for dx in 0..k {
            for dz in 0..k {
                let Some(block) = chunk.get(local + IVec3::new(dx, dy, dz)) else {
                    continue;
                };
                if fills(block) {
                    filled += 1;
                    match layer.iter_mut().find(|(id, _)| *id == block.id) {
                        Some((_, count)) => *count += 1,
                        None => layer.push((block.id, 1)),
                    }
                } else if is_liquid(block) {
                    let (id, count) = liquid.get_or_insert((block.id, 0));
                    if *id == block.id {
                        *count += 1;
                    }
                }
            }
        }
        if top.is_none() {
            // The first of the most common, for the same cells to give the same block
            top = layer
                .iter()
                .rev()
                .max_by_key(|(_, count)| *count)
                .map(|(id, _)| *id);
        }
    }
    if filled * 2 >= blocks {
        return top.map(|id| BlockData::new(id, BlockDirection::Front));
    }
    liquid
        .filter(|(_, count)| *count * 2 >= blocks - filled)
        .map(|(id, _)| BlockData::new(id, BlockDirection::Front))
}

/// The coarse cells of the group `group` at coarseness `k` and of one cell around them, from
/// the blocks of `fine`, lit from `light`, the light of the blocks (`LightVolume::of_chunks`
/// over the chunks of the group). The cells across a side of `skirts` are left as air.
pub(crate) fn coarse_group(
    fine: &ChunkMap,
    light: &LightVolume,
    group: IVec3,
    k: i32,
    skirts: u8,
) -> CoarseGroup {
    let cells = GROUP_BLOCKS / k;
    let first = group * cells;
    let low = first - IVec3::ONE;
    let high = first + IVec3::splat(cells + 1);
    // The cells, x major then y then z, read by the light without looking through the chunks
    let span = high - low;
    let index = |cell: IVec3| {
        let at = cell - low;
        ((at.x * span.y + at.y) * span.z + at.z) as usize
    };
    let mut cells_of: Vec<Option<BlockData>> = vec![None; (span.x * span.y * span.z) as usize];
    for x in low.x..high.x {
        for y in low.y..high.y {
            for z in low.z..high.z {
                let cell = IVec3::new(x, y, z);
                let skirted = (0..3).any(|axis| {
                    let side = if cell[axis] < first[axis] {
                        axis * 2 + 1
                    } else if cell[axis] >= first[axis] + cells {
                        axis * 2
                    } else {
                        return false;
                    };
                    skirts & 1 << side != 0
                });
                if !skirted {
                    cells_of[index(cell)] = coarse_cell(fine, cell, k);
                }
            }
        }
    }
    // Every coarse chunk the cells reach, empty or not, as the mesher reads them
    let size = IVec3::splat(CHUNK_SIZE);
    let first_chunk = low.div_euclid(size);
    let chunks_span = (high - IVec3::ONE).div_euclid(size) - first_chunk + IVec3::ONE;
    let chunk_index = |chunk_pos: IVec3| {
        let at = chunk_pos - first_chunk;
        ((at.x * chunks_span.y + at.y) * chunks_span.z + at.z) as usize
    };
    let mut chunks: Vec<Chunk> = (0..chunks_span.x * chunks_span.y * chunks_span.z)
        .map(|_| Chunk::default())
        .collect();
    for x in low.x..high.x {
        for y in low.y..high.y {
            for z in low.z..high.z {
                let cell = IVec3::new(x, y, z);
                if let Some(block) = cells_of[index(cell)] {
                    let chunk_pos = cell.div_euclid(size);
                    chunks[chunk_index(chunk_pos)].set(cell - chunk_pos * CHUNK_SIZE, block);
                }
            }
        }
    }
    let mut map = ChunkMap::default();
    for (at, chunk) in chunks.into_iter().enumerate() {
        let at = at as i32;
        let local = IVec3::new(
            at / (chunks_span.y * chunks_span.z),
            at / chunks_span.z % chunks_span.y,
            at % chunks_span.z,
        );
        map.insert_chunk(first_chunk + local, chunk);
    }
    let light = LightVolume::coarse(light, (low, span), k, |cell| cells_of[index(cell)]);
    let chunk = first.div_euclid(size);
    let local = first - chunk * CHUNK_SIZE;
    CoarseGroup {
        map,
        chunk,
        region: (local, local + IVec3::splat(cells)),
        light,
        offset: chunk * CHUNK_SIZE * k - group * GROUP_BLOCKS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rendering::lighting::TerrainPrior;
    use crate::world::rendering::meshing::{coarse_group_mesh, BlockLooks};
    use bevy::math::Vec3;

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    /// A map of the chunk at the origin, `fill` saying the block at each position.
    fn map_of(fill: impl Fn(IVec3) -> Option<BlockId>) -> ChunkMap {
        let mut chunk = Chunk::new();
        for x in 0..CHUNK_SIZE {
            for y in 0..CHUNK_SIZE {
                for z in 0..CHUNK_SIZE {
                    let pos = IVec3::new(x, y, z);
                    if let Some(id) = fill(pos) {
                        chunk.set(pos, block(id));
                    }
                }
            }
        }
        let mut map = ChunkMap::default();
        map.insert_chunk(IVec3::ZERO, chunk);
        map
    }

    #[test]
    fn a_coarse_cell_is_filled_when_half_of_its_blocks_are_with_the_block_of_its_top() {
        // Stone up to y 4, grass on it at y 5, water above it up to y 9
        let map = map_of(|pos| match pos.y {
            0..=4 => Some(BlockId::Stone),
            5 => Some(BlockId::Grass),
            6..=9 => Some(BlockId::Water),
            _ => None,
        });
        // y 4 and 5: half stone half grass, grass on top
        assert_eq!(
            coarse_cell(&map, IVec3::new(0, 2, 0), 2),
            Some(block(BlockId::Grass))
        );
        assert_eq!(
            coarse_cell(&map, IVec3::new(0, 1, 0), 2),
            Some(block(BlockId::Stone))
        );
        // y 4 to 7: half filled, the grass on top
        assert_eq!(
            coarse_cell(&map, IVec3::new(0, 1, 0), 4),
            Some(block(BlockId::Grass))
        );
        // y 6 and 7, y 8 and 9: water
        assert_eq!(
            coarse_cell(&map, IVec3::new(1, 3, 1), 2),
            Some(block(BlockId::Water))
        );
        assert_eq!(
            coarse_cell(&map, IVec3::new(1, 4, 1), 2),
            Some(block(BlockId::Water))
        );
        // y 8 to 11: half water, half air
        assert_eq!(
            coarse_cell(&map, IVec3::new(0, 2, 0), 4),
            Some(block(BlockId::Water))
        );
        // y 10 and 11: air
        assert_eq!(coarse_cell(&map, IVec3::new(0, 5, 0), 2), None);
        // Not loaded: air
        assert_eq!(coarse_cell(&map, IVec3::new(0, 8, 0), 2), None);
    }

    /// Stone under the height 10 in the chunks from -3 to 4 along x and z, and from -1 to 1 up.
    fn flat_ground() -> ChunkMap {
        let mut map = ChunkMap::default();
        for x in -3..=4 {
            for y in -1..=1 {
                for z in -3..=4 {
                    let mut chunk = Chunk::new();
                    for local in
                        (0..CHUNK_SIZE.pow(3)).map(|i| IVec3::new(i / 256, i / 16 % 16, i % 16))
                    {
                        if y * CHUNK_SIZE + local.y < 10 {
                            chunk.set(local, block(BlockId::Stone));
                        }
                    }
                    map.insert_chunk(IVec3::new(x, y, z), chunk);
                }
            }
        }
        map
    }

    /// The triangles and the box of the solid faces of the group `group` of `fine` at
    /// coarseness `k`, with `skirts`.
    fn coarse_mesh(fine: &ChunkMap, group: IVec3, k: i32, skirts: u8) -> (usize, Vec3, Vec3) {
        let chunks: Vec<IVec3> = fine.chunk_positions().collect();
        let light = LightVolume::of_chunks(fine, &chunks, &mut TerrainPrior::new(None));
        let looks = BlockLooks::new(&std::collections::HashMap::from([(
            "_Default".to_string(),
            0,
        )]));
        let coarse = coarse_group(fine, &light, group, k, skirts);
        let meshes = coarse_group_mesh(&coarse, k, &looks);
        let (min, max) = meshes
            .solid
            .iter()
            .flatten()
            .fold((Vec3::MAX, Vec3::MIN), |(min, max), (_, aabb)| {
                (min.min(aabb.min().into()), max.max(aabb.max().into()))
            });
        (meshes.solid_triangles(), min, max)
    }

    #[test]
    fn a_flat_ground_is_one_coarse_rectangle_at_the_height_its_cells_round_to() {
        let fine = flat_ground();
        // y 8 and 9 fill the cells of 2: the top stays at 10, one rectangle over the group
        let (triangles, min, max) = coarse_mesh(&fine, IVec3::ZERO, 2, 0);
        assert_eq!(triangles, 2);
        assert_eq!(
            (min, max),
            (Vec3::new(0., 10., 0.), Vec3::new(32., 10., 32.))
        );
        // y 8 to 11 half fill the cells of 4: the top rises to 12. A group in the second half
        // of its coarse chunk is meshed alone, in its own place
        for group in [IVec3::ZERO, IVec3::new(1, 0, 1), IVec3::new(-1, 0, 0)] {
            let (triangles, min, max) = coarse_mesh(&fine, group, 4, 0);
            assert_eq!(triangles, 2, "{group}");
            assert_eq!(
                (min, max),
                (Vec3::new(0., 12., 0.), Vec3::new(32., 12., 32.))
            );
        }
    }

    #[test]
    fn a_skirt_closes_the_side_of_a_coarse_group_against_a_finer_one() {
        let fine = flat_ground();
        // Against +x, the cells from 0 to 10 high are drawn as against air
        let (triangles, min, max) = coarse_mesh(&fine, IVec3::ZERO, 2, 1);
        assert_eq!(triangles, 4);
        assert_eq!(
            (min, max),
            (Vec3::new(0., 0., 0.), Vec3::new(32., 10., 32.))
        );
        // Against -z too, at coarseness 4: 12 high, each side in two rectangles, the top cells
        // lit by the sky over the stone of the finer group, those under them dark
        let (triangles, min, max) = coarse_mesh(&fine, IVec3::ZERO, 4, 1 | 1 << 5);
        assert_eq!(triangles, 10);
        assert_eq!(
            (min, max),
            (Vec3::new(0., 0., 0.), Vec3::new(32., 12., 32.))
        );
    }

    #[test]
    fn a_coarse_cell_of_fewer_than_half_its_blocks_is_air_and_a_decoration_fills_nothing() {
        // One pillar of a block across: a quarter of a cell of 2
        let map = map_of(|pos| (pos.x == 0 && pos.z == 0).then_some(BlockId::OakLog));
        assert_eq!(coarse_cell(&map, IVec3::ZERO, 2), None);
        // A floor of one block: half of a cell of 2
        let map = map_of(|pos| (pos.y == 0).then_some(BlockId::Stone));
        assert_eq!(
            coarse_cell(&map, IVec3::ZERO, 2),
            Some(block(BlockId::Stone))
        );
        assert_eq!(coarse_cell(&map, IVec3::ZERO, 4), None);
        // Tall grass is no block
        let map = map_of(|pos| (pos.y < 2).then_some(BlockId::TallGrass));
        assert_eq!(coarse_cell(&map, IVec3::ZERO, 2), None);
    }
}
