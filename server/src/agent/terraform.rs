//! `terraform`, of the agent bridge (`docs/rfcs/agent-bridge.md`): brushes that reshape the
//! ground of a zone as one edit: raise or lower it with soft edges, flatten it, smooth it, carve
//! a riverbed along a line, or paint its surface. Only natural ground under nothing but plants
//! and trees is touched; the trees follow their ground, or go when a riverbed takes it.

use bevy::math::{IVec2, IVec3, Vec2, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use serde::Deserialize;
use serde_json::{json, Value};

use super::land::{
    self, distance_to_line, flat, move_tree, reshape, Draft, Ground, Land, Nature, Zone,
};
use crate::network::names;
use crate::world_edit::CellEdit;

/// The most blocks a brush raises or lowers the ground by, or a riverbed is deep.
pub const MAX_AMOUNT: i32 = 64;
/// The widest a riverbed is, in blocks.
const MAX_WIDTH: f32 = 64.0;
/// How far `smooth` looks around a column, at most, in columns.
const MAX_SMOOTH: i32 = 8;

/// What a brush does to the ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Brush {
    Raise,
    Lower,
    Flatten,
    Smooth,
    Carve,
    Paint,
}

/// A `terraform` of the agent.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terraform {
    pub brush: Brush,
    #[serde(default)]
    pub min: Option<[i32; 2]>,
    #[serde(default)]
    pub max: Option<[i32; 2]>,
    #[serde(default)]
    pub center: Option<Vec<i32>>,
    #[serde(default)]
    pub radius: Option<f32>,
    /// Raise, lower: by how many blocks; smooth: how far it looks around each column.
    #[serde(default)]
    pub amount: Option<i32>,
    /// Flatten: to which height (the top of the ground); that of the middle by default.
    #[serde(default)]
    pub height: Option<i32>,
    /// How many columns the edge of the zone eases over.
    #[serde(default)]
    pub soft: Option<f32>,
    /// Paint: the surface laid (a block or a mix); the others: the surface of the ground moved,
    /// its own by default.
    #[serde(default)]
    pub block: Option<String>,
    /// Carve: the line of the riverbed, `[x, z]` or `[x, y, z]` each; one point starts from
    /// where the player asked.
    #[serde(default)]
    pub points: Vec<Vec<i32>>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub depth: Option<i32>,
    /// Carve: fills the bed with water up to `level`.
    #[serde(default)]
    pub water: bool,
    /// Carve: the top of its water; a block under the lowest ground of the line by default.
    #[serde(default)]
    pub level: Option<i32>,
}

