//! What the tools of the agent bridge that shape a whole landscape share (`terraform`, `path`,
//! `scatter`; `docs/rfcs/agent-bridge.md`): the zone they work on, the ground of a column and
//! what stands on it, which blocks the world made rather than a player, and the trees that go
//! with the ground they grow on.

use bevy::math::{IVec2, IVec3, Vec2, Vec3Swizzles};
use bevy::platform::collections::{HashMap, HashSet};
use shared::world::biome::Biomes;
use shared::world::liquid::Liquid;
use shared::world::world_edit::MAX_EDIT_CELLS;
use shared::world::{BlockData, BlockDirection, BlockId, BlockTransparency, ChunkMap};
use shared::CHUNK_SIZE;

use super::survey::{column, stands_on_ground};
use crate::world_edit::CellEdit;

/// The most columns a zone holds.
pub const MAX_ZONE_COLUMNS: i64 = 1 << 15;
/// The farthest the parts of a tree reach from its trunk, across.
const TREE_REACH: i32 = 6;
/// The most blocks of one tree.
const TREE_CELLS: usize = 4096;

/// The columns a tool works on: a box from `min` to `max` (x, z), or a disc of `radius` around
/// a centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub min: IVec2,
    pub max: IVec2,
    disc: Option<(Vec2, f32)>,
}

/// The column of a point given as `[x, z]` or `[x, y, z]`.
pub fn flat(point: &[i32]) -> Result<IVec2, String> {
    match point {
        [x, z] | [x, _, z] => Ok(IVec2::new(*x, *z)),
        _ => Err("a point is [x, z] or [x, y, z]".into()),
    }
}

impl Zone {
    /// The zone of a request: its box, or its disc around `center` (by default `origin`, where
    /// the player stood as they asked for the work).
    pub fn of(
        min: Option<[i32; 2]>,
        max: Option<[i32; 2]>,
        center: Option<&[i32]>,
        radius: Option<f32>,
        origin: IVec2,
    ) -> Result<Self, String> {
        let zone = match (min, max, radius) {
            (Some(a), Some(b), None) if center.is_none() => {
                let (a, b) = (IVec2::from(a), IVec2::from(b));
                Self {
                    min: a.min(b),
                    max: a.max(b),
                    disc: None,
                }
            }
            (None, None, Some(radius)) if radius >= 0.5 && radius <= 1024.0 => {
                let centre = center.map(flat).transpose()?.unwrap_or(origin);
                let reach = radius.ceil() as i32;
                Self {
                    min: centre - reach,
                    max: centre + reach,
                    disc: Some((centre.as_vec2() + 0.5, radius)),
                }
            }
            (None, None, Some(_)) => return Err("a radius is 0.5 to 1024 blocks".into()),
            _ => {
                return Err(
                    "give the zone as `min` and `max` [x, z], or a `radius` (around \
                 `center`, or where the player asked)"
                        .into(),
                )
            }
        };
        let size = (zone.max - zone.min + 1).as_i64vec2();
        if size.x * size.y > MAX_ZONE_COLUMNS {
            return Err(format!(
                "{} columns: a zone holds at most {MAX_ZONE_COLUMNS}",
                size.x * size.y
            ));
        }
        Ok(zone)
    }

    /// The box of the columns within `width` of `points` (a line, segment after segment).
    pub fn along(points: &[IVec2], width: f32) -> Result<Self, String> {
        let reach = (width / 2.0).ceil() as i32 + 1;
        let first = *points.first().ok_or("give the points of the line")?;
        let (min, max) = points.iter().fold((first, first), |(min, max), at| {
            (min.min(*at), max.max(*at))
        });
        let size = (max - min + 1 + 2 * reach).as_i64vec2();
        if size.x * size.y > MAX_ZONE_COLUMNS {
            return Err(format!(
                "the line spans {} columns: at most {MAX_ZONE_COLUMNS}; cut it in parts",
                size.x * size.y
            ));
        }
        Ok(Self {
            min: min - reach,
            max: max + reach,
            disc: None,
        })
    }

