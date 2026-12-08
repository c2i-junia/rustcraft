//! The signal, simulated by the server only (`shared::world::signal`): the blocks it changes reach
//! the clients as block updates, and are saved with their chunks. This system feeds the
//! simulation with what changed in the tick (blocks, chests, chunks loaded, who stands where and
//! the light of the day) and acts upon what it did: the items of the blocks that broke, what the
//! ejectors threw, and the players and mobs a ram lifted.

use bevy::prelude::*;
use rand::Rng;
use shared::{
    players::{blocks::BrokenBlock, bow::BowShot},
    world::{
        global_block_to_chunk_pos,
        growth::reaped,
        logistics::insert,
        signal::{daylight, Ejection, Harvest, SignalContext, SignalEffects, SignalSim},
        BlockData, BlockId, ChunkMap, DroppedItem, ItemId, ItemStack, ItemType, ServerMob,
    },
};

use super::data::ServerWorldMap;
use super::logistics::Logistics;
use crate::init::ServerTime;

/// The simulation of the signal of the world being played.
#[derive(Resource, Default)]
pub struct Signal {
    pub sim: SignalSim,
}

/// How fast an ejector throws an item, in blocks per second.
const EJECT_SPEED: f32 = 4.0;
/// How hard an ejector shoots an arrow, as a bow drawn this far.
const EJECTED_ARROW_POWER: f32 = 0.8;
/// The damage of an arrow an ejector shoots.
const EJECTED_ARROW_DAMAGE: u32 = 4;
/// The shooter of an arrow no player shot.
pub const NO_SHOOTER: u64 = u64::MAX;

/// A tick of the signal: once the players, the fires and the liquids have changed the blocks of
/// the tick.
pub fn signal_system(
    mut signal: ResMut<Signal>,
    mut logistics: ResMut<Logistics>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
) {
    let map = &mut *world_map;
    let signal = &mut *signal;
    let chunks = &mut map.chunks;
    // A world just loaded: its chunks loaded so far are looked at, those to come as they come
    let plate_chunks = &mut map.plate_chunks;
    let may_hold_plates = |chunks: &ChunkMap, chunk_pos| {
        chunks
            .chunk(chunk_pos)
            .is_some_and(|chunk| chunk.may_hold(is_plate))
    };
    if !chunks.keeps_loaded_chunks() {
        signal.sim = SignalSim::default();
        logistics.reset();
        plate_chunks.clear();
        chunks.keep_loaded_chunks();
        let mut loaded: Vec<IVec3> = chunks.chunk_positions().collect();
        loaded.sort_by_key(|c| (c.x, c.y, c.z));
        for chunk_pos in loaded {
            signal.sim.load_chunk(chunks, chunk_pos);
            logistics.load_chunk(chunks, chunk_pos);
            if may_hold_plates(chunks, chunk_pos) {
                plate_chunks.insert(chunk_pos);
            }
        }
    }
    for chunk_pos in chunks.take_loaded_chunks() {
        signal.sim.load_chunk(chunks, chunk_pos);
        logistics.load_chunk(chunks, chunk_pos);
        if may_hold_plates(chunks, chunk_pos) {
            plate_chunks.insert(chunk_pos);
        }
    }
    // In a fixed order, for the order of the evaluations not to depend on a hash
    let mut changed: Vec<IVec3> = chunks.changed_blocks().collect();
    changed.sort_by_key(|pos| (pos.x, pos.y, pos.z));
    for pos in changed {
        signal.sim.notify(chunks, pos);
        if is_plate(chunks.get_block(pos)) {
            plate_chunks.insert(global_block_to_chunk_pos(&pos));
        }
    }
    // Those unloaded, or whose plates are gone
    plate_chunks.retain(|&chunk_pos| may_hold_plates(chunks, chunk_pos));
    let mut containers: Vec<IVec3> = chunks.changed_containers().collect();
    containers.sort_by_key(|pos| (pos.x, pos.y, pos.z));
    for pos in containers {
        signal.sim.notify_container(chunks, pos);
    }

    // What stands where, for the plates only: none to press, none looked for
    let mut feet = Vec::new();
    if !map.plate_chunks.is_empty() {
        feet.extend(
            map.players
                .values()
                .map(|player| player.position - Vec3::Y * player.height / 2.0),
        );
        feet.extend(
            map.mobs
                .values()
                .map(|mob| mob.position - Vec3::Y * mob.kind.size().y / 2.0),
        );
        feet.extend(map.dropped_items.positions());
    }
    let context = SignalContext {
        feet,
        daylight: daylight(map.day_frozen_at.unwrap_or(time.0)),
    };
    let effects = signal.sim.step(chunks, &context);
    apply_effects(map, effects);
}

