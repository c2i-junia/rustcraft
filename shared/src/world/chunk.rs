use std::fmt;
use std::sync::{Arc, OnceLock};

use bevy::math::IVec3;
use serde::{
    de::{self, SeqAccess, Visitor},
    Deserialize, Deserializer, Serialize, Serializer,
};

use crate::{
    world::{BlockData, BlockId},
    CHUNK_SIZE,
};

/// Number of cells of a chunk.
const CHUNK_VOLUME: usize = (CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE) as usize;

/// A cube of `CHUNK_SIZE^3` cells, each holding a block or air (`None`). A chunk made of a
/// single kind of cell, such as the air above the ground or the stone below it, holds that one
/// cell, as most chunks of a large render distance are; the others hold the few kinds of cells
/// they are made of and, for each position, the index of its kind in a byte: a quarter of the
/// cells themselves. Those are in one allocation, which the copies of a chunk share until one
/// of them changes: copying a chunk to mesh, send or save it costs nothing.
///
/// Positions are local: every coordinate is in `0..CHUNK_SIZE`.
#[derive(Clone)]
pub struct Chunk {
    cells: Cells,
    /// `content_hash`, worked out once for these cells: any change forgets it.
    hash: OnceLock<u64>,
}

#[derive(Clone)]
enum Cells {
    /// Every position holds this cell.
    Uniform(Option<BlockData>),
    Paletted(Arc<Paletted>),
    /// Each position holds its own cell, when there are more kinds than a palette holds.
    /// Indexed by `(x * CHUNK_SIZE + y) * CHUNK_SIZE + z`.
    Varied(Arc<[Option<BlockData>]>),
}

/// Most kinds of cells a palette holds: as many as a byte indexes.
const PALETTE_SIZE: usize = 256;

/// The cells of a chunk as the kinds of cells it holds, and the index of the kind of each
/// position.
#[derive(Clone)]
struct Paletted {
    palette: Vec<Option<BlockData>>,
    /// Indexed by `(x * CHUNK_SIZE + y) * CHUNK_SIZE + z`.
    indices: [u8; CHUNK_VOLUME],
    /// The kind `kind` found last, looked at first: cells come in runs of air, stone or water.
    last: u8,
}

impl Paletted {
    /// The index in the palette of `cell`, added to it if it has room, `None` if not.
    fn kind(&mut self, cell: Option<BlockData>) -> Option<u8> {
        if self.palette.get(self.last as usize) == Some(&cell) {
            return Some(self.last);
        }
        if let Some(kind) = self.palette.iter().position(|c| *c == cell) {
            self.last = kind as u8;
            return Some(self.last);
        }
        if self.palette.len() == PALETTE_SIZE {
            self.forget_unused_kinds();
        }
        (self.palette.len() < PALETTE_SIZE).then(|| {
            self.palette.push(cell);
            self.last = (self.palette.len() - 1) as u8;
            self.last
        })
    }

    /// Takes out of the palette the kinds no position holds any more.
    fn forget_unused_kinds(&mut self) {
        let mut used = [false; PALETTE_SIZE];
        for &kind in &self.indices {
            used[kind as usize] = true;
        }
        let mut new_kind = [0; PALETTE_SIZE];
        let mut kept = Vec::new();
        for (kind, cell) in self.palette.iter().enumerate() {
            if used[kind] {
                new_kind[kind] = kept.len() as u8;
                kept.push(*cell);
            }
        }
        for kind in &mut self.indices {
            *kind = new_kind[*kind as usize];
        }
        self.palette = kept;
        self.last = 0;
    }
}

impl Chunk {
    /// A chunk made of air only.
    pub fn new() -> Self {
        Self::of(Cells::Uniform(None))
    }

    fn of(cells: Cells) -> Self {
        Self {
            cells,
            hash: OnceLock::new(),
        }
    }

    /// A hash of the cells, however they are held: the same in every process and every build
    /// that encodes a chunk the same way, which a client keeping the chunks of a server compares
    /// with the server's (`ClientToServerMessage::CachedChunks`). Worked out once for a version
    /// of the chunk, some microseconds.
    pub fn content_hash(&self) -> u64 {
        *self.hash.get_or_init(|| {
            use bincode::Options;
            let bytes = bincode::options()
                .serialize(self)
                .expect("a chunk serializes to memory");
            crate::stable_hash(&bytes)
        })
    }

    /// A chunk made of `block` only.
    pub fn filled(block: BlockData) -> Self {
        Self::of(Cells::Uniform(Some(block)))
    }

