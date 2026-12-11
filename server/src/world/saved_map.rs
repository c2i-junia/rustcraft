//! The saved maps: a box of blocks kept in a file, a room, an arena or a whole small map, which a
//! pack ships in its folder (`maps/<name>.ron`) and its mod places in its world and puts back as
//! it was saved (`mods::maps`). `/savemap` writes one from the world (`capture`, `to_ron`).
//!
//! The file is RON, written by `to_ron` and read by `SavedMap::parse`:
//!
//! ```ron
//! (
//!     version: 1,
//!     size: (9, 5, 9),
//!     palette: [(block: "stone_bricks"), (block: "oak_stairs", facing: Right)],
//!     marks: {"boss": (4, 1, 4)},
//!     cells: [(81, 1), (5, 0), (1, 2), ...],
//! )
//! ```
//!
//! `size` is the box in blocks (x, y, z); `palette` the blocks it holds, by their names in the
//! content files, turned (`facing`, `Front` when left out) and, for a liquid, its `level` (0, the
//! source, when left out); `cells` the cells in runs, `(count, cell)`, a cell 0 being air and `n`
//! the `n`-th block of the palette, in the order of x, then z, then y: layer by layer from the
//! bottom, each layer row by row from its north. `marks` names points of the box from its lowest
//! corner (where a boss stands, where the players come in), which `/savemap` leaves empty and the
//! maker writes by hand.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use bevy::math::IVec3;
use serde::Deserialize;
use shared::content::content;
use shared::world::{
    global_block_to_chunk_pos, BlockData, BlockDirection, ChunkMap, PalettedCells,
};

/// The version of the format `to_ron` writes and `parse` reads.
pub const VERSION: u32 = 1;
/// The most cells a saved map holds: a box of 128 blocks on each side.
pub const MAP_CELLS: u64 = 1 << 21;
/// The longest name of a map, in bytes.
pub const NAME_BYTES: usize = 64;
/// The runs of `to_ron` on a line.
const RUNS_PER_LINE: usize = 12;

/// Whether `name` may name a saved map: 1 to `NAME_BYTES` of `a-z`, `0-9`, `_` and `-`, so that
/// it is a plain file name.
pub fn is_map_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// A saved map, its names read against the content.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedMap {
    /// The box, in blocks, at least 1 on each axis.
    pub size: IVec3,
    /// The blocks of its cells, without their breaking.
    palette: Vec<BlockData>,
    /// Each cell, in the order of `index`: 0 for air, `n` for the `n`-th block of `palette`.
    cells: Vec<u16>,
    /// The points it names, from its lowest corner.
    pub marks: BTreeMap<String, IVec3>,
}

/// The file of a saved map, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MapFile {
    version: u32,
    size: (i32, i32, i32),
    palette: Vec<PaletteEntry>,
    #[serde(default)]
    marks: BTreeMap<String, (i32, i32, i32)>,
    cells: Vec<(u32, u16)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PaletteEntry {
    block: String,
    #[serde(default = "front")]
    facing: BlockDirection,
    #[serde(default)]
    level: u8,
}

fn front() -> BlockDirection {
    BlockDirection::Front
}