/// Whether `block` is a pressure plate, pressed or not.
pub fn is_plate(block: Option<&BlockData>) -> bool {
    block.is_some_and(|block| block.id == BlockId::PressurePlate)
}

/// Drops the items of the blocks that broke, throws what the ejectors threw, and carries what
/// stood where a ram pushed a block.
fn apply_effects(map: &mut ServerWorldMap, effects: SignalEffects) {
    let mut rng = rand::thread_rng();
    for (position, block) in effects.broken {
        let broken = BrokenBlock {
            position,
            block,
            contents: None,
            furnace: None,
            harvested: true,
        };
        map.dropped_items.drop_block_items(&broken, &mut rng);
    }
    for ejection in effects.ejected {
        eject(map, ejection, &mut rng);
    }
    for harvest in effects.harvested {
        gather(map, harvest);
    }
    for (cell, step) in effects.pushed {
        let inside = |centre: Vec3, half: Vec3| {
            let low = centre - half;
            let high = centre + half;
            let (min, max) = (cell.as_vec3(), cell.as_vec3() + Vec3::ONE);
            low.cmplt(max).all() && high.cmpgt(min).all()
        };
        for player in map.players.values_mut() {
            if inside(player.position, player.half_size()) {
                let mut moved = player.movement_state();
                moved.position += step.as_vec3();
                player.set_movement_state(moved);
            }
        }
        for (id, mob) in map.mobs.iter_mut() {
            if inside(mob.position, mob.kind.size() / 2.0) {
                mob.position += step.as_vec3();
                map.changed_mobs.insert(*id);
            }
        }
    }
}

/// What a harvester reaped: the drops of the crop, but a seed for the sprout already planted
/// again, go into the container behind it, or fall where the crop stood.
fn gather(map: &mut ServerWorldMap, harvest: Harvest) {
    let mut drops: Vec<(ItemId, u32)> = if harvest.crop == BlockId::RipeBerryBush {
        vec![(ItemId::Berries, 2)]
    } else {
        let mut drops: Vec<_> = harvest.crop.get_drops(1).into_iter().collect();
        drops.sort_by_key(|(item, _)| item.index());
        drops
    };
    if let Some(sprout) = reaped(harvest.crop) {
        if let Some((_, nb)) = drops
            .iter_mut()
            .find(|(item, nb)| *nb > 0 && item.get_default_type() == ItemType::Block(sprout))
        {
            *nb -= 1;
        }
    }
    let at = harvest.at.as_vec3() + Vec3::new(0.5, 0.25, 0.5);
    for (item, nb) in drops {
        if nb == 0 {
            continue;
        }
        let stack = ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb,
        };
        if let Some(left) = insert(&mut map.chunks, harvest.behind, stack, false) {
            map.dropped_items
                .spawn(DroppedItem::new(left, at, Vec3::Y * 2.0));
        }
    }
}

/// Feeds the item an ejector throws to an animal in front of it that eats it, if one does and
/// may: it wants a mate, or grows up sooner. One not tamed is never tamed by an ejector.
/// Returns whether one ate it.
fn feed_animal(map: &mut ServerWorldMap, ejection: &Ejection, rng: &mut impl Rng) -> bool {
    let item = ejection.stack.item_id;
    let cell = (ejection.from + ejection.toward.as_vec3() * 0.4).floor();
    let (low, high) = (cell - Vec3::splat(0.25), cell + Vec3::splat(1.25));
    let mut ids: Vec<_> = map.mobs.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let Some(mob) = map.mobs.get_mut(&id) else {
            continue;
        };
        let half = mob.kind.size() / 2.0;
        let touches =
            (mob.position - half).cmplt(high).all() && (mob.position + half).cmpgt(low).all();
        let wild = mob.kind.is_tameable() && mob.owner.is_none();
        if !touches || wild || !mob.kind.eats(item) {
            continue;
        }
        if crate::mob::breeding::feed(mob, "", item, rng) {
            map.changed_mobs.insert(id);
            return true;
        }
    }
    false
}

