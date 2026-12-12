//! World edit: the operators' tools that change a box of the world at once (fill it, hollow
//! it, replace a block in it, copy and paste it, stack it), and take an edit back. The client's
//! Architect mode draws the boxes (`client::world_edit`), the chat commands `/fill`, `/undo` and
//! `/redo` type them, and the server checks and applies them a few chunks a tick
//! (`server::world_edit`), keeping what each one changed for `/undo`.
//!
//! This module holds what both sides agree on: the box, the shapes drawn in it, the blocks put
//! there, which cells may change, and the messages of the feature `rustcraft:world_edit`.
//!
//! A blueprint is a box of blocks the player keeps in a file of its own, the text of a saved map
//! (`server::world::saved_map`): the server writes it from the world (`SaveBlueprint`) and reads
//! it into the clipboard (`LoadBlueprint`), the client keeps it in the game folder, so that it
//! goes from one world to another.

use bevy::math::{I64Vec3, IVec3};
use serde::{Deserialize, Serialize};

use crate::features::FeatureCodec;
use crate::world::decor::{bed_head_step, BED_HEAD};
use crate::world::{BlockData, BlockDirection, BlockId};

pub const WORLD_EDIT_FEATURE: &str = "rustcraft:world_edit";

/// The most cells one edit may go through: a box of 128 blocks on each side, as much as a saved
/// map holds (`server::world::saved_map::MAP_CELLS`), so that what is copied can be pasted.
pub const MAX_EDIT_CELLS: u64 = 1 << 21;
/// The most copies `EditOrder::Stack` makes.
pub const MAX_STACK: u16 = 64;
/// The most blocks a material mixes.
pub const MAX_MATERIAL_BLOCKS: usize = 9;
/// The most bytes of a blueprint's text: more than the text of the most varied box of
/// `MAX_EDIT_CELLS` cells.
pub const MAX_BLUEPRINT_BYTES: usize = 32 << 20;
/// The most characters of a blueprint's name.
pub const BLUEPRINT_NAME_CHARS: usize = 48;
/// The most bytes of the text of a blueprint in one message: a client's messages are of 1 MiB at
/// most (`MAX_CLIENT_MESSAGE_SIZE`), so a larger blueprint is sent in parts.
pub const BLUEPRINT_PART_BYTES: usize = 512 << 10;
const _: () = assert!(BLUEPRINT_PART_BYTES * 2 <= crate::MAX_CLIENT_MESSAGE_SIZE);

/// A box of cells, both corners included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditBox {
    pub min: IVec3,
    pub max: IVec3,
}

impl EditBox {
    /// The box between two corners, in any order.
    pub fn new(a: IVec3, b: IVec3) -> Self {
        Self {
            min: a.min(b),
            max: a.max(b),
        }
    }

    /// Its size in blocks, at least 1 on each axis.
    pub fn size(&self) -> IVec3 {
        self.max.saturating_sub(self.min).saturating_add(IVec3::ONE)
    }

    /// How many cells it holds.
    pub fn volume(&self) -> u64 {
        let size = self.max.as_i64vec3() - self.min.as_i64vec3() + I64Vec3::ONE;
        size.to_array().into_iter().fold(1, |cells: u64, side| {
            cells.saturating_mul(side.unsigned_abs())
        })
    }

    pub fn contains(&self, at: IVec3) -> bool {
        at.cmpge(self.min).all() && at.cmple(self.max).all()
    }

    /// The box moved by `offset`.
    pub fn moved(&self, offset: IVec3) -> Self {
        Self {
            min: self.min + offset,
            max: self.max + offset,
        }
    }

    /// The box with its side facing `normal` (a unit step) pushed out by `by` blocks, or pulled
    /// in when `by` is negative, never thinner than one block.
    pub fn pushed(&self, normal: IVec3, by: i32) -> Self {
        let mut pushed = *self;
        for axis in 0..3 {
            match normal[axis].signum() {
                1 => pushed.max[axis] = (self.max[axis] + by).max(self.min[axis]),
                -1 => pushed.min[axis] = (self.min[axis] - by).min(self.max[axis]),
                _ => {}
            }
        }
        pushed
    }
}

