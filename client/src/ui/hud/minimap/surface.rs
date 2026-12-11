//! The loaded world seen from above, as the minimap draws it: the top visible block of each
//! column, kept per column of chunks and scanned again when its chunks or its blocks change.

use std::collections::BTreeSet;

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
pub use shared::world::cartography::{scan_cell, Surface, MAX_WATER_DEPTH};
use shared::world::{Chunk, ChunkMap};
use shared::CHUNK_SIZE;

/// The columns of chunks scanned in a frame at most, so that entering a world, which brings
/// hundreds of chunks at once, never makes a frame stutter.
pub const COLUMNS_PER_FRAME: usize = 8;

pub(super) const TILE_CELLS: usize = (CHUNK_SIZE * CHUNK_SIZE) as usize;

/// The surface of a column of chunks.
struct ColumnTile {
    /// The heights of the chunks of the column that are loaded.
    chunks: BTreeSet<i32>,
    /// Indexed by `x * CHUNK_SIZE + z`, in local coordinates. `None` for a column with no
    /// visible block, or not scanned yet. Boxed: the map of tiles moves each of them as it
    /// grows, and kilobytes held inline made every growth at a large render distance move tens
    /// of megabytes in one frame.
    cells: Box<[Option<Surface>; TILE_CELLS]>,
    /// The `revision` its cells last changed at, or past the revision it came at: what the world
    /// map draws again (`compose_changes`).
    changed: u64,
}

/// The surface of every column of chunks the client holds.
#[derive(Resource, Default)]
pub struct MinimapSurface {
    tiles: HashMap<IVec2, ColumnTile>,
    /// The columns of chunks to scan again, as their chunks changed.
    dirty: HashSet<IVec2>,
    /// Changes whenever what the map shows changes, so that it is drawn again.
    pub revision: u64,
    /// Changes whenever what the map shows changes near the player, within the reach given to
    /// `scan_dirty`: the minimap shows no more, and the far columns of a large render distance,
    /// scanned a few a frame, would draw it again on every frame.
    pub near_revision: u64,
}

/// The column of chunks of a position, and the index of its cell in the tile.
fn split(x: i32, z: i32) -> (IVec2, usize) {
    let column = IVec2::new(x.div_euclid(CHUNK_SIZE), z.div_euclid(CHUNK_SIZE));
    let cell = x.rem_euclid(CHUNK_SIZE) * CHUNK_SIZE + z.rem_euclid(CHUNK_SIZE);
    (column, cell as usize)
}

/// The loaded chunks of the column of chunks `column` at the heights `chunks`, from the top, with
/// their heights, but those of air: they are found once for the cells of the column.
fn column_chunks<'a>(
    map: &'a ChunkMap,
    column: IVec2,
    chunks: &BTreeSet<i32>,
) -> Vec<(i32, &'a Chunk)> {
    chunks
        .iter()
        .rev()
        .filter_map(|&y| Some((y, map.chunk(IVec3::new(column.x, y, column.y))?)))
        // Most chunks above the ground: nothing to see, and water above them is as deep as the
        // map tells below
        .filter(|(_, chunk)| chunk.uniform() != Some(None))
        .collect()
}

impl MinimapSurface {
    /// A surface for the chunks of `map`, all to scan.
    pub fn of(map: &ChunkMap) -> Self {
        let mut surface = Self::default();
        for chunk in map.chunk_positions() {
            surface.chunk_loaded(chunk);
        }
        surface
    }

    /// What the map shows at `x`, `z`: `None` where nothing is loaded or seen.
    pub fn get(&self, x: i32, z: i32) -> Option<Surface> {
        let (column, cell) = split(x, z);
        self.tiles.get(&column)?.cells[cell]
    }

    /// The cells of the column of chunks `column`, indexed by `x * CHUNK_SIZE + z`.
    pub fn tile(&self, column: IVec2) -> Option<&[Option<Surface>; TILE_CELLS]> {
        self.tiles.get(&column).map(|tile| &*tile.cells)
    }

