//! Sealed rooms (`docs/rfcs/space-living.md`, 3): the space a flood fill reaches from a cell of
//! air through the cells that let air through, and whether it ends shut in. The server keeps the
//! rooms that matter and their air (`server::world::rooms`); the screen of an air generator
//! fills its room again on the client to show it. Here: what seals, the fill, the fuel of the
//! air generator and the cells the air generator and the pump work on.

use std::collections::{HashSet, VecDeque};

use bevy::math::IVec3;

use super::blocks::BlockHitbox;
use super::palette::Form;
use super::{global_block_to_chunk_pos, BlockData, BlockId, ChunkMap, ItemId};

/// The most cells a room holds: a fill that reaches more is open (`Fill::sealed`).
pub const MAX_ROOM: usize = 4096;

/// The cells' worth of air an air generator adds to its room per tick while it burns, and a
/// pump moves per tick while the signal powers it: 40 a second.
pub const AIR_PER_TICK: f32 = 2.0;

/// The six steps to the faces of a cell, in a fixed order.
const SIDES: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];

/// Whether `block` keeps the air in: a whole block by its collision (glass among them), a pane
/// of glass, or a door, a trapdoor or a fence gate shut. Slabs, stairs, torches, ladders,
/// flowers and every other partial block let it through.
pub fn seals(block: &BlockData) -> bool {
    match block.id.form() {
        Some(Form::Door { open, .. } | Form::Trapdoor { open } | Form::FenceGate { open }) => !open,
        Some(Form::Pane) => true,
        _ => block.id.get_hitbox() == BlockHitbox::FullBlock,
    }
}

/// What a fill found from a cell.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fill {
    /// The cells reached, the first one first: all those of the room when it is sealed, the
    /// first `MAX_ROOM` or so otherwise.
    pub cells: Vec<IVec3>,
    /// Whether the fill ended shut in: never past `MAX_ROOM` cells, never at a chunk not
    /// loaded.
    pub sealed: bool,
    /// Where the fill went out, when it did at a chunk not loaded: a cell of that chunk.
    pub breach: Option<IVec3>,
}

/// Fills the room from `start`, a cell that lets the air through (`seals` false, or empty).
/// A `start` that seals makes a room of no cell, sealed.
pub fn fill(chunks: &ChunkMap, start: IVec3) -> Fill {
    let loaded = |pos: IVec3| chunks.is_chunk_loaded(global_block_to_chunk_pos(&pos));
    if !loaded(start) {
        return Fill {
            cells: Vec::new(),
            sealed: false,
            breach: Some(start),
        };
    }
    if chunks.get_block(start).is_some_and(seals) {
        return Fill {
            sealed: true,
            ..Fill::default()
        };
    }
    let mut seen = HashSet::from([start]);
    let mut cells = vec![start];
    let mut queue = VecDeque::from([start]);
    while let Some(cell) = queue.pop_front() {
        for step in SIDES {
            let next = cell + step;
            if seen.contains(&next) {
                continue;
            }
            if !loaded(next) {
                return Fill {
                    cells,
                    sealed: false,
                    breach: Some(next),
                };
            }
            if chunks.get_block(next).is_some_and(seals) {
                continue;
            }
            if cells.len() >= MAX_ROOM {
                return Fill {
                    cells,
                    sealed: false,
                    breach: None,
                };
            }
            seen.insert(next);
            cells.push(next);
            queue.push_back(next);
        }
    }
    Fill {
        cells,
        sealed: true,
        breach: None,
    }
}

/// Whether `id` is an air generator, lit or out.
pub fn is_air_generator(id: BlockId) -> bool {
    matches!(id, BlockId::AirGenerator | BlockId::LitAirGenerator)
}

/// The ticks one `item` burns in an air generator: ice, and snow, a block or a ball. `None` for
/// anything else, which it does not take.
pub fn air_fuel_ticks(item: ItemId) -> Option<u16> {
    match item {
        // 20 s of 40 cells a second: an ice block fills 800 cells
        ItemId::Ice | ItemId::Snow => Some(400),
        ItemId::Snowball => Some(100),
        _ => None,
    }
}

/// The cell an air generator at `pos` breathes into: the first beside it that lets the air
/// through, its front first. `None` when it is walled in.
pub fn generator_cell(chunks: &ChunkMap, pos: IVec3) -> Option<IVec3> {
    let block = chunks.get_block(pos)?;
    let front = pos + block.direction.offset();
    std::iter::once(front)
        .chain(SIDES.iter().map(|&step| pos + step))
        .find(|&cell| !chunks.get_block(cell).is_some_and(seals))
}

