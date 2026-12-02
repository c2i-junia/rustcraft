//! The Pass's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the two bases and
//! their goals, the keystone, the pens and the gallery) in the chunks of a void world.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the map.
struct Pass {
    floor: [BlockId; 2],
    under: BlockId,
    gold: BlockId,
    glass: BlockId,
}

impl Worldgen for Pass {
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
        let pass = Self {
            floor: common::FLOOR_BLOCKS.map(block),
            under: block(common::UNDER_BLOCK),
            gold: block(common::GOLD_BLOCK),
            glass: block(common::GLASS_BLOCK),
        };
        (pass, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32) {
                        Cell::Air => continue,
                        Cell::Floor(side) => self.floor[side],
                        Cell::Under => self.under,
                        Cell::Gold => self.gold,
                        Cell::Glass => self.glass,
                    };
                    cells[cell_index(x, y, z)] = id;
                    changed = true;
                }
            }
        }
        changed
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        common::surface(x, z)
    }
}

rustcraft_modapi::worldgen!(Pass);
