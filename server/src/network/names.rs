//! The names of the content that the commands and the agents give (`crate::agent`): the answer to
//! one the game does not know holds those near it, so that its author, who may see no list of
//! them, needs no search to write it right.

use shared::commands::{material_named, summoned_mobs};
use shared::players::blocks::{placed_from, side_placed_from};
use shared::vehicles::blueprint::{block_of_name, name_of_block, Facing};
use shared::world::world_edit::Material;
use shared::world::{BlockData, BlockId, ItemId, MobKind};

/// The most names an answer gives.
const MOST_NEAR: usize = 5;
/// The fewest letters two words share to be near.
const FEWEST_SHARED: usize = 3;

/// The item named `name`.
pub fn item(name: &str) -> Result<ItemId, String> {
    ItemId::from_name(name)
        .ok_or_else(|| unknown("item", name, ItemId::all().filter_map(ItemId::content_name)))
}

/// The block named `name`.
pub fn block(name: &str) -> Result<BlockId, String> {
    BlockId::from_name(name)
        .ok_or_else(|| unknown("block", name, BlockId::all().filter_map(BlockId::name)))
}

/// The mob named `name`.
pub fn mob(name: &str) -> Result<MobKind, String> {
    MobKind::named(name).ok_or_else(|| {
        let mobs: Vec<String> = summoned_mobs().collect();
        unknown("mob", name, mobs.iter().map(String::as_str))
    })
}

/// The block `cell` writes as a palette does, with where it faces (`block_of_name`).
pub fn facing_block(cell: &str) -> Result<BlockData, String> {
    block(cell.split('@').next().unwrap_or_default())?;
    block_of_name(cell)
}

/// The block `cell` names for the agents (`crate::agent`): `name@side` is the block turned as a
/// player standing on that side of it places it, looking at it (`placed_from`): its front toward
/// that side, or hung on the wall across; without a side, from the north. `@up` and `@down`, and
/// a block every side places alike, are read as a palette reads them (`block_of_name`).
pub fn agent_block(cell: &str) -> Result<BlockData, String> {
    let id = block(cell.split('@').next().unwrap_or_default())?;
    let mut words = cell.split('@').skip(1);
    let side = match (words.next(), words.next()) {
        // named without a side, it is placed from the north
        (None, _) => Some(Facing::North.step()),
        (Some(word), None) => Facing::named(word)
            .map(Facing::step)
            .filter(|step| step.y == 0),
        _ => None,
    };
    // a block every side places alike reads as the palette reads it
    match side.and_then(|side| placed_from(id, side)) {
        Some(placed) if side_placed_from(&placed).is_some() => Ok(placed),
        _ => block_of_name(cell),
    }
}

/// How the agents name `block` (`agent_block` reads it back): with the side a player stood on
/// to place it so, or as a palette names it.
pub fn agent_name(block: &BlockData) -> String {
    match (block.id.name(), side_placed_from(block)) {
        (Some(name), Some(side)) => format!("{name}@{}", Facing::of_step(side).name()),
        _ => name_of_block(block),
    }
}

/// The blocks `word` mixes for the agents: each as `agent_block` reads it, checked as
/// `material` checks them.
pub fn agent_material(word: &str) -> Result<Material, String> {
    let material = material(word)?;
    if word == "air" {
        return Ok(material);
    }
    word.split(',')
        .map(agent_block)
        .collect::<Result<Vec<_>, String>>()
        .map(Material)
}

/// The blocks `word` mixes, as `material_named` reads them.
pub fn material(word: &str) -> Result<Material, String> {
    if word != "air" {
        for cell in word.split(',') {
            facing_block(cell)?;
        }
    }
    material_named(word)
}

/// The answer to `name`, that no `kind` has: with those of `known` near it, if any.
fn unknown<'a>(kind: &str, name: &str, known: impl Iterator<Item = &'a str>) -> String {
    let near = near(name, known);
    match near.is_empty() {
        true => format!("Unknown {kind}: {name}"),
        false => format!("Unknown {kind}: {name} (perhaps {})", near.join(", ")),
    }
}

/// The names of `known` that share words with `name`, or the start of a word: those that share
/// the most letters first, then the shortest.
fn near<'a>(name: &str, known: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split([' ', '_']).collect();
    let shared_with = |other: &str| {
        words
            .iter()
            .filter(|word| word.starts_with(other) || other.starts_with(**word))
            .map(|word| word.len().min(other.len()))
            .filter(|shared| *shared >= FEWEST_SHARED)
            .max()
            .unwrap_or(0)
    };
    let mut near: Vec<(usize, &str)> = known
        .map(|known| (known.split('_').map(shared_with).sum(), known))
        .filter(|(shared, _)| *shared > 0)
        .collect();
    near.sort_by_key(|(shared, known)| (usize::MAX - shared, known.len(), *known));
    near.truncate(MOST_NEAR);
    near.into_iter().map(|(_, known)| known).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 6] = [
        "stone",
        "rye_bread",
        "oak_log",
        "oak_planks",
        "cobblestone_stairs",
        "cobblestone",
    ];

    fn near_known(name: &str) -> Vec<&'static str> {
        near(name, KNOWN.into_iter())
    }

    #[test]
    fn the_names_that_share_words_are_near_the_closest_first() {
        assert_eq!(near_known("bread"), ["rye_bread"]);
        assert_eq!(
            near_known("mossy_cobblestone"),
            ["cobblestone", "cobblestone_stairs"]
        );
        assert_eq!(near_known("oak_plank")[0], "oak_planks");
        assert_eq!(near_known("Oak Log")[0], "oak_log");
        assert!(near_known("emerald").is_empty());
        assert!(near_known("").is_empty());
    }

    #[test]
    fn every_name_of_the_content_is_read_and_is_the_nearest_to_itself() {
        for id in BlockId::all() {
            let Some(name) = id.name() else { continue };
            assert_eq!(block(name), Ok(id), "{name}");
            let found = near(name, BlockId::all().filter_map(BlockId::name));
            assert!(
                found.is_empty() || found.contains(&name),
                "{name}: {found:?}"
            );
        }
    }

    #[test]
    fn a_wrong_facing_is_told_as_such_and_not_as_an_unknown_block() {
        let (_, stairs) = BlockId::all()
            .filter_map(|id| Some((id, id.name()?)))
            .find(|(_, name)| name.ends_with("_stairs"))
            .unwrap();
        let wrong = material(&format!("{stairs}@nowhere")).unwrap_err();
        assert!(!wrong.starts_with("Unknown"), "{wrong}");
        assert!(material(&format!("{stairs}@north")).is_ok());
        assert!(material("air").is_ok());
    }
}
