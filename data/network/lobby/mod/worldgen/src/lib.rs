//! The lobby's worldgen, as the pack's `worldgen.wasm`: lays the archipelago of `common` into the
//! chunks over the void, and the sea of clouds under it (`veil`).

use common::{Cell, Column, COLOURS};
use rustcraft_modapi::prelude::*;

/// How far from the centre the sea of clouds spreads, in blocks, on x and z: the region the
/// worldgen gives, wider than the map, whose sky well the clients draw the sea over.
const SEA: i32 = 256;
/// The birds over the sea.
const FLOCK: u16 = 48;
/// The surface the worldgen gives the columns of the void: under the sea.
const VOID_SURFACE: i32 = common::VEIL_BOTTOM - 32;

/// The blocks of the map's cells, resolved once in `init`.
struct Lobby {
    basalt: BlockId,
    polished_basalt: BlockId,
    gloomrock: BlockId,
    polished_gloomrock: BlockId,
    chiseled_gloomrock: BlockId,
    cobbled_gloomrock: BlockId,
    obsidian: BlockId,
    magma: BlockId,
    lava: BlockId,
    snow: BlockId,
    ice: BlockId,
    glowcrystal: BlockId,
    planks: BlockId,
    log: BlockId,
    fence: BlockId,
    barrel: BlockId,
    campfire: BlockId,
    lantern: BlockId,
    gold: BlockId,
    wool: [BlockId; 16],
    lanterns: [BlockId; 16],
    glass: [BlockId; 16],
}

impl Lobby {
    fn block_of(&self, cell: Cell) -> Option<BlockId> {
        Some(match cell {
            Cell::Keep => return None,
            Cell::Basalt => self.basalt,
            Cell::PolishedBasalt => self.polished_basalt,
            Cell::Gloomrock => self.gloomrock,
            Cell::PolishedGloomrock => self.polished_gloomrock,
            Cell::ChiseledGloomrock => self.chiseled_gloomrock,
            Cell::CobbledGloomrock => self.cobbled_gloomrock,
            Cell::Obsidian => self.obsidian,
            Cell::Magma => self.magma,
            Cell::EmberGlass => self.glass[1],
            Cell::FlameGlass => self.glass[4],
            Cell::Lava => self.lava,
            Cell::Snow => self.snow,
            Cell::Ice => self.ice,
            Cell::Glowcrystal => self.glowcrystal,
            Cell::Planks => self.planks,
            Cell::Log => self.log,
            Cell::Fence => self.fence,
            Cell::Barrel => self.barrel,
            Cell::Campfire => self.campfire,
            Cell::Lantern => self.lantern,
            Cell::Gold => self.gold,
            Cell::Wool(colour) => self.wool[usize::from(colour)],
            Cell::ColouredLantern(colour) => self.lanterns[usize::from(colour)],
            Cell::StainedGlass(colour) => self.glass[usize::from(colour)],
        })
    }
}

/// The block of each colour of `COLOURS`, named `<colour><suffix>`; the white wool is `wool`.
fn coloured(suffix: &str) -> [BlockId; 16] {
    COLOURS.map(|colour| match (colour, suffix) {
        ("white", "_wool") => block("wool"),
        _ => block(&format!("{colour}{suffix}")),
    })
}

impl Worldgen for Lobby {
    fn init() -> (Self, Vec<Region>) {
        let lobby = Lobby {
            basalt: block("basalt"),
            polished_basalt: block("polished_basalt"),
            gloomrock: block("gloomrock"),
            polished_gloomrock: block("polished_gloomrock"),
            chiseled_gloomrock: block("chiseled_gloomrock"),
            cobbled_gloomrock: block("cobbled_gloomrock"),
            obsidian: block("obsidian"),
            magma: block("magma"),
            lava: block("lava"),
            snow: block("snow"),
            ice: block("ice"),
            glowcrystal: block("glowcrystal"),
            planks: block("spruce_planks"),
            log: block("spruce_log"),
            fence: block("fence"),
            barrel: block("barrel"),
            campfire: block("campfire"),
            lantern: block("lantern"),
            gold: block("gold_block"),
            wool: coloured("_wool"),
            lanterns: coloured("_lantern"),
            glass: coloured("_stained_glass"),
        };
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
        let top = (common::VEIL_BOTTOM..=common::SURFACE_Y + 16)
            .rev()
            .find(|&y| column.cell(y) != Cell::Keep);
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
