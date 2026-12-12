//! `furnish`, of the agent bridge (`docs/rfcs/agent-bridge.md`): what the hands of a player put
//! in a block or do with it, done at a distance: the items of a chest, what a furnace smelts and
//! burns, the words of a sign, what a frame or a pot shows, a door opened, a lever switched.

use bevy::math::IVec3;
use serde::Deserialize;
use serde_json::{json, Value};
use shared::messages::SIGN_LINES;
use shared::players::blocks::switch_block;
use shared::world::logistics::insert;
use shared::world::{
    global_block_to_chunk_pos, large_chest, BlockData, BlockId, ChunkMap, Container, DecorKind,
    Furnace, ItemId, ItemStack, Shown,
};

use super::api::{error, ok, stack_name};
use super::survey::inspect;
use crate::network::names;
use crate::world::data::ServerWorldMap;
use crate::world::home::{set_sign, sign_lines};

/// The most stacks a `furnish` puts: those of a large chest.
const MOST_STACKS: usize = 54;

/// Items to put in a block.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goods {
    pub item: String,
    #[serde(default = "one")]
    pub count: u32,
}

fn one() -> u32 {
    1
}

/// What to do with the block at `at`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Furnishing {
    pub at: [i32; 3],
    /// Takes out what a chest holds first.
    #[serde(default)]
    pub empty: bool,
    #[serde(default)]
    pub items: Vec<Goods>,
    /// The text of a sign, cut in its lines, or one line for each line break.
    #[serde(default)]
    pub sign: Option<String>,
    /// What a frame or a pot shows, `air` for nothing.
    #[serde(default)]
    pub show: Option<String>,
    /// Opens or shuts a door, a trapdoor or a gate, and switches a lever or a button.
    #[serde(default)]
    pub switch: bool,
}

/// Does `order` in the world: the answer is that of `inspect` on the block after, with what did
/// not fit in it in `left`.
pub fn furnish(world_map: &mut ServerWorldMap, order: &Furnishing) -> Value {
    match apply(world_map, order) {
        Ok(left) => {
            let mut answer = inspect(world_map, order.at);
            if !left.is_empty() {
                answer["left"] = json!(left);
            }
            ok(answer)
        }
        Err(why) => error(why),
    }
}

fn apply(world_map: &mut ServerWorldMap, order: &Furnishing) -> Result<Vec<String>, String> {
    let at = IVec3::from(order.at);
    if !world_map
        .chunks
        .is_chunk_loaded(global_block_to_chunk_pos(&at))
    {
        return Err("that place is not loaded".into());
    }
    let block = world_map.chunks.get_block(at).copied();
    let block = block.ok_or("there is no block there")?;
    let name = block.id.name().unwrap_or("this block");
    // everything is checked before anything is done
    let stacks = order
        .items
        .iter()
        .map(stacks_of)
        .collect::<Result<Vec<_>, String>>()?
        .concat();
    if stacks.len() > MOST_STACKS {
        return Err(format!("at most {MOST_STACKS} stacks at once"));
    }
    let holds = block.id.is_container() || block.id.holds_furnace();
    if !stacks.is_empty() && !holds {
        return Err(format!("{name} holds no items"));
    }
    if order.empty && !block.id.is_container() {
        return Err(format!("{name} is no chest to empty"));
    }
    if order.sign.is_some() && block.id != BlockId::Sign {
        return Err(format!("{name} is no sign"));
    }
    let shown = order
        .show
        .as_deref()
        .map(|item| shown_in(&block, item))
        .transpose()?;

    if order.switch && !switch_block(&mut world_map.chunks, at) {
        return Err(format!("{name} neither opens nor switches"));
    }
    let left = fill(&mut world_map.chunks, at, &block, order.empty, stacks);
    if let Some(text) = &order.sign {
        let lines: [String; SIGN_LINES] = sign_lines(text);
        set_sign(world_map, at, &lines);
    }
    if let Some(item) = shown {
        match item {
            Some(item) => {
                let shown = Shown { item, turn: 0 };
                world_map.places.displays.insert(at, shown);
            }
            None => {
                world_map.places.displays.remove(&at);
            }
        }
        // saved and sent to the players by `decor_system`
        world_map.home.decorations_changed = true;
    }
    Ok(left)
}

/// The stacks `goods` makes, none past the most its item stacks to.
fn stacks_of(goods: &Goods) -> Result<Vec<ItemStack>, String> {
    let item_id = names::item(&goods.item)?;
    let most = item_id.get_max_stack().max(1);
    let full = (goods.count / most) as usize;
    if full > MOST_STACKS {
        return Err(format!("at most {MOST_STACKS} stacks at once"));
    }
    let stack = |nb| ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    };
    let rest = goods.count % most;
    let mut stacks = vec![stack(most); full];
    if rest > 0 {
        stacks.push(stack(rest));
    }
    Ok(stacks)
}

/// What `block`, a frame or a pot, is to show for `item`, if it may: none for `air`.
fn shown_in(block: &BlockData, item: &str) -> Result<Option<ItemId>, String> {
    let kind = block.id.decor_kind();
    let is_pot = kind == Some(DecorKind::FlowerPot);
    if !is_pot && kind != Some(DecorKind::ItemFrame) {
        let name = block.id.name().unwrap_or("this block");
        return Err(format!("{name} is neither an item frame nor a flower pot"));
    }
    if item == "air" {
        return Ok(None);
    }
    let item = names::item(item)?;
    match is_pot && !item.fits_flower_pot() {
        true => Err("a flower pot takes a small plant only".into()),
        false => Ok(Some(item)),
    }
}

/// Puts `stacks` in what `block`, at `at`, holds, emptied first if `empty`: what did not fit.
fn fill(
    chunks: &mut ChunkMap,
    at: IVec3,
    block: &BlockData,
    empty: bool,
    stacks: Vec<ItemStack>,
) -> Vec<String> {
    if block.id.is_container() {
        let (first, second) = large_chest(chunks, at).unwrap_or((at, at));
        for half in [first, second] {
            // one just laid holds nothing yet
            if chunks.container(half).is_none() {
                chunks.insert_container(half, Container::default());
            }
            if let Some(container) = chunks.container_mut(half).filter(|_| empty) {
                *container = Container::default();
            }
        }
    } else if block.id.holds_furnace() && chunks.furnace(at).is_none() {
        chunks.insert_furnace(at, Furnace::default());
    }
    stacks
        .into_iter()
        .filter_map(|stack| {
            // a furnace smelts what comes from above, and burns what comes from a side
            let left = insert(chunks, at, stack, true)?;
            insert(chunks, at, left, false)
        })
        .map(|left| stack_name(&left))
        .collect()
}

#[cfg(test)]
mod tests;
