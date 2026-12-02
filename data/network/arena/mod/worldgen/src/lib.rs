//! The Cage's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the floor and its
//! zone, the bases and their pedestals, the rim and the posts of the cage, and the gallery) in the
//! chunks of a void world.

use common::{Cell, KITS};
use rustcraft_modapi::prelude::*;

/// The blocks of the map.
struct Cage {
    floor: BlockId,
    bases: [BlockId; 2],
    pedestals: [BlockId; 5],
    zone: BlockId,
    rim: BlockId,
    glass: BlockId,
}

impl Worldgen for Cage {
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
        let cage = Self {
            floor: block(common::FLOOR_BLOCK),
            bases: common::BASE_BLOCKS.map(block),
            pedestals: KITS.map(|kit| block(kit.pedestal())),
            zone: block(common::ZONE_BLOCK),
            rim: block(common::RIM_BLOCK),
            glass: block(common::GLASS_BLOCK),
        };
        (cage, vec![region])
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
                        Cell::Base(base) => self.bases[base],
                        Cell::Pedestal(kit) => {
                            self.pedestals[KITS.iter().position(|&k| k == kit).unwrap_or(0)]
                        }
                        Cell::Zone => self.zone,
                        Cell::Rim => self.rim,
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

rustcraft_modapi::worldgen!(Cage);