impl SavedMap {
    /// The map the RON `text` writes, or why it is not one: a block the content does not have,
    /// a size, a run or a mark out of bounds.
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::read(text, false).map(|(map, _)| map)
    }

    /// `parse`, but a block the content does not have is air: the map, and the names of the
    /// blocks it left out. A blueprint made in a world of other packs is laid so.
    pub fn parse_lenient(text: &str) -> Result<(Self, Vec<String>), String> {
        Self::read(text, true)
    }

    fn read(text: &str, lenient: bool) -> Result<(Self, Vec<String>), String> {
        let file: MapFile = ron::from_str(text).map_err(|err| err.to_string())?;
        if file.version != VERSION {
            return Err(format!(
                "version {} of the format, not {VERSION}",
                file.version
            ));
        }
        let size = IVec3::new(file.size.0, file.size.1, file.size.2);
        let volume = volume(size).ok_or_else(|| {
            format!("a size of {size} is not 1 to {MAP_CELLS} cells, at least 1 on each axis")
        })?;
        if file.palette.len() >= usize::from(u16::MAX) {
            return Err("more than 65 534 blocks in the palette".to_string());
        }
        // what each cell of the file is in the map's palette: 0 for air, and for a block the
        // content does not have when lenient
        let mut palette = Vec::new();
        let mut cell_of = vec![0u16];
        let mut missing: Vec<String> = Vec::new();
        for entry in &file.palette {
            match content().block_named(&entry.block) {
                Some(id) => {
                    palette.push(BlockData {
                        level: entry.level,
                        ..BlockData::new(id, entry.facing)
                    });
                    cell_of.push(palette.len() as u16);
                }
                None if lenient => {
                    if !missing.contains(&entry.block) {
                        missing.push(entry.block.clone());
                    }
                    cell_of.push(0);
                }
                None => return Err(format!("no block is named {}", entry.block)),
            }
        }
        let mut cells = Vec::with_capacity(volume as usize);
        for (count, cell) in file.cells {
            let Some(&cell) = cell_of.get(usize::from(cell)) else {
                return Err(format!(
                    "the cell {cell} is past the {} blocks of the palette",
                    file.palette.len()
                ));
            };
            if cells.len() as u64 + u64::from(count) > volume {
                return Err(format!(
                    "the runs hold more than the {volume} cells of the box"
                ));
            }
            cells.extend(std::iter::repeat_n(cell, count as usize));
        }
        if cells.len() as u64 != volume {
            return Err(format!(
                "the runs hold {} cells, not the {volume} of the box",
                cells.len()
            ));
        }
        let mut marks = BTreeMap::new();
        for (name, (x, y, z)) in file.marks {
            let at = IVec3::new(x, y, z);
            if at.cmplt(IVec3::ZERO).any() || at.cmpge(size).any() {
                return Err(format!("the mark {name} at {at} is out of the box"));
            }
            marks.insert(name, at);
        }
        let map = Self {
            size,
            palette,
            cells,
            marks,
        };
        Ok((map, missing))
    }

    /// The cells of the box from `min` to `max` (both included, in any order) of `chunks`, or
    /// why they cannot be saved: a chunk of the box not loaded, or a box of more than
    /// `MAP_CELLS` cells. A block is kept without its breaking, a chest without what it holds.
    pub fn capture(chunks: &ChunkMap, a: IVec3, b: IVec3) -> Result<Self, String> {
        let (min, max) = (a.min(b), a.max(b));
        let size = max - min + IVec3::ONE;
        volume(size).ok_or_else(|| format!("the box holds more than {MAP_CELLS} cells"))?;
        let mut palette: Vec<BlockData> = Vec::new();
        let mut cells = Vec::new();
        for y in 0..size.y {
            for z in 0..size.z {
                for x in 0..size.x {
                    let pos = min + IVec3::new(x, y, z);
                    if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&pos)) {
                        return Err(format!("the block {pos} is not loaded"));
                    }
                    let cell = match chunks.get_block(pos) {
                        None => 0,
                        Some(block) => {
                            let block = kept(*block);
                            let at = match palette.iter().position(|known| *known == block) {
                                Some(at) => at,
                                None => {
                                    palette.push(block);
                                    palette.len() - 1
                                }
                            };
                            at as u16 + 1
                        }
                    };
                    cells.push(cell);
                }
            }
        }
        Ok(Self {
            size,
            palette,
            cells,
            marks: BTreeMap::new(),
        })
    }

    /// The file of the map, which `parse` reads back.
    pub fn to_ron(&self) -> String {
        let names = &content().block_names;
        let mut out = String::from(
            "// A saved map of Rustcraft (docs/MODS.md, \"Saved maps\"): its marks are written by hand.\n(\n",
        );
        out += &format!("    version: {VERSION},\n");
        out += &format!(
            "    size: ({}, {}, {}),\n",
            self.size.x, self.size.y, self.size.z
        );
        out += "    palette: [\n";
        for block in &self.palette {
            let name = names
                .get(block.id.index())
                .map_or("air", |name| name.as_str());
            out += &format!("        (block: {name:?}");
            if block.direction != BlockDirection::Front {
                out += &format!(", facing: {:?}", block.direction);
            }
            if block.level != 0 {
                out += &format!(", level: {}", block.level);
            }
            out += "),\n";
        }
        out += "    ],\n    marks: {\n";
        for (name, at) in &self.marks {
            out += &format!("        {name:?}: ({}, {}, {}),\n", at.x, at.y, at.z);
        }
        out += "    },\n    cells: [\n";
        let runs = self.runs();
        for line in runs.chunks(RUNS_PER_LINE) {
            let line: Vec<String> = line
                .iter()
                .map(|(count, cell)| format!("({count}, {cell})"))
                .collect();
            out += &format!("        {},\n", line.join(", "));
        }
        out += "    ],\n)\n";
        out
    }

    /// The cells in runs of the same cell, in their order.
    fn runs(&self) -> Vec<(u32, u16)> {
        let mut runs: Vec<(u32, u16)> = Vec::new();
        for &cell in &self.cells {
            match runs.last_mut() {
                Some((count, last)) if *last == cell => *count += 1,
                _ => runs.push((1, cell)),
            }
        }
        runs
    }

    /// The block of the cell at `local` from the lowest corner, unturned: none for air.
    pub fn cell(&self, local: IVec3) -> Option<BlockData> {
        match self.cells[self.index(local)] {
            0 => None,
            cell => Some(self.palette[usize::from(cell) - 1]),
        }
    }

    /// Where the cell at `local` from the lowest corner is in `cells`.
    fn index(&self, local: IVec3) -> usize {
        ((local.y * self.size.z + local.z) * self.size.x + local.x) as usize
    }

    /// How many cells are not air.
    pub fn blocks(&self) -> usize {
        self.cells.iter().filter(|&&cell| cell != 0).count()
    }
}

