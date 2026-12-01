//! The lobby's worldgen, as the pack's `worldgen.wasm`: lays the island of `common` into the
//! chunks of its region, over the void.

use common::{Cell, PORTALS};
use rustcraft_modapi::prelude::*;

/// The blocks of the map's cells, resolved once in `init`.
struct Lobby {
    grass: BlockId,
    dirt: BlockId,
    stone: BlockId,
    cobblestone: BlockId,
    plaza: BlockId,
    ring: BlockId,
    spawn: BlockId,
    wool: [BlockId; PORTALS.len()],
    lanterns: [BlockId; PORTALS.len()],
    crystal: BlockId,
    fence: BlockId,
    lamp: BlockId,
    log: BlockId,
    leaves: BlockId,
    tall_grass: BlockId,
    dandelion: BlockId,
    poppy: BlockId,
}

impl Lobby {
    fn block_of(&self, cell: Cell) -> Option<BlockId> {
        Some(match cell {
            Cell::Keep => return None,
            Cell::Grass => self.grass,
            Cell::Dirt => self.dirt,
            Cell::Stone => self.stone,
            Cell::Cobblestone => self.cobblestone,
            Cell::Plaza => self.plaza,
            Cell::PlazaRing => self.ring,
            Cell::Spawn => self.spawn,
            Cell::Path(index) | Cell::Frame(index) => self.wool[index],
            Cell::Lantern(index) => self.lanterns[index],
            Cell::Crystal => self.crystal,
            Cell::Fence => self.fence,
            Cell::Lamp => self.lamp,
            Cell::Log => self.log,
            Cell::Leaves => self.leaves,
            Cell::TallGrass => self.tall_grass,
            Cell::Dandelion => self.dandelion,
            Cell::Poppy => self.poppy,
        })
    }
}

impl Worldgen for Lobby {
    fn init() -> (Self, Vec<Region>) {
        let ([x0, y0, z0], [x1, y1, z1]) = common::region();
        let lobby = Lobby {
            grass: block("grass"),
            dirt: block("dirt"),
            stone: block("stone"),
            cobblestone: block("cobblestone"),
            plaza: block("hewn_stone"),
            ring: block("polished_basalt"),
            spawn: block("gold_block"),
            wool: PORTALS.map(|portal| block(&format!("{}_wool", portal.colour))),
            lanterns: PORTALS.map(|portal| block(&format!("{}_lantern", portal.colour))),
            crystal: block("glowcrystal"),
            fence: block("fence"),
            lamp: block("lantern"),
            log: block("oak_log"),
            leaves: block("oak_leaves"),
            tall_grass: block("tall_grass"),
            dandelion: block("dandelion"),
            poppy: block("poppy"),
        };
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
        (lobby, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let at = |chunk: i32, offset: usize| chunk * 16 + offset as i32;
                    let cell = common::cell(at(chunk.x, x), at(chunk.y, y), at(chunk.z, z));
                    let Some(id) = self.block_of(cell) else {
                        continue;
                    };
                    let index = cell_index(x, y, z);
                    if cells[index] != id {
                        cells[index] = id;
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

rustcraft_modapi::worldgen!(Lobby);
