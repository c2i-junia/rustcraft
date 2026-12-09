//! The Orb's worldgen, as the pack's `worldgen.wasm`: lays the stadium (`common::cell`) in the
//! chunks of a void world: the pitch, its walls and goals, and the gallery over its north wall.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the stadium, by the cells of `common`.
struct Stadium {
    grass: BlockId,
    dirt: BlockId,
    bedrock: BlockId,
    line: BlockId,
    rune: BlockId,
    wall: BlockId,
    glass: BlockId,
    gold: BlockId,
    sides: [BlockId; 2],
    nets: [BlockId; 2],
}

impl Stadium {
    fn block_of(&self, cell: Cell) -> Option<BlockId> {
        Some(match cell {
            Cell::Air => return None,
            Cell::Grass => self.grass,
            Cell::Dirt => self.dirt,
            Cell::Bedrock => self.bedrock,
            Cell::Line => self.line,
            Cell::Rune => self.rune,
            Cell::Wall => self.wall,
            Cell::Glass => self.glass,
            Cell::Gold => self.gold,
            Cell::Side(side) => self.sides[side % 2],
            Cell::Net(side) => self.nets[side % 2],
        })
    }
}

impl Worldgen for Stadium {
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
        let stadium = Stadium {
            grass: block(common::GRASS_BLOCK),
            dirt: block(common::DIRT_BLOCK),
            bedrock: block(common::BEDROCK_BLOCK),
            line: block(common::LINE_BLOCK),
            rune: block(common::RUNE_BLOCK),
            wall: block(common::WALL_BLOCK),
            glass: block(common::GLASS_BLOCK),
            gold: block(common::GOLD_BLOCK),
            sides: common::SIDE_BLOCKS.map(block),
            nets: common::NET_BLOCKS.map(block),
        };
        (stadium, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let cell = common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32);
                    if let Some(id) = self.block_of(cell) {
                        cells[cell_index(x, y, z)] = id;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        common::surface(x, z)
    }
}

rustcraft_modapi::worldgen!(Stadium);
