//! Blueprints: a vehicle's blocks as a RON file a person can read and write
//! (`docs/rfcs/vehicles.md`, Commands and blueprints). The prefabs are in `assets/vehicles/`,
//! the blueprints players save in `<game folder>/blueprints/`.
//!
//! ```ron
//! (
//!     palette: {
//!         'P': "oak_planks",
//!         'C': "vehicle_core",
//!         'H': "vehicle_helm@east",
//!     },
//!     // from the bottom up; in each layer, rows go toward +Z and characters toward +X
//!     layers: [
//!         ["PPP", "PCP", "PPP"],
//!         [" H ", "   ", "   "],
//!     ],
//!     // the cell of the layers that is the grid's (0, 0, 0): its Core
//!     origin: (1, 0, 1),
//! )
//! ```
//!
//! A space or a dot is air. A block faces north (-Z, the front of a block) unless its name ends
//! with `@north`, `@south`, `@east`, `@west`, `@up` or `@down`. A part that faces up or down
//! may name a side after it, `vehicle_flap@up@east`: a plate standing vertical faces that side
//! (`parts::Part::plate_normal`).

use std::collections::BTreeMap;

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

use super::parts::{facing, facing_block, PartKind};
use crate::world::{BlockData, BlockDirection, BlockId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Blueprint {
    /// Each character's block name, with its facing after an `@`.
    pub palette: BTreeMap<char, String>,
    pub layers: Vec<Vec<String>>,
    #[serde(default)]
    pub origin: (i32, i32, i32),
}

/// Which way a block faces.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    North,
    South,
    East,
    West,
    Up,
    Down,
}

impl Facing {
    const NAMES: [(Facing, &'static str); 6] = [
        (Facing::North, "north"),
        (Facing::South, "south"),
        (Facing::East, "east"),
        (Facing::West, "west"),
        (Facing::Up, "up"),
        (Facing::Down, "down"),
    ];

    fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(f, _)| *f == self)
            .map_or("north", |(_, n)| n)
    }

    fn named(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(_, n)| *n == name)
            .map(|(f, _)| *f)
    }

    pub fn step(self) -> IVec3 {
        match self {
            Self::North => IVec3::NEG_Z,
            Self::South => IVec3::Z,
            Self::East => IVec3::X,
            Self::West => IVec3::NEG_X,
            Self::Up => IVec3::Y,
            Self::Down => IVec3::NEG_Y,
        }
    }

    pub fn of_step(step: IVec3) -> Self {
        match step {
            IVec3::Z => Self::South,
            IVec3::X => Self::East,
            IVec3::NEG_X => Self::West,
            IVec3::Y => Self::Up,
            IVec3::NEG_Y => Self::Down,
            _ => Self::North,
        }
    }
}

