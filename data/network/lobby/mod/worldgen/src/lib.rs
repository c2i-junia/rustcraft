//! The lobby's worldgen, as the pack's `worldgen.wasm`: lays the islands of `common` into the
//! chunks over the void, and the sea of clouds under it (`veil`).

use std::collections::HashMap;

use common::{Cell, Column};
use rustcraft_modapi::prelude::*;

/// How far from the centre the sea of clouds spreads, in blocks, on x and z: the region the
/// worldgen gives, wider than the map, whose sky well the clients draw the sea over.
const SEA: i32 = 256;
/// The birds over the sea.
const FLOCK: u16 = 48;
/// The surface the worldgen gives the columns of the void: under the sea.
const VOID_SURFACE: i32 = common::VEIL_BOTTOM - 32;

/// The blocks of the map's cells, resolved by their names as they are first met.
#[derive(Default)]
struct Lobby {
    blocks: HashMap<Cell, BlockId>,
}

impl Lobby {
    fn block_of(&mut self, cell: Cell) -> Option<BlockId> {
        if let Some(&id) = self.blocks.get(&cell) {
            return Some(id);
        }
        let id = block(&cell.name()?);
        self.blocks.insert(cell, id);
        Some(id)
    }
}

impl Worldgen for Lobby {
    fn init() -> (Self, Vec<Region>) {
        let lobby = Lobby::default();
        let ([_, y0, _], [_, y1, _]) = common::region();
        let region = Region {
            min: BlockPos {
                x: -SEA,
                y: y0,
                z: -SEA,
            },
            max: BlockPos {
                x: SEA,
                y: y1,
                z: SEA,
            },
        };
        (lobby, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let ([x0, y0, z0], [x1, y1, z1]) = common::region();
        let low = [chunk.x * 16, chunk.y * 16, chunk.z * 16];
        let outside = |at: i32, from: i32, to: i32| at + 15 < from || at > to;
        if outside(low[0], x0, x1) || outside(low[1], y0, y1) || outside(low[2], z0, z1) {
            return false;
        }
        let mut changed = false;
        for x in 0..16 {
            for z in 0..16 {
                let column = Column::at(low[0] + x as i32, low[2] + z as i32);
                for y in 0..16 {
                    let Some(id) = self.block_of(column.cell(low[1] + y as i32)) else {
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

    /// The top of the islands, and under the sea elsewhere, where the void is.
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        let column = Column::at(x, z);
        let ([_, bottom, _], [_, top, _]) = common::region();
        let top = (bottom..=top).rev().find(|&y| column.cell(y) != Cell::Keep);
        Some(top.unwrap_or(VOID_SURFACE))
    }

    /// The sea of clouds under the islands, and the birds over it.
    fn veil(&self) -> Option<Veil> {
        Some(Veil {
            top: common::VEIL_TOP,
            bottom: common::VEIL_BOTTOM,
            flock: FLOCK,
        })
    }
}

rustcraft_modapi::worldgen!(Lobby);