    /// A chunk of these `CHUNK_VOLUME` cells, held as one cell when they are all the same.
    fn from_cells(cells: Vec<Option<BlockData>>) -> Self {
        debug_assert_eq!(cells.len(), CHUNK_VOLUME);
        match Self::packed(&cells) {
            Some(packed) => Self::of(packed),
            None => Self::of(Cells::Varied(cells.into())),
        }
    }

    /// `CHUNK_VOLUME` cells held as one cell when they are all the same, or as a palette when
    /// it has room for their kinds, `None` if not.
    fn packed(cells: &[Option<BlockData>]) -> Option<Cells> {
        if cells.iter().all(|cell| *cell == cells[0]) {
            return Some(Cells::Uniform(cells[0]));
        }
        let mut paletted = Paletted {
            palette: Vec::new(),
            indices: [0; CHUNK_VOLUME],
            last: 0,
        };
        for (index, cell) in cells.iter().enumerate() {
            paletted.indices[index] = paletted.kind(*cell)?;
        }
        Some(Cells::Paletted(Arc::new(paletted)))
    }

    /// Every cell, air included, to change many of them at once, without the cost of a palette
    /// on each: indexed by `Chunk::index`. The chunk holds them one by one until `pack`.
    pub fn cells_mut(&mut self) -> &mut [Option<BlockData>] {
        self.hash = OnceLock::new();
        if !matches!(self.cells, Cells::Varied(_)) {
            self.cells = Cells::Varied(self.cells().copied().collect());
        }
        match &mut self.cells {
            Cells::Varied(cells) => Arc::make_mut(cells),
            _ => unreachable!("held as cells above"),
        }
    }

    /// Holds the cells as one cell or a palette if they allow it, as a chunk made from them
    /// would be: after `cells_mut`, to take less memory and copy faster.
    pub fn pack(&mut self) {
        if let Cells::Varied(cells) = &self.cells {
            if let Some(packed) = Self::packed(cells) {
                self.cells = packed;
            }
        }
    }

    /// Whether a local position is inside the chunk: every coordinate is in `0..CHUNK_SIZE`.
    pub fn contains(local: IVec3) -> bool {
        local.cmpge(IVec3::ZERO).all() && local.cmplt(IVec3::splat(CHUNK_SIZE)).all()
    }

    /// The index of a local position among the cells (`cells_mut`), `None` if it is outside
    /// the chunk.
    pub fn index(local: IVec3) -> Option<usize> {
        Self::contains(local)
            .then(|| ((local.x * CHUNK_SIZE + local.y) * CHUNK_SIZE + local.z) as usize)
    }

    /// The local position of a cell index. Inverse of `index` for `index < CHUNK_VOLUME`.
    fn local_pos(index: usize) -> IVec3 {
        let index = index as i32;
        IVec3::new(
            index / (CHUNK_SIZE * CHUNK_SIZE),
            index / CHUNK_SIZE % CHUNK_SIZE,
            index % CHUNK_SIZE,
        )
    }

    /// The cell at an index below `CHUNK_VOLUME`.
    fn cell(&self, index: usize) -> &Option<BlockData> {
        match &self.cells {
            Cells::Uniform(cell) => cell,
            Cells::Paletted(paletted) => &paletted.palette[paletted.indices[index] as usize],
            Cells::Varied(cells) => &cells[index],
        }
    }

    /// Stores `cell` at an index below `CHUNK_VOLUME`, where another cell is: a chunk of a
    /// single cell gets a palette, and a palette that is full gives way to the cells themselves.
    fn set_cell(&mut self, index: usize, cell: Option<BlockData>) {
        self.hash = OnceLock::new();
        if let Cells::Uniform(old) = self.cells {
            self.cells = Cells::Paletted(Arc::new(Paletted {
                palette: vec![old],
                indices: [0; CHUNK_VOLUME],
                last: 0,
            }));
        }
        if let Cells::Paletted(paletted) = &mut self.cells {
            let paletted = Arc::make_mut(paletted);
            if let Some(kind) = paletted.kind(cell) {
                paletted.indices[index] = kind;
                return;
            }
            self.cells = Cells::Varied(self.cells().copied().collect());
        }
        match &mut self.cells {
            Cells::Varied(cells) => Arc::make_mut(cells)[index] = cell,
            _ => unreachable!("held as cells above"),
        }
    }