/// The cells of a box of `size`, when it holds 1 to `MAP_CELLS`.
fn volume(size: IVec3) -> Option<u64> {
    if size.cmplt(IVec3::ONE).any() {
        return None;
    }
    let cells = size.x as u64 * size.y as u64 * size.z as u64;
    (cells <= MAP_CELLS).then_some(cells)
}

/// `block` as a map keeps it: without its breaking.
fn kept(block: BlockData) -> BlockData {
    BlockData {
        breaking_progress: 0,
        ..block
    }
}

/// Where a saved map stands in the world: its lowest corner, and the quarter turns about the
/// vertical it is turned by. A turn takes its -z to +x, as a block turned `Right` (`turn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub origin: IVec3,
    /// 0 to 3.
    pub turns: u8,
    /// The size of the map, unturned.
    pub size: IVec3,
}

impl Placement {
    pub fn new(origin: IVec3, turns: u8, size: IVec3) -> Self {
        Self {
            origin,
            turns: turns % 4,
            size,
        }
    }

    /// The size of the box it fills in the world: x and z swapped by an odd turn.
    pub fn extent(&self) -> IVec3 {
        match self.turns % 2 {
            0 => self.size,
            _ => IVec3::new(self.size.z, self.size.y, self.size.x),
        }
    }

    /// The lowest and the highest cells of the box it fills, both included.
    pub fn bounds(&self) -> (IVec3, IVec3) {
        (self.origin, self.origin + self.extent() - IVec3::ONE)
    }

    /// The cell of the world of the cell `local` of the map.
    pub fn to_world(self, local: IVec3) -> IVec3 {
        let (sx, sz) = (self.size.x, self.size.z);
        let (x, z) = (local.x, local.z);
        let (u, v) = match self.turns {
            0 => (x, z),
            1 => (sz - 1 - z, x),
            2 => (sx - 1 - x, sz - 1 - z),
            _ => (z, sx - 1 - x),
        };
        self.origin + IVec3::new(u, local.y, v)
    }

    /// The cell of the map at the cell `world` of the world, none out of its box.
    pub fn to_local(self, world: IVec3) -> Option<IVec3> {
        let (min, max) = self.bounds();
        if world.cmplt(min).any() || world.cmpgt(max).any() {
            return None;
        }
        let (sx, sz) = (self.size.x, self.size.z);
        let at = world - self.origin;
        let (u, v) = (at.x, at.z);
        let (x, z) = match self.turns {
            0 => (u, v),
            1 => (v, sz - 1 - u),
            2 => (sx - 1 - u, sz - 1 - v),
            _ => (sx - 1 - v, u),
        };
        Some(IVec3::new(x, at.y, z))
    }

    /// `block` of the map, turned with it.
    pub fn turn(&self, block: BlockData) -> BlockData {
        const ORDER: [BlockDirection; 4] = [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ];
        let at = ORDER
            .iter()
            .position(|direction| *direction == block.direction)
            .unwrap_or(0);
        BlockData {
            direction: ORDER[(at + usize::from(self.turns)) % 4],
            ..block
        }
    }

    /// The chunks its box meets.
    pub fn chunks(&self) -> impl Iterator<Item = IVec3> {
        let (min, max) = self.bounds();
        let (low, high) = (
            global_block_to_chunk_pos(&min),
            global_block_to_chunk_pos(&max),
        );
        (low.x..=high.x).flat_map(move |x| {
            (low.y..=high.y).flat_map(move |y| (low.z..=high.z).map(move |z| IVec3::new(x, y, z)))
        })
    }
}

/// Puts the cells of `map`, placed at `placement`, into the chunk at `chunk` of `chunks`, where
/// they differ from what is there (the breaking of a block aside): how many it wrote. Nothing
/// when the chunk is not loaded.
pub fn lay_chunk(
    map: &SavedMap,
    placement: &Placement,
    chunks: &mut ChunkMap,
    chunk: IVec3,
) -> u32 {
    if !chunks.is_chunk_loaded(chunk) {
        return 0;
    }
    let (min, max) = placement.bounds();
    let corner = chunk * shared::CHUNK_SIZE;
    let low = min.max(corner);
    let high = max.min(corner + IVec3::splat(shared::CHUNK_SIZE - 1));
    // The cells of the map turned with it, by their number; and where the cells of the box are
    // in the map's, the same steps all along it, a placement turning the box as a whole
    let palette: Vec<Option<BlockData>> = std::iter::once(None)
        .chain(map.palette.iter().map(|&block| Some(placement.turn(block))))
        .collect();
    let index = |world: IVec3| {
        let local = placement.to_local(world).expect("within the box");
        map.index(local) as isize
    };
    let first = index(low);
    let steps = [IVec3::X, IVec3::Y, IVec3::Z].map(|step| {
        let next = low + step;
        match next.cmple(high).all() {
            true => index(next) - first,
            false => 0,
        }
    });
    let cells = PalettedCells {
        palette: &palette,
        numbers: &map.cells,
        first,
        steps,
    };
    chunks.lay_cells(low, high, &cells)
}