impl Blueprint {
    /// Reads a blueprint from its RON text.
    pub fn parse(text: &str) -> Result<Self, String> {
        ron::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_ron(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .expect("a blueprint is always written")
    }

    /// The blocks it holds, by grid cell, or why it cannot be read: an unknown character or
    /// block name.
    pub fn blocks(&self) -> Result<Vec<(IVec3, BlockData)>, String> {
        let mut palette = BTreeMap::new();
        for (key, cell) in &self.palette {
            let mut words = cell.split('@');
            let name = words.next().unwrap_or_default();
            let mut facings = words.map(|toward| {
                Facing::named(toward).ok_or_else(|| {
                    format!("palette '{key}': {toward} is not a facing (north, south, east, west, up, down)")
                })
            });
            let toward = facings.next().transpose()?.unwrap_or(Facing::North);
            let side = facings.next().transpose()?;
            let id = BlockId::from_name(name)
                .ok_or_else(|| format!("palette '{key}': no block is named {name}"))?;
            palette.insert(*key, block_facing(id, toward, side));
        }
        let origin = IVec3::new(self.origin.0, self.origin.1, self.origin.2);
        let mut blocks = Vec::new();
        for (y, layer) in self.layers.iter().enumerate() {
            for (z, row) in layer.iter().enumerate() {
                for (x, key) in row.chars().enumerate() {
                    if key == ' ' || key == '.' {
                        continue;
                    }
                    let block = palette.get(&key).ok_or_else(|| {
                        format!("layer {y}, row {z}: '{key}' is not in the palette")
                    })?;
                    blocks.push((IVec3::new(x as i32, y as i32, z as i32) - origin, *block));
                }
            }
        }
        Ok(blocks)
    }

    /// The blueprint of these blocks, by grid cell: its layers span their box, its origin is
    /// the grid's (0, 0, 0).
    pub fn of_blocks(blocks: &[(IVec3, BlockData)]) -> Self {
        const KEYS: &str =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789#$%&*+-=@^~";
        let Some(lo) = blocks.iter().map(|(c, _)| *c).reduce(IVec3::min) else {
            return Self {
                palette: BTreeMap::new(),
                layers: Vec::new(),
                origin: (0, 0, 0),
            };
        };
        let hi = blocks
            .iter()
            .map(|(c, _)| *c)
            .reduce(IVec3::max)
            .unwrap_or(lo);
        let size = hi - lo + IVec3::ONE;
        let mut keys: BTreeMap<(String, Facing, Option<Facing>), char> = BTreeMap::new();
        let mut palette = BTreeMap::new();
        let mut layers = vec![vec![vec![' '; size.x as usize]; size.z as usize]; size.y as usize];
        for (cell, block) in blocks {
            let name = block.id.name().unwrap_or("debug").to_string();
            let toward = Facing::of_step(facing(block));
            let side = (matches!(toward, Facing::Up | Facing::Down)
                && block.direction != BlockDirection::Front)
                .then(|| Facing::of_step(block.direction.offset()));
            let next = KEYS.chars().nth(keys.len()).unwrap_or('?');
            let key = *keys.entry((name.clone(), toward, side)).or_insert_with(|| {
                palette.insert(
                    next,
                    match (toward, side) {
                        (Facing::North, None) => name.clone(),
                        (_, None) => format!("{name}@{}", toward.name()),
                        (_, Some(side)) => format!("{name}@{}@{}", toward.name(), side.name()),
                    },
                );
                next
            });
            let at = *cell - lo;
            layers[at.y as usize][at.z as usize][at.x as usize] = key;
        }
        Self {
            palette,
            layers: layers
                .into_iter()
                .map(|layer| {
                    layer
                        .into_iter()
                        .map(|row| row.into_iter().collect())
                        .collect()
                })
                .collect(),
            origin: (-lo.x, -lo.y, -lo.z),
        }
    }
}

/// The block `id` facing `toward`: up and down only for the parts that face six ways, which
/// may then face a `side` too.
fn block_facing(id: BlockId, toward: Facing, side: Option<Facing>) -> BlockData {
    let six = PartKind::of(id).is_some_and(PartKind::faces_six_ways);
    match toward {
        Facing::Up | Facing::Down if six => {
            let mut block = facing_block(id, toward.step());
            if let Some(direction) = side.and_then(|side| BlockDirection::toward(side.step())) {
                block.direction = direction;
            }
            block
        }
        Facing::Up | Facing::Down => BlockData::new(id, BlockDirection::Front),
        side => BlockData::new(
            id,
            BlockDirection::toward(side.step()).unwrap_or(BlockDirection::Front),
        ),
    }
}

/// `facing` for a blueprint: Ord for the keys of the palette.
impl PartialOrd for Facing {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Facing {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (*self as u8).cmp(&(*other as u8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blueprint_saved_reads_back_the_same_blocks() {
        let blocks = vec![
            (
                IVec3::new(0, 0, 0),
                BlockData::new(BlockId::VehicleCore, BlockDirection::Front),
            ),
            (
                IVec3::new(-2, 0, 1),
                BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
            ),
            (
                IVec3::new(1, 1, -1),
                facing_block(BlockId::VehiclePropeller, IVec3::NEG_Y),
            ),
            (
                IVec3::new(0, 1, 0),
                BlockData::new(BlockId::VehicleHelm, BlockDirection::Left),
            ),
            (IVec3::new(0, 2, 0), {
                let mut rudder = facing_block(BlockId::VehicleFlap, IVec3::Y);
                rudder.direction = BlockDirection::Right;
                rudder
            }),
        ];
        let blueprint = Blueprint::of_blocks(&blocks);
        let text = blueprint.to_ron();
        let mut read = Blueprint::parse(&text).unwrap().blocks().unwrap();
        let mut expected = blocks.clone();
        read.sort_by_key(|(c, _)| c.to_array());
        expected.sort_by_key(|(c, _)| c.to_array());
        assert_eq!(read, expected, "{text}");
    }

    #[test]
    fn an_unknown_block_is_named_in_the_error() {
        let blueprint =
            Blueprint::parse(r#"(palette: {'X': "no_such_block"}, layers: [["X"]])"#).unwrap();
        assert!(blueprint.blocks().unwrap_err().contains("no_such_block"));
    }
}