    /// Its columns, row by row.
    pub fn columns(&self) -> impl Iterator<Item = IVec2> + '_ {
        (self.min.y..=self.max.y)
            .flat_map(move |z| (self.min.x..=self.max.x).map(move |x| IVec2::new(x, z)))
            .filter(|at| self.holds(*at))
    }

    pub fn holds(&self, at: IVec2) -> bool {
        match self.disc {
            Some((centre, radius)) => (at.as_vec2() + 0.5).distance(centre) <= radius,
            None => at.cmpge(self.min).all() && at.cmple(self.max).all(),
        }
    }

    /// How far `at` lies inside, in columns from its edge: 0 just outside.
    fn depth(&self, at: IVec2) -> f32 {
        match self.disc {
            Some((centre, radius)) => radius + 0.5 - (at.as_vec2() + 0.5).distance(centre),
            None => {
                let from_min = at - self.min;
                let from_max = self.max - at;
                (from_min.min(from_max).min_element() + 1) as f32
            }
        }
    }

    /// How much a brush acts at `at`: 1 deeper than `soft` columns inside, easing to 0 at the
    /// edge.
    pub fn weight(&self, at: IVec2, soft: f32) -> f32 {
        if !self.holds(at) {
            return 0.0;
        }
        if soft <= 0.0 {
            return 1.0;
        }
        let t = (self.depth(at) / soft).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// The soft edge a brush takes when the request names none: a third of its half-width, 4
    /// columns at most.
    pub fn default_soft(&self) -> f32 {
        let half = match self.disc {
            Some((_, radius)) => radius,
            None => ((self.max - self.min + 1).min_element() as f32) / 2.0,
        };
        (half / 3.0).min(4.0)
    }
}

/// The distance from `at` to the line through `points`, segment after segment.
pub fn distance_to_line(at: Vec2, points: &[Vec2]) -> f32 {
    match points {
        [] => f32::INFINITY,
        [one] => at.distance(*one),
        _ => points
            .windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let along = b - a;
                let t = ((at - a).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0);
                at.distance(a + along * t)
            })
            .fold(f32::INFINITY, f32::min),
    }
}

/// The ground of a column: its height and block, the top of the water over it, and the highest
/// cell that holds anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub y: i32,
    pub block: BlockData,
    pub water: Option<i32>,
    pub top: i32,
}

/// What is natural ground: the blocks the world lays under the sky, which a tool may reshape and
/// grow things on, unlike what a player built.
pub struct Nature {
    ground: HashSet<BlockId>,
}

/// Grounds the world lays beside the surfaces of its biomes: its rocks, its beds and its shores.
const NATURAL: [&str; 18] = [
    "stone",
    "dirt",
    "grass",
    "sand",
    "red_sand",
    "gravel",
    "clay",
    "snow",
    "ice",
    "podzol",
    "coarse_dirt",
    "mud",
    "moss_block",
    "deepslate",
    "granite",
    "diorite",
    "andesite",
    "sandstone",
];

impl Nature {
    pub fn new(biomes: &Biomes) -> Self {
        let mut ground: HashSet<BlockId> = NATURAL
            .iter()
            .filter_map(|name| BlockId::from_name(name))
            .collect();
        for biome in biomes.defs() {
            ground.insert(biome.ground.surface);
            ground.insert(biome.ground.sub_surface);
        }
        Self { ground }
    }

    pub fn is_ground(&self, id: BlockId) -> bool {
        self.ground.contains(&id)
    }
}

/// A plant that grows on the ground, which anything replaces: grass, flowers, a snow layer.
pub fn is_plant(id: BlockId) -> bool {
    id.get_visibility() == BlockTransparency::Decoration
        && id.is_replaceable()
        && id != BlockId::Fire
}

/// The wood of a tree: a log, the stem of a mushroom, a cactus.
pub fn is_wood(id: BlockId) -> bool {
    id.name().is_some_and(|name| {
        (name.ends_with("_log") && name != "charred_log")
            || name.ends_with("_stem")
            || name == "cactus"
    })
}

/// What hangs from the wood of a tree: leaves, the cap of a mushroom, vines, pods.
pub fn is_crown(id: BlockId) -> bool {
    id.name().is_some_and(|name| {
        name.ends_with("_leaves") || name.ends_with("_cap") || name == "vine" || name == "cocoa"
    })
}

