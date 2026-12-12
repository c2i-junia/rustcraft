//! What the agent bridge reads of the world at a distance, so that an agent never has to walk
//! there nor move its player (`docs/rfcs/agent-bridge.md`): the lie of the land (`terrain`),
//! the blocks and the mobs around a place (`find`, `mobs`), what a block holds and says
//! (`inspect`), and the names and the recipes of the game (`search`, `recipe`).

use std::collections::BTreeMap;
use std::path::Path;

use bevy::math::{IVec2, IVec3, Vec3, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use shared::commands::{effect_name, enchantment_name, summoned_mobs};
use shared::players::effects::EffectKind;
use shared::players::Player;
use shared::world::furnace::{fuel_ticks, smelting_inputs, smelting_result};
use shared::world::liquid::Liquid;
use shared::world::world_edit::may_put;
use shared::world::{
    global_block_to_chunk_pos, recipes_for, uses_of, BlockData, BlockDirection, BlockHitbox,
    BlockId, ChunkMap, Enchantment, Furnace, Ingredient, ItemId, MobId, MobKind, RecipeView,
    ServerMob,
};
use shared::{CHUNK_SIZE, TICKS_PER_SECOND};

use super::api::{error, item_name, ivec3, ok, stack_name, vec3};
use crate::network::names;
use crate::network::world_commands::{
    blueprints, enchantments_of, find_blocks, sounds, FIND_RADIUS,
};
use crate::world::data::ServerWorldMap;
use crate::world::home::{sign_lines, Places};

/// The most columns `terrain` reads at once.
pub const TERRAIN_COLUMNS: i32 = 4096;
/// The most blocks `find` tells, and how many when the request says none.
const MOST_FOUND: usize = 64;
const FOUND: usize = 8;
/// The most mobs `mobs` tells, and how far it looks when the request says nothing, in blocks.
const MOST_MOBS: usize = 64;
const MOBS_RADIUS: f32 = 64.0;
/// The most names `search` tells.
const MOST_NAMES: usize = 200;
/// The most recipes an item goes into that `recipe` names.
const MOST_USES: usize = 24;

/// The letters of the map of `terrain`, one for each block of the surface.
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
/// The letter of the blocks past the letters, and of the columns not known.
const OTHER: char = '*';
const UNKNOWN: char = '?';

/// What `search` looks through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Catalogue {
    Blocks,
    Items,
    Mobs,
    Sounds,
    Effects,
    Enchantments,
    Biomes,
    Blueprints,
}

/// Whether `block` stands on the ground rather than is some: a tree, a plant, what is walked
/// through.
pub(super) fn stands_on_ground(block: &BlockData) -> bool {
    if block.id.is_watery() || Liquid::of(block.id).is_some() {
        return false;
    }
    let name = block.id.name().unwrap_or_default();
    let of_tree = ["leaves", "_log", "_wood", "_stem", "cactus", "bamboo"];
    block.get_hitbox() == BlockHitbox::None || of_tree.iter().any(|part| name.contains(part))
}

/// A column of `terrain`: its ground, or the top of its water, and the highest cell that holds
/// something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Column {
    pub ground: i32,
    pub block: BlockId,
    pub top: i32,
}

/// The column of `x`, `z`, read from `from` down; none where a chunk is missing before the
/// ground, or where it stands at the very top of what is loaded, the sky being somewhere above.
pub(super) fn column(chunks: &ChunkMap, x: i32, z: i32, from: i32, is_top: bool) -> Option<Column> {
    let mut top = None;
    let mut y = from;
    loop {
        let at = IVec3::new(x, y, z);
        let chunk_pos = global_block_to_chunk_pos(&at);
        let chunk = chunks.chunk(chunk_pos)?;
        // a chunk of air is stepped over
        if !chunk.may_hold(|cell| cell.is_some()) {
            y = chunk_pos.y * CHUNK_SIZE - 1;
            continue;
        }
        if let Some(block) = chunks.get_block(at) {
            if is_top && y == from {
                return None;
            }
            let top = *top.get_or_insert(y);
            if !stands_on_ground(block) {
                return Some(Column {
                    ground: y,
                    block: block.id,
                    top,
                });
            }
        }
        y -= 1;
    }
}

/// The height of the ground of the column `x`, `z`, where its chunks are loaded down to it.
pub fn ground_at(chunks: &ChunkMap, x: i32, z: i32) -> Option<i32> {
    column_at(chunks, x, z).map(|column| column.ground)
}

