//! The Arena's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the closed hall
//! with a base per team, and the glass boxes over it) in the chunks of a void world.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the map.
struct Arena {
    floor: BlockId,
    wall: BlockId,
    glass: BlockId,
    bases: [BlockId; 2],
    pillar: BlockId,
}

impl Worldgen for Arena {
    fn init() -> (Self, Vec<Region>) {
        let ([x0, y0, z0], [x1, y1, z1]) = common::REGION;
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
        let arena = Self {
            floor: block("stone"),
            wall: block("cobblestone"),
            glass: block("glass"),
            bases: [block("red_concrete"), block("blue_concrete")],
            pillar: block("polished_basalt"),
        };
        (arena, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32) {
                        Cell::Air => continue,
                        Cell::Floor => self.floor,
                        Cell::Wall => self.wall,
                        Cell::Glass => self.glass,
                        Cell::Base(team) => self.bases[team],
                        Cell::Pillar => self.pillar,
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

rustcraft_modapi::worldgen!(Arena);
