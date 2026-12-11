//! How an edit changes the cells of one chunk, keeping what each held before, so that it can be
//! put back (`restore`) and done again from what `restore` kept in turn.

use bevy::math::IVec3;
use shared::world::power::PowerCell;
use shared::world::{
    global_block_to_chunk_pos, to_local_pos, BlockData, ChunkMap, Container, Furnace,
};
use shared::CHUNK_SIZE;

/// The cells an edit changed in one chunk, with what they held before: their blocks, the
/// contents of the chests and furnaces it took away, and the states of its electrical devices
/// (a battery's charge).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChunkRecord {
    pub chunk: IVec3,
    /// Each cell changed, by its index in the chunk (`local_index`), with its block before (None
    /// for air), in the order they changed.
    cells: Vec<(u16, Option<BlockData>)>,
    containers: Vec<(u16, Container)>,
    furnaces: Vec<(u16, Furnace)>,
    power_cells: Vec<(u16, PowerCell)>,
}

impl ChunkRecord {
    fn new(chunk: IVec3) -> Self {
        Self {
            chunk,
            ..Default::default()
        }
    }

    /// How many cells it holds.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

/// The index of `local`, a cell of a chunk, in a record.
fn local_index(local: IVec3) -> u16 {
    (local.x | local.y << 4 | local.z << 8) as u16
}

fn local_of(index: u16) -> IVec3 {
    let index = i32::from(index);
    IVec3::new(index & 15, (index >> 4) & 15, (index >> 8) & 15)
}

/// A block without its breaking, which an edit neither sets nor compares.
fn plain(block: Option<&BlockData>) -> Option<BlockData> {
    block.map(|block| BlockData {
        breaking_progress: 0,
        ..*block
    })
}

/// Puts `to` at `at`, first noting in `record` what was there (`before`), with what a chest, a
/// furnace or an electrical device there held.
fn put(
    chunks: &mut ChunkMap,
    record: &mut ChunkRecord,
    at: IVec3,
    before: Option<BlockData>,
    to: Option<BlockData>,
) {
    let index = local_index(to_local_pos(&at));
    record.cells.push((index, before));
    if let Some(container) = chunks.container(at) {
        record.containers.push((index, container.clone()));
    }
    if let Some(furnace) = chunks.furnace(at) {
        record.furnaces.push((index, furnace.clone()));
    }
    if let Some(&cell) = chunks.power_cell(at) {
        record.power_cells.push((index, cell));
    }
    match to {
        Some(block) => chunks.set_block(at, block),
        None => {
            chunks.remove_block(at);
        }
    }
}

/// Changes the cells `low..=high`, which lie in one chunk, as `target` says: given a cell and
/// what it holds, the block to put there (`Some(None)` for air), or `None` to leave it. Only the
/// cells that then differ are written. Returns what they held. Nothing when the chunk is not
/// loaded.
pub fn apply_box(
    chunks: &mut ChunkMap,
    low: IVec3,
    high: IVec3,
    target: impl Fn(IVec3, Option<&BlockData>) -> Option<Option<BlockData>>,
) -> ChunkRecord {
    let chunk_pos = global_block_to_chunk_pos(&low);
    debug_assert_eq!(
        chunk_pos,
        global_block_to_chunk_pos(&high),
        "within one chunk"
    );
    let mut record = ChunkRecord::new(chunk_pos);
    let Some(chunk) = chunks.chunk(chunk_pos) else {
        return record;
    };
    let corner = chunk_pos * CHUNK_SIZE;
    let mut changes = Vec::new();
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let at = IVec3::new(x, y, z);
                let here = chunk.get(at - corner);
                let Some(to) = target(at, here) else {
                    continue;
                };
                let before = plain(here);
                if before != to {
                    changes.push((at, before, to));
                }
            }
        }
    }
    for (at, before, to) in changes {
        put(chunks, &mut record, at, before, to);
    }
    record
}