/// The cells behind and in front of a pump at `pos`: it moves the air from the first to the
/// second.
pub fn pump_cells(block: &BlockData, pos: IVec3) -> (IVec3, IVec3) {
    let front = block.direction.offset();
    (pos - front, pos + front)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockDirection;

    /// A map loaded well around the cells from `min` to `max`, walled in stone from `min` to
    /// `max` and hollow inside.
    fn hollow_box(min: IVec3, max: IVec3) -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(min - IVec3::splat(16), max + IVec3::splat(16));
        wall(&mut chunks, min, max);
        chunks
    }

    /// The walls, the floor and the roof of the box from `min` to `max`, in stone.
    fn wall(chunks: &mut ChunkMap, min: IVec3, max: IVec3) {
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    let pos = IVec3::new(x, y, z);
                    if pos.cmpeq(min).any() || pos.cmpeq(max).any() {
                        put(chunks, pos, BlockId::Stone);
                    }
                }
            }
        }
    }

    fn put(chunks: &mut ChunkMap, pos: IVec3, id: BlockId) {
        chunks.set_block(pos, BlockData::new(id, BlockDirection::Front));
    }

    #[test]
    fn a_closed_box_of_stone_is_sealed_and_holds_its_inside() {
        let chunks = hollow_box(IVec3::splat(4), IVec3::splat(8));
        let room = fill(&chunks, IVec3::splat(6));
        assert!(room.sealed);
        // every cell inside, and no wall
        assert_eq!(room.cells.len(), 3 * 3 * 3);
        assert!(room
            .cells
            .iter()
            .all(|cell| cell.cmpgt(IVec3::splat(4)).all() && cell.cmplt(IVec3::splat(8)).all()));
    }

    #[test]
    fn a_hole_in_a_wall_or_a_slab_in_it_opens_the_room() {
        let roof = IVec3::new(6, 8, 6);
        let mut chunks = hollow_box(IVec3::splat(4), IVec3::splat(8));
        chunks.remove_block(roof);
        assert!(!fill(&chunks, IVec3::splat(6)).sealed);
        for hole in [BlockId::OakSlab, BlockId::Torch] {
            put(&mut chunks, roof, hole);
            assert!(!fill(&chunks, IVec3::splat(6)).sealed, "{hole:?}");
        }
    }

    #[test]
    fn a_closed_door_or_a_pane_of_glass_seals_and_an_open_door_does_not() {
        let mut chunks = hollow_box(IVec3::splat(4), IVec3::splat(8));
        put(&mut chunks, IVec3::new(6, 6, 8), BlockId::GlassPane);
        assert!(fill(&chunks, IVec3::splat(6)).sealed);
        put(&mut chunks, IVec3::new(6, 5, 8), BlockId::Door);
        assert!(fill(&chunks, IVec3::splat(6)).sealed);
        put(&mut chunks, IVec3::new(6, 5, 8), BlockId::OpenDoor);
        assert!(!fill(&chunks, IVec3::splat(6)).sealed);
    }

    #[test]
    fn a_room_larger_than_the_most_cells_is_open() {
        // a hall of more cells than a room holds, walled all around
        let side = (MAX_ROOM as f32).cbrt().ceil() as i32 + 2;
        let chunks = hollow_box(IVec3::ZERO, IVec3::splat(side + 1));
        let room = fill(&chunks, IVec3::ONE);
        assert!(!room.sealed);
        assert!(room.cells.len() <= MAX_ROOM);
    }

    #[test]
    fn a_fill_that_reaches_a_chunk_not_loaded_is_open_there() {
        let chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::ZERO);
        let room = fill(&chunks, IVec3::splat(3));
        assert!(!room.sealed);
        assert!(room
            .breach
            .is_some_and(|breach| !chunks.is_chunk_loaded(global_block_to_chunk_pos(&breach))));
    }

    #[test]
    fn a_generator_breathes_through_its_front_first_and_not_when_walled_in() {
        let mut chunks = hollow_box(IVec3::splat(4), IVec3::splat(8));
        let at = IVec3::splat(6);
        chunks.set_block(
            at,
            BlockData::new(BlockId::AirGenerator, BlockDirection::Right),
        );
        assert_eq!(
            generator_cell(&chunks, at),
            Some(at + BlockDirection::Right.offset())
        );
        wall(&mut chunks, IVec3::splat(5), IVec3::splat(7));
        chunks.set_block(
            at,
            BlockData::new(BlockId::AirGenerator, BlockDirection::Right),
        );
        assert_eq!(generator_cell(&chunks, at), None);
    }

    #[test]
    fn only_ice_and_snow_burn_in_an_air_generator() {
        assert!(air_fuel_ticks(ItemId::Ice).is_some());
        assert!(air_fuel_ticks(ItemId::Snow).is_some());
        assert!(air_fuel_ticks(ItemId::Coal).is_none());
        assert!(air_fuel_ticks(ItemId::Dirt).is_none());
    }
}