    /// The block at a local position, `None` for air and for a position outside the chunk.
    pub fn get(&self, local: IVec3) -> Option<&BlockData> {
        self.cell(Self::index(local)?).as_ref()
    }

    /// Each cell mapped by `f`, in the order of their indices, `(x * CHUNK_SIZE + y) *
    /// CHUNK_SIZE + z`: `f` is called once for each kind of cell a palette holds, not for each
    /// position.
    pub fn map_cells<T: Copy>(&self, mut f: impl FnMut(Option<&BlockData>) -> T) -> Vec<T> {
        match &self.cells {
            Cells::Uniform(cell) => vec![f(cell.as_ref()); CHUNK_VOLUME],
            Cells::Paletted(paletted) => {
                let kinds: Vec<T> = paletted.palette.iter().map(|c| f(c.as_ref())).collect();
                paletted
                    .indices
                    .iter()
                    .map(|&kind| kinds[kind as usize])
                    .collect()
            }
            Cells::Varied(cells) => cells.iter().map(|c| f(c.as_ref())).collect(),
        }
    }

    /// The block every position holds, `Some(None)` for air, when the chunk is held as a single
    /// cell. `None` does not say that the cells differ.
    pub fn uniform(&self) -> Option<Option<&BlockData>> {
        match &self.cells {
            Cells::Uniform(cell) => Some(cell.as_ref()),
            Cells::Paletted(_) | Cells::Varied(_) => None,
        }
    }

    /// Stores `block` at a local position. A position outside the chunk is a programming
    /// error: it is ignored (and trips a `debug_assert!` in debug builds).
    pub fn set(&mut self, local: IVec3, block: BlockData) {
        let Some(index) = Self::index(local) else {
            debug_assert!(false, "local position {local} is outside the chunk");
            return;
        };
        if *self.cell(index) != Some(block) {
            self.set_cell(index, Some(block));
        }
    }

    /// Empties a local position and returns the block that was there. Same contract as `set`
    /// for a position outside the chunk.
    pub fn remove(&mut self, local: IVec3) -> Option<BlockData> {
        let Some(index) = Self::index(local) else {
            debug_assert!(false, "local position {local} is outside the chunk");
            return None;
        };
        let old = (*self.cell(index))?;
        self.set_cell(index, None);
        Some(old)
    }

    /// Whether some cell may be one that `f` accepts: `f` is called once for each kind of cell
    /// a palette holds, and a kind no position holds any more may still count.
    pub fn may_hold(&self, mut f: impl FnMut(Option<&BlockData>) -> bool) -> bool {
        match &self.cells {
            Cells::Uniform(cell) => f(cell.as_ref()),
            Cells::Paletted(paletted) => paletted.palette.iter().any(|cell| f(cell.as_ref())),
            Cells::Varied(cells) => cells.iter().any(|cell| f(cell.as_ref())),
        }
    }

    /// The chunk with the id of each block turned into `to(id)`, its direction and its state
    /// kept: `to` is called once for each kind of cell a palette holds, not for each position.
    pub fn map_blocks(&self, mut to: impl FnMut(BlockId) -> BlockId) -> Chunk {
        self.map_data(|block| BlockData {
            id: to(block.id),
            ..block
        })
    }

    /// The chunk with each block turned into `to(block)`: `to` is called once for each kind of
    /// cell a palette holds, not for each position.
    pub fn map_data(&self, mut to: impl FnMut(BlockData) -> BlockData) -> Chunk {
        let mut map = |cell: &Option<BlockData>| cell.map(&mut to);
        let cells = match &self.cells {
            Cells::Uniform(cell) => Cells::Uniform(map(cell)),
            Cells::Paletted(paletted) => Cells::Paletted(Arc::new(Paletted {
                palette: paletted.palette.iter().map(map).collect(),
                indices: paletted.indices,
                last: 0,
            })),
            Cells::Varied(cells) => Cells::Varied(cells.iter().map(map).collect()),
        };
        Chunk::of(cells)
    }

    /// Whether the chunk is made of air only.
    pub fn is_empty(&self) -> bool {
        match &self.cells {
            Cells::Uniform(cell) => cell.is_none(),
            _ => self.cells().all(Option::is_none),
        }
    }

    /// The blocks of the chunk with their local position, in ascending order of `x`, then `y`,
    /// then `z`.
    pub fn iter(&self) -> impl Iterator<Item = (IVec3, &BlockData)> {
        let count = match self.cells {
            Cells::Uniform(None) => 0,
            _ => CHUNK_VOLUME,
        };
        (0..count).filter_map(|index| Some((Self::local_pos(index), self.cell(index).as_ref()?)))
    }