/// Puts back what `record` kept, the last change first, and returns what the cells held before
/// it did: a record that does the edit again.
pub fn restore(chunks: &mut ChunkMap, record: ChunkRecord) -> ChunkRecord {
    let ChunkRecord {
        chunk,
        cells,
        containers,
        furnaces,
        power_cells,
    } = record;
    let mut again = ChunkRecord::new(chunk);
    if !chunks.is_chunk_loaded(chunk) {
        return again;
    }
    let corner = chunk * CHUNK_SIZE;
    for &(index, before) in cells.iter().rev() {
        let at = corner + local_of(index);
        let now = plain(chunks.get_block(at));
        put(chunks, &mut again, at, now, before);
    }
    // What the chests, the furnaces and the electrical devices held, once their blocks are back
    for (index, container) in containers {
        chunks.insert_container(corner + local_of(index), container);
    }
    for (index, furnace) in furnaces {
        chunks.insert_furnace(corner + local_of(index), furnace);
    }
    for (index, cell) in power_cells {
        chunks.insert_power_cell(corner + local_of(index), cell);
    }
    again
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockDirection, BlockId, Chunk, ItemId, ItemStack};

    fn block(name: &str) -> BlockData {
        BlockData::new(BlockId::from_name(name).unwrap(), BlockDirection::Front)
    }

    /// Two chunks side by side, their lower half stone.
    fn world() -> ChunkMap {
        let mut chunks = ChunkMap::default();
        for x in 0..2 {
            let pos = IVec3::new(x, 0, 0);
            chunks.insert_chunk(pos, Chunk::default());
            for local in 0..CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE / 2 {
                let at = IVec3::new(local % 16, local / 256, (local / 16) % 16);
                chunks.set_block(pos * CHUNK_SIZE + at, block("stone"));
            }
        }
        chunks
    }

    fn snapshot(chunks: &ChunkMap) -> Vec<Option<BlockData>> {
        (0..32)
            .flat_map(|x| (0..16).flat_map(move |y| (0..16).map(move |z| IVec3::new(x, y, z))))
            .map(|at| plain(chunks.get_block(at)))
            .collect()
    }

    #[test]
    fn local_indices_name_every_cell_of_a_chunk_once() {
        let mut seen = std::collections::HashSet::new();
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let local = IVec3::new(x, y, z);
                    assert_eq!(local_of(local_index(local)), local);
                    assert!(seen.insert(local_index(local)));
                }
            }
        }
    }

    #[test]
    fn an_edit_writes_only_what_differs_and_restoring_it_brings_back_every_cell() {
        let mut chunks = world();
        let before = snapshot(&chunks);
        // planks over every cell of a box that is half stone, half air
        let planks = block("oak_planks");
        let record = apply_box(
            &mut chunks,
            IVec3::new(2, 4, 2),
            IVec3::new(9, 11, 9),
            |_, _| Some(Some(planks)),
        );
        assert_eq!(record.len(), 8 * 8 * 8);
        assert_eq!(chunks.get_block(IVec3::new(5, 10, 5)), Some(&planks));
        // the same edit again changes nothing
        let again = apply_box(
            &mut chunks,
            IVec3::new(2, 4, 2),
            IVec3::new(9, 11, 9),
            |_, _| Some(Some(planks)),
        );
        assert!(again.is_empty());
        let after = snapshot(&chunks);
        let redo = restore(&mut chunks, record);
        assert_eq!(snapshot(&chunks), before);
        // and the record restore gave does the edit again
        restore(&mut chunks, redo);
        assert_eq!(snapshot(&chunks), after);
    }

    #[test]
    fn a_cell_the_target_leaves_keeps_its_block() {
        let mut chunks = world();
        let record = apply_box(&mut chunks, IVec3::ZERO, IVec3::splat(15), |_, here| {
            // only the air is filled
            here.is_none().then_some(Some(block("glass")))
        });
        assert_eq!(chunks.get_block(IVec3::new(3, 2, 3)), Some(&block("stone")));
        assert_eq!(
            chunks.get_block(IVec3::new(3, 12, 3)),
            Some(&block("glass"))
        );
        assert_eq!(record.len(), 16 * 16 * 8);
    }

    #[test]
    fn a_chest_emptied_by_an_edit_gets_its_contents_back_when_it_is_restored() {
        let mut chunks = world();
        let at = IVec3::new(4, 9, 4);
        let chest = BlockId::all()
            .find(|id| id.is_container() && id.name().is_some())
            .expect("a chest in the content");
        chunks.set_block(at, BlockData::new(chest, BlockDirection::Front));
        let mut contents = Container::default();
        let item = ItemId::all().next().unwrap();
        contents.slots[3] = Some(ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: 5,
        });
        chunks.insert_container(at, contents.clone());

        let record = apply_box(&mut chunks, at, at, |_, _| Some(None));
        assert!(chunks.container(at).is_none() && chunks.get_block(at).is_none());
        restore(&mut chunks, record);
        assert_eq!(chunks.get_block(at).map(|block| block.id), Some(chest));
        assert_eq!(chunks.container(at), Some(&contents));
    }

    #[test]
    fn a_battery_taken_away_by_an_edit_gets_its_charge_back_when_it_is_restored() {
        let mut chunks = world();
        let at = IVec3::new(4, 9, 4);
        let battery = BlockId::all()
            .find(|id| id.holds_power_cell() && id.name().is_some())
            .expect("an electrical block that keeps a state in the content");
        chunks.set_block(at, BlockData::new(battery, BlockDirection::Front));
        let cell = PowerCell {
            energy: 12_345,
            work: 67,
            depth: 3,
            timer: 9,
        };
        chunks.insert_power_cell(at, cell);

        let record = apply_box(&mut chunks, at, at, |_, _| Some(None));
        assert!(chunks.power_cell(at).is_none() && chunks.get_block(at).is_none());
        restore(&mut chunks, record);
        assert_eq!(chunks.get_block(at).map(|block| block.id), Some(battery));
        assert_eq!(chunks.power_cell(at), Some(&cell));
    }

    #[test]
    fn nothing_is_written_into_a_chunk_that_is_not_loaded() {
        let mut chunks = world();
        let far = IVec3::new(100, 2, 100);
        let record = apply_box(&mut chunks, far, far, |_, _| Some(Some(block("stone"))));
        assert!(record.is_empty() && chunks.get_block(far).is_none());
    }
}
