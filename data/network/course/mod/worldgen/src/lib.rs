//! Parkour's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the course of
//! jumps and the glass box the players wait in) in the chunks of a void world.

use common::{Cell, Course};
use rustcraft_modapi::prelude::*;

/// The course, and the blocks it is made of.
struct Parkour {
    course: Course,
    glass: BlockId,
    gold: BlockId,
    checkpoint: BlockId,
    /// The platforms of each section, easy to hard: green, yellow, orange, red.
    steps: [BlockId; 4],
}

impl Worldgen for Parkour {
    fn init() -> (Self, Vec<Region>) {
        let course = Course::new();
        let ([x0, y0, z0], [x1, y1, z1]) = course.region();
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
        let parkour = Self {
            course,
            glass: block("glass"),
            gold: block("gold_block"),
            checkpoint: block("light_blue_wool"),
            steps: [
                block("lime_wool"),
                block("yellow_wool"),
                block("orange_wool"),
                block("red_wool"),
            ],
        };
        (parkour, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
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
                        Cell::Glass => self.glass,
                        Cell::Gold => self.gold,
                        Cell::Checkpoint => self.checkpoint,
                        Cell::Step(level) => self.steps[usize::from(level).min(3)],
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

rustcraft_modapi::worldgen!(Parkour);