pub fn is_liquid(id: BlockId) -> bool {
    id.is_watery() || Liquid::of(id).is_some()
}

pub fn water() -> BlockData {
    BlockData::new(BlockId::Water, BlockDirection::Front)
}

/// Reads the ground of columns, knowing once the highest chunk loaded over each.
pub struct Land<'a> {
    pub chunks: &'a ChunkMap,
    tops: HashMap<IVec2, i32>,
    grounds: HashMap<IVec2, Option<Ground>>,
}

impl<'a> Land<'a> {
    pub fn new(chunks: &'a ChunkMap) -> Self {
        let mut tops: HashMap<IVec2, i32> = HashMap::default();
        for at in chunks.chunk_positions() {
            let top = tops.entry(at.xz()).or_insert(at.y);
            *top = (*top).max(at.y);
        }
        Self {
            chunks,
            tops,
            grounds: HashMap::default(),
        }
    }

    /// The ground of the column `at`, the bed under its water; none where it is not loaded.
    pub fn ground(&mut self, at: IVec2) -> Option<Ground> {
        if let Some(known) = self.grounds.get(&at) {
            return *known;
        }
        let ground = self.read(at);
        self.grounds.insert(at, ground);
        ground
    }

    fn read(&self, at: IVec2) -> Option<Ground> {
        let chunk = IVec2::new(at.x.div_euclid(CHUNK_SIZE), at.y.div_euclid(CHUNK_SIZE));
        let highest = *self.tops.get(&chunk)?;
        let found = column(
            self.chunks,
            at.x,
            at.y,
            (highest + 1) * CHUNK_SIZE - 1,
            true,
        )?;
        let mut y = found.ground;
        let mut water = None;
        // under water, the bed
        loop {
            let cell = IVec3::new(at.x, y, at.y);
            let block = *self.chunks.get_block(cell)?;
            if is_liquid(block.id) || stands_on_ground(&block) {
                water.get_or_insert(found.ground);
                y -= 1;
                continue;
            }
            return Some(Ground {
                y,
                block,
                water,
                top: found.top,
            });
        }
    }

    /// Whether nothing but plants and trees stands on the ground `ground` of the column `at`:
    /// no torch, no fence, nothing a player put there.
    pub fn bare(&self, at: IVec2, ground: &Ground) -> bool {
        (ground.y + 1..=ground.top).all(|y| {
            self.chunks
                .get_block(IVec3::new(at.x, y, at.y))
                .is_none_or(|block| {
                    is_plant(block.id)
                        || is_wood(block.id)
                        || is_crown(block.id)
                        || is_liquid(block.id)
                })
        })
    }
}

/// An edit drawn over the world: what each cell holds once it is done.
pub struct Draft<'a> {
    pub chunks: &'a ChunkMap,
    pub edit: CellEdit,
}

impl<'a> Draft<'a> {
    pub fn new(chunks: &'a ChunkMap) -> Self {
        Self {
            chunks,
            edit: CellEdit::default(),
        }
    }

    /// What the cell `at` holds once the edit is done.
    pub fn there(&self, at: IVec3) -> Option<BlockData> {
        match self.edit.at(at) {
            Some(laid) => laid,
            None => self.chunks.get_block(at).copied(),
        }
    }

    /// Puts `block` at `at`, unless it is there already.
    pub fn put(&mut self, at: IVec3, block: Option<BlockData>) {
        if self.edit.at(at).is_some() || self.chunks.get_block(at).copied() != block {
            self.edit.put(at, block);
        }
    }

    /// The edit, unless it is too large.
    pub fn finish(self) -> Result<CellEdit, String> {
        let mut edit = self.edit;
        if edit.len() as u64 > MAX_EDIT_CELLS {
            return Err(format!(
                "{} cells: an edit puts at most {MAX_EDIT_CELLS}; work on a smaller zone",
                edit.len()
            ));
        }
        edit.complete();
        Ok(edit)
    }
}

