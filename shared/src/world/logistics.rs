//! The logistics: what moves the items of a base without a player.
//!
//! - A funnel takes in the items lying on it and, one at a time, those of the container above
//!   it, and passes them on, one at a time, to the container it points to, down or to a side;
//! - a conveyor carries the items lying on it and the bodies standing on it toward its direction;
//! - a harvester reaps the ripe crops in front of it at each signal, and plants them again;
//! - the ejector of the signal plants what it holds on the soil in front of it (`planted`).
//!
//! The three are blocks of the signal (`signal::SignalKind`): a funnel or a conveyor that
//! receives the signal stops (`signal::state::LOCKED`), a harvester reaps as an ejector throws.
//! Their state is in their block, the items a funnel holds in its `Container`, so that all of it
//! is saved with the world. The server moves the items (`server/src/world/logistics.rs`), at
//! most `MAX_TRANSFERS` a tick; a player on a conveyor is carried by the movement both sides
//! simulate (`conveyor_push`).

use bevy::math::{IVec3, Vec3};

use super::furnace::{fuel_ticks, smelting_result};
use super::growth::reaped;
use super::liquid::Liquid;
use super::power::PowerKind;
use super::signal::{facing, state, EJECTOR_SLOTS};
use super::{BlockData, BlockDirection, BlockId, ChunkMap, ItemId, ItemStack, ItemType};
use crate::world::alchemy::is_ingredient;
use crate::world::container::CHEST_SLOTS;

/// The slots of a funnel, the first of its container.
pub const FUNNEL_SLOTS: usize = 5;
/// A funnel passes an item on, and takes one in, once in this many ticks of the server.
pub const FUNNEL_TICKS: u64 = 4;
/// The most moves of items of a tick: the funnels beyond wait for the next one, so that a large
/// base never stalls the server.
pub const MAX_TRANSFERS: usize = 512;
/// How fast a conveyor carries what lies or stands on it, in blocks per second.
pub const CONVEYOR_SPEED: f32 = 1.5;
/// The height of a conveyor in its cell: what lies on it lies this high.
pub const CONVEYOR_HEIGHT: f32 = 0.125;
/// How far a harvester reaps on each side of the cell in front of it.
pub const HARVEST_REACH: i32 = 1;

/// The slots a block holding a `Container` uses, the first ones: a chest or a barrel all of them.
pub fn container_slots(id: BlockId) -> usize {
    match id {
        BlockId::Ejector => EJECTOR_SLOTS,
        BlockId::Funnel => FUNNEL_SLOTS,
        _ => CHEST_SLOTS as usize,
    }
}

/// Whether a funnel stands at `pos` and the signal leaves it working.
pub fn working_funnel(world: &ChunkMap, pos: IVec3) -> Option<BlockData> {
    let block = *world.get_block(pos)?;
    (block.id == BlockId::Funnel && block.level & state::LOCKED == 0).then_some(block)
}

/// Where a funnel passes its items on: the cell it points to.
pub fn funnel_output(block: &BlockData) -> IVec3 {
    facing(block)
}

/// Adds as much of `stack` as fits to `slot`: an empty slot takes it, a slot of the same item
/// fills up. Returns what is left, if any.
fn add_to(slot: &mut Option<ItemStack>, stack: ItemStack) -> Option<ItemStack> {
    match slot {
        None => {
            let max = stack.item_id.get_max_stack().max(1);
            let put = stack.nb.min(max);
            *slot = Some(ItemStack { nb: put, ..stack });
            (stack.nb > put).then_some(ItemStack {
                nb: stack.nb - put,
                ..stack
            })
        }
        Some(held) if held.item_id == stack.item_id && held.item_type == stack.item_type => {
            let room = held.item_id.get_max_stack().saturating_sub(held.nb);
            let put = stack.nb.min(room);
            held.nb += put;
            (stack.nb > put).then_some(ItemStack {
                nb: stack.nb - put,
                ..stack
            })
        }
        Some(_) => Some(stack),
    }
}

