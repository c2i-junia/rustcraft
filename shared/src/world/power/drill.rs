//! The drill (`docs/rfcs/electricity.md`, "Using"): it digs the 3×3 column under it, a layer at a
//! time from the top, the cells of a layer in a fixed order (`RING`) and its centre last, where it
//! lays drill pipe before it goes down. Its layer is found from its pipe: the first under it whose
//! centre is not drill pipe (`layer`), which `PowerCell::depth` only caches, so that a pipe broken
//! is laid again. It digs no more than a blast may, and no cell of a layer before it may dig them
//! all: it stops, saying why, at a liquid, at a block that holds something, at a block no blast
//! breaks, in a mod's blast shield or a portal, at a chunk not loaded and at the floor of the
//! world. It leaves the pipe of another drill beside it standing. What it digs goes into the
//! container above it, else beside it (`OUTPUTS`), at once (`deliver`); it stops while they are
//! all full.

use bevy::math::IVec3;

use super::specs::{PowerProps, DRILL_KJ_PER_HARDNESS, MJ_PER_KJ};
use super::PowerStatus;
use crate::world::{
    global_block_to_chunk_pos, logistics, BlockData, BlockId, BlockTransparency, ChunkMap,
    ItemStack,
};

/// The cells of a layer around its centre, in the order a drill digs them: from the north,
/// clockwise. The centre comes after them.
pub const RING: [IVec3; 8] = [
    IVec3::new(0, 0, -1),
    IVec3::new(1, 0, -1),
    IVec3::new(1, 0, 0),
    IVec3::new(1, 0, 1),
    IVec3::new(0, 0, 1),
    IVec3::new(-1, 0, 1),
    IVec3::new(-1, 0, 0),
    IVec3::new(-1, 0, -1),
];

/// Where a drill puts what it digs, in order: into the container above it, then into those
/// north, east, south and west of it.
pub const OUTPUTS: [IVec3; 5] = [IVec3::Y, IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

/// A block the drill at `drill` dug at `at`, and what of its drops none of the drill's outputs
/// took (`deliver`): the server drops it on top of the drill.
#[derive(Debug, Clone, PartialEq)]
pub struct Dug {
    pub drill: IVec3,
    pub at: IVec3,
    pub block: BlockData,
    pub left: Vec<ItemStack>,
}

fn is_pipe(world: &ChunkMap, pos: IVec3) -> bool {
    world
        .get_block(pos)
        .is_some_and(|block| block.id == BlockId::DrillPipe)
}

/// Whether drill pipe hangs from nothing under `pos`, where its drill may have stood: pipe under
/// it, and no drill on top of it, past the gaps broken in it. Up from `pos` over air and pipe, the
/// first other block is the drill or not. A walk that leaves the chunks loaded first met pipe, and
/// the drill may stand beyond: the pipe is kept; or met none, and the top of the pipe is under
/// `pos`, where no drill stands.
pub fn pipe_hangs_under(world: &ChunkMap, pos: IVec3) -> bool {
    if !is_pipe(world, pos - IVec3::Y) {
        return false;
    }
    let mut met_pipe = false;
    let mut at = pos;
    while world.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
        match world.get_block(at).map(|block| block.id) {
            None => {}
            Some(BlockId::DrillPipe) => met_pipe = true,
            Some(id) => return id != BlockId::Drill,
        }
        at.y += 1;
    }
    !met_pipe
}

/// The layer the drill at `drill` digs: the first under it whose centre is not drill pipe, and
/// one under the floor of the world once its pipe reaches it.
pub fn layer(world: &ChunkMap, drill: IVec3) -> i32 {
    let floor = world.floor();
    let mut y = drill.y - 1;
    while y >= floor && is_pipe(world, IVec3::new(drill.x, y, drill.z)) {
        y -= 1;
    }
    y
}

/// `layer`, looked at first `depth` layers under the drill's first, where it was last
/// (`PowerCell::depth`): the pipe is walked down only when that is not the layer any more.
pub fn layer_from(world: &ChunkMap, drill: IVec3, depth: u16) -> i32 {
    let y = drill.y - 1 - i32::from(depth);
    let pipe = |y: i32| is_pipe(world, IVec3::new(drill.x, y, drill.z));
    if !pipe(y) && (depth == 0 || pipe(y + 1)) {
        y
    } else {
        layer(world, drill)
    }
}

/// The `PowerCell::depth` of a drill at `drill` digging the layer `y`.
pub fn depth_of(drill: IVec3, y: i32) -> u16 {
    u16::try_from(drill.y - 1 - y).unwrap_or(u16::MAX)
}

