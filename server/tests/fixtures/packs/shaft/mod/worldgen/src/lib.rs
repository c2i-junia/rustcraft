//! The Abyss's worldgen, as the pack's `worldgen.wasm`: carves the shaft of `common` into the
//! chunks of its region.

use common::{Cell, Site, Stratum};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The shaft of the world, and the blocks it is made of.
struct Shaft {
    site: Site,
    slate: BlockId,
    glassrock: BlockId,
    seal: BlockId,
    lamp: BlockId,
    nest: BlockId,
}

impl Worldgen for Shaft {
    fn init() -> (Self, Vec<Region>) {
        let site = common::site(terrain::seed(), terrain::surface_height);
        let ([x0, y0, z0], [x1, y1, z1]) = common::region(&site);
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
        let shaft = Self {
            site,
            slate: block("abyss_slate"),
            glassrock: block("abyss_glassrock"),
            seal: block("abyss_seal"),
            lamp: block("abyss_lamp"),
            nest: block("abyss_moth_nest"),
        };
        (shaft, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let at = |chunk: i32, offset: usize| chunk * 16 + offset as i32;
                    let id = match common::cell(
                        &self.site,
                        at(chunk.x, x),
                        at(chunk.y, y),
                        at(chunk.z, z),
                    ) {
                        Cell::Keep => continue,
                        Cell::Air => AIR,
                        Cell::Rock(Stratum::Drizzle) => self.slate,
                        Cell::Rock(Stratum::Glass) => self.glassrock,
                        Cell::Seal => self.seal,
                        Cell::Lamp => self.lamp,
                        Cell::Nest => self.nest,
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

rustcraft_modapi::worldgen!(Shaft);