/// How many of `stack` `slots` would take.
fn room_in(slots: &[Option<ItemStack>], stack: &ItemStack) -> u32 {
    slots
        .iter()
        .map(|slot| match slot {
            None => stack.item_id.get_max_stack().max(1),
            Some(held) if held.item_id == stack.item_id && held.item_type == stack.item_type => {
                held.item_id.get_max_stack().saturating_sub(held.nb)
            }
            Some(_) => 0,
        })
        .sum()
}

/// How many of `stack` the container at `pos` has room for, in both halves of a large chest:
/// what `insert` would put into it.
pub fn room(world: &ChunkMap, pos: IVec3, stack: &ItemStack) -> u32 {
    let one = |pos: IVec3| {
        let Some(block) = world.get_block(pos).filter(|block| block.id.is_container()) else {
            return 0;
        };
        world.container(pos).map_or(0, |held| {
            room_in(&held.slots[..container_slots(block.id)], stack)
        })
    };
    match super::large_chest(world, pos) {
        Some((first, second)) => one(first).saturating_add(one(second)),
        None => one(pos),
    }
}

/// Puts what of `stack` fits into the container at `pos`, in its slots: onto what is already
/// there first, then into the empty slots. Returns what is left.
fn into_container(world: &mut ChunkMap, pos: IVec3, stack: ItemStack) -> Option<ItemStack> {
    let Some(block) = world.get_block(pos) else {
        return Some(stack);
    };
    let slots = container_slots(block.id);
    let room = world
        .container(pos)
        .map_or(0, |held| room_in(&held.slots[..slots], &stack));
    if room == 0 {
        return Some(stack);
    }
    let Some(container) = world.container_mut(pos) else {
        return Some(stack);
    };
    let mut left = Some(stack);
    for fill_empty in [false, true] {
        for slot in container.slots[..slots].iter_mut() {
            let Some(rest) = left else {
                break;
            };
            if slot.is_none() == fill_empty {
                left = add_to(slot, rest);
            }
        }
    }
    left
}

/// Puts what of `stack` fits into the block at `pos` that holds things, given from above it
/// (`from_above`) or from a side, and returns what is left. A chest, a barrel, an ejector or a
/// funnel takes it in its slots; a furnace takes what it smelts from above and its fuel from a
/// side; an alembic its ingredients from above, and from a side its fuel, or an empty vial when
/// it has none; a combustion generator its fuel from a side, nothing from above; an induction
/// furnace what it smelts from above, nothing from a side. Nothing else takes anything.
pub fn insert(
    world: &mut ChunkMap,
    pos: IVec3,
    stack: ItemStack,
    from_above: bool,
) -> Option<ItemStack> {
    let Some(block) = world.get_block(pos).copied() else {
        return Some(stack);
    };
    if block.id.is_container() {
        // what one half of a large chest does not take goes to the other
        if let Some((first, second)) = super::large_chest(world, pos) {
            let left = into_container(world, first, stack)?;
            return into_container(world, second, left);
        }
        return into_container(world, pos, stack);
    }
    if !block.id.holds_furnace() {
        return Some(stack);
    }
    let Some(furnace) = world.furnace(pos) else {
        return Some(stack);
    };
    let item = stack.item_id;
    let alembic = block.id == BlockId::Alembic;
    let power = block.id.power();
    // an air generator burns ice, nothing else, at its side
    let air = super::rooms::is_air_generator(block.id);
    let fits = |slot: &Option<ItemStack>| room_in(std::slice::from_ref(slot), &stack) > 0;
    // 0: the input, 1: the fuel, 2: the output
    let target = if from_above {
        let takes = if alembic {
            is_ingredient(item)
        } else if air {
            false
        } else if block.id == BlockId::Still {
            super::furnace::distilling_of(item).is_some()
        } else {
            power != Some(PowerKind::Generator) && smelting_result(item).is_some()
        };
        (takes && fits(&furnace.input)).then_some(0)
    } else if power == Some(PowerKind::Induction) {
        None
    } else if air {
        (super::rooms::air_fuel_ticks(item).is_some() && fits(&furnace.fuel)).then_some(1)
    } else if fuel_ticks(item).is_some() && fits(&furnace.fuel) {
        Some(1)
    } else if alembic && item.is_vial() && furnace.output.is_none() {
        Some(2)
    } else {
        None
    };
    let Some(target) = target else {
        return Some(stack);
    };
    let Some(furnace) = world.furnace_mut(pos) else {
        return Some(stack);
    };
    match target {
        0 => add_to(&mut furnace.input, stack),
        1 => add_to(&mut furnace.fuel, stack),
        _ => {
            // a vial at a time
            let left = (stack.nb > 1).then_some(ItemStack {
                nb: stack.nb - 1,
                ..stack
            });
            furnace.output = Some(ItemStack { nb: 1, ..stack });
            left
        }
    }
}