/// Throws `ejection` out of its ejector: an arrow is shot, a food an animal in front of it eats
/// is fed to it, any other item flies.
fn eject(map: &mut ServerWorldMap, ejection: Ejection, rng: &mut impl Rng) {
    if !ejection.shot && feed_animal(map, &ejection, rng) {
        return;
    }
    let toward = ejection.toward.as_vec3();
    // a little off its line, as Minecraft's dispenser
    let spread = Vec3::new(
        rng.gen_range(-0.1..0.1),
        rng.gen_range(0.0..0.15),
        rng.gen_range(-0.1..0.1),
    );
    if ejection.shot {
        let shot = BowShot {
            power: EJECTED_ARROW_POWER,
            damage: EJECTED_ARROW_DAMAGE,
            recoverable: true,
            ammo: ejection.stack.item_id,
            pierce: 0,
            ammo_type: ejection.stack.item_type,
            flame: 0,
        };
        let arrow: ServerMob = crate::mob::arrow::arrow(
            NO_SHOOTER,
            ejection.from + Vec3::Y * crate::mob::arrow::BELOW_EYES,
            toward + spread,
            shot,
        );
        crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, arrow);
        return;
    }
    map.dropped_items.spawn(DroppedItem::new(
        ejection.stack,
        ejection.from,
        (toward + spread) * EJECT_SPEED,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockData, BlockDirection, ChunkMap, Container, MobKind};

    fn world() -> ServerWorldMap {
        ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15)),
            ..Default::default()
        }
    }

    #[test]
    fn a_harvest_goes_into_the_chest_behind_but_a_seed_for_the_sprout() {
        let mut map = world();
        let chest = IVec3::new(-1, 1, 0);
        map.chunks
            .set_block(chest, BlockData::new(BlockId::Chest, BlockDirection::Front));
        map.chunks.insert_container(chest, Container::default());
        let harvest = Harvest {
            at: IVec3::new(1, 1, 0),
            crop: BlockId::RipeRye,
            harvester: IVec3::new(0, 1, 0),
            behind: chest,
        };
        gather(&mut map, harvest);
        let held: Vec<_> = map.chunks.container(chest).unwrap().stacks().collect();
        assert_eq!(held.len(), 1);
        assert_eq!((held[0].item_id, held[0].nb), (ItemId::Rye, 2));
        // without a container, it falls where the crop stood
        gather(
            &mut map,
            Harvest {
                behind: IVec3::new(5, 1, 5),
                ..harvest
            },
        );
        assert_eq!(map.dropped_items.ids().len(), 1);
    }

    #[test]
    fn an_ejector_feeds_the_animal_in_front_of_it_rather_than_throwing() {
        let mut map = world();
        let cow = ServerMob::new(MobKind::Cow, Vec3::new(1.5, 1.7, 0.5));
        map.mobs.insert(7, cow);
        let ejection = |item: ItemId| Ejection {
            from: Vec3::new(1.1, 1.5, 0.5),
            toward: IVec3::X,
            stack: ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            },
            shot: false,
        };
        let mut rng = rand::thread_rng();
        // what it does not eat flies
        eject(&mut map, ejection(ItemId::Cobblestone), &mut rng);
        assert_eq!(map.dropped_items.ids().len(), 1);
        eject(&mut map, ejection(ItemId::Rye), &mut rng);
        assert_eq!(map.dropped_items.ids().len(), 1);
        assert!(map.mobs[&7].in_love > 0);
        assert!(map.changed_mobs.contains(&7));
    }

    #[test]
    fn the_feet_are_looked_for_while_a_plate_is_loaded_only_and_press_it() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(Signal::default());
        world.insert_resource(Logistics::default());
        world.insert_resource(ServerTime(0));
        let mut map = self::world();
        map.chunks.fill_box(
            IVec3::new(-16, 0, -16),
            IVec3::new(15, 0, 15),
            BlockId::Stone,
        );
        map.chunks.take_changed_blocks();
        map.mobs
            .insert(1, ServerMob::new(MobKind::Cow, Vec3::new(3.5, 1.7, 3.5)));
        world.insert_resource(map);
        let tick = |world: &mut World| world.run_system_once(signal_system).unwrap();
        let plate_at = |world: &World, pos: IVec3| {
            world
                .resource::<ServerWorldMap>()
                .chunks
                .get_block(pos)
                .copied()
        };
        tick(&mut world);
        assert!(world.resource::<ServerWorldMap>().plate_chunks.is_empty());

        // A plate set under the cow: pressed
        let plate = IVec3::new(3, 1, 3);
        world.resource_mut::<ServerWorldMap>().chunks.set_block(
            plate,
            BlockData::new(BlockId::PressurePlate, BlockDirection::Front),
        );
        tick(&mut world);
        let chunk = global_block_to_chunk_pos(&plate);
        assert_eq!(
            world.resource::<ServerWorldMap>().plate_chunks,
            [chunk].into()
        );
        assert_ne!(
            plate_at(&world, plate).unwrap().level & shared::world::signal::state::ON,
            0
        );

        // Its chunk unloaded: none looked for
        let mut map = world.resource_mut::<ServerWorldMap>();
        let unloaded = map.chunks.remove_chunk(chunk).unwrap();
        tick(&mut world);
        assert!(world.resource::<ServerWorldMap>().plate_chunks.is_empty());

        // Loaded again, with its plate
        let mut map = world.resource_mut::<ServerWorldMap>();
        map.chunks.insert_chunk(chunk, unloaded);
        tick(&mut world);
        assert_eq!(
            world.resource::<ServerWorldMap>().plate_chunks,
            [chunk].into()
        );
    }
}