    /// Every cell, air included, in the order of their indices.
    fn cells(&self) -> impl Iterator<Item = &Option<BlockData>> {
        (0..CHUNK_VOLUME).map(|index| self.cell(index))
    }
}

/// Two chunks are equal when their cells are, however they are held.
impl PartialEq for Chunk {
    fn eq(&self, other: &Self) -> bool {
        match (&self.cells, &other.cells) {
            (Cells::Uniform(a), Cells::Uniform(b)) => a == b,
            _ => self.cells().eq(other.cells()),
        }
    }
}

impl Eq for Chunk {}

/// The cells of a chunk as it holds them, borrowed: what a codec writes as they are, without
/// looking at the cells one by one (`codec::wire_chunks`).
pub enum HeldCells<'a> {
    /// Every position holds this cell.
    Uniform(Option<BlockData>),
    /// The kinds of cells (at most 256, a kind no position holds any more among them), and the
    /// index among them of the kind of each position, indexed by `Chunk::index`.
    Paletted {
        palette: &'a [Option<BlockData>],
        indices: &'a [u8],
    },
    /// The cell of each position, indexed by `Chunk::index`.
    Cells(&'a [Option<BlockData>]),
}

impl Chunk {
    /// The cells as the chunk holds them.
    pub fn held_cells(&self) -> HeldCells<'_> {
        match &self.cells {
            Cells::Uniform(cell) => HeldCells::Uniform(*cell),
            Cells::Paletted(paletted) => HeldCells::Paletted {
                palette: &paletted.palette,
                indices: &paletted.indices,
            },
            Cells::Varied(cells) => HeldCells::Cells(cells),
        }
    }

    /// A chunk made of `cell` only, air for `None`.
    pub fn uniform_of(cell: Option<BlockData>) -> Self {
        Self::of(Cells::Uniform(cell))
    }

    /// The chunk of the kinds of cells `palette` and of the index among them of the kind of each
    /// position, `indices`, indexed by `Chunk::index`, as `held_cells` gives them: held as one
    /// cell when every position is of the same kind, else as this palette, rebuilding nothing.
    /// `None` if there is not one index per position, if the palette holds no kind or more than
    /// 256, or if an index is past its end.
    pub fn from_palette(palette: Vec<Option<BlockData>>, indices: &[u8]) -> Option<Self> {
        if indices.len() != CHUNK_VOLUME || palette.is_empty() || palette.len() > PALETTE_SIZE {
            return None;
        }
        let first = indices[0];
        // Both loops over the bytes are vectorized: a few hundred nanoseconds
        if usize::from(*indices.iter().max()?) >= palette.len() {
            return None;
        }
        if indices.iter().all(|&kind| kind == first) {
            return Some(Self::of(Cells::Uniform(palette[usize::from(first)])));
        }
        let mut kinds = [0; CHUNK_VOLUME];
        kinds.copy_from_slice(indices);
        Some(Self::of(Cells::Paletted(Arc::new(Paletted {
            palette,
            indices: kinds,
            last: 0,
        }))))
    }
}

impl Default for Chunk {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Chunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Chunk({} blocks)", self.iter().count())
    }
}

/// A chunk is serialized as the runs of equal cells it is made of, in the order of the cells:
/// a sequence of `(length, cell)`. Encoding and decoding cell by cell cost about 60 and 85 µs a
/// chunk, a few runs cost a few µs, and most chunks are a few hundred runs (one for air).
///
/// The cells one by one, `CHUNK_VOLUME` of them, air included, are read too: that is how the
/// chunks of the worlds of format version 3 and older are written. They are what a chunk is in
/// a human-readable format such as RON, and what a chunk made of `CHUNK_VOLUME` runs is written
/// as, so that a sequence of `CHUNK_VOLUME` elements is always cells.
impl Serialize for Chunk {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            return serializer.collect_seq(self.cells());
        }
        if let Cells::Uniform(cell) = &self.cells {
            return serializer.collect_seq([(CHUNK_VOLUME as u16, cell)]);
        }
        let mut runs: Vec<(u16, &Option<BlockData>)> = Vec::new();
        for cell in self.cells() {
            match runs.last_mut() {
                Some((length, last)) if *last == cell => *length += 1,
                _ => runs.push((1, cell)),
            }
        }
        match runs.len() {
            CHUNK_VOLUME => serializer.collect_seq(self.cells()),
            _ => serializer.collect_seq(runs),
        }
    }
}