/// The shape drawn in a box, touching its sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Shape {
    /// The whole box.
    #[default]
    Cuboid,
    /// A cylinder standing upright, its ellipse touching the four sides.
    Cylinder,
    /// An ellipsoid touching the six sides: a sphere in a cube.
    Sphere,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Shape::Cuboid, Shape::Cylinder, Shape::Sphere];
    /// Their names in the chat commands, in the order of `ALL`.
    pub const NAMES: [&'static str; 3] = ["cuboid", "cylinder", "sphere"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .position(|known| *known == name)
            .map(|at| Self::ALL[at])
    }

    /// The next one, after the last the first.
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Whether the cell `at` lies in the shape drawn in `area`: its centre within it.
    pub fn holds(self, area: &EditBox, at: IVec3) -> bool {
        if !area.contains(at) {
            return false;
        }
        // From the centre of the box, in halves of its size: within 1 on each axis
        let size = area.size().as_vec3();
        let centre = (area.min.as_vec3() + area.max.as_vec3() + 1.0) / 2.0;
        let from = (at.as_vec3() + 0.5 - centre) / (size / 2.0);
        match self {
            Shape::Cuboid => true,
            Shape::Cylinder => from.x * from.x + from.z * from.z <= 1.0,
            Shape::Sphere => from.length_squared() <= 1.0,
        }
    }
}

/// Which cells of a shape are filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Fill {
    /// All of them.
    #[default]
    Solid,
    /// Those of its skin, a cell thick, closed on every side: a room, a dome, a tank.
    Hollow,
    /// Those of its sides, open on top and below: the walls of a room, a tower, a well.
    Walls,
    /// Those of its edges: the frame of a box, the rims of a cylinder.
    Outline,
}

impl Fill {
    pub const ALL: [Fill; 4] = [Fill::Solid, Fill::Hollow, Fill::Walls, Fill::Outline];
    /// Their names in the chat commands, in the order of `ALL`.
    pub const NAMES: [&'static str; 4] = ["solid", "hollow", "walls", "outline"];

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .position(|known| *known == name)
            .map(|at| Self::ALL[at])
    }

    /// The next one, after the last the first.
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

/// Whether the cell `at` is one that `fill` fills of `shape` drawn in `area`. A cell of the skin
/// has a neighbour out of the shape: on any side for `Hollow`, beside it for `Walls`, on two
/// axes for `Outline`.
pub fn is_filled(shape: Shape, fill: Fill, area: &EditBox, at: IVec3) -> bool {
    fills(fill, |at| shape.holds(area, at), at)
}

/// Whether the cell `at` is one that `fill` fills of the shape whose cells `holds` tells, as
/// `is_filled`.
pub fn fills(fill: Fill, holds: impl Fn(IVec3) -> bool, at: IVec3) -> bool {
    if !holds(at) {
        return false;
    }
    if fill == Fill::Solid {
        return true;
    }
    let open = |step: IVec3| !holds(at + step) || !holds(at - step);
    let [x, y, z] = [IVec3::X, IVec3::Y, IVec3::Z].map(open);
    match fill {
        Fill::Solid => true,
        Fill::Hollow => x || y || z,
        Fill::Walls => x || z,
        Fill::Outline => usize::from(x) + usize::from(y) + usize::from(z) >= 2,
    }
}

/// The cells of `area` that `fill` fills of `shape`, in the order of x, then y, then z.
pub fn filled_cells(shape: Shape, fill: Fill, area: &EditBox) -> impl Iterator<Item = IVec3> + '_ {
    (area.min.x..=area.max.x)
        .flat_map(move |x| {
            (area.min.y..=area.max.y)
                .flat_map(move |y| (area.min.z..=area.max.z).map(move |z| IVec3::new(x, y, z)))
        })
        .filter(move |&at| is_filled(shape, fill, area, at))
}

/// The blocks an edit puts: one, or a mix of a few, each cell taking one of them by its place,
/// the same cell always the same block, so that the client foresees it and an undone edit
/// done again lays it the same. None is air.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Material(pub Vec<BlockData>);

impl Material {
    pub fn air() -> Self {
        Self(Vec::new())
    }

    pub fn block(block: BlockData) -> Self {
        Self(vec![block])
    }

    pub fn is_air(&self) -> bool {
        self.0.is_empty()
    }