/// The folder of the game folder `/savemap` writes the maps in.
pub const SAVED_MAPS_DIR: &str = "saved_maps";

/// Runs `/savemap name corners` for `author`: the box between the corners (relative to its feet
/// where they say `~`), both included, written as `<game folder>/saved_maps/<name>.ron`. Returns
/// the answer.
pub fn save_map_command(
    world_map: &crate::world::data::ServerWorldMap,
    author: u64,
    game_folder: &std::path::Path,
    name: &str,
    corners: [[shared::commands::Coordinate; 3]; 2],
) -> String {
    let Some(player) = world_map.players.get(&author) else {
        return String::new();
    };
    let feet = player.position - bevy::math::Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    let [a, b] = corners.map(|[x, y, z]| {
        bevy::math::Vec3::new(
            x.from(feet.x, false),
            y.from(feet.y, false),
            z.from(feet.z, false),
        )
        .floor()
        .as_ivec3()
    });
    let map = match SavedMap::capture(&world_map.chunks, a, b) {
        Ok(map) => map,
        Err(err) => return format!("Could not save the map: {err}"),
    };
    let dir = game_folder.join(SAVED_MAPS_DIR);
    let file = dir.join(format!("{name}.ron"));
    let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, map.to_ron()));
    match written {
        Ok(()) => format!(
            "Saved the map {name}, {} by {} by {}, {} blocks, to {}",
            map.size.x,
            map.size.y,
            map.size.z,
            map.blocks(),
            file.display()
        ),
        Err(err) => format!("Could not write {}: {err}", file.display()),
    }
}

/// The most maps a pack keeps placed at once.
pub const PLACEMENTS_PER_PACK: usize = 64;

/// A saved map placed in the world by the mod of a pack, and the chunks of its box it has not
/// gone into yet.
pub struct PlacedMap {
    pub pack: String,
    pub map: Arc<SavedMap>,
    pub placement: Placement,
    pending: HashSet<IVec3>,
}

impl PlacedMap {
    /// How many chunks of its box it has not gone into yet.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Lays it into its chunks not laid yet that are loaded: how many cells it wrote.
    fn lay_loaded(&mut self, chunks: &mut ChunkMap) -> u32 {
        let (map, placement) = (&self.map, &self.placement);
        let mut written = 0;
        self.pending.retain(|&chunk| {
            if !chunks.is_chunk_loaded(chunk) {
                return true;
            }
            written += lay_chunk(map, placement, chunks, chunk);
            false
        });
        written
    }
}

/// The saved maps the mods placed in the world, by id, kept while the server runs: each is laid
/// into the chunks of its box as they load (`lay_loaded`), until it is forgotten. A pack reaches
/// its own only.
#[derive(Default)]
pub struct PlacedMaps {
    placed: BTreeMap<u64, PlacedMap>,
}

