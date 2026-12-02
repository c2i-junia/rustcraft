//! Trapline's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the corridor
//! and its traps at rest, the pen and its gate, the finish, the posts of the runners' lights,
//! and the gallery with its buttons on their lamps) in the chunks of a void world.

use std::collections::HashMap;

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The map, by chunk: the cells of each, by their index in the chunk; and the top of each
/// column.
struct Corridor {
    chunks: HashMap<[i32; 3], Vec<(usize, BlockId)>>,
    tops: HashMap<[i32; 2], i32>,
}

impl Worldgen for Corridor {
    fn init() -> (Self, Vec<Region>) {
        let ([x0, y0, z0], [x1, y1, z1]) = common::region();
        let region = Region {
            min: BlockPos {
                x: x0,
                y: y0,
                z: z0,
            },
            max: BlockPos {
                x: x1,
                y: y1,
                z: z1,
            },
        };
        let blocks = |cell: Cell| match cell {
            Cell::Floor => block(common::FLOOR_BLOCK),
            Cell::TrapFloor(kind) => block(kind.floor()),
            Cell::Start => block(common::START_BLOCK),
            Cell::Checkpoint => block(common::CHECKPOINT_BLOCK),
            Cell::Finish(square) => block(common::FINISH_BLOCKS[square]),
            Cell::Glass => block(common::GLASS_BLOCK),
            Cell::Wall => block(common::WALL_BLOCK),
            Cell::Post => block(common::POST_BLOCK),
            Cell::GalleryFloor => block(common::GALLERY_FLOOR_BLOCK),
            Cell::Lamp => block(common::LAMP_BLOCK),
            Cell::Button => block(common::BUTTON_BLOCK),
            Cell::Light => block(common::READY_LIGHT),
        };
        let mut chunks: HashMap<[i32; 3], Vec<(usize, BlockId)>> = HashMap::new();
        let mut tops: HashMap<[i32; 2], i32> = HashMap::new();
        for ([x, y, z], cell) in common::map() {
            let chunk = [x.div_euclid(16), y.div_euclid(16), z.div_euclid(16)];
            let index = cell_index(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            chunks.entry(chunk).or_default().push((index, blocks(cell)));
            let top = tops.entry([x, z]).or_insert(y);
            *top = (*top).max(y);
        }
        (Corridor { chunks, tops }, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let Some(laid) = self.chunks.get(&[chunk.x, chunk.y, chunk.z]) else {
            return false;
        };
        for &(index, id) in laid {
            cells[index] = id;
        }
        true
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.tops.get(&[x, z]).copied()
    }
}

rustcraft_modapi::worldgen!(Corridor);
