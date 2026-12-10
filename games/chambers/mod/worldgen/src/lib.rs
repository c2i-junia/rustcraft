//! The Chambers' worldgen, as the pack's `worldgen.wasm`: lays the chambers of `common` in each
//! lane, and the glass box at the spawn, in the chunks of a void world.

use common::{Cell, Course};
use rustcraft_modapi::prelude::*;

/// The course, and the blocks it is made of.
struct Chambers {
    course: Course,
    plating: BlockId,
    panel: BlockId,
    glass: BlockId,
    airlock: BlockId,
    gold: BlockId,
    expert: BlockId,
}

impl Worldgen for Chambers {
    fn init() -> (Self, Vec<Region>) {
        let course = Course::new();
        // the box, and a region a lane: only the chunks a player comes near are made
        let regions = course
            .regions()
            .into_iter()
            .map(|([x0, y0, z0], [x1, y1, z1])| Region {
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
            })
            .collect();
        let chambers = Self {
            course,
            plating: block("portal_proof_plating"),
            panel: block("white_concrete"),
            glass: block("glass"),
            airlock: block("light_blue_stained_glass"),
            gold: block("gold_block"),
            expert: block("purple_concrete"),
        };
        (chambers, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match self
                        .course
                        .cell(x0 + x as i32, y0 + y as i32, z0 + z as i32)
                    {
                        Cell::Air => continue,
                        Cell::Plating => self.plating,
                        Cell::Panel => self.panel,
                        Cell::Glass => self.glass,
                        Cell::Airlock => self.airlock,
                        Cell::Gold => self.gold,
                        Cell::Expert => self.expert,
                    };
                    cells[cell_index(x, y, z)] = id;
                    changed = true;
                }
            }
        }
        changed
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.course.surface(x, z)
    }
}

rustcraft_modapi::worldgen!(Chambers);
