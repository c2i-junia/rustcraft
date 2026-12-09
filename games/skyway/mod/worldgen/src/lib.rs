//! The Skyway's worldgen, as the pack's `worldgen.wasm`: lays the glass box the players wait in,
//! at the spawn of a void world, and the gold starts of both routes east of it (`common::cell`).
//! The modules of the courses are saved maps, which the gameplay places.

use rustcraft_modapi::prelude::*;

/// The blocks the worldgen lays, by their names in `common`.
struct Start {
    glass: BlockId,
    gold: BlockId,
}

fn region(([x0, y0, z0], [x1, y1, z1]): ([i32; 3], [i32; 3])) -> Region {
    Region {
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
    }
}

impl Worldgen for Start {
    fn init() -> (Self, Vec<Region>) {
        let walls = (
            [-common::BOX_HALF, common::BOX_Y, -common::BOX_HALF],
            [
                common::BOX_HALF,
                common::BOX_Y + common::BOX_WALL,
                common::BOX_HALF,
            ],
        );
        let mut regions = vec![region(walls)];
        regions.extend(common::start_regions().into_iter().map(region));
        let start = Self {
            glass: block(common::GLASS),
            gold: block(common::GOLD),
        };
        (start, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32) {
                        None => continue,
                        Some(common::GLASS) => self.glass,
                        Some(_) => self.gold,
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

rustcraft_modapi::worldgen!(Start);