    /// Every column of chunks held, with its cells.
    pub fn tiles(&self) -> impl Iterator<Item = (IVec2, &[Option<Surface>; TILE_CELLS])> {
        self.tiles
            .iter()
            .map(|(column, tile)| (*column, &*tile.cells))
    }

    /// Whether the column of chunks `column` is held.
    pub fn holds(&self, column: IVec2) -> bool {
        self.tiles.contains_key(&column)
    }

    /// Every column of chunks held, with the `revision` its cells last changed at: those of a
    /// column that came in since a revision count as changed since then.
    pub fn changes(&self) -> impl Iterator<Item = (IVec2, u64)> + '_ {
        self.tiles
            .iter()
            .map(|(column, tile)| (*column, tile.changed))
    }

    /// The first and the last columns of chunks held, along x and z, or `None` when none is.
    pub fn bounds(&self) -> Option<(IVec2, IVec2)> {
        let mut columns = self.tiles.keys();
        let first = *columns.next()?;
        Some(columns.fold((first, first), |(min, max), column| {
            (min.min(*column), max.max(*column))
        }))
    }

    /// A chunk came in: its column is scanned again.
    pub fn chunk_loaded(&mut self, chunk: IVec3) {
        let column = chunk.xz();
        self.tiles
            .entry(column)
            .or_insert_with(|| ColumnTile {
                chunks: BTreeSet::new(),
                cells: Box::new([None; TILE_CELLS]),
                changed: self.revision + 1,
            })
            .chunks
            .insert(chunk.y);
        self.dirty.insert(column);
    }

    /// A chunk went: its column is scanned again, or forgotten with its last chunk. A column
    /// forgotten within `reach` columns of the column `near` moves `near_revision` too.
    pub fn chunk_unloaded(&mut self, chunk: IVec3, near: IVec2, reach: i32) {
        let column = chunk.xz();
        let Some(tile) = self.tiles.get_mut(&column) else {
            return;
        };
        tile.chunks.remove(&chunk.y);
        if tile.chunks.is_empty() {
            self.tiles.remove(&column);
            self.dirty.remove(&column);
            self.revision += 1;
            if (column - near).abs().max_element() <= reach {
                self.near_revision += 1;
            }
        } else {
            self.dirty.insert(column);
        }
    }

    /// The block at `position` changed in `map`: its cell is scanned again, unless its whole
    /// column is about to be. A cell changed within `reach` columns of the column `near` moves
    /// `near_revision` too.
    pub fn block_changed(
        &mut self,
        map: &ChunkMap,
        position: IVec3,
        near: IVec2,
        reach: i32,
    ) -> bool {
        let (column, cell) = split(position.x, position.z);
        if self.dirty.contains(&column) {
            return false;
        }
        let Some(tile) = self.tiles.get_mut(&column) else {
            return false;
        };
        let chunks = column_chunks(map, column, &tile.chunks);
        let surface = scan_cell(&chunks, position.x, position.z);
        if tile.cells[cell] != surface {
            tile.cells[cell] = surface;
            self.revision += 1;
            tile.changed = self.revision;
            if (column - near).abs().max_element() <= reach {
                self.near_revision += 1;
            }
        }
        true
    }

    /// Scans again at most `budget` dirty columns, the nearest to the column `near` first. Those
    /// within `reach` columns of it move `near_revision` too.
    pub fn scan_dirty(&mut self, map: &ChunkMap, near: IVec2, reach: i32, budget: usize) {
        let dirty = self.select_dirty(near, budget);
        self.scan_columns(map, near, reach, dirty);
    }

    pub(super) fn dirty_count(&self) -> usize {
        self.dirty.len()
    }

    pub(super) fn select_dirty(&self, near: IVec2, budget: usize) -> Vec<IVec2> {
        let mut dirty: Vec<IVec2> = self.dirty.iter().copied().collect();
        let distance = |column: &IVec2| (*column - near).abs().max_element();
        // The nearest `budget`, without sorting the thousands of a large render distance
        if budget < dirty.len() {
            dirty.select_nth_unstable_by_key(budget, distance);
            dirty.truncate(budget);
        }
        dirty.sort_by_key(distance);
        dirty
    }

    pub(super) fn scan_columns(
        &mut self,
        map: &ChunkMap,
        near: IVec2,
        reach: i32,
        dirty: Vec<IVec2>,
    ) {
        for column in dirty {
            self.dirty.remove(&column);
            let Some(tile) = self.tiles.get_mut(&column) else {
                continue;
            };
            let origin = column * CHUNK_SIZE;
            let chunks = column_chunks(map, column, &tile.chunks);
            let mut changed = false;
            for (cell, surface) in tile.cells.iter_mut().enumerate() {
                let x = origin.x + cell as i32 / CHUNK_SIZE;
                let z = origin.y + cell as i32 % CHUNK_SIZE;
                let scanned = scan_cell(&chunks, x, z);
                changed |= *surface != scanned;
                *surface = scanned;
            }
            if changed {
                self.revision += 1;
                tile.changed = self.revision;
                if (column - near).abs().max_element() <= reach {
                    self.near_revision += 1;
                }
            }
        }
    }

    /// Whether some columns wait to be scanned.
    pub fn has_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use shared::world::{BlockData, BlockDirection, BlockId, Chunk};

    use super::*;

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    /// A map holding `blocks`, with every chunk they fall in.
    fn map_of(blocks: &[(IVec3, BlockId)]) -> ChunkMap {
        let mut map = ChunkMap::default();
        for &(position, id) in blocks {
            let chunk = position.div_euclid(IVec3::splat(CHUNK_SIZE));
            if !map.is_chunk_loaded(chunk) {
                map.insert_chunk(chunk, Chunk::new());
            }
            map.set_block(position, block(id));
        }
        map
    }

    /// The surface of `map`, fully scanned.
    fn scanned(map: &ChunkMap) -> MinimapSurface {
        let mut surface = MinimapSurface::of(map);
        surface.scan_dirty(map, IVec2::ZERO, i32::MAX, usize::MAX);
        surface
    }

    fn solid(block: BlockId, y: i32) -> Option<Surface> {
        Some(Surface {
            block,
            y,
            water_depth: 0,
        })
    }

    #[test]
    fn the_top_block_of_a_column_is_its_surface() {
        let map = map_of(&[
            (IVec3::new(3, 60, 5), BlockId::Stone),
            (IVec3::new(3, 61, 5), BlockId::Grass),
        ]);
        let surface = scanned(&map);
        assert_eq!(surface.get(3, 5), solid(BlockId::Grass, 61));
        // a column of air in a loaded chunk shows nothing
        assert_eq!(surface.get(4, 5), None);
        // nor does a column of chunks never loaded
        assert_eq!(surface.get(100, 5), None);
    }

    #[test]
    fn glass_and_plants_are_seen_through_and_leaves_are_not() {
        let map = map_of(&[
            (IVec3::new(0, 10, 0), BlockId::Grass),
            (IVec3::new(0, 11, 0), BlockId::TallGrass),
            (IVec3::new(1, 10, 0), BlockId::Sand),
            (IVec3::new(1, 12, 0), BlockId::Glass),
            (IVec3::new(2, 10, 0), BlockId::Grass),
            (IVec3::new(2, 14, 0), BlockId::OakLeaves),
        ]);
        let surface = scanned(&map);
        assert_eq!(surface.get(0, 0), solid(BlockId::Grass, 10));
        assert_eq!(surface.get(1, 0), solid(BlockId::Sand, 10));
        assert_eq!(surface.get(2, 0), solid(BlockId::OakLeaves, 14));
    }

    #[test]
    fn water_keeps_its_depth_down_to_its_floor_or_to_the_deepest_told() {
        let mut blocks = vec![(IVec3::new(0, 5, 0), BlockId::Sand)];
        blocks.extend((6..=8).map(|y| (IVec3::new(0, y, 0), BlockId::Water)));
        // deeper than the map tells apart, across two chunks
        blocks.push((IVec3::new(1, -10, 0), BlockId::Dirt));
        blocks.extend((-9..=12).map(|y| (IVec3::new(1, y, 0), BlockId::Water)));
        let map = map_of(&blocks);
        let surface = scanned(&map);
        let water = |block, y, water_depth| {
            Some(Surface {
                block,
                y,
                water_depth,
            })
        };
        assert_eq!(surface.get(0, 0), water(BlockId::Sand, 8, 3));
        assert_eq!(
            surface.get(1, 0),
            water(BlockId::Water, 12, MAX_WATER_DEPTH)
        );
    }

    #[test]
    fn a_column_reads_its_chunks_from_the_top_and_negative_positions_their_own_cells() {
        let map = map_of(&[
            (IVec3::new(-1, 3, -17), BlockId::Stone),
            (IVec3::new(-1, 40, -17), BlockId::Snow),
            (IVec3::new(-16, -30, -1), BlockId::Dirt),
        ]);
        let surface = scanned(&map);
        assert_eq!(surface.get(-1, -17), solid(BlockId::Snow, 40));
        assert_eq!(surface.get(-16, -1), solid(BlockId::Dirt, -30));
        assert_eq!(surface.get(-2, -17), None);
    }

    #[test]
    fn a_changed_block_rescans_its_cell_only_and_the_revision_moves() {
        let mut map = map_of(&[
            (IVec3::new(0, 10, 0), BlockId::Grass),
            (IVec3::new(1, 10, 0), BlockId::Grass),
        ]);
        let mut surface = scanned(&map);
        let revision = surface.revision;

        map.set_block(IVec3::new(0, 11, 0), block(BlockId::Cobblestone));
        // changed in the map but not told: the other cell keeps what was scanned
        map.set_block(IVec3::new(1, 11, 0), block(BlockId::Cobblestone));
        surface.block_changed(&map, IVec3::new(0, 11, 0), IVec2::ZERO, i32::MAX);
        assert_eq!(surface.get(0, 0), solid(BlockId::Cobblestone, 11));
        assert_eq!(surface.get(1, 0), solid(BlockId::Grass, 10));
        assert!(surface.revision > revision);

        // a change under the surface changes nothing
        let revision = surface.revision;
        map.set_block(IVec3::new(0, 2, 0), block(BlockId::Stone));
        surface.block_changed(&map, IVec3::new(0, 2, 0), IVec2::ZERO, i32::MAX);
        assert_eq!(surface.revision, revision);
    }

    #[test]
    fn an_unloaded_chunk_takes_its_blocks_away_and_the_last_one_its_column() {
        let mut map = map_of(&[
            (IVec3::new(0, 20, 0), BlockId::Snow),
            (IVec3::new(0, 2, 0), BlockId::Stone),
        ]);
        let mut surface = scanned(&map);
        assert_eq!(surface.get(0, 0), solid(BlockId::Snow, 20));

        map.remove_chunk(IVec3::new(0, 1, 0));
        surface.chunk_unloaded(IVec3::new(0, 1, 0), IVec2::ZERO, i32::MAX);
        // shown until the column is scanned again
        assert!(surface.has_dirty());
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, 1);
        assert_eq!(surface.get(0, 0), solid(BlockId::Stone, 2));

        let revision = surface.revision;
        map.remove_chunk(IVec3::ZERO);
        surface.chunk_unloaded(IVec3::ZERO, IVec2::ZERO, i32::MAX);
        assert_eq!(surface.get(0, 0), None);
        assert!(surface.revision > revision);
        assert!(!surface.has_dirty());
    }

    #[test]
    fn the_dirty_columns_nearest_to_the_player_are_scanned_first_within_the_budget() {
        let far = IVec3::new(5 * CHUNK_SIZE, 0, 0);
        let near = IVec3::new(CHUNK_SIZE, 0, 0);
        let map = map_of(&[(far, BlockId::Stone), (near, BlockId::Stone)]);
        let mut surface = MinimapSurface::of(&map);
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, 1);
        assert_eq!(surface.get(near.x, 0), solid(BlockId::Stone, 0));
        assert_eq!(surface.get(far.x, 0), None);
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, 1);
        assert_eq!(surface.get(far.x, 0), solid(BlockId::Stone, 0));
        assert!(!surface.has_dirty());
    }

    #[test]
    fn a_column_beyond_the_reach_moves_the_revision_but_not_the_near_one() {
        let far = IVec3::new(5 * CHUNK_SIZE, 0, 0);
        let near = IVec3::new(CHUNK_SIZE, 0, 0);
        let mut map = map_of(&[(far, BlockId::Stone), (near, BlockId::Stone)]);
        let mut surface = MinimapSurface::of(&map);

        surface.scan_dirty(&map, IVec2::ZERO, 2, 1);
        let (revision, near_revision) = (surface.revision, surface.near_revision);
        assert!(near_revision > 0);
        surface.scan_dirty(&map, IVec2::ZERO, 2, 1);
        assert!(surface.revision > revision);
        assert_eq!(surface.near_revision, near_revision);

        // Nor does a block changed there, nor its column forgotten
        let revision = surface.revision;
        map.set_block(far + IVec3::Y, block(BlockId::Stone));
        surface.block_changed(&map, far + IVec3::Y, IVec2::ZERO, 2);
        assert!(surface.revision > revision);
        let revision = surface.revision;
        surface.chunk_unloaded(IVec3::new(5, 0, 0), IVec2::ZERO, 2);
        assert!(surface.revision > revision);
        assert_eq!(surface.near_revision, near_revision);
        // Near the player, both move it
        map.set_block(near + IVec3::Y, block(BlockId::Stone));
        surface.block_changed(&map, near + IVec3::Y, IVec2::ZERO, 2);
        assert!(surface.near_revision > near_revision);
        let near_revision = surface.near_revision;
        surface.chunk_unloaded(IVec3::new(1, 0, 0), IVec2::ZERO, 2);
        assert!(surface.near_revision > near_revision);
    }
    /// The columns of a render distance of 64 coming in, then the player walking across the
    /// world, the far edge coming in and the back edge going: the worst call and the total time
    /// of `chunk_loaded` and `chunk_unloaded`. Run it in release:
    ///
    /// ```sh
    /// cargo test -p client --release --lib bench_minimap_churn -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "benchmark"]
    fn bench_minimap_churn() {
        use std::hint::black_box;
        use web_time::{Duration, Instant};

        const RADIUS: i32 = 64;
        const STEPS: i32 = 128;
        const ROUNDS: usize = 5;
        let mut worst = Duration::ZERO;
        let mut total = Duration::ZERO;
        let mut timed = |f: &mut dyn FnMut()| {
            let start = Instant::now();
            f();
            let spent = start.elapsed();
            worst = worst.max(spent);
            total += spent;
        };
        for _ in 0..ROUNDS {
            let mut surface = MinimapSurface::default();
            for x in -RADIUS..=RADIUS {
                for z in -RADIUS..=RADIUS {
                    timed(&mut || surface.chunk_loaded(IVec3::new(x, 0, z)));
                }
            }
            for step in 0..STEPS {
                for z in -RADIUS..=RADIUS {
                    timed(&mut || surface.chunk_loaded(IVec3::new(step + RADIUS + 1, 0, z)));
                    timed(&mut || {
                        surface.chunk_unloaded(IVec3::new(step - RADIUS, 0, z), IVec2::ZERO, 0)
                    });
                }
            }
            black_box(&surface);
        }
        let side = (2 * RADIUS + 1) as usize;
        println!(
            "bench_minimap_churn: {} columns, {ROUNDS} rounds: worst call {:.3} ms, total {:.1} ms",
            side * side,
            worst.as_secs_f64() * 1e3,
            total.as_secs_f64() * 1e3,
        );
    }
}