/// Takes one item out of the block at `pos` that holds things, for a funnel under it: the first
/// stack of a chest, a barrel, an ejector or a funnel, what a furnace or an induction furnace
/// made, a potion an alembic is done with; nothing of a combustion generator. `accepts` says
/// whether the funnel has room for it.
pub fn extract_one(
    world: &mut ChunkMap,
    pos: IVec3,
    accepts: impl Fn(&ItemStack) -> bool,
) -> Option<ItemStack> {
    let block = *world.get_block(pos)?;
    let one = |stack: &ItemStack| ItemStack { nb: 1, ..*stack };
    if block.id.is_container() {
        let slots = container_slots(block.id);
        let index = world.container(pos)?.slots[..slots]
            .iter()
            .position(|slot| slot.is_some_and(|stack| accepts(&one(&stack))))?;
        let container = world.container_mut(pos)?;
        return take_one(&mut container.slots[index]);
    }
    if !block.id.holds_furnace()
        || block.id.power() == Some(PowerKind::Generator)
        || super::rooms::is_air_generator(block.id)
    {
        return None;
    }
    let furnace = world.furnace(pos)?;
    let output = furnace.output?;
    // An alembic keeps its vial while it has something to distil it with
    let busy = block.id == BlockId::Alembic
        && (furnace.input.is_some() || !output.item_id.is_vial_filled());
    if busy || !accepts(&one(&output)) {
        return None;
    }
    take_one(&mut world.furnace_mut(pos)?.output)
}

/// Takes one item of `slot`.
fn take_one(slot: &mut Option<ItemStack>) -> Option<ItemStack> {
    let stack = (*slot)?;
    *slot = (stack.nb > 1).then_some(ItemStack {
        nb: stack.nb - 1,
        ..stack
    });
    Some(ItemStack { nb: 1, ..stack })
}

/// Whether the funnel at `pos` has room for all of `stack`.
pub fn funnel_takes(world: &ChunkMap, pos: IVec3, stack: &ItemStack) -> bool {
    world
        .container(pos)
        .is_some_and(|held| room_in(&held.slots[..FUNNEL_SLOTS], stack) >= stack.nb)
}

/// How many of `stack` the funnel at `pos` has room for.
pub fn funnel_room(world: &ChunkMap, pos: IVec3, stack: &ItemStack) -> u32 {
    world
        .container(pos)
        .map_or(0, |held| room_in(&held.slots[..FUNNEL_SLOTS], stack))
}

/// One turn of the funnel at `pos`: it passes one item to the block it points to, then takes one
/// from the container above it. Returns the moves it made, 0 to 2.
pub fn step_funnel(world: &mut ChunkMap, pos: IVec3) -> usize {
    let Some(block) = working_funnel(world, pos) else {
        return 0;
    };
    let mut moves = 0;
    let output = funnel_output(&block);
    let target = pos + output;
    let from_above = output == IVec3::NEG_Y;
    // the first stack the target takes one of
    let held = world.container(pos).map(|c| c.slots).unwrap_or_default();
    for (index, stack) in held[..FUNNEL_SLOTS].iter().enumerate() {
        let Some(stack) = stack else {
            continue;
        };
        let one = ItemStack { nb: 1, ..*stack };
        if insert(world, target, one, from_above).is_none() {
            if let Some(container) = world.container_mut(pos) {
                take_one(&mut container.slots[index]);
            }
            moves += 1;
            break;
        }
    }
    let above = pos + IVec3::Y;
    let room = world.container(pos).map(|c| c.slots).unwrap_or_default();
    let takes = |one: &ItemStack| room_in(&room[..FUNNEL_SLOTS], one) > 0;
    if let Some(taken) = extract_one(world, above, takes) {
        let _ = insert(world, pos, taken, true);
        moves += 1;
    }
    moves
}