    /// The block it puts at `at`, None for air.
    pub fn at(&self, at: IVec3) -> Option<BlockData> {
        match self.0.len() {
            0 => None,
            1 => Some(self.0[0]),
            n => Some(self.0[(cell_hash(at) % n as u64) as usize]),
        }
    }
}

/// A hash of a cell, the same on every machine.
fn cell_hash(at: IVec3) -> u64 {
    let mut hash = (at.x as u32 as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((at.y as u32 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F))
        .wrapping_add((at.z as u32 as u64).wrapping_mul(0x1656_67B1_9E37_79F9));
    hash ^= hash >> 31;
    hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash ^ (hash >> 29)
}

/// Which of the cells of a shape an edit may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Mask {
    /// Every one.
    #[default]
    All,
    /// The empty ones (air, or a block that gives way, as grass does to a placed block):
    /// what stands stays.
    Empty,
    /// Those that hold a block: what is built takes the new blocks, the air around stays air.
    Blocks,
    /// Those that hold this block, whichever way it is turned: it is replaced.
    Only(BlockId),
}

impl Mask {
    /// The names in the chat commands of those that take no block: `All`, `Empty` and `Blocks`.
    pub const NAMES: [&'static str; 3] = ["all", "empty", "blocks"];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "all" => Some(Mask::All),
            "empty" => Some(Mask::Empty),
            "blocks" => Some(Mask::Blocks),
            _ => None,
        }
    }

    /// Whether a cell that holds `here` may change.
    pub fn allows(self, here: Option<&BlockData>) -> bool {
        match self {
            Mask::All => true,
            Mask::Empty => here.is_none_or(|block| block.id.is_replaceable()),
            Mask::Blocks => here.is_some(),
            Mask::Only(id) => here.is_some_and(|block| block.id == id),
        }
    }
}

/// What the client, or a chat command, asks of the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EditOrder {
    /// Puts `material` in the cells of `area` that `fill` fills of `shape` and `mask` allows.
    Fill {
        area: EditBox,
        shape: Shape,
        fill: Fill,
        material: Material,
        mask: Mask,
    },
    /// Copies the blocks of `area` into the author's clipboard, and empties it when `cut`.
    Copy { area: EditBox, cut: bool },
    /// Puts the clipboard with its lowest corner at `at`, turned `turns` quarters clockwise seen
    /// from above; its air leaves what is there when `skip_air`.
    Paste {
        at: IVec3,
        turns: u8,
        skip_air: bool,
    },
    /// Repeats the blocks of `area` `count` times beside it toward `step` (a unit step): a
    /// wall made longer, a tower higher, a row of pillars.
    Stack {
        area: EditBox,
        step: IVec3,
        count: u16,
    },
    /// Takes back the last edit of the author.
    Undo,
    /// Does again the last edit taken back.
    Redo,
    /// Writes the blocks of `area` as a blueprint named `name`, sent back to be kept
    /// (`EditNews::Blueprint`); the clipboard stays as it is.
    SaveBlueprint { name: String, area: EditBox },
    /// Puts the blueprint `name` in the author's clipboard (`EditNews::BlueprintLoaded`): `text`
    /// is the `part`-th of the `parts` parts of its file's text, in order (`blueprint_parts`).
    LoadBlueprint {
        name: String,
        part: u16,
        parts: u16,
        text: String,
    },
}

/// What an edit was, for the words of its outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditKind {
    Fill,
    Clear,
    Replace,
    Copy,
    Cut,
    Paste,
    Stack,
    Undo,
    Redo,
}

/// Why an order was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditRefusal {
    /// The author is no operator.
    NotOperator,
    /// The box holds more cells than `MAX_EDIT_CELLS`.
    TooLarge {
        cells: u64,
    },
    /// Part of the box lies where the world is not loaded, or beyond its end.
    NotLoaded,
    /// A block the edit would put is not one of the content, or stands two cells tall.
    WrongBlock,
    NothingToUndo,
    NothingToRedo,
    EmptyClipboard,
    /// Too many orders are waiting for the author's edits under way.
    Busy,
    /// A stack of no copy, too many, or toward no axis.
    WrongStack,
    /// A blueprint that is no saved map, or holds more than `MAX_BLUEPRINT_BYTES` or
    /// `MAX_EDIT_CELLS`.
    BadBlueprint,
}