/// The column of `x`, `z` read from the sky, where its chunks are loaded down to its ground.
pub(super) fn column_at(chunks: &ChunkMap, x: i32, z: i32) -> Option<Column> {
    let chunk = global_block_to_chunk_pos(&IVec3::new(x, 0, z)).xz();
    let highest = chunks
        .chunk_positions()
        .filter(|at| at.xz() == chunk)
        .map(|at| at.y)
        .max()?;
    column(chunks, x, z, (highest + 1) * CHUNK_SIZE - 1, true)
}

/// The answer to `terrain`: the columns from `min` to `max`, one every `step` blocks, read from
/// `top` down or from the sky. `ground` holds the height of each, row by row from the north,
/// each row from the west; `surface` a letter for the block there, told by `legend`; `over` how
/// high what stands on it reaches, left out when nothing does.
pub fn terrain(
    chunks: &ChunkMap,
    a: [i32; 2],
    b: [i32; 2],
    step: Option<i32>,
    top: Option<i32>,
) -> Value {
    let (a, b) = (IVec2::from(a), IVec2::from(b));
    let (min, max) = (a.min(b), a.max(b));
    let span = max.as_i64vec2() - min.as_i64vec2() + 1;
    let step = step.unwrap_or(1);
    if step < 1 {
        return error("step is at least 1");
    }
    let side = |span: i64| (span + i64::from(step) - 1) / i64::from(step);
    let size = [side(span.x), side(span.y)];
    if size[0] * size[1] > i64::from(TERRAIN_COLUMNS) {
        return error(format!(
            "{} columns: read at most {TERRAIN_COLUMNS} at once, or every few blocks with step",
            size[0] * size[1]
        ));
    }
    let mut tops: HashMap<IVec2, i32> = HashMap::default();
    for at in chunks.chunk_positions() {
        let highest = tops.entry(at.xz()).or_insert(at.y);
        *highest = (*highest).max(at.y);
    }
    let mut letters: Vec<BlockId> = Vec::new();
    let (mut ground, mut surface, mut over) = (Vec::new(), Vec::new(), Vec::new());
    let mut something_stands = false;
    for z in (min.y..=max.y).step_by(step as usize) {
        let (mut heights, mut row, mut standing) = (Vec::new(), String::new(), Vec::new());
        for x in (min.x..=max.x).step_by(step as usize) {
            let chunk = global_block_to_chunk_pos(&IVec3::new(x, 0, z)).xz();
            let read = tops.get(&chunk).and_then(|highest| {
                let sky = (highest + 1) * CHUNK_SIZE - 1;
                let from = top.map_or(sky, |top| top.min(sky));
                column(chunks, x, z, from, top.is_none())
            });
            let Some(read) = read else {
                heights.push(Value::Null);
                standing.push(0);
                row.push(UNKNOWN);
                continue;
            };
            heights.push(json!(read.ground));
            standing.push(read.top - read.ground);
            something_stands |= read.top > read.ground;
            let letter = letters.iter().position(|known| *known == read.block);
            let letter = letter.unwrap_or_else(|| {
                letters.push(read.block);
                letters.len() - 1
            });
            row.push(LETTERS.chars().nth(letter).unwrap_or(OTHER));
        }
        ground.push(Value::Array(heights));
        surface.push(row);
        over.push(standing);
    }
    let legend: BTreeMap<String, &str> = LETTERS
        .chars()
        .zip(&letters)
        .map(|(letter, id)| (letter.to_string(), id.name().unwrap_or("debug")))
        .collect();
    let mut answer = json!({
        "min": [min.x, min.y],
        "step": step,
        "ground": ground,
        "surface": surface,
        "legend": legend,
    });
    if something_stands {
        answer["over"] = json!(over);
    }
    ok(answer)
}

/// Whether `name` holds every word of `text`, whatever the case.
fn says(name: &str, text: &str) -> bool {
    let name = name.to_lowercase();
    text.to_lowercase()
        .split([' ', '_'])
        .all(|word| name.contains(word))
}

