//! Space's worldgen, as the pack's `worldgen.wasm`: declares the vault and the Pâle's body, and
//! lays the Pâle and the asteroids of `common` into the chunks of its regions.

use common::{Material, Space, Way as CommonWay};
use rustcraft_modapi::prelude::*;

/// The blocks space is made of.
struct Palette {
    regolith: BlockId,
    anorthosite: BlockId,
    ice: BlockId,
    crystal: BlockId,
    meteoric_iron: BlockId,
    iron_ore: BlockId,
    copper_ore: BlockId,
    stone: BlockId,
    dark_rock: BlockId,
}

impl Palette {
    fn of(&self, material: Material) -> BlockId {
        match material {
            Material::Regolith => self.regolith,
            Material::Anorthosite => self.anorthosite,
            Material::Ice => self.ice,
            Material::Crystal(_) => self.crystal,
            Material::MeteoricIron => self.meteoric_iron,
            Material::IronOre => self.iron_ore,
            Material::CopperOre => self.copper_ore,
            Material::Stone => self.stone,
            Material::DarkRock => self.dark_rock,
        }
    }
}

struct SpaceGen {
    space: Space,
    palette: Palette,
}

/// The mod API's way of `way`.
fn way(way: CommonWay) -> Way {
    match way {
        CommonWay::Down => Way::Down,
        CommonWay::Up => Way::Up,
        CommonWay::North => Way::North,
        CommonWay::South => Way::South,
        CommonWay::East => Way::East,
        CommonWay::West => Way::West,
    }
}

fn pos([x, y, z]: [i32; 3]) -> BlockPos {
    BlockPos { x, y, z }
}

impl Worldgen for SpaceGen {
    fn init() -> (Self, Vec<Region>) {
        let space = Space::new(terrain::seed());
        let regions = space
            .regions()
            .into_iter()
            .map(|(min, max)| Region {
                min: pos(min),
                max: pos(max),
            })
            .collect();
        let palette = Palette {
            regolith: block("space_regolith"),
            anorthosite: block("space_anorthosite"),
            ice: block("ice"),
            crystal: block("gravity_crystal"),
            meteoric_iron: block("meteoric_iron_ore"),
            iron_ore: block("iron_ore"),
            copper_ore: block("copper_ore"),
            stone: block("stone"),
            dark_rock: block("gloomrock"),
        };
        (SpaceGen { space, palette }, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let mut changed = false;
        let mut facings = Vec::new();
        let palette = &self.palette;
        self.space
            .fill_chunk([chunk.x, chunk.y, chunk.z], &mut |index, material| {
                let id = palette.of(material);
                if cells[index] != id {
                    cells[index] = id;
                    changed = true;
                }
                if let Material::Crystal(facing) = material {
                    facings.push((index, way(facing)));
                }
            });
        for (index, facing) in facings {
            cells.set_facing(index, facing);
        }
        changed
    }

    fn vault(&self) -> Option<Vault> {
        Some(Vault {
            fade_bottom: common::FADE_BOTTOM,
            void_bottom: common::VOID_BOTTOM,
        })
    }

    fn bodies(&self) -> Vec<Body> {
        let pale = &self.space.pale;
        vec![Body {
            centre: pos(pale.centre),
            half: pale.half,
            strength: common::STRENGTH,
            look: self.palette.regolith,
        }]
    }
}

rustcraft_modapi::worldgen!(SpaceGen);