/// What the server tells the client of its edits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EditNews {
    /// Whether the player may edit the world: an operator. Sent when it joins and when it
    /// changes.
    Access(bool),
    /// An edit under way over several ticks: `done` of its `total` cells gone through.
    Working {
        done: u64,
        total: u64,
    },
    /// An edit done: the blocks it changed, and the edits that may now be undone and redone.
    Done {
        kind: EditKind,
        changed: u64,
        undo: u16,
        redo: u16,
    },
    /// What the clipboard holds now: a box of this size.
    Clipboard {
        size: IVec3,
    },
    /// The blueprint `name` written from the world, to keep: the text of its file.
    Blueprint {
        name: String,
        text: String,
    },
    /// The blueprint `name` is the clipboard now, a box of `size`; its cells of the blocks
    /// named in `missing`, which this world does not have, are air.
    BlueprintLoaded {
        name: String,
        size: IVec3,
        missing: Vec<String>,
    },
    Refused(EditRefusal),
}

impl FeatureCodec for EditOrder {
    const FEATURE: &'static str = WORLD_EDIT_FEATURE;
}

impl FeatureCodec for EditNews {
    const FEATURE: &'static str = WORLD_EDIT_FEATURE;
}

/// The block an edit puts for `id` from the hand, facing as a block placed by a player
/// looking `facing` would.
pub fn block_facing(id: BlockId, facing: BlockDirection) -> BlockData {
    BlockData::new(id, facing)
}

/// Whether `name` may name a blueprint, its file being `<name>.ron`: 1 to
/// `BLUEPRINT_NAME_CHARS` letters (of any language), digits, spaces, `-`, `_` and apostrophes,
/// with no space at either end.
pub fn is_blueprint_name(name: &str) -> bool {
    let chars = name.chars().count();
    (1..=BLUEPRINT_NAME_CHARS).contains(&chars)
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\'' | '’'))
}

/// The orders that load the blueprint `name` whose file says `text`: its text in parts of at
/// most `BLUEPRINT_PART_BYTES`, cut between characters.
pub fn blueprint_parts(name: &str, text: &str) -> Vec<EditOrder> {
    let mut pieces = Vec::new();
    let mut rest = text;
    loop {
        let mut end = rest.len().min(BLUEPRINT_PART_BYTES);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (piece, after) = rest.split_at(end);
        pieces.push(piece);
        rest = after;
        if rest.is_empty() {
            break;
        }
    }
    let parts = pieces.len() as u16;
    pieces
        .into_iter()
        .enumerate()
        .map(|(part, piece)| EditOrder::LoadBlueprint {
            name: name.to_string(),
            part: part as u16,
            parts,
            text: piece.to_string(),
        })
        .collect()
}

/// Whether an edit may put `block`: a block of the content.
pub fn may_put(block: &BlockData) -> bool {
    block.id.name().is_some()
}