/// The answer to `find`: the cells nearest to `from` that hold the block named `name`, or one
/// whose name holds its words when none is named so.
pub fn find(
    chunks: &ChunkMap,
    from: Vec3,
    name: &str,
    radius: Option<u32>,
    count: Option<usize>,
) -> Value {
    let wanted: Vec<BlockId> = match names::block(name) {
        Ok(id) => vec![id],
        Err(unknown) => {
            let like_it: Vec<BlockId> = BlockId::all()
                .filter(|id| id.name().is_some_and(|known| says(known, name)))
                .collect();
            if like_it.is_empty() || name.trim().is_empty() {
                return error(unknown);
            }
            like_it
        }
    };
    let radius = radius.unwrap_or(FIND_RADIUS).min(FIND_RADIUS) as f32;
    let count = count.unwrap_or(FOUND).clamp(1, MOST_FOUND);
    let found: Vec<Value> = find_blocks(chunks, from, radius, count, |id| wanted.contains(&id))
        .into_iter()
        .map(|at| {
            json!({
                "at": ivec3(at),
                "block": chunks.get_block(at).map(crate::network::names::agent_name),
                "distance": tenth((at.as_vec3() + 0.5).distance(from)),
            })
        })
        .collect();
    ok(json!({ "found": found, "radius": radius }))
}

fn tenth(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

/// The mobs within `radius` of `from`, of `kind` if it names one, the nearest first, `most` at
/// most: their id (as text, a number too long for JSON), kind, centre, distance and health, and
/// what sets one apart (young, tamed, still).
pub fn mobs_around(
    mobs: &HashMap<MobId, ServerMob>,
    from: Vec3,
    radius: f32,
    kind: Option<MobKind>,
    most: usize,
) -> Value {
    let mut near: Vec<(f32, MobId, &ServerMob)> = mobs
        .iter()
        .filter(|(_, mob)| kind.is_none_or(|kind| mob.kind == kind))
        .map(|(id, mob)| (mob.position.distance(from), *id, mob))
        .filter(|(distance, ..)| *distance <= radius)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let near = near.into_iter().take(most).map(|(distance, id, mob)| {
        let mut view = json!({
            "id": id.to_string(),
            "kind": mob.kind.name(),
            "at": vec3(mob.position),
            "distance": tenth(distance),
            "health": mob.max_health().saturating_sub(mob.damage),
        });
        if mob.growing > 0 {
            view["young"] = json!(true);
        }
        if let Some(owner) = &mob.owner {
            view["owner"] = json!(owner);
        }
        if mob.pinned {
            view["still"] = json!(true);
        }
        view
    });
    Value::Array(near.collect())
}

/// The answer to `mobs`.
pub fn mobs(
    mobs: &HashMap<MobId, ServerMob>,
    from: Vec3,
    kind: Option<&str>,
    radius: Option<f32>,
) -> Value {
    let kind = match kind.map(names::mob).transpose() {
        Ok(kind) => kind,
        Err(unknown) => return error(unknown),
    };
    let radius = radius.unwrap_or(MOBS_RADIUS);
    ok(json!({ "mobs": mobs_around(mobs, from, radius, kind, MOST_MOBS) }))
}

/// The effects `player` is under, and for how many seconds.
pub fn effects_of(player: &Player) -> Value {
    let effects = player.effects.0.iter().map(|effect| {
        json!({
            "effect": effect_name(effect.kind),
            "level": effect.level,
            "seconds": effect.seconds_left(),
        })
    });
    Value::Array(effects.collect())
}

/// The answer to `inspect`: the block at `at`, with what it holds (a chest, a furnace), says (a
/// sign) or shows (a frame, a pot).
pub fn inspect(world_map: &ServerWorldMap, at: [i32; 3]) -> Value {
    let at = IVec3::from(at);
    let chunks = &world_map.chunks;
    if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
        return error("that place is not loaded");
    }
    let Some(block) = chunks.get_block(at) else {
        return ok(json!({ "at": ivec3(at), "block": "air" }));
    };
    let mut view = Map::new();
    view.insert("at".into(), ivec3(at));
    view.insert(
        "block".into(),
        crate::network::names::agent_name(block).into(),
    );
    if block.id.is_container() {
        // a large chest is told whole, the second half after the first
        let halves = match shared::world::large_chest(chunks, at) {
            Some((first, second)) => vec![first, second],
            None => vec![at],
        };
        let slots: Vec<Value> = halves
            .iter()
            .flat_map(|half| {
                let held = chunks.container(*half).cloned().unwrap_or_default();
                held.slots
            })
            .enumerate()
            .filter_map(|(slot, stack)| Some(json!([slot, stack_name(&stack?)])))
            .collect();
        view.insert("holds".into(), slots.into());
    }
    if let Some(furnace) = chunks.furnace(at) {
        view.insert("furnace".into(), furnace_view(furnace));
    }
    said_and_shown(&world_map.places, at, &mut view);
    ok(Value::Object(view))
}