/// Whether a box of `shields`, `(min, max)` with both corners in, holds `cell`.
fn shielded(shields: &[(IVec3, IVec3)], cell: IVec3) -> bool {
    shields
        .iter()
        .any(|&(min, max)| cell.cmpge(min).all() && cell.cmple(max).all())
}

/// The cells of the layer `y` of the drill at `drill` that a portal of `world` stands on or
/// opens onto: the portals are looked at once for the 9 cells.
fn portal_cells(world: &ChunkMap, drill: IVec3, y: i32) -> Vec<IVec3> {
    world
        .portals()
        .iter()
        .flat_map(|portal| portal.cells().chain(portal.front_cells()))
        .filter(|cell| {
            cell.y == y && (cell.x - drill.x).abs() <= 1 && (cell.z - drill.z).abs() <= 1
        })
        .collect()
}

/// What a drill finds at `cell`: the block to dig, none for air; or why it may not dig there.
/// `portals` are the cells of its layer a portal holds (`portal_cells`).
fn diggable(
    world: &ChunkMap,
    cell: IVec3,
    shields: &[(IVec3, IVec3)],
    portals: &[IVec3],
) -> Result<Option<BlockData>, PowerStatus> {
    // what a chunk not loaded holds is not known: it waits
    if !world.is_chunk_loaded(global_block_to_chunk_pos(&cell)) {
        return Err(PowerStatus::Idle);
    }
    if shielded(shields, cell) || portals.contains(&cell) {
        return Err(PowerStatus::Shielded);
    }
    // the pipe of another drill beside it is passed over as air: that drill would lay it again
    let Some(block) = world
        .get_block(cell)
        .copied()
        .filter(|b| b.id != BlockId::DrillPipe)
    else {
        return Ok(None);
    };
    let id = block.id;
    if id.get_visibility() == BlockTransparency::Liquid || id.is_submerged() {
        Err(PowerStatus::Flooded)
    } else if id.is_container() || id.holds_furnace() || id.holds_power_cell() {
        Err(PowerStatus::HitContainer)
    } else if id.get_hardness().is_none() || id.blast_resistance().is_none() {
        Err(PowerStatus::Unbreakable)
    } else {
        Ok(Some(block))
    }
}

/// The cell the drill at `drill` digs next (`next_cell_in` its `layer`).
pub fn next_cell(
    world: &ChunkMap,
    drill: IVec3,
    shields: &[(IVec3, IVec3)],
) -> Result<IVec3, PowerStatus> {
    next_cell_in(world, drill, layer(world, drill), shields)
}

/// The cell the drill at `drill` digs next in its layer `y`: the first of `RING` that is not
/// air, else the centre, where it lays its pipe. None, and why, when a cell of the layer may not
/// be dug, whichever: the whole layer, or nothing of it; or when the layer is under the floor of
/// the world. `shields` are the boxes no blast breaks a block in.
pub fn next_cell_in(
    world: &ChunkMap,
    drill: IVec3,
    y: i32,
    shields: &[(IVec3, IVec3)],
) -> Result<IVec3, PowerStatus> {
    if y < world.floor() {
        return Err(PowerStatus::ReachedBottom);
    }
    let centre = IVec3::new(drill.x, y, drill.z);
    let portals = portal_cells(world, drill, y);
    let mut next = None;
    for cell in RING.iter().map(|&step| centre + step).chain([centre]) {
        let block = diggable(world, cell, shields, &portals)?;
        if next.is_none() && (block.is_some() || cell == centre) {
            next = Some(cell);
        }
    }
    Ok(next.unwrap_or(centre))
}

/// What digging `block` costs a drill of `props`: its `cost`, and `DRILL_KJ_PER_HARDNESS` more
/// for each point of the block's hardness.
pub fn cost(props: PowerProps, block: &BlockData) -> u64 {
    let hardness = block.id.get_hardness().unwrap_or(0.0).max(0.0);
    let extra = (f64::from(hardness) * f64::from(DRILL_KJ_PER_HARDNESS) * MJ_PER_KJ as f64).round();
    props.cost.saturating_add(extra as u64)
}

/// Whether the outputs of the drill at `drill` are full for `block`: some container stands
/// there, and something `block` may drop fits in none of them. With no container, what it digs
/// falls on top of it, and it never is.
pub fn outputs_full(world: &ChunkMap, drill: IVec3, block: &BlockData) -> bool {
    let outputs: Vec<IVec3> = OUTPUTS
        .iter()
        .map(|&step| drill + step)
        .filter(|&at| world.get_block(at).is_some_and(|b| b.id.is_container()))
        .collect();
    if outputs.is_empty() {
        return false;
    }
    block
        .id
        .get_drop_table()
        .into_iter()
        .any(|(_, item_id, nb)| {
            let stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb,
            };
            outputs
                .iter()
                .all(|&at| logistics::room(world, at, &stack) < nb)
        })
}