/// The blocks of the tree whose trunk rises from `base`: its wood joined to the trunk, and the
/// crown within reach of that wood. None where no wood stands at `base`.
pub fn tree_at(chunks: &ChunkMap, base: IVec3) -> Option<Vec<(IVec3, BlockData)>> {
    let block = chunks.get_block(base)?;
    if !is_wood(block.id) {
        return None;
    }
    let near = |at: IVec3| {
        (at.x - base.x).abs() <= TREE_REACH && (at.z - base.z).abs() <= TREE_REACH && at.y >= base.y
    };
    let mut wood = vec![base];
    let mut seen: HashSet<IVec3> = HashSet::from_iter([base]);
    let mut index = 0;
    while index < wood.len() && wood.len() < TREE_CELLS {
        let at = wood[index];
        index += 1;
        for step in neighbours() {
            let next = at + step;
            if near(next)
                && chunks
                    .get_block(next)
                    .is_some_and(|block| is_wood(block.id))
                && seen.insert(next)
            {
                wood.push(next);
            }
        }
    }
    let mut crown = Vec::new();
    let mut frontier = wood.clone();
    while let Some(at) = frontier.pop() {
        if crown.len() + wood.len() >= TREE_CELLS {
            break;
        }
        for step in neighbours() {
            let next = at + step;
            // a crown hangs a few cells around its wood
            let close = wood
                .iter()
                .any(|log| (*log - next).abs().max_element() <= 3);
            if near(next.with_y(next.y.max(base.y)))
                && close
                && chunks
                    .get_block(next)
                    .is_some_and(|block| is_crown(block.id))
                && seen.insert(next)
            {
                crown.push(next);
                frontier.push(next);
            }
        }
    }
    Some(
        wood.into_iter()
            .chain(crown)
            .filter_map(|at| Some((at, *chunks.get_block(at)?)))
            .collect(),
    )
}

/// The 26 cells around a cell.
fn neighbours() -> impl Iterator<Item = IVec3> {
    (-1..=1)
        .flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z))))
        .filter(|step| *step != IVec3::ZERO)
}

/// Moves the tree `tree` by `dy` in `draft`, or takes it away when `dy` is none: none of it is
/// left in the air. A cell it would take from the ground is left out.
pub fn move_tree(draft: &mut Draft, tree: &[(IVec3, BlockData)], dy: Option<i32>) {
    for (at, block) in tree {
        if draft.there(*at) == Some(*block) {
            draft.put(*at, None);
        }
    }
    let Some(dy) = dy else {
        return;
    };
    for (at, block) in tree {
        let to = *at + IVec3::Y * dy;
        let free = draft
            .there(to)
            .is_none_or(|there| is_plant(there.id) || is_crown(there.id) || is_liquid(there.id));
        if free {
            draft.put(to, Some(*block));
        }
    }
}

/// Moves the ground of the column `at` from `ground` to the height `to`, with `surface` on top
/// (that of the ground by default): what fills it is the block under the surface, a dug cell
/// under water takes water, and the plant that stood on it follows. Trees are moved apart
/// (`move_tree`).
pub fn reshape(
    draft: &mut Draft,
    nature: &Nature,
    at: IVec2,
    ground: &Ground,
    to: i32,
    surface: Option<BlockData>,
) {
    let cell = |y: i32| IVec3::new(at.x, y, at.y);
    let top = surface.unwrap_or(ground.block);
    let under = draft
        .chunks
        .get_block(cell(ground.y - 1))
        .copied()
        .filter(|block| nature.is_ground(block.id))
        .unwrap_or(ground.block);
    let plant = draft
        .chunks
        .get_block(cell(ground.y + 1))
        .copied()
        .filter(|block| is_plant(block.id));
    if to > ground.y {
        for y in ground.y..to {
            draft.put(cell(y), Some(under));
        }
    } else if to < ground.y {
        for y in to + 1..=ground.y {
            let filled = ground.water.is_some_and(|water| y <= water);
            draft.put(cell(y), filled.then(water));
        }
    }
    draft.put(cell(to), Some(top));
    if let Some(plant) = plant.filter(|_| to != ground.y) {
        if draft.there(cell(ground.y + 1)) == Some(plant) {
            draft.put(cell(ground.y + 1), None);
        }
        if draft.there(cell(to + 1)).is_none() {
            draft.put(cell(to + 1), Some(plant));
        }
    }
}
