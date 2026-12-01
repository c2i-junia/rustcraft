//! The logistics of the world being played (`shared::world::logistics`): the funnels pass the
//! items on, the conveyors carry the items and the mobs on them. The server keeps where the
//! funnels and the conveyors are, from the chunks loaded (`Logistics::load_chunk`, which the
//! signal calls as it takes them) and the blocks changed; their state and what the funnels hold
//! are in the world, saved with it.

use std::collections::{BTreeSet, HashMap};

use bevy::math::bounding::Aabb3d;
use bevy::prelude::*;
use shared::{
    messages::ItemRemoval,
    world::{
        logistics::{
            conveyor_under, funnel_room, insert, step_funnel, working_funnel, CONVEYOR_SPEED,
            FUNNEL_TICKS, MAX_TRANSFERS,
        },
        to_global_pos, BlockId, ChunkMap, DroppedItemId, ItemStack, DROPPED_ITEM_SIZE,
    },
};

use super::data::ServerWorldMap;

/// How fast an item on a conveyor is drawn to the middle of the belt, per block off it, in
/// blocks per second.
const CENTRING: f32 = 3.0;

/// Where the funnels and the conveyors of the loaded chunks are, and the ticks counted.
#[derive(Resource, Default, Debug)]
pub struct Logistics {
    funnels: BTreeSet<[i32; 3]>,
    conveyors: BTreeSet<[i32; 3]>,
    tick: u64,
    /// The moves of items of the last tick.
    pub transfers: usize,
}

fn is_logistic(id: BlockId) -> bool {
    matches!(id, BlockId::Funnel | BlockId::Conveyor)
}

impl Logistics {
    /// Forgets everything: a world was loaded.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Notes the block at `pos`, as it is now.
    fn note(&mut self, chunks: &ChunkMap, pos: IVec3) {
        let key = pos.to_array();
        let id = chunks.get_block(pos).map(|block| block.id);
        if id == Some(BlockId::Funnel) {
            self.funnels.insert(key);
        } else {
            self.funnels.remove(&key);
        }
        if id == Some(BlockId::Conveyor) {
            self.conveyors.insert(key);
        } else {
            self.conveyors.remove(&key);
        }
    }

    /// The chunk at `chunk_pos` was loaded: its funnels and conveyors are noted.
    pub fn load_chunk(&mut self, chunks: &ChunkMap, chunk_pos: IVec3) {
        let Some(chunk) = chunks.chunk(chunk_pos) else {
            return;
        };
        if !chunk.may_hold(|block| block.is_some_and(|b| is_logistic(b.id))) {
            return;
        }
        for (local, block) in chunk.iter() {
            if is_logistic(block.id) {
                self.note(chunks, to_global_pos(&chunk_pos, &local));
            }
        }
    }

    /// Whether the funnel at `pos` acts at this tick: each once in `FUNNEL_TICKS`, the funnels
    /// spread over them.
    fn acts(&self, pos: [i32; 3]) -> bool {
        let spread = (pos[0] + 3 * pos[1] + 7 * pos[2]).rem_euclid(FUNNEL_TICKS as i32) as u64;
        (self.tick + spread).is_multiple_of(FUNNEL_TICKS)
    }
}

/// A tick of the logistics, after the signal: the conveyors carry, then the funnels pass on, at
/// most `MAX_TRANSFERS` moves of items together.
pub fn logistics_system(
    mut logistics: ResMut<Logistics>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<Time<Fixed>>,
) {
    let logistics = &mut *logistics;
    let map = &mut *world_map;
    let mut changed: Vec<IVec3> = map.chunks.changed_blocks().collect();
    changed.sort_by_key(|pos| (pos.x, pos.y, pos.z));
    for pos in changed {
        logistics.note(&map.chunks, pos);
    }
    // A funnel or a conveyor whose chunk went is no longer there
    logistics
        .funnels
        .retain(|pos| map.chunks.get_block(IVec3::from_array(*pos)).is_some());
    logistics
        .conveyors
        .retain(|pos| map.chunks.get_block(IVec3::from_array(*pos)).is_some());
    logistics.tick += 1;
    if !logistics.conveyors.is_empty() {
        carry(map, time.delta_secs());
    }
    logistics.transfers = if logistics.funnels.is_empty() {
        0
    } else {
        pass_on(logistics, map)
    };
}

/// The conveyors carry the items lying on them, drawn to the middle of the belt, and the mobs
/// standing on them, where they have room.
fn carry(map: &mut ServerWorldMap, delta: f32) {
    let chunks = &map.chunks;
    for id in map.dropped_items.ids() {
        let Some(item) = map.dropped_items.get(id) else {
            continue;
        };
        let bottom = item.position - Vec3::Y * DROPPED_ITEM_SIZE / 2.0;
        let Some((cell, step)) = conveyor_under(chunks, bottom).filter(|_| item.on_ground) else {
            continue;
        };
        let along = step.as_vec3();
        let off = (cell.as_vec3() + Vec3::splat(0.5) - item.position).with_y(0.0);
        let across = off - along * off.dot(along);
        let velocity = along * CONVEYOR_SPEED + across * CENTRING;
        if let Some(item) = map.dropped_items.get_mut(id) {
            item.velocity.x = velocity.x;
            item.velocity.z = velocity.z;
        }
    }
    let mut ids: Vec<_> = map.mobs.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let Some(mob) = map.mobs.get_mut(&id) else {
            continue;
        };
        if mob.kind.is_cart() {
            continue;
        }
        let half = mob.kind.size() / 2.0;
        let feet = mob.position - Vec3::Y * half.y;
        let Some((_, step)) = conveyor_under(chunks, feet) else {
            continue;
        };
        let moved = mob.position + step.as_vec3() * CONVEYOR_SPEED * delta;
        // a little above its feet, so that the belt itself is not in the way
        let body = Aabb3d::new(moved + Vec3::Y * 0.02, half);
        if !chunks.check_collision_box(&body) {
            mob.position = moved;
            map.changed_mobs.insert(id);
        }
    }
}