impl<'de> Deserialize<'de> for Chunk {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ChunkVisitor {
            human_readable: bool,
        }

        impl<'de> Visitor<'de> for ChunkVisitor {
            type Value = Chunk;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(
                    f,
                    "runs of cells adding up to {CHUNK_VOLUME}, or exactly {CHUNK_VOLUME} cells"
                )
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Chunk, A::Error> {
                // Never reads past the expected length: the announced one comes from the network.
                let mut cells = vec![None; CHUNK_VOLUME];
                let cell_by_cell =
                    self.human_readable || seq.size_hint().is_none_or(|n| n == CHUNK_VOLUME);
                if cell_by_cell {
                    for (index, cell) in cells.iter_mut().enumerate() {
                        *cell = seq
                            .next_element()?
                            .ok_or_else(|| de::Error::invalid_length(index, &self))?;
                    }
                    if seq.next_element::<Option<BlockData>>()?.is_some() {
                        return Err(de::Error::invalid_length(CHUNK_VOLUME + 1, &self));
                    }
                    return Ok(Chunk::from_cells(cells));
                }
                let mut filled = 0;
                while let Some((length, cell)) = seq.next_element::<(u16, Option<BlockData>)>()? {
                    let end = filled + usize::from(length);
                    if length == 0 || end > CHUNK_VOLUME {
                        return Err(de::Error::invalid_length(end, &self));
                    }
                    cells[filled..end].fill(cell);
                    filled = end;
                }
                if filled != CHUNK_VOLUME {
                    return Err(de::Error::invalid_length(filled, &self));
                }
                Ok(Chunk::from_cells(cells))
            }
        }

