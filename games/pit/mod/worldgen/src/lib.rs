//! The Pit's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the shaft's
//! walls and their glowing rings, its lid, its glowing bottom and the glass gallery) in the
//! chunks of a void world. The strata are the gameplay's, laid each round.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the map.
struct Pit {
    wall: BlockId,
    glow: BlockId,
    core: BlockId,
    lid: BlockId,
    gallery: BlockId,
}

impl Worldgen for Pit {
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
        let pit = Self {
            wall: block(common::WALL_BLOCK),
            glow: block(common::GLOW_BLOCK),
            core: block(common::CORE_BLOCK),
            lid: block(common::LID_BLOCK),
            gallery: block(common::GALLERY_BLOCK),
        };
        (pit, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32) {
                        Cell::Air => continue,
                        Cell::Wall => self.wall,
                        Cell::Glow => self.glow,
                        Cell::Core => self.core,
                        Cell::Lid => self.lid,
                        Cell::Gallery => self.gallery,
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

rustcraft_modapi::worldgen!(Pit);
