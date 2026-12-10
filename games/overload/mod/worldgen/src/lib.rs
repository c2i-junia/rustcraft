//! Overload's worldgen, as the pack's `worldgen.wasm`: lays the arena of `common` (the hub, the
//! ring of islands, their campfires and chimneys, the upper islands, the crown, the bridges and
//! the arches) and the glass box where the players wait, in the chunks of a void world.

use std::collections::HashMap;

use rustcraft_modapi::prelude::*;

/// The arena, cell by cell, and the blocks of the content it is made of.
struct Overload {
    map: common::Map,
    blocks: HashMap<common::Block, BlockId>,
}

impl Worldgen for Overload {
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
        let blocks = common::Block::ALL
            .into_iter()
            .map(|kind| (kind, block(kind.name())))
            .collect();
        let overload = Self {
            map: common::map(),
            blocks,
        };
        (overload, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let at = [x0 + x as i32, y0 + y as i32, z0 + z as i32];
                    if let Some(kind) = self.map.get(at) {
                        cells[cell_index(x, y, z)] = self.blocks[&kind];
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.map.surface(x, z)
    }
}

rustcraft_modapi::worldgen!(Overload);
