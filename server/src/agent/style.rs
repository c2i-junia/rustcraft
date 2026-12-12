//! `copy_style`, of the agent bridge (`docs/rfcs/agent-bridge.md`): the palette of a building,
//! read in a box and sorted by use (walls, floor, roof, frames, openings, details), each with its
//! share, for an agent to build "in the style of my house".

use std::collections::BTreeMap;

use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use bevy::platform::collections::{HashMap, HashSet};
use serde_json::{json, Value};
use shared::world::palette::Form;
use shared::world::world_edit::EditBox;
use shared::world::{global_block_to_chunk_pos, BlockData, BlockHitbox, ChunkMap};

use super::api::{error, ivec3, ok, READ_CELLS};
use super::land::{is_crown, is_liquid, is_plant, Nature};
use crate::network::names;

/// The most blocks told for each use, the most used first.
const MOST_BLOCKS: usize = 6;

/// What a block of a building is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Walls,
    Floor,
    Roof,
    /// Around the openings, and the corners of the walls.
    Frames,
    /// Doors, windows.
    Openings,
    /// What is not a whole block: fences, lanterns, trapdoors, signs...
    Details,
    /// Inside the walls, out of sight.
    Fill,
}

impl Use {
    fn name(self) -> &'static str {
        match self {
            Use::Walls => "walls",
            Use::Floor => "floor",
            Use::Roof => "roof",
            Use::Frames => "frames",
            Use::Openings => "openings",
            Use::Details => "details",
            Use::Fill => "fill",
        }
    }
}

/// The name of a block, whichever way it is turned.
fn plain_name(block: &BlockData) -> String {
    let name = names::agent_name(block);
    name.split('@').next().unwrap_or_default().to_string()
}

fn is_opening(block: &BlockData) -> bool {
    let name = block.id.name().unwrap_or_default();
    block.id.is_glass()
        || matches!(block.id.form(), Some(Form::Door { .. } | Form::Pane))
        || (name.contains("door") && !name.contains("trapdoor"))
        || name.contains("pane")
        || name.contains("window")
}

fn is_whole(block: &BlockData) -> bool {
    block.get_hitbox() == BlockHitbox::FullBlock
}

/// The answer to `copy_style` on the box from `a` to `b`: for each use, its blocks and their
/// shares, the most used first.
pub fn copy_style(chunks: &ChunkMap, nature: &Nature, a: [i32; 3], b: [i32; 3]) -> Value {
    let (a, b) = (IVec3::from(a), IVec3::from(b));
    let area = EditBox::new(a.min(b), a.max(b));
    if area.volume() > READ_CELLS {
        return error(format!(
            "{} cells: read at most {READ_CELLS} at once",
            area.volume()
        ));
    }
    let (min, max) = (area.min, area.max);
    let mut cells: HashMap<IVec3, BlockData> = HashMap::default();
    for x in min.x..=max.x {
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                let at = IVec3::new(x, y, z);
                if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
                    return error("part of the box is not loaded");
                }
                if let Some(block) = chunks.get_block(at) {
                    // what grows and flows is no part of a building; logs may be
                    if !(is_plant(block.id) || is_liquid(block.id) || is_crown(block.id)) {
                        cells.insert(at, *block);
                    }
                }
            }
        }
    }
    // the land under and around the building is no part of it: the natural ground under its
    // lowest block laid by a player, or beside the columns it stands on
    let lowest = cells
        .iter()
        .filter(|(_, block)| !nature.is_ground(block.id))
        .map(|(at, _)| at.y)
        .min();
    let Some(lowest) = lowest else {
        return error("nothing built in that box: only the land and what grows on it");
    };
    let footprint: HashSet<IVec2> = cells
        .iter()
        .filter(|(_, block)| !nature.is_ground(block.id))
        .map(|(at, _)| at.xz())
        .collect();
    cells.retain(|at, block| {
        !nature.is_ground(block.id) || (at.y >= lowest && footprint.contains(&at.xz()))
    });
    let built = |at: IVec3| cells.get(&at);
    let open = |at: IVec3| built(at).is_none_or(|block| !is_whole(block));
    let sides = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
    let mut uses: BTreeMap<Use, BTreeMap<String, usize>> = BTreeMap::new();
    for (at, block) in &cells {
        let usage = if is_opening(block) {
            Use::Openings
        } else if block.id.is_stairs() || block.id.form() == Some(Form::Slab) {
            match at.y > lowest + 1 {
                true => Use::Roof,
                false => Use::Details,
            }
        } else if !is_whole(block) {
            Use::Details
        } else if at.y == lowest {
            Use::Floor
        } else if open(*at + IVec3::Y)
            && !open(*at - IVec3::Y)
            && at.y > lowest + 2
            && sides.iter().filter(|side| open(*at + **side)).count() < 3
            && (at.y..=max.y)
                .skip(1)
                .all(|y| built(at.with_y(y)).is_none())
        {
            Use::Roof
        } else if sides
            .iter()
            .any(|side| built(*at + *side).is_some_and(is_opening))
            || built(*at + IVec3::Y).is_some_and(is_opening)
            || built(*at - IVec3::Y).is_some_and(is_opening)
        {
            Use::Frames
        } else if sides.iter().any(|side| open(*at + *side)) {
            let x_open = open(*at + IVec3::X) || open(*at - IVec3::X);
            let z_open = open(*at + IVec3::Z) || open(*at - IVec3::Z);
            match x_open && z_open {
                true => Use::Frames,
                false => Use::Walls,
            }
        } else {
            Use::Fill
        };
        *uses
            .entry(usage)
            .or_default()
            .entry(plain_name(block))
            .or_default() += 1;
    }
    let mut answer = json!({
        "min": ivec3(min),
        "size": [max.x - min.x + 1, max.y - min.y + 1, max.z - min.z + 1],
        "blocks": cells.len(),
    });
    for (usage, counts) in uses {
        let total: usize = counts.values().sum();
        let mut counts: Vec<(String, usize)> = counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let shares: Vec<Value> = counts
            .into_iter()
            .take(MOST_BLOCKS)
            .map(|(name, count)| {
                let share = (count as f64 / total as f64 * 100.0).round() / 100.0;
                json!([name, share])
            })
            .collect();
        answer[usage.name()] = json!(shares);
    }
    ok(answer)
}