/// The crop a harvester reaps in the cell `at`, if ripe: it sets its sprout, or the bush without
/// its berries, in its place, and returns the crop.
fn reap(world: &mut ChunkMap, at: IVec3) -> Option<BlockId> {
    let block = *world.get_block(at)?;
    let replanted = reaped(block.id)?;
    world.set_block(at, BlockData::new(replanted, BlockDirection::Front));
    Some(block.id)
}

/// What the harvester at `pos` reaps: the ripe crops of the row of cells in front of it,
/// `HARVEST_REACH` on each side, planted again. Returns each with where it stood.
pub fn harvest(world: &mut ChunkMap, pos: IVec3, block: &BlockData) -> Vec<(IVec3, BlockId)> {
    let ahead = facing(block);
    let across = IVec3::new(ahead.z, 0, -ahead.x);
    (-HARVEST_REACH..=HARVEST_REACH)
        .filter_map(|side| {
            let at = pos + ahead + across * side;
            Some((at, reap(world, at)?))
        })
        .collect()
}

/// The plant an ejector puts in the cell `front` when it throws `item`: a seed or a sapling that
/// takes the soil under that cell, if the cell is free.
pub fn planted(world: &ChunkMap, front: IVec3, item: ItemId) -> Option<BlockId> {
    let ItemType::Block(plant) = item.get_default_type() else {
        return None;
    };
    let soils = plant.soil()?;
    if !world.is_chunk_loaded(super::global_block_to_chunk_pos(&front)) {
        return None;
    }
    let free = world.get_block(front).is_none_or(|block| {
        block.id.is_replaceable() && !block.id.is_watery() && Liquid::of(block.id).is_none()
    });
    let soil = world.get_block(front - IVec3::Y)?;
    (free && soils.contains(&soil.id)).then_some(plant)
}

/// The cell of the conveyor that carries a body whose feet are at `feet`, with the step it
/// carries it by, if it runs: the body lies or stands on it.
pub fn conveyor_under(world: &ChunkMap, feet: Vec3) -> Option<(IVec3, IVec3)> {
    let cell = (feet - Vec3::Y * 0.01).floor().as_ivec3();
    let block = world.get_block(cell)?;
    let on_it = feet.y - cell.y as f32 <= CONVEYOR_HEIGHT + 0.02;
    (block.id == BlockId::Conveyor && block.level & state::LOCKED == 0 && on_it)
        .then(|| (cell, block.direction.offset()))
}

