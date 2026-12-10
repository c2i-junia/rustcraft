//! The Room Without Up's worldgen, as the pack's `worldgen.wasm`: lays the room of `common` (its
//! walls, its cover, its core) and the gallery under it in the chunks of a void world, and
//! declares the weightless zone that holds the room.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the room, by the cells of `common`.
struct Room {
    panel: BlockId,
    sides: [BlockId; 2],
    seam: BlockId,
    frame: BlockId,
    lamp: BlockId,
    glass: BlockId,
    crate_: BlockId,
    plate: BlockId,
    core: BlockId,
    floor: BlockId,
}

impl Room {
    fn block_of(&self, cell: Cell) -> Option<BlockId> {
        Some(match cell {
            Cell::Air => return None,
            Cell::Panel => self.panel,
            Cell::Side(side) => self.sides[side % 2],
            Cell::Seam => self.seam,
            Cell::Frame => self.frame,
            Cell::Lamp => self.lamp,
            Cell::Glass => self.glass,
            Cell::Crate => self.crate_,
            Cell::Plate => self.plate,
            Cell::Core => self.core,
            Cell::Floor => self.floor,
        })
    }
}

impl Worldgen for Room {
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
        let room = Room {
            panel: block(common::PANEL_BLOCK),
            sides: common::SIDE_BLOCKS.map(block),
            seam: block(common::SEAM_BLOCK),
            frame: block(common::FRAME_BLOCK),
            lamp: block(common::LAMP_BLOCK),
            glass: block(common::GLASS_BLOCK),
            crate_: block(common::CRATE_BLOCK),
            plate: block(common::PLATE_BLOCK),
            core: block(common::CORE_BLOCK),
            floor: block(common::FLOOR_BLOCK),
        };
        (room, vec![region])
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

    /// The room weighs nothing: one weightless zone holds it, with its look, a cool light on
    /// what no glowcrystal lights and a dark haze.
    fn zones(&self) -> Vec<Zone> {
        let (x, z) = common::ZONE_CENTRE;
        vec![Zone {
            x,
            z,
            radius: common::ZONE_RADIUS,
            bottom: common::ZONE_BOTTOM,
            top: common::ZONE_TOP,
            gravity: Some(ZoneGravity::Weightless),
            reach: false,
            look: Some(ZoneLook {
                light: common::LOOK_LIGHT,
                brightness: common::LOOK_BRIGHTNESS,
                above: common::LOOK_HAZE,
                below: common::LOOK_HAZE,
            }),
        }]
    }
}

rustcraft_modapi::worldgen!(Room);
