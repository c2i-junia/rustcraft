//! `path`, of the agent bridge (`docs/rfcs/agent-bridge.md`): a road between points as one edit.
//! Its line is found on the land (`route`, an A* over the columns that never climbs more than a
//! block from a cell to the next, goes around buildings, and around water or over it on a
//! bridge), or dug straight through the hills as a tunnel. The road is laid on that line, its
//! width wide, with its border, a stair where it climbs, and a lantern every few blocks.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use bevy::math::{IVec2, IVec3, Vec2, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use serde::Deserialize;
use serde_json::{json, Value};
use shared::players::blocks::placed_from;
use shared::world::world_edit::Material;
use shared::world::BlockData;

use super::land::{
    self, flat, is_crown, is_plant, is_wood, move_tree, reshape, Draft, Land, Nature,
};
use crate::network::names;
use crate::world_edit::CellEdit;

/// The widest a road is.
const MAX_WIDTH: i32 = 9;
/// The most columns the search of a line between two points looks at.
const MAX_SEARCH: usize = 1 << 16;
/// How far around the box of its two points the search of a line may go, in columns, at least.
const MARGIN: i32 = 16;
/// The cells cleared over a road, for a player to walk it.
const HEADROOM: i32 = 3;
/// A pillar under a bridge every so many cells of its line.
const PILLAR_EVERY: usize = 5;
/// What a climb of a block costs the search, against a step on the flat.
const CLIMB_COST: f32 = 3.0;
/// What a cell over water costs the search, on top of the step.
const WATER_COST: f32 = 2.0;

/// What a road does at water.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtWater {
    /// Goes around it.
    #[default]
    Avoid,
    /// Crosses it on a bridge.
    Bridge,
}

/// A `path` of the agent.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathOrder {
    /// `[x, z]` or `[x, y, z]` each; one point: from where the player asked.
    pub points: Vec<Vec<i32>>,
    #[serde(default)]
    pub width: Option<i32>,
    /// The road (a block or a mix).
    #[serde(default)]
    pub block: Option<String>,
    /// The cells along its two sides.
    #[serde(default)]
    pub border: Option<String>,
    /// The stairs laid where it climbs.
    #[serde(default)]
    pub stairs: Option<String>,
    #[serde(default)]
    pub water: AtWater,
    /// The deck of a bridge, and its rails.
    #[serde(default)]
    pub bridge: Option<String>,
    #[serde(default)]
    pub rails: Option<String>,
    /// Straight through the hills, at an even slope, rather than along the land.
    #[serde(default)]
    pub tunnel: bool,
    /// A lantern every so many cells of its line.
    #[serde(default)]
    pub lanterns: Option<u32>,
    #[serde(default)]
    pub lantern: Option<String>,
}

/// A cell of the line of a road: its column, the height of the top of its road, and whether it
/// is a bridge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub at: IVec2,
    pub y: i32,
    pub bridge: bool,
}

/// A column the search reaches, and how.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    y: i32,
    water: bool,
}