/// Puts what `block`, dug by the drill at `drill`, drops into the drill's outputs, in the order
/// of `OUTPUTS`, at once: a drill digging after it in the same tick finds them as they are.
/// Returns what none of them took.
pub fn deliver(world: &mut ChunkMap, drill: IVec3, block: &BlockData) -> Vec<ItemStack> {
    let mut drops: Vec<_> = block.id.get_drops(1).into_iter().collect();
    drops.sort_by_key(|(item, _)| item.index());
    let mut left_over = Vec::new();
    for (item_id, nb) in drops {
        if nb == 0 {
            continue;
        }
        let mut left = Some(ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        });
        for step in OUTPUTS {
            let Some(rest) = left else {
                break;
            };
            let at = drill + step;
            if world.get_block(at).is_some_and(|b| b.id.is_container()) {
                left = logistics::insert(world, at, rest, false);
            }
        }
        left_over.extend(left);
    }
    left_over
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockDirection, Container, Furnace, ItemId};

    const DRILL: IVec3 = IVec3::new(0, 8, 0);

    /// An empty world whose chunks span -16..16 along each axis, the drill at `DRILL`, and a
    /// layer of dirt under it.
    fn world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(15, 15, 15));
        put(&mut world, DRILL, BlockId::Drill);
        let centre = DRILL - IVec3::Y;
        world.fill_box(
            centre - IVec3::new(1, 0, 1),
            centre + IVec3::new(1, 0, 1),
            BlockId::Dirt,
        );
        world
    }

    fn put(world: &mut ChunkMap, pos: IVec3, id: BlockId) {
        world.set_block(pos, BlockData::new(id, BlockDirection::Front));
        if id.holds_furnace() {
            world.insert_furnace(pos, Furnace::default());
        }
        if id.is_container() {
            world.insert_container(pos, Container::default());
        }
    }

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    #[test]
    fn harder_blocks_cost_a_drill_more() {
        let props = BlockId::Drill.power_props();
        let hardness = |id: BlockId| id.get_hardness().unwrap();
        let (soft, hard) = (BlockId::Dirt, BlockId::Stone);
        assert!(hardness(hard) > hardness(soft));
        assert!(cost(props, &block(hard)) > cost(props, &block(soft)));
        // a block of no hardness costs the drill's own cost, and none costs less
        let soft_as_air = BlockId::all()
            .find(|id| id.get_hardness() == Some(0.0))
            .expect("a block broken at once");
        assert_eq!(cost(props, &block(soft_as_air)), props.cost);
        assert!(cost(props, &block(soft)) > props.cost);
    }

    #[test]
    fn a_drill_digs_its_ring_from_the_north_and_its_centre_last() {
        let mut world = world();
        let centre = DRILL - IVec3::Y;
        assert_eq!(layer(&world, DRILL), centre.y);
        assert_eq!(next_cell(&world, DRILL, &[]), Ok(centre + RING[0]));
        // the cells of air are passed over, and the pipe of another drill beside it, which
        // would lay it again as soon as dug
        world.remove_block(centre + RING[0]);
        put(&mut world, centre + RING[1], BlockId::DrillPipe);
        assert_eq!(next_cell(&world, DRILL, &[]), Ok(centre + RING[2]));
        for step in RING {
            world.remove_block(centre + step);
        }
        assert_eq!(next_cell(&world, DRILL, &[]), Ok(centre));
        // the centre of air: the pipe goes there
        world.remove_block(centre);
        assert_eq!(next_cell(&world, DRILL, &[]), Ok(centre));
        // laid, the next layer down
        put(&mut world, centre, BlockId::DrillPipe);
        assert_eq!(layer(&world, DRILL), centre.y - 1);
        assert_eq!(layer_from(&world, DRILL, 0), centre.y - 1);
        assert_eq!(
            layer_from(&world, DRILL, depth_of(DRILL, centre.y - 1)),
            centre.y - 1
        );
        // a pipe broken is laid again: the walk down the pipe stops at its gap
        put(&mut world, centre - IVec3::Y, BlockId::DrillPipe);
        world.remove_block(centre);
        assert_eq!(layer(&world, DRILL), centre.y);
    }

    #[test]
    fn a_drill_stops_at_water_at_bedrock_at_a_chest_and_in_a_shield() {
        let centre = DRILL - IVec3::Y;
        // the last cell of its layer: nothing of the layer is dug
        let at = centre;
        let flowing = BlockData {
            level: crate::world::liquid::MAX_FLOW_LEVEL / 2,
            ..block(BlockId::Water)
        };
        // a plant of the sea, standing in water; and a block a tool breaks but no blast does
        let submerged = BlockId::all()
            .find(|id| id.is_submerged())
            .expect("a plant of the sea");
        let blast_proof = BlockId::all()
            .find(|id| {
                id.get_hardness().is_some()
                    && id.blast_resistance().is_none()
                    && !id.is_container()
                    && !id.holds_furnace()
                    && !id.holds_power_cell()
                    && !id.is_submerged()
                    && id.get_visibility() != BlockTransparency::Liquid
                    && *id != BlockId::DrillPipe
            })
            .expect("a block no blast breaks");
        let refused = [
            (block(BlockId::Water), PowerStatus::Flooded),
            (flowing, PowerStatus::Flooded),
            (block(BlockId::Lava), PowerStatus::Flooded),
            (block(submerged), PowerStatus::Flooded),
            (block(BlockId::Bedrock), PowerStatus::Unbreakable),
            (block(blast_proof), PowerStatus::Unbreakable),
            (block(BlockId::Chest), PowerStatus::HitContainer),
            (block(BlockId::Barrel), PowerStatus::HitContainer),
            (block(BlockId::Furnace), PowerStatus::HitContainer),
            (block(BlockId::Battery), PowerStatus::HitContainer),
        ];
        for (found, status) in refused {
            let mut refusing = world();
            refusing.set_block(at, found);
            assert_eq!(next_cell(&refusing, DRILL, &[]), Err(status), "{found:?}");
        }

        // a shield over a cell of its layer
        let open = world();
        let shield = (centre + RING[4], centre + RING[4] + IVec3::splat(4));
        assert_eq!(
            next_cell(&open, DRILL, &[shield]),
            Err(PowerStatus::Shielded)
        );
        // and a shield elsewhere stops nothing
        let away = (IVec3::splat(-10), IVec3::splat(-8));
        assert!(next_cell(&open, DRILL, &[away]).is_ok());

        // the floor of the world
        let mut bottom = world();
        bottom.set_floor(centre.y + 1);
        assert_eq!(
            next_cell(&bottom, DRILL, &[]),
            Err(PowerStatus::ReachedBottom)
        );

        // a chunk not loaded: it waits, and digs nothing there
        let mut edge = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        let corner = IVec3::new(0, 8, 0);
        put(&mut edge, corner, BlockId::Drill);
        assert_eq!(next_cell(&edge, corner, &[]), Err(PowerStatus::Idle));
    }

    #[test]
    fn a_drill_stops_at_the_wall_of_a_portal() {
        use crate::world::{FaceDirection, Portal, PortalColor};
        let mut world = world();
        // a portal on the floor of the drill's first layer, facing up into it
        let portal = Portal {
            owner: 1,
            color: PortalColor::Blue,
            anchor: DRILL - IVec3::new(0, 2, 0),
            face: FaceDirection::PlusY,
            up: FaceDirection::PlusZ,
        };
        world.portals_mut().insert(portal);
        assert!(portal.front_cells().any(|cell| cell.y == DRILL.y - 1));
        assert_eq!(next_cell(&world, DRILL, &[]), Err(PowerStatus::Shielded));
    }

    #[test]
    fn a_drill_is_full_when_what_it_digs_fits_in_none_of_its_containers() {
        let mut world = world();
        let dirt = block(BlockId::Dirt);
        // no container: it digs, and what it digs falls on it
        assert!(!outputs_full(&world, DRILL, &dirt));
        let above = DRILL + OUTPUTS[0];
        put(&mut world, above, BlockId::Chest);
        assert!(!outputs_full(&world, DRILL, &dirt));
        // filled with something else
        let other = ItemStack {
            item_id: ItemId::Coal,
            item_type: ItemId::Coal.get_default_type(),
            nb: 1,
        };
        for slot in world.container_mut(above).unwrap().slots.iter_mut() {
            *slot = Some(other);
        }
        assert!(outputs_full(&world, DRILL, &dirt));
        // a block that drops nothing fills nothing
        let air_like = block(BlockId::DrillPipe);
        assert!(air_like.id.get_drop_table().is_empty());
        assert!(!outputs_full(&world, DRILL, &air_like));
        // a container beside it with room
        put(&mut world, DRILL + OUTPUTS[3], BlockId::Barrel);
        assert!(!outputs_full(&world, DRILL, &dirt));
    }
}