        let human_readable = deserializer.is_human_readable();
        deserializer.deserialize_seq(ChunkVisitor { human_readable })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockDirection, BlockId};

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    #[test]
    fn a_new_chunk_is_air() {
        let chunk = Chunk::new();
        assert!(chunk.is_empty());
        assert_eq!(chunk.iter().count(), 0);
        assert_eq!(chunk.get(IVec3::new(3, 4, 5)), None);
    }

    #[test]
    fn set_get_and_remove_round_trip_on_every_corner() {
        let corners = [0, CHUNK_SIZE - 1];
        let mut chunk = Chunk::new();
        for &x in &corners {
            for &y in &corners {
                for &z in &corners {
                    let pos = IVec3::new(x, y, z);
                    chunk.set(pos, block(BlockId::Stone));
                    assert_eq!(chunk.get(pos), Some(&block(BlockId::Stone)));
                }
            }
        }
        assert_eq!(chunk.iter().count(), 8);
        assert_eq!(
            chunk.remove(IVec3::new(0, 15, 0)),
            Some(block(BlockId::Stone))
        );
        assert_eq!(chunk.get(IVec3::new(0, 15, 0)), None);
        assert_eq!(chunk.remove(IVec3::new(0, 15, 0)), None);
        assert_eq!(chunk.iter().count(), 7);
    }

    #[test]
    fn every_position_has_its_own_cell() {
        for x in 0..CHUNK_SIZE {
            for y in 0..CHUNK_SIZE {
                for z in 0..CHUNK_SIZE {
                    let pos = IVec3::new(x, y, z);
                    let mut chunk = Chunk::new();
                    chunk.set(pos, block(BlockId::Stone));
                    let listed: Vec<IVec3> = chunk.iter().map(|(p, _)| p).collect();
                    assert_eq!(listed, vec![pos]);
                    assert_eq!(chunk.get(pos), Some(&block(BlockId::Stone)));
                }
            }
        }
    }

    #[test]
    fn contains_matches_the_range() {
        assert!(Chunk::contains(IVec3::ZERO));
        assert!(Chunk::contains(IVec3::splat(CHUNK_SIZE - 1)));
        assert!(!Chunk::contains(IVec3::new(-1, 0, 0)));
        assert!(!Chunk::contains(IVec3::new(0, CHUNK_SIZE, 0)));
        assert!(!Chunk::contains(IVec3::new(0, 0, i32::MAX)));
    }

    #[test]
    fn set_replaces_the_block() {
        let mut chunk = Chunk::new();
        let pos = IVec3::new(1, 2, 3);
        chunk.set(pos, block(BlockId::Dirt));
        chunk.set(pos, block(BlockId::Sand));
        assert_eq!(chunk.get(pos).map(|b| b.id), Some(BlockId::Sand));
        assert_eq!(chunk.iter().count(), 1);
    }

    #[test]
    fn is_empty_follows_the_content() {
        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(7, 7, 7), block(BlockId::Glass));
        assert!(!chunk.is_empty());
        chunk.remove(IVec3::new(7, 7, 7));
        assert!(chunk.is_empty());
    }

    #[test]
    fn iter_gives_local_positions_in_x_then_y_then_z_order() {
        let mut chunk = Chunk::new();
        let positions = [
            IVec3::new(15, 0, 0),
            IVec3::new(0, 0, 15),
            IVec3::new(0, 1, 0),
            IVec3::new(0, 0, 1),
            IVec3::new(2, 3, 4),
        ];
        for pos in positions {
            chunk.set(pos, block(BlockId::Stone));
        }
        let listed: Vec<IVec3> = chunk.iter().map(|(pos, _)| pos).collect();
        assert_eq!(
            listed,
            vec![
                IVec3::new(0, 0, 1),
                IVec3::new(0, 0, 15),
                IVec3::new(0, 1, 0),
                IVec3::new(2, 3, 4),
                IVec3::new(15, 0, 0),
            ]
        );
    }

    #[test]
    fn out_of_range_reads_return_none() {
        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(0, 0, 0), block(BlockId::Stone));
        for pos in [
            IVec3::new(-1, 0, 0),
            IVec3::new(0, -1, 0),
            IVec3::new(0, 0, -1),
            IVec3::new(CHUNK_SIZE, 0, 0),
            IVec3::new(0, CHUNK_SIZE, 0),
            IVec3::new(0, 0, CHUNK_SIZE),
            IVec3::new(0, 0, CHUNK_SIZE * CHUNK_SIZE),
        ] {
            assert_eq!(chunk.get(pos), None, "{pos}");
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "outside the chunk")]
    fn out_of_range_set_is_a_programming_error() {
        Chunk::new().set(IVec3::new(CHUNK_SIZE, 0, 0), block(BlockId::Stone));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "outside the chunk")]
    fn out_of_range_remove_is_a_programming_error() {
        Chunk::new().remove(IVec3::new(0, -1, 0));
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn out_of_range_writes_are_ignored() {
        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(CHUNK_SIZE, 0, 0), block(BlockId::Stone));
        assert_eq!(chunk.remove(IVec3::new(0, -1, 0)), None);
        assert!(chunk.is_empty());
    }

    fn sample() -> Chunk {
        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(0, 0, 0), block(BlockId::Bedrock));
        chunk.set(
            IVec3::new(5, 6, 7),
            BlockData {
                breaking_progress: 3,
                ..BlockData::new(BlockId::OakLog, BlockDirection::Left)
            },
        );
        chunk.set(IVec3::new(15, 15, 15), block(BlockId::Water));
        chunk
    }

    #[test]
    fn the_content_hash_follows_the_cells_however_they_are_held() {
        let paletted = sample();
        // the same cells, one by one
        let varied = Chunk::of(Cells::Varied(paletted.cells().copied().collect()));
        assert_eq!(paletted.content_hash(), varied.content_hash());
        assert_ne!(paletted.content_hash(), Chunk::new().content_hash());

        let mut copy = paletted.clone();
        let at = IVec3::new(1, 1, 1);
        copy.set(at, block(BlockId::Stone));
        assert_ne!(
            copy.content_hash(),
            paletted.content_hash(),
            "a change forgets it"
        );
        copy.remove(at);
        assert_eq!(copy.content_hash(), paletted.content_hash());
        // as it comes from the network
        let read: Chunk =
            crate::payload_to_game_message(&crate::game_message_to_payload(&paletted)).unwrap();
        assert_eq!(read.content_hash(), paletted.content_hash());
    }

    #[test]
    fn a_copy_shares_the_cells_until_one_of_the_two_changes() {
        let shared = |a: &Chunk, b: &Chunk| match (&a.cells, &b.cells) {
            (Cells::Paletted(a), Cells::Paletted(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        let original = sample();
        let mut copy = original.clone();
        assert!(shared(&original, &copy));

        copy.set(IVec3::new(1, 1, 1), block(BlockId::Stone));
        copy.remove(IVec3::ZERO);

        assert!(!shared(&original, &copy));
        assert_eq!(original, sample());
        assert_eq!(copy.get(IVec3::new(1, 1, 1)), Some(&block(BlockId::Stone)));
        assert_eq!(copy.get(IVec3::ZERO), None);
    }

    /// One of 512 kinds of blocks.
    fn kind(i: usize) -> BlockData {
        let id = if i < 256 {
            BlockId::Stone
        } else {
            BlockId::Dirt
        };
        BlockData {
            breaking_progress: (i % 256) as u8,
            ..block(id)
        }
    }

    #[test]
    fn a_chunk_of_more_kinds_of_cells_than_a_palette_holds_keeps_them_all() {
        let mut chunk = Chunk::new();
        for i in 0..300 {
            chunk.set(Chunk::local_pos(i), kind(i));
        }
        assert!(matches!(chunk.cells, Cells::Varied(_)));
        for i in 0..300 {
            assert_eq!(chunk.get(Chunk::local_pos(i)), Some(&kind(i)));
        }
        assert_eq!(chunk.iter().count(), 300);
        let bytes = bincode::serialize(&chunk).unwrap();
        assert_eq!(bincode::deserialize::<Chunk>(&bytes).unwrap(), chunk);
    }

    #[test]
    fn the_kinds_no_position_holds_any_more_make_room_in_the_palette() {
        let mut chunk = Chunk::new();
        for i in 0..400 {
            chunk.set(IVec3::ONE, kind(i));
        }
        assert!(matches!(chunk.cells, Cells::Paletted(_)));
        assert_eq!(chunk.get(IVec3::ONE), Some(&kind(399)));
        assert_eq!(chunk.iter().count(), 1);
    }

    #[test]
    fn a_chunk_of_one_kind_of_cell_is_held_as_that_cell_until_it_changes() {
        let stone = block(BlockId::Stone);
        let mut chunk = Chunk::filled(stone);
        assert_eq!(chunk.uniform(), Some(Some(&stone)));
        assert_eq!(chunk.get(IVec3::new(3, 9, 15)), Some(&stone));
        assert_eq!(chunk.iter().count(), CHUNK_VOLUME);
        assert!(!chunk.is_empty());
        // Nothing changes: it stays one cell
        chunk.set(IVec3::ONE, stone);
        assert_eq!(chunk.uniform(), Some(Some(&stone)));
        assert_eq!(Chunk::new().remove(IVec3::ONE), None);
        assert_eq!(Chunk::new().uniform(), Some(None));

        assert_eq!(chunk.remove(IVec3::ONE), Some(stone));
        assert_eq!(chunk.uniform(), None);
        assert_eq!(chunk.get(IVec3::ONE), None);
        assert_eq!(chunk.get(IVec3::ZERO), Some(&stone));
        assert_eq!(chunk.iter().count(), CHUNK_VOLUME - 1);
    }

    #[test]
    fn chunks_of_the_same_cells_are_equal_however_they_are_held() {
        let stone = block(BlockId::Stone);
        let mut varied = Chunk::filled(stone);
        varied.remove(IVec3::ONE);
        varied.set(IVec3::ONE, stone);
        assert_eq!(varied.uniform(), None);
        assert_eq!(varied, Chunk::filled(stone));
        assert_ne!(varied, Chunk::new());
        assert_ne!(Chunk::filled(stone), Chunk::new());
    }

    #[test]
    fn a_chunk_of_one_kind_of_cell_is_one_run_and_is_read_back_as_one_cell() {
        let stone = block(BlockId::Stone);
        for chunk in [Chunk::new(), Chunk::filled(stone)] {
            let bytes = bincode::serialize(&chunk).unwrap();
            assert!(bytes.len() < 32, "{} bytes", bytes.len());
            let read: Chunk = bincode::deserialize(&bytes).unwrap();
            assert_eq!(read.uniform(), chunk.uniform());
            let text = ron::ser::to_string(&chunk).unwrap();
            assert_eq!(
                ron::de::from_str::<Chunk>(&text).unwrap().uniform(),
                chunk.uniform()
            );
        }
    }

    #[test]
    fn bincode_round_trip() {
        let chunk = sample();
        let bytes = bincode::serialize(&chunk).unwrap();
        assert_eq!(bincode::deserialize::<Chunk>(&bytes).unwrap(), chunk);
    }

    #[test]
    fn a_chunk_is_written_as_its_runs_and_as_cells_in_ron() {
        let chunk = sample();
        let runs = bincode::serialize(&chunk).unwrap();
        let cells = bincode::serialize(&chunk.cells().collect::<Vec<_>>()).unwrap();
        assert!(runs.len() * 50 < cells.len(), "{} bytes", runs.len());

        let text = ron::ser::to_string(&chunk).unwrap();
        assert_eq!(text.matches("None").count(), CHUNK_VOLUME - 3);
        assert_eq!(ron::de::from_str::<Chunk>(&text).unwrap(), chunk);
    }

    #[test]
    fn a_chunk_of_as_many_runs_as_cells_round_trips() {
        let mut chunk = Chunk::new();
        for index in (0..CHUNK_VOLUME).step_by(2) {
            chunk.set(Chunk::local_pos(index), block(BlockId::Stone));
        }
        let bytes = bincode::serialize(&chunk).unwrap();
        assert_eq!(bincode::deserialize::<Chunk>(&bytes).unwrap(), chunk);
    }

    #[test]
    fn runs_that_do_not_add_up_to_a_chunk_are_rejected() {
        let stone = Some(block(BlockId::Stone));
        for runs in [
            vec![],
            vec![(4095, stone)],
            vec![(4095, stone), (2, None)],
            vec![(0, stone), (4096, None)],
            vec![(u16::MAX, None)],
        ] {
            let bytes = bincode::serialize(&runs).unwrap();
            assert!(bincode::deserialize::<Chunk>(&bytes).is_err(), "{runs:?}");
        }
        let whole = bincode::serialize(&vec![(4000u16, stone), (96, None)]).unwrap();
        assert_eq!(
            bincode::deserialize::<Chunk>(&whole)
                .unwrap()
                .iter()
                .count(),
            4000
        );
    }

    #[test]
    fn cells_written_at_once_make_the_chunk_set_one_by_one_makes() {
        let kinds = [
            None,
            Some(block(BlockId::Stone)),
            Some(block(BlockId::Dirt)),
            Some(block(BlockId::Water)),
        ];
        // runs of each kind, then a cell of each kind by turns, then a single kind
        let patterns: [&dyn Fn(usize) -> Option<BlockData>; 3] = [
            &|index| kinds[index / 700 % kinds.len()],
            &|index| kinds[index % kinds.len()],
            &|_| kinds[1],
        ];
        for (n, pattern) in patterns.iter().enumerate() {
            let mut one_by_one = Chunk::new();
            for index in 0..CHUNK_VOLUME {
                let local = Chunk::local_pos(index);
                match pattern(index) {
                    Some(block) => one_by_one.set(local, block),
                    None => {
                        one_by_one.remove(local);
                    }
                }
            }
            let mut at_once = Chunk::new();
            for (index, cell) in at_once.cells_mut().iter_mut().enumerate() {
                assert_eq!(Chunk::index(Chunk::local_pos(index)), Some(index));
                *cell = pattern(index);
            }
            at_once.pack();
            assert!(!matches!(at_once.cells, Cells::Varied(_)), "pattern {n}");
            assert_eq!(at_once, one_by_one, "pattern {n}");
            assert_eq!(
                at_once.content_hash(),
                one_by_one.content_hash(),
                "pattern {n}"
            );
            assert_eq!(at_once.uniform().is_some(), n == 2, "pattern {n}");
        }
    }

    #[test]
    fn a_chunk_changed_after_its_cells_forgets_its_hash() {
        let mut chunk = Chunk::new();
        let empty = chunk.content_hash();
        chunk.cells_mut()[0] = Some(block(BlockId::Stone));
        assert_ne!(chunk.content_hash(), empty);
        chunk.cells_mut()[0] = None;
        chunk.pack();
        assert_eq!(chunk.uniform(), Some(None));
        assert_eq!(chunk.content_hash(), empty);
    }

    #[test]
    fn a_payload_with_the_wrong_cell_count_is_rejected() {
        let cells = vec![None::<BlockData>; CHUNK_VOLUME];
        for count in [0, 1, CHUNK_VOLUME - 1, CHUNK_VOLUME + 1, CHUNK_VOLUME * 2] {
            let payload: Vec<Option<BlockData>> =
                cells.iter().copied().cycle().take(count).collect();
            let bytes = bincode::serialize(&payload).unwrap();
            assert!(
                bincode::deserialize::<Chunk>(&bytes).is_err(),
                "{count} cells were accepted"
            );
        }
    }

    #[test]
    fn a_payload_announcing_an_absurd_length_is_rejected() {
        let mut bytes = bincode::serialize(&Vec::<Option<BlockData>>::new()).unwrap();
        bytes.splice(0..8, u64::MAX.to_le_bytes());
        assert!(bincode::deserialize::<Chunk>(&bytes).is_err());
    }
}