/// The funnels whose turn it is take in the items lying on them, then pass one on and take one
/// from above (`step_funnel`). Returns the moves made.
fn pass_on(logistics: &Logistics, map: &mut ServerWorldMap) -> usize {
    let acting: Vec<IVec3> = logistics
        .funnels
        .iter()
        .filter(|pos| logistics.acts(**pos))
        .map(|pos| IVec3::from_array(*pos))
        .collect();
    if acting.is_empty() {
        return 0;
    }
    // The items by the cell they lie in, in the order of their ids
    let mut lying: HashMap<IVec3, Vec<DroppedItemId>> = HashMap::new();
    for id in map.dropped_items.ids() {
        let Some(item) = map.dropped_items.get(id) else {
            continue;
        };
        if item.is_orb() || !item.can_be_picked_up() {
            continue;
        }
        let bottom = item.position - Vec3::Y * DROPPED_ITEM_SIZE / 2.0;
        let cell = (bottom + Vec3::Y * 0.01).floor().as_ivec3();
        lying.entry(cell).or_default().push(id);
    }
    let mut moves = 0;
    for pos in acting {
        if moves >= MAX_TRANSFERS {
            break;
        }
        if working_funnel(&map.chunks, pos).is_none() {
            continue;
        }
        for id in lying.get(&(pos + IVec3::Y)).into_iter().flatten() {
            let Some(item) = map.dropped_items.get(*id) else {
                continue;
            };
            let stack = item.stack;
            let room = funnel_room(&map.chunks, pos, &stack);
            if room == 0 {
                continue;
            }
            let taken = room.min(stack.nb);
            let left = insert(&mut map.chunks, pos, ItemStack { nb: taken, ..stack }, true);
            let taken = taken - left.map_or(0, |left| left.nb);
            if taken == stack.nb {
                map.dropped_items.remove(*id, ItemRemoval::Gone);
            } else if let Some(item) = map.dropped_items.get_mut(*id) {
                item.stack.nb -= taken;
            }
            moves += 1;
        }
        moves += step_funnel(&mut map.chunks, pos);
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{
        signal::state, BlockData, BlockDirection, Container, DroppedItem, ItemId,
        PICKUP_DELAY_TICKS,
    };

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    fn world() -> ServerWorldMap {
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(16, 16, 16)),
            ..Default::default()
        };
        map.chunks
            .fill_box(IVec3::new(-8, 0, -8), IVec3::new(8, 0, 8), BlockId::Stone);
        map
    }

    #[test]
    fn a_funnel_takes_in_the_items_lying_on_it_and_passes_them_to_the_chest_below() {
        let mut map = world();
        let (funnel, chest) = (IVec3::new(0, 2, 0), IVec3::new(0, 1, 0));
        map.chunks
            .set_block(chest, BlockData::new(BlockId::Chest, BlockDirection::Front));
        map.chunks.insert_container(chest, Container::default());
        map.chunks.set_block(
            funnel,
            BlockData {
                level: state::DOWN,
                ..BlockData::new(BlockId::Funnel, BlockDirection::Front)
            },
        );
        map.chunks.insert_container(funnel, Container::default());
        let mut lying = DroppedItem::new(
            stack(ItemId::Rye, 3),
            Vec3::new(0.5, 3.125, 0.5),
            Vec3::ZERO,
        );
        lying.on_ground = true;
        lying.age_ticks = PICKUP_DELAY_TICKS;
        map.dropped_items.spawn(lying);
        let mut logistics = Logistics::default();
        logistics.load_chunk(&map.chunks, IVec3::ZERO);
        for _ in 0..FUNNEL_TICKS * 4 {
            logistics.tick += 1;
            pass_on(&logistics, &mut map);
        }
        assert!(map.dropped_items.ids().is_empty());
        let held: u32 = map
            .chunks
            .container(chest)
            .unwrap()
            .stacks()
            .map(|s| s.nb)
            .sum();
        assert_eq!(held, 3);
    }

    #[test]
    fn a_conveyor_carries_an_item_lying_on_it() {
        let mut map = world();
        let cell = IVec3::new(0, 1, 0);
        map.chunks.set_block(
            cell,
            BlockData::new(BlockId::Conveyor, BlockDirection::Right),
        );
        let mut lying =
            DroppedItem::new(stack(ItemId::Rye, 1), Vec3::new(0.5, 1.25, 0.6), Vec3::ZERO);
        lying.on_ground = true;
        let id = map.dropped_items.spawn(lying);
        carry(&mut map, 0.05);
        let velocity = map.dropped_items.get(id).unwrap().velocity;
        assert!(velocity.x > 1.0 && velocity.z < 0.0, "{velocity}");
    }
}
