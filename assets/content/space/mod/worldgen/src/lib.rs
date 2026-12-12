//! Space's worldgen, as the pack's `worldgen.wasm`: declares the vault and the solar system, and
//! lays the planets and the asteroids of `common` into the chunks of its regions.

use common::{givre, pale, rouille, Ball, Material, Space, Way as CommonWay};
use rustcraft_modapi::prelude::*;

/// The blocks space is made of.
struct Palette {
    regolith: BlockId,
    anorthosite: BlockId,
    rust_dust: BlockId,
    rust_rock: BlockId,
    orange_clay: BlockId,
    red_clay: BlockId,
    brown_clay: BlockId,
    snow: BlockId,
    ice: BlockId,
    frost_ice: BlockId,
    frost_crystal: BlockId,
    crystal: BlockId,
    meteoric_iron: BlockId,
    iron_ore: BlockId,
    copper_ore: BlockId,
    gold_ore: BlockId,
    diamond_ore: BlockId,
    stone: BlockId,
    dark_rock: BlockId,
}

impl Palette {
    fn of(&self, material: Material) -> BlockId {
        match material {
            Material::Regolith => self.regolith,
            Material::Anorthosite => self.anorthosite,
            Material::RustDust => self.rust_dust,
            Material::RustRock => self.rust_rock,
            Material::OrangeClay => self.orange_clay,
            Material::RedClay => self.red_clay,
            Material::BrownClay => self.brown_clay,
            Material::Snow => self.snow,
            Material::Ice => self.ice,
            Material::FrostIce => self.frost_ice,
            Material::FrostCrystal => self.frost_crystal,
            Material::Crystal(_) => self.crystal,
            Material::MeteoricIron => self.meteoric_iron,
            Material::IronOre => self.iron_ore,
            Material::CopperOre => self.copper_ore,
            Material::GoldOre => self.gold_ore,
            Material::DiamondOre => self.diamond_ore,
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
            rust_dust: block("space_rust_dust"),
            rust_rock: block("space_rust_rock"),
            orange_clay: block("orange_terracotta"),
            red_clay: block("red_terracotta"),
            brown_clay: block("brown_terracotta"),
            snow: block("snow"),
            ice: block("ice"),
            frost_ice: block("space_frost_ice"),
            frost_crystal: block("space_frost_crystal"),
            crystal: block("gravity_crystal"),
            meteoric_iron: block("meteoric_iron_ore"),
            iron_ore: block("iron_ore"),
            copper_ore: block("copper_ore"),
            gold_ore: block("gold_ore"),
            diamond_ore: block("diamond_ore"),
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

    fn solar(&self) -> Option<Solar> {
        let palette = &self.palette;
        let planet = |id: &str, ball: Ball, strength: f32, orbit: Orbit| Planet {
            id: id.to_string(),
            home: pos(ball.centre),
            radius: ball.radius,
            strength,
            orbit,
            air: 0.0,
            ground: palette.regolith,
            patches: palette.dark_rock,
            poles: palette.regolith,
            terrain: TerrainLook::Craters,
        };
        let space = &self.space;
        let moon = planet("pale", space.pale.ball, pale::STRENGTH, MOON);
        let rouille = Planet {
            air: rouille::AIR,
            ground: palette.rust_dust,
            patches: palette.rust_rock,
            poles: palette.snow,
            terrain: TerrainLook::Dunes,
            ..planet("rouille", space.rouille.ball, rouille::STRENGTH, ROUILLE)
        };
        let givre = Planet {
            ground: palette.snow,
            patches: palette.frost_ice,
            poles: palette.frost_ice,
            terrain: TerrainLook::Cracks,
            ..planet("givre", space.givre.ball, givre::STRENGTH, GIVRE)
        };
        Some(Solar {
            earth: common::EARTH_RADIUS,
            sky: common::FADE_BOTTOM,
            ceiling: common::CEILING,
            centre: vec3(common::EARTH.map(|c| c as f32)),
            edge: common::EDGE,
            space_floor: common::SPACE_FLOOR,
            planets: vec![moon, rouille, givre],
            belt: Some(Belt {
                inner: common::BELT_INNER,
                outer: common::BELT_OUTER,
                half_width: common::BELT_HALF_WIDTH,
                axis: vec3([0.0, 0.0, 1.0]),
            }),
        })
    }
}

const fn vec3([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

/// The moon's orbit: on the path of the sun, whose axis leans by 30° (the engine's
/// `solar::sky_axis`), a turn behind it every 8 days and full on the first (`moon_orbit`), so
/// that its phases are those the nights had.
const MOON: Orbit = Orbit {
    radius: 5200.0,
    axis: vec3([0.866_025_4, 0.5, 0.0]),
    period: DAY * 8 / 7,
    phase: 0.5,
};
/// The planets' orbits lie flatter, each leaning its own way, farther and slower: by 40° and 29°,
/// about the most that keeps them over the bottom of the open space, so that they rise well over
/// the horizon of the spawn.
const ROUILLE: Orbit = Orbit {
    radius: 7600.0,
    axis: vec3([0.625039, 0.766044, 0.150009]),
    period: 2 * DAY,
    phase: 0.1,
};
const GIVRE: Orbit = Orbit {
    radius: 10_400.0,
    axis: vec3([-0.279582, 0.87462, 0.396074]),
    period: 3 * DAY,
    phase: 0.62,
};
/// The ticks of a day of the world.
const DAY: i64 = 24_000;

rustcraft_modapi::worldgen!(SpaceGen);
