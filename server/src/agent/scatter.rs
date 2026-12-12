//! `scatter`, of the agent bridge (`docs/rfcs/agent-bridge.md`): peoples a zone with trees,
//! bushes, rocks and plants as one edit: the trees and bushes of the world's own generator
//! (`crate::world::generation::grown`), rocks drawn here, and any plant. Each grows on natural
//! ground only, never on a block a player laid, nor into anything that stands there, a few
//! blocks from the next.

use bevy::math::{IVec2, IVec3, Vec3, Vec3Swizzles};
use bevy::platform::collections::{HashMap, HashSet};
use serde::Deserialize;
use serde_json::{json, Value};
use shared::world::{BlockData, BlockDirection, BlockHitbox, BlockId};

use super::land::{is_plant, Draft, Land, Nature, Zone};
use crate::network::names;
use crate::world::generation::{grown, GROWN};
use crate::world_edit::CellEdit;

/// The rocks, as the agents name them, and their radius.
const ROCKS: [(&str, f32); 2] = [("rock", 1.3), ("boulder", 2.4)];
/// The most things a scatter grows.
const MOST: usize = 4096;

/// A `scatter` of the agent.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScatterOrder {
    #[serde(default)]
    pub min: Option<[i32; 2]>,
    #[serde(default)]
    pub max: Option<[i32; 2]>,
    #[serde(default)]
    pub center: Option<Vec<i32>>,
    #[serde(default)]
    pub radius: Option<f32>,
    /// What grows: a tree or a bush of the generator, a rock, or a plant (a block).
    pub kinds: Vec<String>,
    /// How often each of `kinds` is taken, against the others: alike by default.
    #[serde(default)]
    pub weights: Vec<f32>,
    /// The share of the columns something is tried on, 0 to 1.
    #[serde(default)]
    pub density: Option<f32>,
    /// The fewest blocks between two things grown: by their kind by default.
    #[serde(default)]
    pub spacing: Option<f32>,
    /// The only grounds it grows on, natural ones still.
    #[serde(default)]
    pub on: Vec<String>,
    #[serde(default)]
    pub seed: Option<u32>,
}

/// What a kind grows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// One of `GROWN`.
    Grown(&'static str),
    /// A rock of that radius.
    Rock(f32),
    Plant(BlockData),
}

impl Kind {
    fn of(name: &str) -> Result<Self, String> {
        if let Some(grown) = GROWN.iter().find(|grown| **grown == name) {
            return Ok(Kind::Grown(grown));
        }
        if let Some((_, radius)) = ROCKS.iter().find(|(rock, _)| *rock == name) {
            return Ok(Kind::Rock(*radius));
        }
        let block = names::agent_block(name).map_err(|why| {
            format!(
                "{why}; or a kind the world grows: {}, {}",
                GROWN.join(", "),
                ROCKS.map(|(rock, _)| rock).join(", ")
            )
        })?;
        match is_plant(block.id) || block.id.get_hitbox() == BlockHitbox::None {
            true => Ok(Kind::Plant(block)),
            false => Err(format!(
                "{name} is no plant: scatter grows plants, trees and rocks"
            )),
        }
    }

    /// The fewest blocks between it and the next thing grown, when the order names none.
    fn spacing(&self) -> f32 {
        match self {
            Kind::Grown("giant_jungle") => 10.0,
            Kind::Grown("bush" | "cactus") => 2.0,
            Kind::Grown(_) => 5.0,
            Kind::Rock(radius) => 2.0 * radius + 1.0,
            Kind::Plant(_) => 1.0,
        }
    }
}

/// A hash of `seed`, a column and `salt`, in [0, 1).
fn unit(seed: u32, at: IVec2, salt: u64) -> f32 {
    let mut hash = u64::from(seed) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for coord in [at.x, at.y] {
        hash ^= coord as u32 as u64;
        hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        hash ^= hash >> 31;
        hash = hash.wrapping_mul(0x94D0_49BB_1331_11EB);
        hash ^= hash >> 29;
    }
    (hash >> 40) as f32 / (1u64 << 24) as f32
}

/// The blocks of a rock of `radius` sitting on the ground at `root`, sunk a little in it.
fn rock(root: IVec3, radius: f32, seed: u32) -> Vec<(IVec3, BlockData)> {
    let stones: Vec<BlockData> = ["stone", "cobblestone", "andesite", "gravel"]
        .iter()
        .filter_map(|name| BlockId::from_name(name))
        .map(|id| BlockData::new(id, BlockDirection::Front))
        .collect();
    let centre = root.as_vec3() + Vec3::new(0.5, radius * 0.4, 0.5);
    let reach = radius.ceil() as i32 + 1;
    let mut cells = Vec::new();
    for dx in -reach..=reach {
        for dy in -1..=reach {
            for dz in -reach..=reach {
                let at = root + IVec3::new(dx, dy, dz);
                let off = at.as_vec3() + 0.5 - centre;
                // a little squashed, and rough
                let rough = 0.75 + 0.5 * unit(seed, at.xz(), at.y as u64);
                if (off * Vec3::new(1.0, 1.4, 1.0)).length() <= radius * rough {
                    let pick =
                        (unit(seed, at.xz(), 7 + at.y as u64) * stones.len() as f32) as usize;
                    cells.push((at, stones[pick.min(stones.len() - 1)]));
                }
            }
        }
    }
    cells
}

