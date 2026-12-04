//! Trapline's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the pen and its
//! gate, the corridor's four sections with their plates at rest, checkpoints and arches, the
//! fork and the ford, the crystals on their ledges, the pillars and their lights, the finish, and
//! the trapper's catwalk) in the chunks of a void world.

use std::collections::HashMap;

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
        let mut ids: HashMap<&str, BlockId> = HashMap::new();
        let mut chunks: HashMap<[i32; 3], Vec<(usize, BlockId)>> = HashMap::new();
        let mut tops: HashMap<[i32; 2], i32> = HashMap::new();
        for ([x, y, z], name) in common::map() {
            let id = *ids.entry(name).or_insert_with(|| block(name));
            let chunk = [x.div_euclid(16), y.div_euclid(16), z.div_euclid(16)];
            let index = cell_index(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            chunks.entry(chunk).or_default().push((index, id));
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
