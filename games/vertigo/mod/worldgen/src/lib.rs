//! Vertigo's worldgen, as the pack's `worldgen.wasm`: lays the cube (`common::cell`) in the
//! chunks of a void world: its shell of six coloured faces, its lights, the Prism in its middle,
//! and its gravity crystals, each facing the block that holds it.

use common::{Cell, Dir};
use rustcraft_modapi::prelude::*;

/// The blocks of the cube, by the cells of `common`.
struct Cube {
    floor: BlockId,
    ceiling: BlockId,
    skylight: BlockId,
    /// The walls, by their gravity: east, west, south, north.
    walls: [BlockId; 4],
    lane: BlockId,
    light: BlockId,
    prism: BlockId,
    crystal: BlockId,
}

fn way(dir: Dir) -> Way {
    match dir {
        Dir::Down => Way::Down,
        Dir::Up => Way::Up,
        Dir::North => Way::North,
        Dir::South => Way::South,
        Dir::East => Way::East,
        Dir::West => Way::West,
    }
}

impl Cube {
    fn block_of(&self, cell: Cell) -> Option<BlockId> {
        Some(match cell {
            Cell::Air => return None,
            Cell::Floor => self.floor,
            Cell::Ceiling => self.ceiling,
            Cell::Skylight => self.skylight,
            Cell::Wall(dir) => self.walls[common::WALL_DIRS.iter().position(|&d| d == dir)?],
            Cell::Lane | Cell::PrismEdge => self.lane,
            Cell::Light => self.light,
            Cell::Prism => self.prism,
            Cell::Crystal(_) => self.crystal,
        })
    }
}

impl Worldgen for Cube {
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
        let cube = Cube {
            floor: block(common::FLOOR_BLOCK),
            ceiling: block(common::CEILING_BLOCK),
            skylight: block(common::SKYLIGHT_BLOCK),
            walls: common::WALL_BLOCKS.map(block),
            lane: block(common::LANE_BLOCK),
            light: block(common::LIGHT_BLOCK),
            prism: block(common::PRISM_BLOCK),
            crystal: block(common::CRYSTAL_BLOCK),
        };
        (cube, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let cell = common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32);
                    if let Some(id) = self.block_of(cell) {
                        let index = cell_index(x, y, z);
                        cells[index] = id;
                        if let Cell::Crystal(pull) = cell {
                            cells.set_facing(index, way(pull));
                        }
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

rustcraft_modapi::worldgen!(Cube);