/// The edit of `order` in the world of `land`, from `origin` where the player asked, and what to
/// answer of it besides: what grew where.
pub fn scatter(
    land: &mut Land,
    nature: &Nature,
    order: &ScatterOrder,
    origin: IVec3,
) -> Result<(CellEdit, Value), String> {
    let zone = Zone::of(
        order.min,
        order.max,
        order.center.as_deref(),
        order.radius,
        origin.xz(),
    )?;
    if order.kinds.is_empty() {
        return Err("say what grows in `kinds`".into());
    }
    let kinds = order
        .kinds
        .iter()
        .map(|name| Kind::of(name))
        .collect::<Result<Vec<_>, _>>()?;
    let weights = match order.weights.len() {
        0 => vec![1.0; kinds.len()],
        n if n == kinds.len() && order.weights.iter().all(|w| *w >= 0.0) => order.weights.clone(),
        _ => return Err("give a weight of 0 or more to each of `kinds`, or none".into()),
    };
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return Err("a weight at least is above 0".into());
    }
    let density = order.density.unwrap_or(0.05);
    if !(0.0..=1.0).contains(&density) {
        return Err("`density` is 0 to 1".into());
    }
    if order
        .spacing
        .is_some_and(|spacing| !(0.0..=64.0).contains(&spacing))
    {
        return Err("`spacing` is 0 to 64 blocks".into());
    }
    let on = order
        .on
        .iter()
        .map(|name| names::block(name))
        .collect::<Result<Vec<_>, _>>()?;
    let seed = order.seed.unwrap_or_else(|| {
        let salt = u64::from(zone.max.x as u32) | (u64::from(zone.max.y as u32) << 32);
        (unit(0x5ca7, zone.min, salt) * u32::MAX as f32) as u32
    });

    // the columns tried, in an order of their own
    let mut tried: Vec<(f32, IVec2)> = zone
        .columns()
        .filter(|at| unit(seed, *at, 1) < density)
        .map(|at| (unit(seed, at, 2), at))
        .collect();
    tried.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));

    let chunks = land.chunks;
    let mut draft = Draft::new(chunks);
    let mut grown_at: Vec<(IVec2, f32)> = Vec::new();
    let mut placed = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::default();
    for (_, at) in tried {
        if placed.len() >= MOST {
            break;
        }
        let Some(ground) = land.ground(at) else {
            return Err(format!(
                "the column {}, {} is not loaded: the edit is refused whole",
                at.x, at.y
            ));
        };
        if ground.water.is_some()
            || !nature.is_ground(ground.block.id)
            || (!on.is_empty() && !on.contains(&ground.block.id))
        {
            continue;
        }
        let root = IVec3::new(at.x, ground.y + 1, at.y);
        let free = |there: Option<BlockData>| there.is_none_or(|there| is_plant(there.id));
        if !free(draft.there(root)) {
            continue;
        }
        let mut pick = unit(seed, at, 3) * total;
        let index = weights
            .iter()
            .position(|weight| {
                pick -= weight;
                pick < 0.0
            })
            .unwrap_or(kinds.len() - 1);
        let (kind, name) = (kinds[index], &order.kinds[index]);
        let spacing = order.spacing.unwrap_or_else(|| kind.spacing());
        let crowded = grown_at.iter().any(|(other, other_spacing)| {
            other.as_vec2().distance(at.as_vec2()) < spacing.max(*other_spacing)
        });
        if crowded {
            continue;
        }
        let cells: Vec<(IVec3, BlockData)> = match kind {
            Kind::Grown(kind) => grown(kind, root, seed)
                .unwrap_or_default()
                .into_iter()
                .map(|(at, id, direction)| (at, BlockData::new(id, direction)))
                .collect(),
            Kind::Rock(radius) => rock(root, radius, seed),
            Kind::Plant(block) => vec![(root, block)],
        };
        let own: HashSet<IVec3> = cells.iter().map(|(cell, _)| *cell).collect();
        // into the air and the plants only, all of it or none; a rock sinks in the ground
        let fits = cells.iter().all(|(cell, _)| {
            let there = draft.there(*cell);
            let sinks = matches!(kind, Kind::Rock(_))
                && there.is_some_and(|there| nature.is_ground(there.id));
            // nothing of it rests on a block a player laid
            let below = draft.there(*cell - IVec3::Y);
            let on_built = below.is_some_and(|below| {
                !nature.is_ground(below.id)
                    && !is_plant(below.id)
                    && !own.contains(&(*cell - IVec3::Y))
            });
            (free(there) || sinks) && !(on_built && free(there))
        });
        if !fits {
            continue;
        }
        for (cell, block) in cells {
            if free(draft.there(cell)) {
                draft.put(cell, Some(block));
            }
        }
        grown_at.push((at, spacing));
        *counts.entry(name.clone()).or_default() += 1;
        placed.push(json!({ "kind": name, "at": [root.x, root.y, root.z] }));
    }
    let edit = draft.finish()?;
    Ok((edit, json!({ "grown": counts, "placed": placed })))
}
