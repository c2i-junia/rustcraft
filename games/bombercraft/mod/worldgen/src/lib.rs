//! Bombercraft's worldgen, as the pack's `worldgen.wasm`: lays the largest arena
//! (`common::world_block`) in the chunks of a void world: its checkerboard floor, its outer wall
//! and its pillars, and the glass gallery over its middle. The gameplay lays the crates of each
//! round, and a smaller arena inside it.

use rustcraft_modapi::prelude::*;

/// The blocks of the arena, by their names in `common`.
struct Arena {
    names: Vec<&'static str>,
    ids: Vec<BlockId>,
}

impl Arena {
    fn id(&self, name: &str) -> Option<BlockId> {
        let index = self.names.iter().position(|&known| known == name)?;
        Some(self.ids[index])
    }
}

impl Worldgen for Arena {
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
        let names: Vec<&'static str> = common::FLOOR_BLOCKS
            .into_iter()
            .chain([
                common::WALL_BLOCK,
                common::PILLAR_BLOCK,
                common::GLASS_BLOCK,
            ])
            .collect();
        let ids = names.iter().map(|&name| block(name)).collect();
        (Arena { names, ids }, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let at = (x0 + x as i32, y0 + y as i32, z0 + z as i32);
                    let laid = common::world_block(at.0, at.1, at.2).and_then(|name| self.id(name));
                    if let Some(id) = laid {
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

rustcraft_modapi::worldgen!(Arena);