/// The velocity a conveyor gives a body whose feet are at `feet`: none off a running conveyor.
pub fn conveyor_push(world: &ChunkMap, feet: Vec3) -> Vec3 {
    conveyor_under(world, feet).map_or(Vec3::ZERO, |(_, step)| step.as_vec3() * CONVEYOR_SPEED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Container, Furnace};

    fn world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(16, 16, 16));
        world.fill_box(IVec3::new(-8, 0, -8), IVec3::new(8, 0, 8), BlockId::Stone);
        world
    }

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    fn put(world: &mut ChunkMap, pos: IVec3, id: BlockId, level: u8) {
        world.set_block(
            pos,
            BlockData {
                level,
                ..BlockData::new(id, BlockDirection::Front)
            },
        );
        if id.is_container() {
            world.insert_container(pos, Container::default());
        }
        if id.holds_furnace() {
            world.insert_furnace(pos, Furnace::default());
        }
    }

    #[test]
    fn a_generator_takes_fuel_from_a_side_and_an_induction_furnace_its_input_from_above() {
        let mut world = world();
        let (generator, induction) = (IVec3::new(0, 1, 0), IVec3::new(3, 1, 0));
        put(&mut world, generator, BlockId::CombustionGenerator, 0);
        put(&mut world, induction, BlockId::InductionFurnace, 0);
        let coal = stack(ItemId::Coal, 1);
        let sand = stack(ItemId::Sand, 1);
        // a generator: fuel from a side, nothing from above, nothing out below
        assert_eq!(insert(&mut world, generator, coal, true), Some(coal));
        assert_eq!(insert(&mut world, generator, sand, true), Some(sand));
        assert_eq!(insert(&mut world, generator, sand, false), Some(sand));
        assert_eq!(insert(&mut world, generator, coal, false), None);
        assert_eq!(world.furnace(generator).unwrap().fuel, Some(coal));
        world.furnace_mut(generator).unwrap().output = Some(sand);
        assert_eq!(extract_one(&mut world, generator, |_| true), None);
        // an induction furnace: its input from above, nothing from a side, its output below
        assert_eq!(insert(&mut world, induction, coal, false), Some(coal));
        assert_eq!(insert(&mut world, induction, sand, false), Some(sand));
        assert_eq!(insert(&mut world, induction, sand, true), None);
        assert_eq!(world.furnace(induction).unwrap().input, Some(sand));
        assert_eq!(world.furnace(induction).unwrap().fuel, None);
        let glass = stack(ItemId::Glass, 1);
        world.furnace_mut(induction).unwrap().output = Some(glass);
        assert_eq!(extract_one(&mut world, induction, |_| true), Some(glass));
    }

    #[test]
    fn a_funnel_takes_from_the_chest_above_and_gives_to_the_chest_below() {
        let mut world = world();
        let (top, funnel, bottom) = (
            IVec3::new(0, 3, 0),
            IVec3::new(0, 2, 0),
            IVec3::new(0, 1, 0),
        );
        put(&mut world, top, BlockId::Chest, 0);
        put(&mut world, funnel, BlockId::Funnel, state::DOWN);
        put(&mut world, bottom, BlockId::Chest, 0);
        world.container_mut(top).unwrap().slots[4] = Some(stack(ItemId::Cobblestone, 3));
        for _ in 0..3 {
            step_funnel(&mut world, funnel);
        }
        let held = |pos| -> u32 { world.container(pos).unwrap().stacks().map(|s| s.nb).sum() };
        assert_eq!((held(top), held(funnel), held(bottom)), (0, 1, 2));
        // the signal stops it
        put(
            &mut world,
            funnel,
            BlockId::Funnel,
            state::DOWN | state::LOCKED,
        );
        world.container_mut(funnel).unwrap().slots[0] = Some(stack(ItemId::Cobblestone, 1));
        assert_eq!(step_funnel(&mut world, funnel), 0);
    }

    #[test]
    fn a_funnel_feeds_a_furnace_its_ore_from_above_and_its_fuel_from_a_side() {
        let mut world = world();
        let furnace = IVec3::new(0, 1, 0);
        put(&mut world, furnace, BlockId::Furnace, 0);
        assert_eq!(
            insert(&mut world, furnace, stack(ItemId::Coal, 1), true),
            Some(stack(ItemId::Coal, 1))
        );
        assert_eq!(
            insert(&mut world, furnace, stack(ItemId::IronOre, 1), true),
            None
        );
        assert_eq!(
            insert(&mut world, furnace, stack(ItemId::Coal, 2), false),
            None
        );
        assert_eq!(
            insert(&mut world, furnace, stack(ItemId::Dirt, 1), false),
            Some(stack(ItemId::Dirt, 1))
        );
        let held = world.furnace(furnace).unwrap();
        assert_eq!(
            (held.input, held.fuel),
            (
                Some(stack(ItemId::IronOre, 1)),
                Some(stack(ItemId::Coal, 2))
            )
        );
        // only what it made comes out
        assert_eq!(extract_one(&mut world, furnace, |_| true), None);
        world.furnace_mut(furnace).unwrap().output = Some(stack(ItemId::IronIngot, 2));
        assert_eq!(
            extract_one(&mut world, furnace, |_| true),
            Some(stack(ItemId::IronIngot, 1))
        );
    }

    #[test]
    fn a_full_funnel_takes_nothing_more() {
        let mut world = world();
        let funnel = IVec3::new(0, 1, 0);
        put(&mut world, funnel, BlockId::Funnel, state::DOWN);
        for slot in 0..FUNNEL_SLOTS {
            world.container_mut(funnel).unwrap().slots[slot] = Some(stack(ItemId::Dirt, 64));
        }
        assert!(!funnel_takes(&world, funnel, &stack(ItemId::Dirt, 1)));
        assert_eq!(
            insert(&mut world, funnel, stack(ItemId::Dirt, 1), true),
            Some(stack(ItemId::Dirt, 1))
        );
        // the slots beyond its five stay empty
        assert!(world.container(funnel).unwrap().slots[FUNNEL_SLOTS].is_none());
    }

    #[test]
    fn a_harvester_reaps_the_ripe_crops_of_its_row_and_plants_them_again() {
        let mut world = world();
        world.fill_box(
            IVec3::new(-2, 0, -2),
            IVec3::new(2, 0, -2),
            BlockId::TilledSoil,
        );
        // facing -Z from z = -1: the row in front is at z = -2
        let harvester = BlockData::new(BlockId::Harvester, BlockDirection::Front);
        let pos = IVec3::new(0, 1, -1);
        world.set_block(pos, harvester);
        for (x, id) in [
            (-1, BlockId::RipeRye),
            (0, BlockId::YoungRye),
            (1, BlockId::RipeCarrots),
            (2, BlockId::RipeRye),
        ] {
            world.set_block(
                IVec3::new(x, 1, -2),
                BlockData::new(id, BlockDirection::Front),
            );
        }
        let mut reaped = harvest(&mut world, pos, &harvester);
        reaped.sort_by_key(|(at, _)| at.x);
        assert_eq!(
            reaped,
            vec![
                (IVec3::new(-1, 1, -2), BlockId::RipeRye),
                (IVec3::new(1, 1, -2), BlockId::RipeCarrots)
            ]
        );
        let at = |x| world.get_block(IVec3::new(x, 1, -2)).unwrap().id;
        assert_eq!(
            [at(-1), at(0), at(1), at(2)],
            [
                BlockId::RyeSprout,
                BlockId::YoungRye,
                BlockId::CarrotSprout,
                BlockId::RipeRye
            ]
        );
    }

    #[test]
    fn an_ejector_plants_a_seed_only_on_its_soil_in_a_free_cell() {
        let mut world = world();
        world.set_block(
            IVec3::new(0, 0, 0),
            BlockData::new(BlockId::TilledSoil, BlockDirection::Front),
        );
        let front = IVec3::new(0, 1, 0);
        assert_eq!(
            planted(&world, front, ItemId::Rye),
            Some(BlockId::RyeSprout)
        );
        assert_eq!(planted(&world, front, ItemId::Dirt), None);
        assert_eq!(planted(&world, front, ItemId::Berries), None);
        // on stone, nothing grows
        assert_eq!(planted(&world, IVec3::new(1, 1, 0), ItemId::Rye), None);
        world.set_block(front, BlockData::new(BlockId::Stone, BlockDirection::Front));
        assert_eq!(planted(&world, front, ItemId::Rye), None);
    }

    #[test]
    fn a_running_conveyor_carries_what_lies_on_it_toward_its_direction() {
        let mut world = world();
        let cell = IVec3::new(0, 1, 0);
        world.set_block(
            cell,
            BlockData::new(BlockId::Conveyor, BlockDirection::Right),
        );
        let feet = Vec3::new(0.5, 1.0 + CONVEYOR_HEIGHT, 0.5);
        assert_eq!(conveyor_push(&world, feet), Vec3::X * CONVEYOR_SPEED);
        // a body above it is not carried, nor is one on a stopped conveyor
        assert_eq!(conveyor_push(&world, feet + Vec3::Y * 0.5), Vec3::ZERO);
        world.set_block(
            cell,
            BlockData {
                level: state::LOCKED,
                ..BlockData::new(BlockId::Conveyor, BlockDirection::Right)
            },
        );
        assert_eq!(conveyor_push(&world, feet), Vec3::ZERO);
    }
}