/// The edit of `order` in the world of `land`, worked from `origin` (where the player asked),
/// and what to answer of it besides the edit.
pub fn terraform(
    land: &mut Land,
    nature: &Nature,
    order: &Terraform,
    origin: IVec3,
) -> Result<(CellEdit, Value), String> {
    let surface = order
        .block
        .as_deref()
        .map(names::agent_material)
        .transpose()?;
    if order.brush == Brush::Paint && surface.as_ref().is_none_or(|it| it.is_air()) {
        return Err("paint lays a `block` (or a mix): grass, sand, snow, gravel...".into());
    }
    if surface.as_ref().is_some_and(|it| it.is_air()) {
        return Err("the surface is a block, not air: lower the ground to dig".into());
    }
    let (zone, line) = match order.brush {
        Brush::Carve => {
            let mut points = order
                .points
                .iter()
                .map(|point| flat(point))
                .collect::<Result<Vec<_>, _>>()?;
            if points.len() == 1 {
                points.insert(0, origin.xz());
            }
            if points.len() < 2 {
                return Err("carve follows `points`, two at least".into());
            }
            let width = order.width.unwrap_or(5.0);
            if !(1.0..=MAX_WIDTH).contains(&width) {
                return Err(format!("a riverbed is 1 to {MAX_WIDTH} blocks wide"));
            }
            let line: Vec<Vec2> = points.iter().map(|at| at.as_vec2() + 0.5).collect();
            (Zone::along(&points, width)?, line)
        }
        _ => {
            let zone = Zone::of(
                order.min,
                order.max,
                order.center.as_deref(),
                order.radius,
                origin.xz(),
            )?;
            (zone, Vec::new())
        }
    };
    let amount = |default: i32, most: i32| {
        let amount = order.amount.unwrap_or(default);
        match (1..=most).contains(&amount) {
            true => Ok(amount),
            false => Err(format!("`amount` is 1 to {most}")),
        }
    };
    let soft = order.soft.unwrap_or_else(|| match order.brush {
        Brush::Raise | Brush::Lower => zone.default_soft(),
        _ => 0.0,
    });

    // the ground of every column, and of those around that `smooth` reads
    let margin = match order.brush {
        Brush::Smooth => amount(2, MAX_SMOOTH)?,
        _ => 0,
    };
    let columns: Vec<IVec2> = zone.columns().collect();
    let mut grounds: HashMap<IVec2, Ground> = HashMap::default();
    for x in zone.min.x - margin..=zone.max.x + margin {
        for z in zone.min.y - margin..=zone.max.y + margin {
            let at = IVec2::new(x, z);
            match land.ground(at) {
                Some(ground) => {
                    grounds.insert(at, ground);
                }
                None if zone.holds(at) => {
                    return Err(format!(
                        "the column {x}, {z} is not loaded: the edit is refused whole"
                    ));
                }
                None => {}
            }
        }
    }

    // the new height of each column worked
    let mut targets: Vec<(IVec2, i32)> = Vec::new();
    match order.brush {
        Brush::Raise | Brush::Lower => {
            let by = amount(4, MAX_AMOUNT)? * if order.brush == Brush::Raise { 1 } else { -1 };
            for at in &columns {
                let dy = (by as f32 * zone.weight(*at, soft)).round() as i32;
                targets.push((*at, grounds[at].y + dy));
            }
        }
        Brush::Flatten => {
            let middle = (zone.min + zone.max).div_euclid(IVec2::splat(2));
            let height = match order.height {
                Some(height) => height,
                None => grounds
                    .get(&middle)
                    .or_else(|| grounds.get(&origin.xz()))
                    .map_or(origin.y - 1, |ground| ground.y),
            };
            for at in &columns {
                let ground = grounds[at].y;
                let w = zone.weight(*at, soft);
                targets.push((
                    *at,
                    (ground as f32 + (height - ground) as f32 * w).round() as i32,
                ));
            }
        }
        Brush::Smooth => {
            for at in &columns {
                let (mut sum, mut count) = (0i64, 0i64);
                for dx in -margin..=margin {
                    for dz in -margin..=margin {
                        if let Some(ground) = grounds.get(&(*at + IVec2::new(dx, dz))) {
                            sum += i64::from(ground.y);
                            count += 1;
                        }
                    }
                }
                let ground = grounds[at].y as f32;
                let mean = sum as f32 / count.max(1) as f32;
                let w = zone.weight(*at, soft);
                targets.push((*at, (ground + (mean - ground) * w).round() as i32));
            }
        }
        Brush::Carve => {
            let depth = order.depth.unwrap_or(3);
            if !(1..=MAX_AMOUNT).contains(&depth) {
                return Err(format!("a riverbed is 1 to {MAX_AMOUNT} blocks deep"));
            }
            let half = order.width.unwrap_or(5.0) / 2.0;
            let level = carve_level(order, &grounds, &line, origin);
            for at in &columns {
                let distance = distance_to_line(at.as_vec2() + 0.5, &line);
                if distance > half {
                    continue;
                }
                let t = distance / half;
                let sink = (depth as f32 * (1.0 - t * t)).round().max(0.0) as i32;
                let ground = grounds[at].y;
                let to = match order.water {
                    true => ground.min(level - sink),
                    false => ground - sink.max(1),
                };
                targets.push((*at, to));
            }
        }
        Brush::Paint => {
            for at in &columns {
                targets.push((*at, grounds[at].y));
            }
        }
    }

    let river = (order.brush == Brush::Carve && order.water)
        .then(|| carve_level(order, &grounds, &line, origin));
    let chunks = land.chunks;
    let mut draft = Draft::new(chunks);
    let (mut worked, mut kept, mut moved, mut removed) = (0, 0, 0, 0);
    let (mut lowest, mut highest) = (i32::MAX, i32::MIN);
    let mut trees = Vec::new();
    for (at, to) in &targets {
        let ground = grounds[at];
        if !nature.is_ground(ground.block.id) || !land.bare(*at, &ground) {
            kept += 1;
            continue;
        }
        let top = surface
            .as_ref()
            .and_then(|surface| surface.at(IVec3::new(at.x, *to, at.y)));
        if *to == ground.y && top.is_none() {
            continue;
        }
        worked += 1;
        lowest = lowest.min(*to);
        highest = highest.max(*to);
        let base = IVec3::new(at.x, ground.y + 1, at.y);
        if *to != ground.y {
            if let Some(tree) = land::tree_at(chunks, base) {
                // a riverbed takes the trees it runs through
                let dy = (order.brush != Brush::Carve).then_some(*to - ground.y);
                trees.push((tree, dy));
            }
        }
        reshape(&mut draft, nature, *at, &ground, *to, top);
        if let Some(level) = river {
            for y in *to + 1..=level {
                draft.put(IVec3::new(at.x, y, at.y), Some(land::water()));
            }
        }
    }
    for (tree, dy) in &trees {
        move_tree(&mut draft, tree, *dy);
        match dy {
            Some(_) => moved += 1,
            None => removed += 1,
        }
    }
    let edit = draft.finish()?;
    let mut answer = json!({
        "columns": worked,
        "kept": kept,
        "trees_moved": moved,
        "trees_removed": removed,
    });
    if worked > 0 {
        answer["ground"] = json!([lowest, highest]);
    }
    Ok((edit, answer))
}

/// The top of the water of a riverbed: its `level`, or a block under the lowest ground (or water)
/// of its bed, so that the water never stands over its banks.
fn carve_level(
    order: &Terraform,
    grounds: &HashMap<IVec2, Ground>,
    line: &[Vec2],
    origin: IVec3,
) -> i32 {
    if let Some(level) = order.level {
        return level;
    }
    let half = order.width.unwrap_or(5.0) / 2.0;
    let lowest = grounds
        .iter()
        .filter(|(at, _)| distance_to_line(at.as_vec2() + 0.5, line) <= half)
        .map(|(_, ground)| ground.water.unwrap_or(ground.y))
        .min();
    lowest.unwrap_or(origin.y - 1) - 1
}