/// The id of the last placement, of any world of the process: the placements a mod makes in its
/// `init`, which has no world yet, are moved into the world without a clash (`absorb`).
static LAST_PLACEMENT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl PlacedMaps {
    /// Places `map` at `placement` for `pack`, laid at once into the loaded chunks of its box:
    /// its id and the cells it wrote. None when the pack has `PLACEMENTS_PER_PACK` already.
    pub fn place(
        &mut self,
        pack: &str,
        map: Arc<SavedMap>,
        placement: Placement,
        chunks: &mut ChunkMap,
    ) -> Option<(u64, u32)> {
        if self
            .placed
            .values()
            .filter(|placed| placed.pack == pack)
            .count()
            >= PLACEMENTS_PER_PACK
        {
            return None;
        }
        let id = LAST_PLACEMENT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let mut placed = PlacedMap {
            pack: pack.to_string(),
            map,
            placement,
            pending: placement.chunks().collect(),
        };
        let written = placed.lay_loaded(chunks);
        self.placed.insert(id, placed);
        Some((id, written))
    }

    /// Takes the placements of `other` in: those a mod made in its `init`, on the empty world
    /// its store holds then. Lays them in the loaded `chunks` at once, the others as they load.
    pub fn absorb(&mut self, other: PlacedMaps, chunks: &mut ChunkMap) {
        for (id, mut placed) in other.placed {
            placed.lay_loaded(chunks);
            self.placed.insert(id, placed);
        }
    }

    /// Whether it holds no placement.
    pub fn is_empty(&self) -> bool {
        self.placed.is_empty()
    }

    /// The placement `id` of `pack`.
    pub fn get(&self, pack: &str, id: u64) -> Option<&PlacedMap> {
        self.placed.get(&id).filter(|placed| placed.pack == pack)
    }

    /// Puts the placement `id` of `pack` back as its map has it: the loaded chunks at once, the
    /// cells that changed only, which it counts; the others once they load. None for an id of
    /// no placement of the pack.
    pub fn reset(&mut self, pack: &str, id: u64, chunks: &mut ChunkMap) -> Option<u32> {
        let placed = self
            .placed
            .get_mut(&id)
            .filter(|placed| placed.pack == pack)?;
        placed.pending = placed.placement.chunks().collect();
        Some(placed.lay_loaded(chunks))
    }

    /// Forgets the placement `id` of `pack`: its cells stay.
    pub fn forget(&mut self, pack: &str, id: u64) {
        if self.get(pack, id).is_some() {
            self.placed.remove(&id);
        }
    }

    /// The chunks `gone` were forgotten without being saved (an ephemeral world): generated
    /// again, they would come back without the maps, so the placements whose boxes hold them lay
    /// themselves there again once they load.
    pub fn forgotten(&mut self, gone: &[IVec3]) {
        for placed in self.placed.values_mut() {
            let (min, max) = placed.placement.bounds();
            let (low, high) = (
                global_block_to_chunk_pos(&min),
                global_block_to_chunk_pos(&max),
            );
            let inside = |chunk: &&IVec3| chunk.cmpge(low).all() && chunk.cmple(high).all();
            placed.pending.extend(gone.iter().filter(inside));
        }
    }

    /// Whether a placement has chunks it has not gone into yet.
    pub fn has_pending(&self) -> bool {
        self.placed
            .values()
            .any(|placed| !placed.pending.is_empty())
    }

    /// Lays every placement into its chunks loaded since: how many cells they wrote.
    pub fn lay_loaded(&mut self, chunks: &mut ChunkMap) -> u32 {
        self.placed
            .values_mut()
            .filter(|placed| !placed.pending.is_empty())
            .map(|placed| placed.lay_loaded(chunks))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec3;
    use shared::world::{BlockId, Chunk};

    fn block(name: &str) -> BlockData {
        BlockData::new(content().block_named(name).unwrap(), BlockDirection::Front)
    }

    /// A world whose chunks from -1 to 1 on each axis are loaded and empty.
    fn world() -> ChunkMap {
        let mut chunks = ChunkMap::default();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    chunks.insert_chunk(IVec3::new(x, y, z), Chunk::default());
                }
            }
        }
        chunks
    }

    /// A room of 3 by 2 by 4: a floor of stone, a glass block, a stair turned right.
    fn room(chunks: &mut ChunkMap, at: IVec3) {
        for x in 0..3 {
            for z in 0..4 {
                chunks.set_block(at + IVec3::new(x, 0, z), block("stone"));
            }
        }
        chunks.set_block(at + IVec3::new(0, 1, 3), block("glass"));
        let stair = BlockData::new(BlockId::OakStairs, BlockDirection::Right);
        chunks.set_block(at + IVec3::new(2, 1, 0), stair);
    }

    #[test]
    fn a_map_captured_is_written_and_read_back_whole() {
        let mut chunks = world();
        let at = IVec3::new(-2, 3, 5);
        room(&mut chunks, at);
        let mut map = SavedMap::capture(&chunks, at + IVec3::new(2, 1, 3), at).unwrap();
        assert_eq!(map.size, IVec3::new(3, 2, 4));
        assert_eq!(map.blocks(), 14);
        map.marks.insert("boss".into(), IVec3::new(1, 1, 2));
        let text = map.to_ron();
        assert_eq!(SavedMap::parse(&text), Ok(map.clone()), "{text}");
        assert_eq!(map.cell(IVec3::new(1, 0, 1)), Some(block("stone")));
        assert_eq!(map.cell(IVec3::new(1, 1, 1)), None);
        assert_eq!(
            map.cell(IVec3::new(2, 1, 0)).map(|b| b.direction),
            Some(BlockDirection::Right)
        );
    }

    #[test]
    fn a_box_not_loaded_or_too_large_is_not_captured() {
        let chunks = world();
        assert!(SavedMap::capture(&chunks, IVec3::ZERO, IVec3::new(0, 0, 40)).is_err());
        let mut big = ChunkMap::default();
        big.insert_chunk(IVec3::ZERO, Chunk::default());
        assert!(SavedMap::capture(&big, IVec3::ZERO, IVec3::splat(128)).is_err());
    }

    #[test]
    fn a_wrong_file_is_refused_with_its_reason() {
        let file = |palette: &str, cells: &str, marks: &str| {
            format!(
                "(version: 1, size: (2, 1, 2), palette: [{palette}], marks: {{{marks}}}, cells: [{cells}])"
            )
        };
        assert!(SavedMap::parse(&file("(block: \"stone\")", "(4, 1)", "")).is_ok());
        let unknown = SavedMap::parse(&file("(block: \"moonrock\")", "(4, 1)", ""));
        assert!(unknown.unwrap_err().contains("moonrock"));
        assert!(SavedMap::parse(&file("(block: \"stone\")", "(4, 2)", "")).is_err());
        assert!(SavedMap::parse(&file("(block: \"stone\")", "(3, 1)", "")).is_err());
        assert!(SavedMap::parse(&file("(block: \"stone\")", "(5, 1)", "")).is_err());
        let mark = file("(block: \"stone\")", "(4, 1)", "\"out\": (2, 0, 0)");
        assert!(SavedMap::parse(&mark).unwrap_err().contains("out"));
        assert!(
            SavedMap::parse("(version: 2, size: (1, 1, 1), palette: [], cells: [(1, 0)])").is_err()
        );
    }

    #[test]
    fn a_lenient_read_lays_air_for_the_blocks_this_content_lacks_and_names_them() {
        let text = "(version: 1, size: (3, 1, 1), palette: [(block: \"moonrock\"), \
                    (block: \"stone\"), (block: \"moonrock\")], cells: [(1, 1), (1, 2), (1, 3)])";
        assert!(SavedMap::parse(text).is_err());
        let (map, missing) = SavedMap::parse_lenient(text).unwrap();
        assert_eq!(missing, vec!["moonrock".to_string()]);
        assert_eq!(map.cell(IVec3::new(0, 0, 0)), None);
        assert_eq!(map.cell(IVec3::new(1, 0, 0)), Some(block("stone")));
        assert_eq!(map.cell(IVec3::new(2, 0, 0)), None);
        // what it kept is written back without what it left out
        let (again, missing) = SavedMap::parse_lenient(&map.to_ron()).unwrap();
        assert_eq!((again, missing), (map, Vec::new()));
        // a cell past the palette is still refused
        let past =
            "(version: 1, size: (1, 1, 1), palette: [(block: \"moonrock\")], cells: [(1, 2)])";
        assert!(SavedMap::parse_lenient(past).is_err());
    }

    #[test]
    fn a_turned_placement_maps_each_cell_and_back() {
        let size = IVec3::new(3, 2, 5);
        for turns in 0..4 {
            let placement = Placement::new(IVec3::new(10, 64, -7), turns, size);
            let (min, max) = placement.bounds();
            let mut seen = std::collections::HashSet::new();
            for x in 0..size.x {
                for y in 0..size.y {
                    for z in 0..size.z {
                        let local = IVec3::new(x, y, z);
                        let world = placement.to_world(local);
                        assert!(world.cmpge(min).all() && world.cmple(max).all());
                        assert_eq!(placement.to_local(world), Some(local));
                        assert!(seen.insert(world), "two cells at {world}");
                    }
                }
            }
            assert_eq!(placement.to_local(max + IVec3::X), None);
        }
        // a turn takes the north of the map, its -z, to the east, +x
        let turned = Placement::new(IVec3::ZERO, 1, size);
        let north_west = turned.to_world(IVec3::ZERO);
        let south_west = turned.to_world(IVec3::new(0, 0, size.z - 1));
        assert!(north_west.x > south_west.x);
        let stair = BlockData::new(BlockId::OakStairs, BlockDirection::Front);
        assert_eq!(turned.turn(stair).direction, BlockDirection::Right);
        assert_eq!(
            Placement::new(IVec3::ZERO, 3, size).turn(stair).direction,
            BlockDirection::Left
        );
    }

    #[test]
    fn a_chunk_laid_writes_only_the_cells_that_differ() {
        let mut chunks = world();
        let at = IVec3::new(-3, 0, -3);
        room(&mut chunks, at);
        let map = SavedMap::capture(&chunks, at, at + IVec3::new(2, 1, 3)).unwrap();
        let placement = Placement::new(IVec3::new(6, 2, -9), 1, map.size);
        let lay = |chunks: &mut ChunkMap| {
            placement
                .chunks()
                .map(|chunk| lay_chunk(&map, &placement, chunks, chunk))
                .sum::<u32>()
        };
        assert_eq!(lay(&mut chunks), 14);
        assert_eq!(lay(&mut chunks), 0, "laid again, nothing differs");
        // the stair of the map, at its north east corner, turned once more
        let stair = placement.to_world(IVec3::new(2, 1, 0));
        assert_eq!(
            chunks.get_block(stair).map(|b| b.direction),
            Some(BlockDirection::Back)
        );
        // broken, placed over air, cracked: put back, the crack left alone
        let floor = placement.to_world(IVec3::new(1, 0, 1));
        chunks.remove_block(floor);
        let air = placement.to_world(IVec3::new(1, 1, 1));
        chunks.set_block(air, block("glass"));
        let cracked = placement.to_world(IVec3::new(0, 0, 0));
        let laid = *chunks.get_block(cracked).unwrap();
        chunks.set_block(
            cracked,
            BlockData {
                breaking_progress: 40,
                ..laid
            },
        );
        assert_eq!(lay(&mut chunks), 2);
        assert_eq!(
            chunks.get_block(floor).map(|b| b.id),
            Some(block("stone").id)
        );
        assert_eq!(chunks.get_block(air), None);
    }

    /// Whichever way a map is turned, each of its cells is laid where its placement puts it,
    /// across the edges of the chunks.
    #[test]
    fn a_map_laid_at_each_turn_holds_each_cell_where_its_placement_puts_it() {
        let mut chunks = world();
        let at = IVec3::new(-3, 0, -3);
        let kinds = [
            BlockId::Stone,
            BlockId::Cobblestone,
            BlockId::Basalt,
            BlockId::Slate,
        ];
        for x in 0..3 {
            for y in 0..2 {
                for z in 0..4 {
                    let n = (x + 3 * z + 12 * y) as usize;
                    if !n.is_multiple_of(5) {
                        let direction = [BlockDirection::Front, BlockDirection::Right][n % 2];
                        let block = BlockData::new(kinds[n % kinds.len()], direction);
                        chunks.set_block(at + IVec3::new(x, y, z), block);
                    }
                }
            }
        }
        let map = SavedMap::capture(&chunks, at, at + IVec3::new(2, 1, 3)).unwrap();
        for turns in 0..4 {
            let placement = Placement::new(IVec3::new(-1, 6, -2), turns, map.size);
            for chunk in placement.chunks() {
                lay_chunk(&map, &placement, &mut chunks, chunk);
            }
            for x in 0..map.size.x {
                for y in 0..map.size.y {
                    for z in 0..map.size.z {
                        let local = IVec3::new(x, y, z);
                        assert_eq!(
                            chunks.get_block(placement.to_world(local)).copied(),
                            map.cell(local).map(|block| placement.turn(block)),
                            "{turns} turns, at {local}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_placed_map_goes_into_its_chunks_as_they_load_and_is_reset() {
        let mut chunks = world();
        let at = IVec3::new(-3, 0, -3);
        room(&mut chunks, at);
        let map = Arc::new(SavedMap::capture(&chunks, at, at + IVec3::new(2, 1, 3)).unwrap());
        // across the edge of the loaded chunks, at x = 32
        let placement = Placement::new(IVec3::new(30, 5, 0), 0, map.size);
        let mut placed = PlacedMaps::default();
        let (id, written) = placed
            .place("arena", map.clone(), placement, &mut chunks)
            .unwrap();
        assert!(written > 0 && written < 14, "{written}");
        assert_eq!(placed.get("arena", id).unwrap().pending(), 1);
        assert!(placed.get("other", id).is_none(), "a pack reaches its own");
        chunks.insert_chunk(IVec3::new(2, 0, 0), Chunk::default());
        assert_eq!(written + placed.lay_loaded(&mut chunks), 14);
        assert_eq!(placed.get("arena", id).unwrap().pending(), 0);
        assert_eq!(placed.lay_loaded(&mut chunks), 0);
        // a block broken, then the chunk across the edge forgotten: reset at once where loaded
        chunks.remove_block(IVec3::new(30, 5, 0));
        chunks.remove_chunk(IVec3::new(2, 0, 0));
        assert_eq!(placed.reset("other", id, &mut chunks), None);
        assert_eq!(placed.reset("arena", id, &mut chunks), Some(1));
        assert_eq!(placed.get("arena", id).unwrap().pending(), 1);
        // generated again after it was forgotten unsaved, a chunk gets the map again
        chunks.insert_chunk(IVec3::new(2, 0, 0), Chunk::default());
        placed.lay_loaded(&mut chunks);
        chunks.remove_chunk(IVec3::new(2, 0, 0));
        placed.forgotten(&[IVec3::new(2, 0, 0), IVec3::new(5, 5, 5)]);
        assert_eq!(
            placed.get("arena", id).unwrap().pending(),
            1,
            "the far one is not its"
        );
        chunks.insert_chunk(IVec3::new(2, 0, 0), Chunk::default());
        assert!(placed.lay_loaded(&mut chunks) > 0);
        placed.forget("arena", id);
        assert!(placed.get("arena", id).is_none());
        for _ in 0..PLACEMENTS_PER_PACK {
            assert!(placed
                .place("arena", map.clone(), placement, &mut chunks)
                .is_some());
        }
        assert!(placed
            .place("arena", map.clone(), placement, &mut chunks)
            .is_none());
        assert!(placed.place("other", map, placement, &mut chunks).is_some());
    }

    /// Lays out the room of the test pack `bossroom` and saves it, as `/savemap` does, in
    /// `server/tests/fixtures/packs/bossroom/maps/room.ron`, with its marks: run it with
    /// `--ignored` after a change of its plan. A hall of 13 by 13, open to the sky, walled 4
    /// high with a doorway north, four pillars with their lanterns, and the boss's plate of
    /// Braise in the middle of a ring.
    #[test]
    #[ignore = "writes the room of the bossroom pack"]
    fn lay_out_the_room_of_the_bossroom_pack() {
        let mut chunks = world();
        let (size, height): (i32, i32) = (13, 6);
        let put = |chunks: &mut ChunkMap, x: i32, y: i32, z: i32, name: &str| {
            chunks.set_block(IVec3::new(x, y, z), block(name));
        };
        for x in 0..size {
            for z in 0..size {
                let ring = (x - 6).abs().max((z - 6).abs());
                let floor = match ring {
                    0..=1 => "orange_concrete",
                    4 => "chiseled_slate",
                    _ => "polished_slate",
                };
                put(&mut chunks, x, 0, z, floor);
                let wall = x == 0 || z == 0 || x == size - 1 || z == size - 1;
                if !wall {
                    continue;
                }
                for y in 1..=4 {
                    let doorway = z == 0 && x == 6 && y <= 2;
                    let middle = (5..=7).contains(&x) || (5..=7).contains(&z);
                    let window = middle && !doorway && (2..=3).contains(&y) && !(z == 0 && x == 6);
                    match () {
                        _ if doorway => {}
                        _ if window => put(&mut chunks, x, y, z, "glass"),
                        _ => put(&mut chunks, x, y, z, "hewn_stone"),
                    }
                }
                if (x + z) % 2 == 0 {
                    put(&mut chunks, x, 5, z, "hewn_stone_low_wall");
                }
            }
        }
        for (x, z) in [(3, 3), (9, 3), (3, 9), (9, 9)] {
            for y in 1..=4 {
                put(&mut chunks, x, y, z, "basalt");
            }
            put(&mut chunks, x, 5, z, "lantern");
        }
        let mut map = SavedMap::capture(
            &chunks,
            IVec3::ZERO,
            IVec3::new(size - 1, height - 1, size - 1),
        )
        .unwrap();
        map.marks.insert("enter".into(), IVec3::new(6, 1, 2));
        map.marks.insert("boss".into(), IVec3::new(6, 1, 6));
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/packs/bossroom/maps/room.ron");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, map.to_ron()).unwrap();
        assert_eq!(SavedMap::parse(&map.to_ron()), Ok(map));
    }

    #[test]
    fn only_plain_names_name_a_map() {
        assert!(is_map_name("arena-1_b"));
        for name in ["", "Arena", "../x", "a b", "a.ron", &"a".repeat(65)] {
            assert!(!is_map_name(name), "{name}");
        }
    }

    #[test]
    fn savemap_writes_the_box_around_its_author_to_the_game_folder() {
        use shared::commands::Coordinate::{Absolute, Relative};
        let mut world_map = crate::world::data::ServerWorldMap {
            chunks: world(),
            ..Default::default()
        };
        room(&mut world_map.chunks, IVec3::new(2, 3, 4));
        let feet = Vec3::new(2.5, 3.0, 4.5);
        let player = shared::players::Player::new(
            7,
            "builder".into(),
            feet + Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0,
            Default::default(),
        );
        world_map.players.insert(7, player);
        let folder = tempfile::tempdir().unwrap();
        // from its feet to 2, 1 and 3 blocks further, written relative and absolute
        let corners = [
            [Relative(0.0), Relative(0.0), Relative(0.0)],
            [Absolute(4.0), Relative(1.0), Absolute(7.0)],
        ];
        let answer = save_map_command(&world_map, 7, folder.path(), "room", corners);
        let file = folder.path().join(SAVED_MAPS_DIR).join("room.ron");
        assert_eq!(
            answer,
            format!(
                "Saved the map room, 3 by 2 by 4, 14 blocks, to {}",
                file.display()
            )
        );
        let saved = SavedMap::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved.cell(IVec3::new(0, 1, 3)), Some(block("glass")));
        // a box that reaches unloaded chunks is not saved
        let far = [
            [Relative(0.0), Relative(0.0), Relative(0.0)],
            [Absolute(40.0), Relative(0.0), Relative(0.0)],
        ];
        let answer = save_map_command(&world_map, 7, folder.path(), "far", far);
        assert!(answer.starts_with("Could not save the map: "), "{answer}");
        assert!(!folder.path().join(SAVED_MAPS_DIR).join("far.ron").exists());
    }
}
