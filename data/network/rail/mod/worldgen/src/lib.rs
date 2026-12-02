//! Rail Rush's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the beds of the
//! circuits of every lane, the inverters of their boosters, the signals of their forks, the
//! arches and the stands) in the chunks of a void world. The rails are the gameplay's: the
//! worldgen cannot give them their shapes.

use std::collections::HashMap;

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The map, by chunk: the cells of each, by their index in the chunk; and the top of each
/// column.
struct Rails {
    chunks: HashMap<[i32; 3], Vec<(usize, BlockId)>>,
    tops: HashMap<[i32; 2], i32>,
}

impl Worldgen for Rails {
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
        let signal = block(common::Gate::Open.signal());
        let blocks = |cell: Cell| match cell {
            Cell::Air => AIR,
            Cell::Bed => block(common::BED_BLOCK),
            Cell::ShortBed => block(common::SHORT_BED_BLOCK),
            Cell::GapBed => block(common::GAP_BED_BLOCK),
            Cell::Buffer => block(common::BUFFER_BLOCK),
            Cell::Inverter => block(common::INVERTER_BLOCK),
            Cell::Support => block(common::SUPPORT_BLOCK),
            Cell::Signal => signal,
            Cell::Start => block(common::START_BLOCK),
            Cell::Finish(square) => block(common::FINISH_BLOCKS[square]),
            Cell::Glass => block(common::GLASS_BLOCK),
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
        (Rails { chunks, tops }, vec![region])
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

rustcraft_modapi::worldgen!(Rails);
