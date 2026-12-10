//! La Ligne Rouge's worldgen, as the pack's `worldgen.wasm`: lays the map of `common`, the glass
//! box at the spawn and every lane of every circuit, in the chunks of a void world, each gate
//! closed; the gameplay opens and closes the gates of the lanes in play.

use common::{Block, Cell, Map};
use rustcraft_modapi::prelude::*;

/// The map, and the blocks it is made of.
struct Lanes {
    map: Map,
    glass: BlockId,
    floor: BlockId,
    edge: BlockId,
    pad: BlockId,
    gold: BlockId,
    wall: BlockId,
    frame: BlockId,
    gate: BlockId,
}

impl Worldgen for Lanes {
    fn init() -> (Self, Vec<Region>) {
        let map = Map::new();
        // the box, and a region a lane: only the chunks a player comes near are made
        let regions = map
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
        let lanes = Self {
            map,
            glass: block("glass"),
            floor: block("white_concrete"),
            edge: block("red_concrete"),
            pad: block("light_blue_wool"),
            gold: block("gold_block"),
            wall: block("black_concrete"),
            frame: block("black_concrete"),
            gate: block("red_stained_glass"),
        };
        (lanes, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match self.map.cell(x0 + x as i32, y0 + y as i32, z0 + z as i32) {
                        Cell::Air => continue,
                        Cell::Glass => self.glass,
                        Cell::Block(block) => match block {
                            Block::Floor => self.floor,
                            Block::Edge => self.edge,
                            Block::Pad => self.pad,
                            Block::Gold => self.gold,
                            Block::Wall => self.wall,
                            Block::Frame => self.frame,
                            Block::Gate => self.gate,
                        },
                    };
                    cells[cell_index(x, y, z)] = id;
                    changed = true;
                }
            }
        }
        changed
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.map.surface(x, z)
    }
}

rustcraft_modapi::worldgen!(Lanes);