/// What the search looks at a column through.
fn cell_of(land: &mut Land, nature: &Nature, at: IVec2, water: AtWater, end: bool) -> Option<Cell> {
    let ground = land.ground(at)?;
    match ground.water {
        Some(top) => (water == AtWater::Bridge).then_some(Cell {
            y: top + 1,
            water: true,
        }),
        // a building is gone around, but where the road starts or ends
        None if !end && !(nature.is_ground(ground.block.id) && land.bare(at, &ground)) => None,
        None => Some(Cell {
            y: ground.y,
            water: false,
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Open {
    cost: f32,
    at: IVec3,
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| self.at.to_array().cmp(&other.at.to_array()))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The line of a road from `from` to `to` along the land: side by side cells, each at most a
/// block above or below the one before; or why there is none.
pub fn route(
    land: &mut Land,
    nature: &Nature,
    (from, to): (IVec2, IVec2),
    water: AtWater,
) -> Result<Vec<Step>, String> {
    let reach = MARGIN.max((to - from).abs().max_element() / 2);
    let (low, high) = (from.min(to) - reach, from.max(to) + reach);
    let inside = |at: IVec2| at.cmpge(low).all() && at.cmple(high).all();
    let mut cells: HashMap<IVec2, Option<Cell>> = HashMap::default();
    let mut cell = |land: &mut Land, at: IVec2| -> Option<Cell> {
        *cells
            .entry(at)
            .or_insert_with(|| cell_of(land, nature, at, water, at == from || at == to))
    };
    if cell(land, from).is_none() {
        return Err(format!(
            "the road cannot start at {from}: not loaded, or water"
        ));
    }
    if cell(land, to).is_none() {
        return Err(format!("the road cannot end at {to}: not loaded, or water"));
    }
    let guess = |at: IVec3| (to - at.xz()).as_vec2().length();
    // a node is a column and the height of the road there: one for the land, a few for the deck
    // of a bridge, which goes level or a block up or down from the cell before
    let first = IVec3::new(from.x, cell(land, from).map_or(0, |cell| cell.y), from.y);
    let mut costs: HashMap<IVec3, f32> = HashMap::from_iter([(first, 0.0)]);
    let mut came: HashMap<IVec3, IVec3> = HashMap::default();
    let mut open = BinaryHeap::from([Open {
        cost: guess(first),
        at: first,
    }]);
    let mut last = None;
    while let Some(Open { at, .. }) = open.pop() {
        if at.xz() == to {
            last = Some(at);
            break;
        }
        if costs.len() > MAX_SEARCH {
            return Err("the points are too far apart to find a way: add points between".into());
        }
        for side in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            let column = at.xz() + side;
            if !inside(column) {
                continue;
            }
            let Some(there) = cell(land, column) else {
                continue;
            };
            let heights = match there.water {
                true => vec![at.y - 1, at.y, at.y + 1],
                false => vec![there.y],
            };
            for y in heights.into_iter().filter(|y| *y >= there.y) {
                let climb = (y - at.y).abs();
                if climb > 1 {
                    continue;
                }
                let next = IVec3::new(column.x, y, column.y);
                let water_cost = if there.water { WATER_COST } else { 0.0 };
                let cost = costs[&at] + 1.0 + CLIMB_COST * climb as f32 + water_cost;
                if costs.get(&next).is_none_or(|known| cost < *known) {
                    costs.insert(next, cost);
                    came.insert(next, at);
                    open.push(Open {
                        cost: cost + guess(next),
                        at: next,
                    });
                }
            }
        }
    }
    let Some(last) = last else {
        return Err(format!(
            "no way from {from} to {to} that climbs a block at most from a cell to the next{}: \
             add points between, or dig a tunnel",
            if water == AtWater::Avoid {
                " and stays out of water (`water`: `bridge` crosses it)"
            } else {
                ""
            }
        ));
    };
    let mut line = vec![last];
    while let Some(before) = came.get(line.last().expect("a cell")) {
        line.push(*before);
    }
    line.reverse();
    Ok(line
        .into_iter()
        .map(|at| Step {
            at: at.xz(),
            y: at.y,
            bridge: cell(land, at.xz()).is_some_and(|cell| cell.water),
        })
        .collect())
}

/// The line of a tunnel from `from` to `to`: straight, side by side cells, its height going
/// evenly from the ground at one end to the ground at the other.
fn bore(land: &mut Land, (from, to): (IVec2, IVec2)) -> Result<Vec<Step>, String> {
    let height = |land: &mut Land, at: IVec2| {
        land.ground(at)
            .map(|ground| ground.y)
            .ok_or_else(|| format!("{at} is not loaded"))
    };
    let (start, end) = (height(land, from)?, height(land, to)?);
    let mut line = vec![from];
    let mut at = from;
    while at != to {
        // a step along the axis that is furthest behind the straight line
        let left = to - at;
        let along = (to - from).as_vec2();
        let candidates = [
            IVec2::new(left.x.signum(), 0),
            IVec2::new(0, left.y.signum()),
        ];
        let next = candidates
            .into_iter()
            .filter(|step| *step != IVec2::ZERO)
            .map(|step| at + step)
            .min_by(|a, b| {
                let off = |p: IVec2| {
                    land::distance_to_line(p.as_vec2(), &[from.as_vec2(), from.as_vec2() + along])
                };
                off(*a).total_cmp(&off(*b))
            })
            .expect("a step toward the end");
        line.push(next);
        at = next;
    }
    let last = (line.len() - 1).max(1) as f32;
    Ok(line
        .iter()
        .enumerate()
        .map(|(index, at)| Step {
            at: *at,
            y: (start as f32 + (end - start) as f32 * index as f32 / last).round() as i32,
            bridge: false,
        })
        .collect())
}

/// What to lay a road with.
struct Kit {
    road: Material,
    border: Option<Material>,
    stairs: BlockData,
    deck: Material,
    rails: BlockData,
    lantern: BlockData,
    hanging: BlockData,
    post: BlockData,
}

fn kit(order: &PathOrder) -> Result<Kit, String> {
    let material = |name: Option<&str>, default: &str| -> Result<Material, String> {
        let material = names::agent_material(name.unwrap_or(default))?;
        match material.is_air() {
            true => Err("a road is laid with blocks, not air".to_string()),
            false => Ok(material),
        }
    };
    let one = |name: Option<&str>, default: &str| names::agent_block(name.unwrap_or(default));
    let stairs = one(order.stairs.as_deref(), "hewn_stone_stairs")?;
    if !stairs.id.is_stairs() {
        return Err(format!(
            "{} are no stairs",
            order.stairs.as_deref().unwrap_or_default()
        ));
    }
    Ok(Kit {
        road: material(order.block.as_deref(), "gravel")?,
        border: order
            .border
            .as_deref()
            .map(|border| material(Some(border), border))
            .transpose()?,
        stairs,
        deck: material(order.bridge.as_deref(), "oak_planks")?,
        rails: one(order.rails.as_deref(), "fence")?,
        lantern: one(order.lantern.as_deref(), "lantern")?,
        hanging: one(None, "hanging_lantern")?,
        post: one(None, "fence")?,
    })
}

/// The edit of `order` in the world of `land`, from `origin` where the player asked, and what to
/// answer of it besides: the line of the road, and what was laid.
pub fn path(
    land: &mut Land,
    nature: &Nature,
    order: &PathOrder,
    origin: IVec3,
) -> Result<(CellEdit, Value), String> {
    let width = order.width.unwrap_or(3);
    if !(1..=MAX_WIDTH).contains(&width) {
        return Err(format!("a road is 1 to {MAX_WIDTH} blocks wide"));
    }
    if order.lanterns.is_some_and(|every| every < 2) {
        return Err("a lantern every 2 cells at least".into());
    }
    let kit = kit(order)?;
    let mut points = order
        .points
        .iter()
        .map(|point| flat(point))
        .collect::<Result<Vec<_>, _>>()?;
    if points.len() == 1 {
        points.insert(0, origin.xz());
    }
    if points.len() < 2 {
        return Err("a road goes through `points`, two at least".into());
    }
    let mut line: Vec<Step> = Vec::new();
    for pair in points.windows(2) {
        let part = match order.tunnel {
            true => bore(land, (pair[0], pair[1]))?,
            false => route(land, nature, (pair[0], pair[1]), order.water)?,
        };
        let skip = usize::from(!line.is_empty());
        line.extend(part.into_iter().skip(skip));
    }
    let laid = lay(land, nature, &line, width, &kit, order)?;
    let edit = laid.draft.finish()?;
    let route: Vec<Value> = line
        .iter()
        .map(|step| json!([step.at.x, step.y, step.at.y]))
        .collect();
    Ok((
        edit,
        json!({
            "route": route,
            "length": line.len(),
            "stairs": laid.stairs,
            "bridge": line.iter().filter(|step| step.bridge).count(),
            "lanterns": laid.lanterns,
            "kept": laid.kept,
        }),
    ))
}

struct Laid<'a> {
    draft: Draft<'a>,
    stairs: usize,
    lanterns: usize,
    kept: usize,
}

/// Lays the road along `line` in a draft of the world of `land`.
fn lay<'a>(
    land: &mut Land<'a>,
    nature: &Nature,
    line: &[Step],
    width: i32,
    kit: &Kit,
    order: &PathOrder,
) -> Result<Laid<'a>, String> {
    let chunks = land.chunks;
    let mut draft = Draft::new(chunks);
    let half = (width - 1) as f32 / 2.0;
    // each column of the road and of its border, with the cell of the line nearest to it
    let mut nearest: HashMap<IVec2, (f32, usize)> = HashMap::default();
    let reach = half.ceil() as i32 + 1;
    for (index, step) in line.iter().enumerate() {
        for dx in -reach..=reach {
            for dz in -reach..=reach {
                let at = step.at + IVec2::new(dx, dz);
                let distance = Vec2::new(dx as f32, dz as f32).length();
                if distance > half + 1.0 {
                    continue;
                }
                let known = nearest.entry(at).or_insert((f32::INFINITY, index));
                if distance < known.0 {
                    *known = (distance, index);
                }
            }
        }
    }
    let mut columns: Vec<(IVec2, f32, usize)> = nearest
        .into_iter()
        .map(|(at, (distance, index))| (at, distance, index))
        .collect();
    columns.sort_unstable_by_key(|(at, _, _)| at.to_array());
    let (mut stairs, mut kept) = (0, 0);
    let mut trees = Vec::new();
    for (at, distance, index) in &columns {
        let step = line[*index];
        let road = *distance <= half + 0.01;
        let cell = |y: i32| IVec3::new(at.x, y, at.y);
        let ground = land.ground(*at).ok_or_else(|| {
            format!(
                "the column {}, {} is not loaded: the edit is refused whole",
                at.x, at.y
            )
        })?;
        if step.bridge || ground.water.is_some() {
            // over water: the deck at the height of its cell of the line, rails on its sides
            let deck = step.y.max(ground.water.map_or(step.y, |top| top + 1));
            match ground.water {
                Some(_) => draft.put(cell(deck), kit.deck.at(cell(deck))),
                None => reshape(
                    &mut draft,
                    nature,
                    *at,
                    &ground,
                    deck,
                    kit.deck.at(cell(deck)),
                ),
            }
            if road {
                let pillar = *distance < 0.5 && index % PILLAR_EVERY == 0;
                if pillar && ground.water.is_some() {
                    for y in ground.y + 1..deck {
                        draft.put(cell(y), kit.deck.at(cell(y)));
                    }
                }
            } else {
                draft.put(cell(deck + 1), Some(kit.rails));
            }
            continue;
        }
        let surface = match (road, &kit.border) {
            (true, _) => kit.road.at(cell(step.y)),
            (false, Some(border)) => border.at(cell(step.y)),
            (false, None) => None,
        };
        if order.tunnel && ground.y > step.y + HEADROOM {
            // under the hill: its floor, and the room over it, the rock left as its walls
            if road {
                draft.put(cell(step.y), surface);
                for y in step.y + 1..=step.y + HEADROOM {
                    draft.put(cell(y), None);
                }
            }
            continue;
        }
        let natural = nature.is_ground(ground.block.id) && land.bare(*at, &ground);
        if !natural {
            kept += 1;
            continue;
        }
        if !road && surface.is_none() {
            continue;
        }
        if let Some(tree) = land::tree_at(chunks, cell(ground.y + 1)) {
            trees.push(tree);
        }
        reshape(&mut draft, nature, *at, &ground, step.y, surface);
        if road {
            // room to walk: plants and the crowns of trees over it go
            for y in step.y + 1..=step.y + HEADROOM {
                let clear = draft.there(cell(y)).is_some_and(|there| {
                    is_plant(there.id) || is_crown(there.id) || is_wood(there.id)
                });
                if clear {
                    draft.put(cell(y), None);
                }
            }
            // a stair where the line climbs to its next cell
            if let Some(next) = line
                .get(index + 1)
                .filter(|next| next.y == step.y + 1 && !next.bridge)
            {
                let down = (step.at - next.at).extend(0).xzy();
                if let Some(stair) = placed_from(kit.stairs.id, down) {
                    draft.put(cell(step.y + 1), Some(stair));
                    stairs += 1;
                }
            }
            // and where it comes down from the one before
            if let Some(before) = index.checked_sub(1).map(|before| line[before]) {
                if before.y == step.y + 1 && !before.bridge {
                    let down = (step.at - before.at).extend(0).xzy();
                    if let Some(stair) = placed_from(kit.stairs.id, down) {
                        draft.put(cell(step.y + 1), Some(stair));
                        stairs += 1;
                    }
                }
            }
        }
    }
    for tree in &trees {
        move_tree(&mut draft, tree, None);
    }
    let mut lanterns = 0;
    if let Some(every) = order.lanterns {
        for (index, step) in line.iter().enumerate().skip(1).step_by(every as usize) {
            let Some(next) = line.get(index + 1).or(line.get(index - 1)) else {
                continue;
            };
            let underground = land
                .ground(step.at)
                .is_some_and(|ground| ground.y > step.y + HEADROOM);
            if underground {
                // hung from the roof of the tunnel
                let hung = IVec3::new(step.at.x, step.y + HEADROOM, step.at.y);
                if draft.there(hung).is_none() {
                    draft.put(hung, Some(kit.hanging));
                    lanterns += 1;
                }
                continue;
            }
            let along = next.at - step.at;
            let side = IVec2::new(-along.y, along.x);
            let at = step.at + side * (half.floor() as i32 + 1);
            let y = land
                .ground(at)
                .map_or(step.y, |ground| ground.y.max(step.y));
            let post = IVec3::new(at.x, y + 1, at.y);
            let free = |there: Option<BlockData>| there.is_none_or(|there| is_plant(there.id));
            if free(draft.there(post)) && free(draft.there(post + IVec3::Y)) {
                draft.put(post, Some(kit.post));
                draft.put(post + IVec3::Y, Some(kit.lantern));
                lanterns += 1;
            }
        }
    }
    Ok(Laid {
        draft,
        stairs,
        lanterns,
        kept,
    })
}