/// The other half of `block` laid at `at`, where `block` is the first half of a thing of two
/// cells, and its cell: the top of a door, the head of a bed, the right of a wide canvas. What a
/// player's hand lays with it (`players::blocks`).
pub fn other_half(at: IVec3, block: &BlockData) -> Option<(IVec3, BlockData)> {
    if let Some(top) = block.id.door_top() {
        return Some((at + IVec3::Y, BlockData { id: top, ..*block }));
    }
    if block.id.is_bedroll() && block.level & BED_HEAD == 0 {
        let head = BlockData {
            level: block.level | BED_HEAD,
            ..*block
        };
        return Some((at + bed_head_step(block.direction), head));
    }
    let (right, step) = block.id.other_painting_half(block.direction)?;
    Some((at + step, BlockData::new(right, block.direction)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(shape: Shape, fill: Fill, area: &EditBox) -> Vec<IVec3> {
        filled_cells(shape, fill, area).collect()
    }

    #[test]
    fn a_box_is_the_same_from_either_pair_of_corners_and_counts_its_cells() {
        let a = EditBox::new(IVec3::new(3, -2, 7), IVec3::new(-1, 4, 7));
        let b = EditBox::new(IVec3::new(-1, 4, 7), IVec3::new(3, -2, 7));
        assert_eq!(a, b);
        assert_eq!(a.size(), IVec3::new(5, 7, 1));
        assert_eq!(a.volume(), 5 * 7);
        assert!(a.contains(IVec3::new(0, 0, 7)) && !a.contains(IVec3::new(0, 0, 8)));
    }

    #[test]
    fn a_side_pushed_or_pulled_moves_alone_and_never_turns_the_box_inside_out() {
        let area = EditBox::new(IVec3::ZERO, IVec3::new(4, 4, 4));
        assert_eq!(area.pushed(IVec3::X, 2).max.x, 6);
        assert_eq!(area.pushed(IVec3::X, 2).min, area.min);
        assert_eq!(area.pushed(IVec3::NEG_Y, 3).min.y, -3);
        let pulled = area.pushed(IVec3::Z, -100);
        assert_eq!((pulled.min.z, pulled.max.z), (0, 0));
        let pulled = area.pushed(IVec3::NEG_Z, -100);
        assert_eq!((pulled.min.z, pulled.max.z), (4, 4));
    }

    #[test]
    fn a_solid_cuboid_fills_every_cell_and_its_hollow_leaves_the_inside_empty() {
        let area = EditBox::new(IVec3::ZERO, IVec3::new(4, 3, 5));
        assert_eq!(
            cells(Shape::Cuboid, Fill::Solid, &area).len() as u64,
            area.volume()
        );
        let hollow = cells(Shape::Cuboid, Fill::Hollow, &area);
        let inside = EditBox::new(IVec3::ONE, area.max - IVec3::ONE);
        assert_eq!(hollow.len() as u64, area.volume() - inside.volume());
        assert!(hollow.iter().all(|&at| !inside.contains(at)));
    }

    #[test]
    fn walls_leave_floor_and_ceiling_open_and_outline_keeps_only_the_edges() {
        let area = EditBox::new(IVec3::ZERO, IVec3::new(4, 3, 4));
        let walls = cells(Shape::Cuboid, Fill::Walls, &area);
        // a cell in the middle of the floor is not a wall, every corner column is
        assert!(!walls.contains(&IVec3::new(2, 0, 2)));
        assert!((0..=3).all(|y| walls.contains(&IVec3::new(0, y, 0))));
        let outline = cells(Shape::Cuboid, Fill::Outline, &area);
        // the middle of a face is not an edge, the cells of an edge are
        assert!(!outline.contains(&IVec3::new(2, 1, 0)));
        assert!(outline.contains(&IVec3::new(2, 0, 0)));
        assert!(outline.contains(&IVec3::new(0, 2, 0)));
        let size = area.size();
        let edges = 4 * (size.x + size.y + size.z) - 16;
        assert_eq!(outline.len() as i32, edges);
    }

    #[test]
    fn round_shapes_lie_within_the_box_are_symmetric_and_hold_its_centre() {
        let area = EditBox::new(IVec3::new(-3, 10, 5), IVec3::new(5, 18, 17));
        let centre = area.min + area.size() / 2;
        for shape in [Shape::Cylinder, Shape::Sphere] {
            let all = cells(shape, Fill::Solid, &area);
            assert!(all.contains(&centre), "{shape:?}");
            assert!(
                (all.len() as u64) < area.volume(),
                "{shape:?} cuts its corners"
            );
            for &at in &all {
                assert!(area.contains(at));
                // mirrored through the centre of the box, a cell stays in the shape
                let mirrored = area.min + area.max - at;
                assert!(shape.holds(&area, mirrored), "{shape:?} {at}");
            }
            // its skin is part of it, and thinner than it
            let skin = cells(shape, Fill::Hollow, &area);
            assert!(skin.iter().all(|at| all.contains(at)));
            assert!(skin.len() < all.len() && !skin.contains(&centre));
        }
        // a cylinder reaches the floor and the ceiling of its box, a sphere touches them only
        let cylinder = cells(Shape::Cylinder, Fill::Solid, &area);
        let sphere = cells(Shape::Sphere, Fill::Solid, &area);
        let on = |cells: &[IVec3], y: i32| cells.iter().filter(|at| at.y == y).count();
        assert_eq!(on(&cylinder, area.min.y), on(&cylinder, centre.y));
        assert!(on(&sphere, area.min.y) < on(&sphere, centre.y));
    }

    #[test]
    fn a_thin_box_is_filled_whatever_its_shape() {
        for area in [
            EditBox::new(IVec3::ZERO, IVec3::ZERO),
            EditBox::new(IVec3::ZERO, IVec3::new(0, 0, 9)),
            EditBox::new(IVec3::ZERO, IVec3::new(1, 0, 1)),
        ] {
            for shape in Shape::ALL {
                for fill in Fill::ALL {
                    assert!(
                        !cells(shape, fill, &area).is_empty(),
                        "{shape:?} {fill:?} {area:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_mixed_material_puts_each_of_its_blocks_and_the_same_one_at_a_cell_each_time() {
        let blocks: Vec<BlockData> = BlockId::all()
            .take(3)
            .map(|id| BlockData::new(id, BlockDirection::Front))
            .collect();
        let material = Material(blocks.clone());
        let area = EditBox::new(IVec3::ZERO, IVec3::splat(7));
        let laid: Vec<_> = filled_cells(Shape::Cuboid, Fill::Solid, &area)
            .map(|at| material.at(at))
            .collect();
        for block in &blocks {
            assert!(laid.contains(&Some(*block)));
        }
        let again: Vec<_> = filled_cells(Shape::Cuboid, Fill::Solid, &area)
            .map(|at| material.at(at))
            .collect();
        assert_eq!(laid, again);
        assert_eq!(Material::air().at(IVec3::ONE), None);
    }

    #[test]
    fn the_names_of_the_shapes_and_fills_are_read_back() {
        for shape in Shape::ALL {
            assert_eq!(Shape::from_name(shape.name()), Some(shape));
        }
        for fill in Fill::ALL {
            assert_eq!(Fill::from_name(fill.name()), Some(fill));
        }
        assert_eq!(Shape::Sphere.next(), Shape::Cuboid);
        assert_eq!(Fill::Outline.next(), Fill::Solid);
    }

    #[test]
    fn the_orders_and_the_news_travel_whole() {
        let order = EditOrder::Fill {
            area: EditBox::new(IVec3::ZERO, IVec3::splat(3)),
            shape: Shape::Sphere,
            fill: Fill::Hollow,
            material: Material::air(),
            mask: Mask::Blocks,
        };
        let msg = order.encode().unwrap();
        assert_eq!(EditOrder::decode(&msg).unwrap(), order);
        let news = EditNews::Done {
            kind: EditKind::Paste,
            changed: 12,
            undo: 3,
            redo: 0,
        };
        assert_eq!(EditNews::decode(&news.encode().unwrap()).unwrap(), news);
    }

    #[test]
    fn a_blueprint_name_is_a_plain_file_name_in_any_language() {
        for name in ["Tour de garde", "église_2", "l'arène-nord", "l’île", "城"] {
            assert!(is_blueprint_name(name), "{name}");
        }
        let long = "a".repeat(BLUEPRINT_NAME_CHARS + 1);
        for name in [
            "", " tour", "tour ", "../tour", "a/b", "a\\b", "tour.ron", "a:b", &long,
        ] {
            assert!(!is_blueprint_name(name), "{name}");
        }
        // counted in characters, not in bytes
        assert!(is_blueprint_name(&"é".repeat(BLUEPRINT_NAME_CHARS)));
    }

    #[test]
    fn a_blueprint_goes_in_parts_that_fit_a_message_and_join_back_whole() {
        // characters of 1, 2 and 3 bytes, so that a cut falls inside one
        let text: String = "aé€".repeat(BLUEPRINT_PART_BYTES / 2);
        let orders = blueprint_parts("Tour", &text);
        assert!(orders.len() > 1);
        let mut joined = String::new();
        for (index, order) in orders.iter().enumerate() {
            let EditOrder::LoadBlueprint {
                name,
                part,
                parts,
                text,
            } = order
            else {
                panic!("not a part of a blueprint");
            };
            assert_eq!((name.as_str(), usize::from(*part)), ("Tour", index));
            assert_eq!(usize::from(*parts), orders.len());
            assert!(text.len() <= BLUEPRINT_PART_BYTES);
            assert!(order.encode().unwrap().payload.len() < crate::MAX_CLIENT_MESSAGE_SIZE);
            joined.push_str(text);
        }
        assert_eq!(joined, text);
        assert_eq!(blueprint_parts("Tour", "()").len(), 1);
    }
}
