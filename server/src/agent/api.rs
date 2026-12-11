//! The requests of the agent bridge and their answers, as JSON (`docs/rfcs/agent-bridge.md`):
//! what each request asks, and the pure functions that read the world for them.

use bevy::math::{IVec3, Vec3};
use serde::Deserialize;
use serde_json::{json, Value};
use shared::players::Player;
use shared::vehicles::blueprint::{block_of_name, name_of_block};
use shared::world::raycast::raycast_colliding_face;
use shared::world::world_edit::{may_put, EditNews, MAX_EDIT_CELLS};
use shared::world::{global_block_to_chunk_pos, ChunkMap, FaceDirectionExt};

use crate::world_edit::{chat_answer, CellEdit};

/// The most cells `blocks` reads at once.
pub const READ_CELLS: u64 = 1 << 18;
/// How far `here` looks for the block the player aims at, in blocks.
pub const TARGET_REACH: f32 = 96.0;
/// The longest name `say` writes under.
pub const SAY_NAME_CHARS: usize = 16;
/// The name `say` writes under when the request names none.
pub const DEFAULT_SAY_NAME: &str = "Claude";

/// A request of the agent: the JSON body of a POST, its kind in `op`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// The bridge answers: the world and the player it acts for.
    Ping,
    /// Where the player is and looks, what it aims at, its game mode, the time, the players.
    Here,
    /// The blocks of the box between two corners, both included.
    Blocks { min: [i32; 3], max: [i32; 3] },
    /// Puts blocks, as one edit of the player: `cells` holds `x, y, z, p` for each cell, `p`
    /// the index of its block in `palette` (`"air"`, or a name as the vehicles' blueprints
    /// name blocks, `oak_stairs@east`). A cell given twice takes its last block.
    Build {
        palette: Vec<String>,
        cells: Vec<i32>,
    },
    /// Takes back the player's last edit, the agent's or its own.
    Undo,
    /// Does again the last edit the player took back.
    Redo,
    /// Runs a chat command as the player typed it, `/` or not before it.
    Command { line: String },
    /// Writes a line in the chat of every player, under `name` (`DEFAULT_SAY_NAME` by default).
    Say {
        text: String,
        #[serde(default)]
        name: Option<String>,
    },
}

/// A successful answer: `fields` and `"ok": true`.
pub fn ok(mut fields: Value) -> Value {
    if let Some(map) = fields.as_object_mut() {
        map.insert("ok".into(), Value::Bool(true));
    }
    fields
}

/// A refused request, and why.
pub fn error(why: impl Into<String>) -> Value {
    json!({ "ok": false, "error": why.into() })
}

fn vec3(v: Vec3) -> Value {
    json!([v.x, v.y, v.z])
}

fn ivec3(v: IVec3) -> Value {
    json!([v.x, v.y, v.z])
}

/// The way of the four that `look` goes most along, on the ground: north is -z, east +x.
pub fn cardinal(look: Vec3) -> &'static str {
    if look.x.abs() > look.z.abs() {
        if look.x > 0.0 {
            "east"
        } else {
            "west"
        }
    } else if look.z > 0.0 {
        "south"
    } else {
        "north"
    }
}

/// What `here` tells of `player`: its feet, eyes and look, the block it aims at within
/// `TARGET_REACH` (the first one it cannot walk through) with the face hit and the empty cell
/// before that face, its game mode and whether it flies.
pub fn player_view(chunks: &ChunkMap, player: &Player) -> Value {
    let feet = player.position - Vec3::Y * player.height / 2.0;
    let eyes = player.camera_transform.translation;
    let look = player.camera_transform.forward().as_vec3();
    let target = raycast_colliding_face(chunks, eyes, look, TARGET_REACH).map(|(at, _, face)| {
        let normal = face.to_ivec3();
        json!({
            "at": ivec3(at),
            "block": chunks.get_block(at).map(name_of_block),
            "face": ivec3(normal),
            "place": ivec3(at + normal),
        })
    });
    json!({
        "name": player.name,
        "feet": vec3(feet),
        "block": ivec3(feet.floor().as_ivec3()),
        "eyes": vec3(eyes),
        "look": vec3(look),
        "facing": cardinal(look),
        "target": target,
        "mode": player.game_mode.name(),
        "flying": player.is_flying,
    })
}