fn furnace_view(furnace: &Furnace) -> Value {
    json!({
        "input": furnace.input.as_ref().map(stack_name),
        "fuel": furnace.fuel.as_ref().map(stack_name),
        "output": furnace.output.as_ref().map(stack_name),
        "lit": furnace.is_lit(),
    })
}

/// Adds to `view` what the sign at `at` says and what the frame or the pot there shows.
fn said_and_shown(places: &Places, at: IVec3, view: &mut Map<String, Value>) {
    if let Some(text) = places.signs.get(&at) {
        view.insert("sign".into(), json!(sign_lines(text)));
    }
    if let Some(shown) = places.displays.get(&at) {
        view.insert("shows".into(), item_name(shown.item).into());
    }
}

/// The answer to `search`: the names of `what` that hold every word of `text`, `biomes` those of
/// the world, with the folders of the game and of its assets.
pub fn search(
    what: Catalogue,
    text: &str,
    biomes: &[String],
    (game_folder, assets_folder): (&Path, &Path),
) -> Value {
    let owned = |names: Vec<&str>| names.into_iter().map(str::to_string).collect::<Vec<_>>();
    let names: Vec<String> = match what {
        Catalogue::Blocks => owned(
            BlockId::all()
                .filter(|id| may_put(&BlockData::new(*id, BlockDirection::Front)))
                .filter_map(BlockId::name)
                .collect(),
        ),
        Catalogue::Items => ItemId::all().map(item_name).collect(),
        Catalogue::Mobs => summoned_mobs().collect(),
        Catalogue::Sounds => sounds(assets_folder),
        Catalogue::Effects => EffectKind::ALL.into_iter().map(effect_name).collect(),
        Catalogue::Enchantments => Enchantment::ALL.into_iter().map(enchantment_name).collect(),
        Catalogue::Biomes => biomes.to_vec(),
        Catalogue::Blueprints => {
            blueprints(&game_folder.join(crate::vehicles::command::BLUEPRINTS_DIR))
        }
    };
    let mut found: Vec<String> = names.into_iter().filter(|name| says(name, text)).collect();
    let total = found.len();
    found.truncate(MOST_NAMES);
    let mut answer = json!({ "names": found });
    if total > MOST_NAMES {
        answer["total"] = json!(total);
    }
    ok(answer)
}

/// How a recipe names what a cell of its grid takes: an item, or a family as `#planks`.
fn ingredient_name(ingredient: Ingredient) -> String {
    match ingredient {
        Ingredient::Item(item) => item_name(item),
        Ingredient::Tag(tag) => format!("#{}", tag.name()),
    }
}

fn recipe_view(recipe: RecipeView) -> Value {
    let rows: Vec<Vec<Option<String>>> = recipe
        .cells
        .chunks(recipe.width)
        .map(|row| row.iter().map(|cell| cell.map(ingredient_name)).collect())
        .collect();
    json!({ "makes": recipe.output.nb, "grid": rows })
}

/// The answer to `recipe`: how `name` is crafted and smelted, what it smelts into and burns,
/// what it goes into and the enchantments it takes.
pub fn recipe(name: &str) -> Value {
    let item = match names::item(name) {
        Ok(item) => item,
        Err(unknown) => return error(unknown),
    };
    let crafted: Vec<Value> = recipes_for(item).map(recipe_view).collect();
    let smelted: Vec<String> = smelting_inputs(item).map(item_name).collect();
    let mut uses: Vec<String> = uses_of(item)
        .map(|recipe| item_name(recipe.output.item_id))
        .collect();
    uses.dedup();
    uses.truncate(MOST_USES);
    let families: BTreeMap<String, Vec<String>> = recipes_for(item)
        .flat_map(|recipe| recipe.cells.iter().flatten())
        .filter_map(|ingredient| match ingredient {
            Ingredient::Tag(tag) => Some((
                format!("#{}", tag.name()),
                tag.members().iter().copied().map(item_name).collect(),
            )),
            Ingredient::Item(_) => None,
        })
        .collect();
    ok(json!({
        "item": item_name(item),
        "crafted": crafted,
        "families": families,
        "smelted_from": smelted,
        "smelts_into": smelting_result(item).map(item_name),
        "burns_seconds": fuel_ticks(item).map(|ticks| u64::from(ticks) / TICKS_PER_SECOND),
        "goes_into": uses,
        "enchantments": enchantments_of(item),
    }))
}

#[cfg(test)]
mod tests;