/// Another player, for `here`: its name and where its feet are.
pub fn other_player(player: &Player) -> Value {
    let feet = player.position - Vec3::Y * player.height / 2.0;
    json!({ "name": player.name, "feet": vec3(feet) })
}

/// The answer to `blocks`: the box from `min` to `max`, the names of its blocks in `palette`
/// (air first), and `cells`, the index of each cell's block, -1 where the world is not loaded,
/// in the order of x, then z, then y (layer by layer from the bottom, as the saved maps).
pub fn read_blocks(chunks: &ChunkMap, a: [i32; 3], b: [i32; 3]) -> Value {
    let (a, b) = (IVec3::from_array(a), IVec3::from_array(b));
    let (min, max) = (a.min(b), a.max(b));
    let size = (max - min + IVec3::ONE).as_i64vec3();
    let volume = size.x * size.y * size.z;
    if volume > READ_CELLS as i64 {
        return error(format!("{volume} cells: read at most {READ_CELLS} at once"));
    }
    let mut palette = vec!["air".to_string()];
    let mut cells = Vec::with_capacity(volume as usize);
    for y in min.y..=max.y {
        for z in min.z..=max.z {
            for x in min.x..=max.x {
                let at = IVec3::new(x, y, z);
                if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
                    cells.push(-1);
                    continue;
                }
                let index = match chunks.get_block(at) {
                    None => 0,
                    Some(block) => {
                        let name = name_of_block(block);
                        match palette.iter().position(|known| *known == name) {
                            Some(index) => index,
                            None => {
                                palette.push(name);
                                palette.len() - 1
                            }
                        }
                    }
                };
                cells.push(index as i64);
            }
        }
    }
    ok(json!({
        "min": ivec3(min),
        "size": [size.x, size.y, size.z],
        "palette": palette,
        "cells": cells,
    }))
}

/// The edit of `build`: the cells of `cells` (`x, y, z, p` each), with the blocks of `palette`;
/// or why it is wrong.
pub fn cell_edit(palette: &[String], cells: &[i32]) -> Result<CellEdit, String> {
    if !cells.len().is_multiple_of(4) {
        return Err("cells holds x, y, z and the index of a block for each cell".to_string());
    }
    if cells.len() / 4 > MAX_EDIT_CELLS as usize {
        return Err(format!(
            "{} cells: an edit puts at most {MAX_EDIT_CELLS}",
            cells.len() / 4
        ));
    }
    let blocks = palette
        .iter()
        .map(|name| match name.as_str() {
            "air" => Ok(None),
            name => {
                let block = block_of_name(name).map_err(|err| format!("palette {name}: {err}"))?;
                if may_put(&block) {
                    Ok(Some(block))
                } else {
                    Err(format!("palette {name}: an edit cannot lay this block"))
                }
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut edit = CellEdit::default();
    for cell in cells.as_chunks::<4>().0 {
        let block = usize::try_from(cell[3])
            .ok()
            .and_then(|index| blocks.get(index))
            .ok_or_else(|| format!("no block {} in a palette of {}", cell[3], blocks.len()))?;
        edit.put(IVec3::new(cell[0], cell[1], cell[2]), *block);
    }
    Ok(edit)
}

/// The answer to a build, an undo or a redo, from the last news of its edit.
pub fn edit_answer(news: &EditNews) -> Value {
    match news {
        EditNews::Done {
            changed,
            undo,
            redo,
            ..
        } => ok(json!({ "changed": changed, "undo": undo, "redo": redo })),
        news => error(chat_answer(news).unwrap_or_else(|| "the edit did not end".to_string())),
    }
}

/// Whether `say` may write under `name`: 1 to `SAY_NAME_CHARS` letters, digits, spaces, `_` or
/// `-`, and none of `taken` (the players', the server's), whatever the case: the agent never
/// speaks as someone else.
pub fn say_name_allowed<'a>(name: &str, mut taken: impl Iterator<Item = &'a str>) -> bool {
    let count = name.chars().count();
    (1..=SAY_NAME_CHARS).contains(&count)
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        && !taken.any(|other| other.eq_ignore_ascii_case(name))
}
