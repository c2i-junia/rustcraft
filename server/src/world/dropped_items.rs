//! The items lying in the world: dropped by the blocks the players break, moved once per
//! tick, merged when they lie together, and picked up by the players who walk over them.

use bevy::platform::collections::{HashMap, HashSet};

use bevy::prelude::*;
use rand::Rng;
use shared::{
    messages::{DroppedItemState, DroppedItemsUpdate, ItemRemoval, PlayerId},
    players::{
        blocks::{BrokenBlock, INTERACTION_DISTANCE},
        constants::GRAVITY,
        experience::{ORB_MERGE_RADIUS, ORB_REACH, ORB_SPEED},
        Player,
    },
    world::{
        hostiles::line_of_sight,
        logistics::{conveyor_under, working_funnel},
        step_dropped_item, void_y, world_position_to_chunk_position, BlockId, ChunkMap,
        DroppedItem, DroppedItemId, ItemId, ItemOrigin, ItemStack, DROPPED_ITEM_SIZE,
        LIFETIME_TICKS, MERGE_RADIUS, THROWN_PICKUP_DELAY_TICKS,
    },
    HALF_BLOCK,
};

use super::data::ServerWorldMap;

/// Ticks between two looks for items to merge.
const MERGE_INTERVAL_TICKS: u64 = 10;
/// How much farther than its own box a player reaches for items, on each side.
const PICKUP_REACH: Vec3 = Vec3::new(1.0, 0.5, 1.0);
/// How far from the middle of a player an item is drawn to it, in blocks.
const ITEM_REACH: f32 = 3.0;
/// How far from the middle of a player the items of the blocks it breaks are drawn to it, in
/// blocks: as far as it breaks blocks, and what they pop away by.
const MINED_REACH: f32 = INTERACTION_DISTANCE + 2.0;
/// The age from which the items of a broken block fly to the player who broke it, in ticks: they
/// pop out first, and leave before they fall off an edge.
const MINED_PULL_TICKS: u32 = 2;
/// The age until which they fly to it even with a block in between, in ticks: the player saw the
/// block it broke, and an item that popped under the edge of a ledge slides up along it.
const MINED_SIGHT_TICKS: u32 = 40;
/// How fast an item flies to a player, in blocks/s: from as far as it is drawn, and what is added
/// next to the player.
const ITEM_SPEED: (f32, f32) = (6.0, 6.0);
/// Most horizontal speed of an item popping out of its block, in blocks per second.
const POP_HORIZONTAL_SPEED: f32 = 2.0;
/// Upward speed of an item popping out of its block, in blocks per second.
const POP_UPWARD_SPEED: f32 = 4.0;
/// Horizontal speed of an item a player has no room for, in blocks per second: it lands about a
/// block ahead.
const OVERFLOW_SPEED: f32 = 2.0;
/// Horizontal speed of an item a player throws out of its inventory, in blocks per second: it
/// comes to rest a few blocks ahead, out of the player's reach, as in Minecraft.
const THROWN_SPEED: f32 = 5.0;
/// The upward speed of an item that does not burn, in lava, in blocks per second: it floats.
const LAVA_FLOAT_SPEED: f32 = 1.5;
/// An item that moved less than this is not sent again.
const MOVE_EPSILON: f32 = 1.0 / 256.0;
/// The side of the cells the items are listed by to find those to merge (`DroppedItems::merge`):
/// no less than the radius of a merge, so that two items that merge lie in neighbouring cells.
const MERGE_CELL: f32 = 1.0;
const _: () = assert!(MERGE_CELL >= MERGE_RADIUS && MERGE_CELL >= ORB_MERGE_RADIUS);
/// The side of the cells the items are listed by to find those within the reach of a player
/// (`DroppedItems::pick_up`).
const PICKUP_CELL: f32 = 2.0;

/// The dropped items of the world, and what changed since the last broadcast.
#[derive(Default, Debug)]
pub struct DroppedItems {
    items: HashMap<DroppedItemId, DroppedItem>,
    next_id: DroppedItemId,
    /// The fixed steps done, which say when to look for items to merge.
    steps: u64,
    changed: HashSet<DroppedItemId>,
    removed: Vec<(DroppedItemId, ItemRemoval)>,
    /// The items that only moved since the last broadcast (their motions go unreliably,
    /// `ItemMotions`), and those that moved before it (one that stops is sent whole).
    moved: HashSet<DroppedItemId>,
    last_moved: HashSet<DroppedItemId>,
    /// Whether nothing drops by itself (`WorldRules::item_drops` off): neither the items of a
    /// broken block nor the loot of a mob, no orb of experience, and a dead player keeps its
    /// inventory. What a player throws, or has no room for, still falls.
    pub off: bool,
    /// Whether a dead player keeps its inventory and its experience
    /// (`WorldRules::keep_inventory`).
    pub keep_inventory: bool,
}

impl DroppedItems {
    /// The items of a saved world, with new ids.
    pub fn from_saved(items: Vec<DroppedItem>) -> Self {
        let mut dropped = Self::default();
        for item in items {
            dropped.spawn(item);
        }
        dropped.changed.clear();
        dropped
    }

    /// The items to save, in the order of their ids.
    pub fn to_saved(&self) -> Vec<DroppedItem> {
        let mut ids: Vec<_> = self.items.keys().copied().collect();
        ids.sort_unstable();
        ids.iter().map(|id| self.items[id].clone()).collect()
    }

    /// Where each item lies: the centre of its box.
    pub fn positions(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.items.values().map(|item| item.position)
    }

    /// The ids of the items, in order: what the logistics look at, in a fixed order.
    pub fn ids(&self) -> Vec<DroppedItemId> {
        let mut ids: Vec<_> = self.items.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub fn get(&self, id: DroppedItemId) -> Option<&DroppedItem> {
        self.items.get(&id)
    }

    /// The item `id`, to change: it is sent again.
    pub fn get_mut(&mut self, id: DroppedItemId) -> Option<&mut DroppedItem> {
        let item = self.items.get_mut(&id)?;
        self.changed.insert(id);
        Some(item)
    }

    pub fn spawn(&mut self, item: DroppedItem) -> DroppedItemId {
        let id = self.next_id;
        self.next_id += 1;
        self.items.insert(id, item);
        self.changed.insert(id);
        id
    }

    pub fn remove(&mut self, id: DroppedItemId, why: ItemRemoval) {
        if self.items.remove(&id).is_some() {
            self.changed.remove(&id);
            self.moved.remove(&id);
            self.removed.push((id, why));
        }
    }

    /// The items that moved by themselves since the previous call, and those that moved before
    /// it and no longer do: they came to rest, and their place of rest is sent reliably.
    pub fn take_moves(&mut self) -> (HashSet<DroppedItemId>, Vec<DroppedItemId>) {
        let moved = std::mem::take(&mut self.moved);
        let mut rested: Vec<_> = self
            .last_moved
            .iter()
            .filter(|id| !moved.contains(*id) && self.items.contains_key(*id))
            .copied()
            .collect();
        rested.sort_unstable();
        self.last_moved.clone_from(&moved);
        (moved, rested)
    }

    /// The items that appeared or changed, and the ones removed, since the previous call.
    pub fn take_changes(&mut self) -> (HashSet<DroppedItemId>, Vec<(DroppedItemId, ItemRemoval)>) {
        (
            std::mem::take(&mut self.changed),
            std::mem::take(&mut self.removed),
        )
    }

    /// Drops an orb worth `points` of experience, if any, at `position`.
    pub fn drop_orb(&mut self, points: u32, position: Vec3, rng: &mut impl Rng) {
        if points > 0 && !self.off {
            self.spawn(DroppedItem::orb(points, position, pop_velocity(rng)));
        }
    }

    /// Sends each orb that can be picked up flying to the nearest living player within
    /// `ORB_REACH`, faster as it nears.
    pub fn attract_orbs(&mut self, players: &HashMap<PlayerId, Player>) {
        for orb in self.items.values_mut() {
            if !orb.is_orb() || !orb.can_be_picked_up() {
                continue;
            }
            let nearest = players
                .values()
                .filter(|player| !player.is_dead())
                .map(|player| player.position - orb.position)
                .filter(|way| way.length() <= ORB_REACH)
                .min_by(|a, b| a.length().total_cmp(&b.length()));
            if let Some(way) = nearest {
                let near = 1.0 - way.length() / ORB_REACH;
                orb.velocity = way.normalize_or_zero() * (ORB_SPEED.0 + ORB_SPEED.1 * near);
                orb.on_ground = false;
            }
        }
    }

    /// Sends the items flying to the players they are drawn to: those of a block to the player
    /// who broke it, within `MINED_REACH`, and any that can be picked up to the nearest player
    /// within `ITEM_REACH`. Only a living player with room for the item and no block in between
    /// draws it, and never one it threw itself. What lies on a conveyor or a funnel stays there, and
    /// so does what a mod dropped.
    pub fn attract_items(&mut self, players: &HashMap<PlayerId, Player>, chunks: &ChunkMap) {
        for item in self.items.values_mut() {
            if item.is_orb() || item.origin == ItemOrigin::Placed {
                continue;
            }
            // How far it is, and the velocity it takes toward the player
            let pull = |player: &Player, reach: f32| {
                let distance = player.position.distance(item.position);
                if distance > reach
                    || player.is_dead()
                    || item.origin == ItemOrigin::Thrown(player.id)
                    || !player.inventory.has_room_for(&item.stack)
                {
                    return None;
                }
                let eyes = player.eye_position();
                let just_mined = item.origin == ItemOrigin::Mined(player.id)
                    && item.age_ticks < MINED_SIGHT_TICKS;
                let seen = [player.position, eyes]
                    .into_iter()
                    .find(|&to| line_of_sight(chunks, item.position, to))
                    .or(just_mined.then_some(eyes))?;
                let near = 1.0 - distance / reach;
                let way = (seen - item.position).normalize_or_zero();
                Some((distance, way * (ITEM_SPEED.0 + ITEM_SPEED.1 * near)))
            };
            let miner = match item.origin {
                ItemOrigin::Mined(miner) if item.age_ticks >= MINED_PULL_TICKS => {
                    players.get(&miner)
                }
                _ => None,
            };
            let pulled = miner
                .and_then(|miner| pull(miner, MINED_REACH))
                .or_else(|| {
                    if !item.can_be_picked_up() {
                        return None;
                    }
                    players
                        .values()
                        .filter_map(|player| pull(player, ITEM_REACH))
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                });
            if let Some((_, velocity)) = pulled.filter(|_| !is_carried(item, chunks)) {
                item.velocity = velocity;
                item.on_ground = false;
            }
        }
    }

    /// Drops the items of `broken` as `drop_block_items`, for `miner`, who broke it: they fly to
    /// it (`attract_items`).
    pub fn drop_mined(&mut self, broken: &BrokenBlock, miner: PlayerId, rng: &mut impl Rng) {
        let first = self.next_id;
        self.drop_block_items(broken, rng);
        for id in first..self.next_id {
            if let Some(item) = self.items.get_mut(&id) {
                item.origin = ItemOrigin::Mined(miner);
            }
        }
    }

    /// Drops the items of `broken` if it was harvested, and what it held if it was a chest or a
    /// furnace, at its centre, each thrown in a random direction.
    pub fn drop_block_items(&mut self, broken: &BrokenBlock, rng: &mut impl Rng) {
        if self.off {
            return;
        }
        let centre = broken.position.as_vec3() + HALF_BLOCK;
        let nb_drops = u32::from(broken.harvested);
        let drops = broken
            .block
            .get_drops(nb_drops)
            .into_iter()
            .map(|(item_id, nb)| ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb,
            });
        let contents = broken
            .contents
            .iter()
            .flat_map(|contents| contents.stacks());
        let furnace = broken.furnace.iter().flat_map(|furnace| furnace.stacks());
        // Leaves sometimes hold a sapling
        let sapling = broken
            .block
            .sapling()
            .filter(|_| broken.harvested && rng.gen_ratio(1, 12))
            .map(|item_id| ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            });
        // An apple tree's leaves hold an apple now and then, and an oak's, rarely, the sapling
        // of an apple tree
        let fruit = match broken.block {
            BlockId::AppleLeaves if rng.gen_ratio(1, 4) => Some(ItemId::Apple),
            BlockId::OakLeaves if rng.gen_ratio(1, 60) => Some(ItemId::AppleSapling),
            _ => None,
        }
        .filter(|_| broken.harvested)
        .map(|item_id| ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb: 1,
        });
        if broken.harvested {
            self.drop_orb(broken.block.experience(), centre, rng);
        }
        for stack in drops
            .chain(sapling)
            .chain(fruit)
            .chain(contents)
            .chain(furnace)
        {
            self.spawn(DroppedItem::new(stack, centre, pop_velocity(rng)));
        }
    }

    /// Drops `stack` at `centre`, thrown in a random direction, as a block's drops.
    pub fn drop_at(&mut self, stack: ItemStack, centre: Vec3, rng: &mut impl Rng) {
        if !self.off {
            self.spawn(DroppedItem::new(stack, centre, pop_velocity(rng)));
        }
    }

    /// Drops `stack`, which `player` had no room for, thrown from the middle of its box toward
    /// where it looks.
    pub fn drop_from_player(&mut self, stack: ItemStack, player: &Player) {
        self.spawn(DroppedItem::new(
            stack,
            player.position,
            throw_velocity(player, OVERFLOW_SPEED),
        ));
    }

    /// Throws `stack`, which `player` threw out of its inventory, from the middle of its box
    /// toward where it looks, farther than `drop_from_player` does: it cannot be picked up for
    /// `THROWN_PICKUP_DELAY_TICKS`, and never flies back to the player.
    pub fn throw_from_player(&mut self, stack: ItemStack, player: &Player) {
        self.spawn(DroppedItem {
            pickup_delay_ticks: THROWN_PICKUP_DELAY_TICKS,
            origin: ItemOrigin::Thrown(player.id),
            ..DroppedItem::new(stack, player.position, throw_velocity(player, THROWN_SPEED))
        });
    }

    /// Drops all that dead `player` held where it died, each stack popping in a random
    /// direction, unless its game mode keeps the inventory (creative never drops) or the rules do
    /// (`item_drops` off, `keep_inventory` on): its slots but
    /// the accessories', which it keeps (`Inventory::take_dropped_at_death`), its crafting grid
    /// and the stack of its cursor; and an orb of its experience, which it loses
    /// (`Experience::lose_at_death`). The inventory is closed. Returns how many stacks fell.
    pub fn drop_on_death(&mut self, player: &mut Player, rng: &mut impl Rng) -> usize {
        if !player.is_dead() || !player.game_mode.takes_damage() || self.off || self.keep_inventory
        {
            return 0;
        }
        let points = player.experience.lose_at_death();
        self.drop_orb(points, player.position, rng);
        let inventory = &mut player.inventory;
        let stacks: Vec<_> = inventory
            .take_dropped_at_death()
            .into_iter()
            .chain(inventory.floating.take())
            .filter(|stack| stack.nb > 0)
            .collect();
        inventory.close_blocks();
        for &stack in &stacks {
            self.spawn(DroppedItem::new(stack, player.position, pop_velocity(rng)));
        }
        stacks.len()
    }

    /// One fixed step of every item: it ages, moves, and vanishes once too old or out of the
    /// world. Every `MERGE_INTERVAL_TICKS` steps, the items lying together merge.
    pub fn step(&mut self, chunks: &ChunkMap, delta: f32) {
        let mut gone = Vec::new();
        let void = void_y(chunks.floor());
        for (&id, item) in self.items.iter_mut() {
            item.age_ticks = item.age_ticks.saturating_add(1);
            if item.age_ticks >= LIFETIME_TICKS || item.position.y < void {
                gone.push(id);
                continue;
            }
            let before = item.position;
            match burning_in(item, chunks) {
                Some(_) if !item.stack.item_id.is_fireproof() => {
                    gone.push(id);
                    continue;
                }
                // What does not burn floats up out of the lava, to be fished back
                Some(BlockId::Lava) => {
                    // Its rise beats the gravity the step adds
                    let lift = LAVA_FLOAT_SPEED - GRAVITY * delta;
                    item.velocity.y = item.velocity.y.max(lift);
                    item.on_ground = false;
                }
                _ => {}
            }
            step_dropped_item(item, chunks, delta);
            if item.position.distance(before) > MOVE_EPSILON {
                self.moved.insert(id);
            }
        }
        for id in gone {
            self.remove(id, ItemRemoval::Gone);
        }

        self.steps += 1;
        if self.steps.is_multiple_of(MERGE_INTERVAL_TICKS) {
            self.merge();
        }
    }

    /// Adds each item resting on the ground, and each orb, to the stack of an older one of the same kind
    /// within `MERGE_RADIUS`, when the two fit in one stack. Each item is matched against those
    /// of the cells around its own only (`MERGE_CELL`), in the order of their ids.
    pub(super) fn merge(&mut self) {
        let mut ids: Vec<_> = self
            .items
            .iter()
            .filter(|(_, item)| item.on_ground || item.is_orb())
            .map(|(&id, _)| id)
            .collect();
        // The older item, the one with the lower id, takes the other
        ids.sort_unstable();
        let grid = self.grid(&ids, MERGE_CELL);
        let mut near = Vec::new();
        for &into in &ids {
            // Gone into an older one
            let Some(target) = self.items.get(&into) else {
                continue;
            };
            let cell = cell_of(target.position, MERGE_CELL);
            near.clear();
            for offset in NEIGHBOURS {
                if let Some(listed) = grid.get(&(cell + offset)) {
                    near.extend(listed.iter().copied().filter(|&from| from > into));
                }
            }
            near.sort_unstable();
            for &from in &near {
                let (Some(target), Some(source)) = (self.items.get(&into), self.items.get(&from))
                else {
                    continue;
                };
                let radius = if target.is_orb() {
                    ORB_MERGE_RADIUS
                } else {
                    MERGE_RADIUS
                };
                if target.position.distance(source.position) > radius || !target.can_merge(source) {
                    continue;
                }
                let wait = target
                    .ticks_before_pickup()
                    .max(source.ticks_before_pickup());
                let (nb, age) = (source.stack.nb, source.age_ticks);
                let points = source.experience;
                let origin = target.origin.merged(source.origin);
                let target = self.items.get_mut(&into).expect("checked above");
                target.origin = origin;
                target.stack.nb += nb;
                target.experience = target.experience.saturating_add(points);
                // The merged stack lasts as long as the younger of the two, and waits as long
                // as the one that waits longer
                target.age_ticks = target.age_ticks.min(age);
                target.pickup_delay_ticks = target.age_ticks + wait;
                self.changed.insert(into);
                self.remove(from, ItemRemoval::Merged(into));
            }
        }
    }

    /// The items of `ids` by the cell of side `side` they lie in, each cell's in the order of
    /// `ids`.
    fn grid(&self, ids: &[DroppedItemId], side: f32) -> HashMap<IVec3, Vec<DroppedItemId>> {
        let mut grid: HashMap<IVec3, Vec<DroppedItemId>> = HashMap::default();
        for &id in ids {
            grid.entry(cell_of(self.items[&id].position, side))
                .or_default()
                .push(id);
        }
        grid
    }

    /// Gives each item that can be picked up to a player close enough, in the order of their
    /// ids, and the points of each orb. A player with no room for the whole stack takes what fits.
    /// Each player is matched against the items of the cells its reach touches only
    /// (`PICKUP_CELL`).
    pub fn pick_up(&mut self, players: &mut HashMap<PlayerId, Player>) {
        let mut player_ids: Vec<_> = players.keys().copied().collect();
        player_ids.sort_unstable();
        let item_ids: Vec<_> = self.items.keys().copied().collect();
        let grid = self.grid(&item_ids, PICKUP_CELL);

        // Each item near a player, with that player, in the order of the items then of the
        // players: in the order the items were given before the grid
        let mut near = Vec::new();
        for &player_id in &player_ids {
            let player = &players[&player_id];
            // a spectator picks nothing up
            if player.is_dead() || player.game_mode.is_spectator() {
                continue;
            }
            let reach = pickup_reach(player);
            let low = cell_of(player.position - reach, PICKUP_CELL);
            let high = cell_of(player.position + reach, PICKUP_CELL);
            for x in low.x..=high.x {
                for y in low.y..=high.y {
                    for z in low.z..=high.z {
                        if let Some(listed) = grid.get(&IVec3::new(x, y, z)) {
                            near.extend(listed.iter().map(|&id| (id, player_id)));
                        }
                    }
                }
            }
        }
        near.sort_unstable();

        for (id, player_id) in near {
            // Picked up already by a player of a lower id
            let Some(item) = self.items.get(&id) else {
                continue;
            };
            let player = players.get_mut(&player_id).expect("listed above");
            if player.is_dead() || !item.can_be_picked_up() || !within_reach(player, item.position)
            {
                continue;
            }
            if item.is_orb() {
                player.experience.gain(item.experience);
                self.remove(id, ItemRemoval::PickedUp(player_id));
                continue;
            }
            let left = player.inventory.add_item_to_inventory(item.stack);
            if left == 0 {
                self.remove(id, ItemRemoval::PickedUp(player_id));
                continue;
            }
            if left != item.stack.nb {
                self.items.get_mut(&id).expect("still there").stack.nb = left;
                self.changed.insert(id);
            }
        }
    }

    /// The items by the chunk they lie in, listed once per broadcast for every client
    /// (`dropped_items_update`).
    pub fn by_chunk(&self) -> ItemChunks {
        let mut chunks: HashMap<IVec3, Vec<DroppedItemId>> = HashMap::default();
        for (&id, item) in &self.items {
            chunks
                .entry(world_position_to_chunk_position(item.position))
                .or_default()
                .push(id);
        }
        ItemChunks(chunks)
    }
}

/// The dropped items by the chunk they lie in (`DroppedItems::by_chunk`).
pub struct ItemChunks(HashMap<IVec3, Vec<DroppedItemId>>);

/// The offsets of a cell and of the 26 around it.
const NEIGHBOURS: [IVec3; 27] = {
    let mut offsets = [IVec3::ZERO; 27];
    let mut i = 0;
    while i < 27 {
        offsets[i] = IVec3::new(i as i32 % 3 - 1, i as i32 / 3 % 3 - 1, i as i32 / 9 - 1);
        i += 1;
    }
    offsets
};

/// The cell of side `side` that `position` lies in.
fn cell_of(position: Vec3, side: f32) -> IVec3 {
    (position / side).floor().as_ivec3()
}

/// `hundredths` of a point of experience in whole points: the rest is a chance of one more.
/// Whether `item` lies on a conveyor or a funnel, which takes it where it goes.
fn is_carried(item: &DroppedItem, chunks: &ChunkMap) -> bool {
    let bottom = item.position - Vec3::Y * DROPPED_ITEM_SIZE / 2.0;
    let under = (bottom - Vec3::Y * 0.05).floor().as_ivec3();
    item.on_ground
        && (conveyor_under(chunks, bottom).is_some() || working_funnel(chunks, under).is_some())
}

/// The lava or the fire `item` lies in, if any: it burns there, unless it is fireproof
/// (`ItemId::is_fireproof`). An orb never burns.
fn burning_in(item: &DroppedItem, chunks: &ChunkMap) -> Option<BlockId> {
    if item.is_orb() {
        return None;
    }
    let cell = item.position.floor().as_ivec3();
    let block = chunks.get_block(cell)?.id;
    matches!(block, BlockId::Lava | BlockId::Fire).then_some(block)
}

pub fn random_points(hundredths: u32, rng: &mut impl Rng) -> u32 {
    hundredths / 100 + u32::from(rng.gen_range(0..100) < hundredths % 100)
}

/// The velocity of an item popping out of its block.
fn pop_velocity(rng: &mut impl Rng) -> Vec3 {
    Vec3::new(
        rng.gen_range(-POP_HORIZONTAL_SPEED..=POP_HORIZONTAL_SPEED),
        POP_UPWARD_SPEED,
        rng.gen_range(-POP_HORIZONTAL_SPEED..=POP_HORIZONTAL_SPEED),
    )
}

/// The velocity of an item thrown by `player`: `speed` toward where it looks, along the ground,
/// and up as an item popping out of its block.
fn throw_velocity(player: &Player, speed: f32) -> Vec3 {
    let ahead = player
        .camera_transform
        .forward()
        .with_y(0.0)
        .normalize_or_zero();
    ahead * speed + Vec3::Y * POP_UPWARD_SPEED
}

/// Whether the box of an item at `position` touches the box of `player` grown by
/// `PICKUP_REACH`.
pub fn within_reach(player: &Player, position: Vec3) -> bool {
    let distance = (position - player.position).abs();
    distance.cmple(pickup_reach(player)).all()
}

/// How far from the centre of `player` the centre of an item within its reach lies at most,
/// along each axis.
fn pickup_reach(player: &Player) -> Vec3 {
    player.half_size() + PICKUP_REACH + Vec3::splat(DROPPED_ITEM_SIZE / 2.0)
}

/// What the client of a player that has the chunks `sent_chunks` must be told: the items in
/// those chunks that it lacks or that `changed`, then the items it has that are `removed` or
/// no longer in its chunks. `sent_items`, the items it has, is kept up to date. Only the items
/// it has, and those of the chunks of `by_chunk` it has, are looked at: not every item of the
/// world for every client.
pub fn dropped_items_update(
    items: &DroppedItems,
    by_chunk: &ItemChunks,
    changed: &HashSet<DroppedItemId>,
    removed: &[(DroppedItemId, ItemRemoval)],
    sent_chunks: &HashSet<IVec3>,
    sent_items: &mut HashSet<DroppedItemId>,
) -> DroppedItemsUpdate {
    let mut update = DroppedItemsUpdate::default();
    for &(id, why) in removed {
        if sent_items.remove(&id) {
            update.removals.push((id, why));
        }
    }

    // Those it has that left its chunks
    let mut gone: Vec<_> = sent_items
        .iter()
        .copied()
        .filter(|id| {
            items.items.get(id).is_some_and(|item| {
                !sent_chunks.contains(&world_position_to_chunk_position(item.position))
            })
        })
        .collect();
    gone.sort_unstable();
    for &id in &gone {
        sent_items.remove(&id);
    }

    let mut upserts = Vec::new();
    for (chunk, ids) in &by_chunk.0 {
        if !sent_chunks.contains(chunk) {
            continue;
        }
        for &id in ids {
            if sent_items.insert(id) || changed.contains(&id) {
                upserts.push(id);
            }
        }
    }
    upserts.sort_unstable();
    update.upserts = upserts
        .into_iter()
        .map(|id| {
            let item = &items.items[&id];
            (
                id,
                DroppedItemState {
                    stack: item.stack,
                    position: item.position,
                    velocity: item.velocity,
                    passes: item.passes,
                    experience: item.experience,
                },
            )
        })
        .collect();
    update
        .removals
        .extend(gone.into_iter().map(|id| (id, ItemRemoval::Gone)));
    update
}

/// Draws the orbs and the items to the players, and moves the dropped items, once per tick.
pub fn dropped_items_physics_system(mut world_map: ResMut<ServerWorldMap>) {
    shared::perf_scope!("server.dropped_items");
    let world_map = world_map.as_mut();
    world_map.dropped_items.attract_orbs(&world_map.players);
    world_map
        .dropped_items
        .attract_items(&world_map.players, &world_map.chunks);
    world_map
        .dropped_items
        .step(&world_map.chunks, shared::WORLD_TICK_SECS);
}

/// Drops the inventory of each player who died in this tick, before anyone picks it up.
pub fn drop_on_death_system(mut world_map: ResMut<ServerWorldMap>) {
    let ServerWorldMap {
        players,
        dropped_items,
        ..
    } = world_map.as_mut();
    let mut rng = rand::thread_rng();
    for player in players.values_mut() {
        let dropped = dropped_items.drop_on_death(player, &mut rng);
        if dropped > 0 {
            info!("{} died and dropped {dropped} stacks", player.name);
        }
    }
}

/// Gives the items lying near the players to them, after the inputs of the tick moved them.
pub fn pickup_dropped_items_system(mut world_map: ResMut<ServerWorldMap>) {
    let world_map = world_map.as_mut();
    world_map.dropped_items.pick_up(&mut world_map.players);
}

#[cfg(test)]
impl DroppedItems {
    fn len(&self) -> usize {
        self.items.len()
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::{
        players::{
            armour::ArmourPiece,
            game_mode::{DamageSource, GameMode},
            inventory::ENGRAVING_SLOT,
            PLAYER_HEIGHT,
        },
        world::{
            global_block_to_chunk_pos, BlockId, ItemId, CRAFTING_GRID_START, PICKUP_DELAY_TICKS,
            THROWN_PICKUP_DELAY_TICKS,
        },
        MAX_INVENTORY_SLOTS,
    };

    const DELTA: f32 = 0.05;

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    /// An item resting on a floor at y = 64, old enough to be picked up.
    fn resting(item_id: ItemId, nb: u32, position: Vec3) -> DroppedItem {
        DroppedItem {
            on_ground: true,
            age_ticks: PICKUP_DELAY_TICKS,
            ..DroppedItem::new(stack(item_id, nb), position, Vec3::ZERO)
        }
    }

    fn floor() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, 48, -16), IVec3::new(15, 79, 15));
        world.fill_box(
            IVec3::new(-16, 63, -16),
            IVec3::new(15, 63, 15),
            BlockId::Stone,
        );
        world
    }

    const ON_FLOOR: Vec3 = Vec3::new(0.5, 64.0 + DROPPED_ITEM_SIZE / 2.0, 0.5);

    fn player_at(id: PlayerId, position: Vec3) -> HashMap<PlayerId, Player> {
        let player = Player::new(id, "p".into(), position, Transform::default());
        HashMap::from([(id, player)])
    }

    #[test]
    fn what_a_player_has_no_room_for_is_thrown_ahead_of_it() {
        let mut items = DroppedItems::default();
        let position = Vec3::new(0.5, 65.0, 0.5);
        // Looking down to the east: the item goes east, and up first
        let camera =
            Transform::from_translation(position).looking_to(Vec3::new(1.0, -1.0, 0.0), Vec3::Y);
        let player = Player::new(1, "p".into(), position, camera);

        items.drop_from_player(stack(ItemId::WaterBucket, 1), &player);

        let item = items.items.values().next().unwrap();
        assert_eq!(item.stack, stack(ItemId::WaterBucket, 1));
        assert_eq!(item.position, position);
        assert!(
            item.velocity.x > 0.0 && item.velocity.y > 0.0,
            "{}",
            item.velocity
        );
        assert!(item.velocity.z.abs() < 1e-5, "{}", item.velocity);
        assert!(!item.can_be_picked_up());
        assert_eq!(item.pickup_delay_ticks, PICKUP_DELAY_TICKS);
    }

    /// A player standing on the floor at y = 64, looking east.
    fn thrower() -> Player {
        let position = Vec3::new(0.5, 64.0 + PLAYER_HEIGHT / 2.0, 0.5);
        let camera = Transform::from_translation(position).looking_to(Vec3::X, Vec3::Y);
        Player::new(1, "p".into(), position, camera)
    }

    #[test]
    fn a_thrown_item_waits_two_seconds_before_it_can_be_picked_up() {
        assert_eq!(THROWN_PICKUP_DELAY_TICKS as f32 * DELTA, 2.0);
        let world = floor();
        let mut items = DroppedItems::default();
        items.throw_from_player(stack(ItemId::Dirt, 1), &thrower());
        let id = *items.items.keys().next().unwrap();
        for tick in 0..THROWN_PICKUP_DELAY_TICKS {
            assert!(!items.get(id).unwrap().can_be_picked_up(), "tick {tick}");
            items.step(&world, DELTA);
        }
        assert!(items.get(id).unwrap().can_be_picked_up());
    }

    #[test]
    fn a_thrown_item_comes_to_rest_ahead_out_of_the_reach_of_its_thrower() {
        let world = floor();
        let mut items = DroppedItems::default();
        let player = thrower();
        items.throw_from_player(stack(ItemId::Dirt, 1), &player);
        for _ in 0..100 {
            items.step(&world, DELTA);
        }

        let item = items.items.values().next().unwrap();
        assert!(item.on_ground && item.velocity.length() < 0.01, "{item:?}");
        let ahead = item.position - player.position;
        assert!(ahead.z.abs() < 1e-4, "{ahead}");
        assert!(ahead.x < 4.0, "{ahead}");
        assert!(!within_reach(&player, item.position), "{ahead}");
    }

    #[test]
    fn merged_items_keep_the_longer_wait_left() {
        let thrown = |item: DroppedItem| DroppedItem {
            pickup_delay_ticks: THROWN_PICKUP_DELAY_TICKS,
            ..item
        };
        let world = floor();
        // The younger one was just thrown, and waits 20 ticks more at the merge
        let mut items = DroppedItems::default();
        let older = items.spawn(DroppedItem {
            age_ticks: 500,
            ..resting(ItemId::Dirt, 3, ON_FLOOR)
        });
        items.spawn(thrown(DroppedItem {
            age_ticks: 10,
            ..resting(ItemId::Dirt, 2, ON_FLOOR + Vec3::X * 0.3)
        }));
        // The older one was thrown, and waits 25 ticks more; the younger one can be picked up
        let mut other = DroppedItems::default();
        let older_thrown = other.spawn(thrown(DroppedItem {
            age_ticks: 5,
            ..resting(ItemId::Dirt, 3, ON_FLOOR)
        }));
        other.spawn(DroppedItem {
            age_ticks: PICKUP_DELAY_TICKS,
            ..resting(ItemId::Dirt, 2, ON_FLOOR + Vec3::X * 0.3)
        });
        for _ in 0..MERGE_INTERVAL_TICKS {
            items.step(&world, DELTA);
            other.step(&world, DELTA);
        }

        for (items, into, left) in [(&items, older, 20), (&other, older_thrown, 25)] {
            assert_eq!(items.len(), 1);
            let merged = items.get(into).unwrap();
            assert_eq!(merged.stack.nb, 5);
            assert_eq!(merged.pickup_delay_ticks - merged.age_ticks, left);
        }
    }

    #[test]
    fn an_item_thrown_through_a_portal_is_picked_up_on_the_other_side() {
        use shared::world::{FaceDirection, Portal, PortalColor};
        // A wall facing south 4 blocks north with the blue portal, x in 0..2; a wall facing west
        // at x = 10 with the orange one, z in 0..2: north into the blue is west out of the orange
        let mut world = floor();
        world.fill_box(
            IVec3::new(-3, 64, -4),
            IVec3::new(4, 68, -4),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(10, 64, -6),
            IVec3::new(10, 68, 6),
            BlockId::Stone,
        );
        let portal = |color, anchor, face| Portal {
            owner: 7,
            color,
            anchor,
            face,
            up: FaceDirection::PlusY,
        };
        world.portals_mut().insert(portal(
            PortalColor::Blue,
            IVec3::new(0, 64, -4),
            FaceDirection::PlusZ,
        ));
        world.portals_mut().insert(portal(
            PortalColor::Orange,
            IVec3::new(10, 64, 0),
            FaceDirection::MinusX,
        ));
        // The thrower stands against the blue portal, looking north
        let at = Vec3::new(1.0, 64.9, -2.6);
        let camera = Transform::from_translation(at).looking_to(Vec3::NEG_Z, Vec3::Y);
        let thrower = Player::new(1, "thrower".into(), at, camera);
        let mut items = DroppedItems::default();
        items.drop_from_player(stack(ItemId::WaterBucket, 1), &thrower);

        // A second player waits west of the orange portal, the thrower being out of its reach
        let waiting = Vec3::new(8.5, 64.9, 1.0);
        let mut players = HashMap::from([(
            2,
            Player::new(2, "catcher".into(), waiting, Transform::default()),
        )]);
        for _ in 0..40 {
            items.step(&world, DELTA);
            items.pick_up(&mut players);
        }
        assert!(items.is_empty(), "{:?}", items.to_saved());
        assert_eq!(items.take_changes().1, vec![(0, ItemRemoval::PickedUp(2))]);
        assert_eq!(
            players[&2].inventory.inner.get(&0).copied(),
            Some(stack(ItemId::WaterBucket, 1))
        );
    }

    #[test]
    fn a_broken_block_drops_its_items_at_its_centre() {
        let mut items = DroppedItems::default();
        let broken = BrokenBlock {
            position: IVec3::new(3, 64, -2),
            block: BlockId::Dirt,
            contents: None,
            furnace: None,
            harvested: true,
        };
        items.drop_block_items(&broken, &mut StdRng::seed_from_u64(1));

        assert_eq!(items.len(), 1);
        let (&id, item) = items.items.iter().next().unwrap();
        assert_eq!(item.stack, stack(ItemId::Dirt, 1));
        assert_eq!(item.position, Vec3::new(3.5, 64.5, -1.5));
        assert!(item.velocity.y > 0.0);
        assert!(!item.can_be_picked_up());
        assert_eq!(items.take_changes().0, HashSet::from([id]));
    }

    #[test]
    fn a_broken_chest_drops_what_it_held_with_itself() {
        let mut items = DroppedItems::default();
        let mut contents = shared::world::Container::default();
        contents.slots[2] = Some(stack(ItemId::Stone, 12));
        contents.slots[20] = Some(stack(ItemId::Dirt, 64));
        let broken = BrokenBlock {
            position: IVec3::new(3, 64, -2),
            block: BlockId::Chest,
            contents: Some(contents),
            furnace: None,
            harvested: true,
        };
        items.drop_block_items(&broken, &mut StdRng::seed_from_u64(1));

        let mut dropped: Vec<ItemStack> = items.items.values().map(|item| item.stack).collect();
        dropped.sort_by_key(|stack| stack.item_id);
        assert_eq!(
            dropped,
            [
                stack(ItemId::Dirt, 64),
                stack(ItemId::Stone, 12),
                stack(ItemId::Chest, 1)
            ]
        );
    }

    #[test]
    fn a_broken_furnace_drops_its_three_stacks_even_without_a_pickaxe() {
        let mut items = DroppedItems::default();
        let furnace = shared::world::Furnace {
            input: Some(stack(ItemId::Sand, 3)),
            fuel: Some(stack(ItemId::Coal, 2)),
            output: Some(stack(ItemId::Glass, 5)),
            ..Default::default()
        };
        let broken = BrokenBlock {
            position: IVec3::new(3, 64, -2),
            block: BlockId::LitFurnace,
            contents: None,
            furnace: Some(furnace),
            harvested: false,
        };
        items.drop_block_items(&broken, &mut StdRng::seed_from_u64(1));

        let mut dropped: Vec<ItemStack> = items.items.values().map(|item| item.stack).collect();
        dropped.sort_by_key(|stack| stack.item_id);
        assert_eq!(
            dropped,
            [
                stack(ItemId::Sand, 3),
                stack(ItemId::Glass, 5),
                stack(ItemId::Coal, 2)
            ]
        );
    }

    #[test]
    fn a_block_broken_without_its_tool_drops_nothing() {
        let mut items = DroppedItems::default();
        let broken = BrokenBlock {
            position: IVec3::new(3, 64, -2),
            block: BlockId::Stone,
            contents: None,
            furnace: None,
            harvested: false,
        };
        items.drop_block_items(&broken, &mut StdRng::seed_from_u64(1));
        assert_eq!(items.len(), 0);
    }

    #[test]
    fn a_worn_tool_dropped_from_a_chest_keeps_its_wear() {
        let mut items = DroppedItems::default();
        let worn = ItemStack {
            item_type: shared::world::ItemType::Tool { wear: 17 },
            ..stack(ItemId::WoodenPickaxe, 1)
        };
        let mut contents = shared::world::Container::default();
        contents.slots[0] = Some(worn);
        let broken = BrokenBlock {
            position: IVec3::new(3, 64, -2),
            block: BlockId::Chest,
            contents: Some(contents),
            furnace: None,
            harvested: true,
        };
        items.drop_block_items(&broken, &mut StdRng::seed_from_u64(1));
        assert!(items.items.values().any(|item| item.stack == worn));
    }

    #[test]
    fn an_item_at_rest_is_not_sent_again() {
        let world = floor();
        let mut items = DroppedItems::default();
        items.spawn(DroppedItem::new(
            stack(ItemId::Dirt, 1),
            ON_FLOOR + Vec3::Y,
            Vec3::ZERO,
        ));
        for _ in 0..40 {
            items.step(&world, DELTA);
        }
        items.take_changes();
        items.take_moves();
        items.step(&world, DELTA);
        assert!(items.take_changes().0.is_empty());
        assert!(items.take_moves().0.is_empty());
    }

    #[test]
    fn a_falling_item_only_moves_then_is_sent_whole_once_at_rest() {
        let world = floor();
        let mut items = DroppedItems::default();
        let id = items.spawn(DroppedItem::new(
            stack(ItemId::Dirt, 1),
            ON_FLOOR + Vec3::Y,
            Vec3::ZERO,
        ));
        assert_eq!(items.take_changes().0, HashSet::from([id]));
        items.step(&world, DELTA);
        // Its fall is a motion, not a change: it is not sent whole again
        assert!(items.take_changes().0.is_empty());
        assert_eq!(items.take_moves(), (HashSet::from([id]), vec![]));
        let mut rested = Vec::new();
        for _ in 0..40 {
            items.step(&world, DELTA);
            rested.extend(items.take_moves().1);
        }
        assert_eq!(rested, vec![id], "sent whole once, where it lies");
    }

    #[test]
    fn items_vanish_once_too_old() {
        let world = floor();
        let mut items = DroppedItems::default();
        let id = items.spawn(DroppedItem {
            age_ticks: LIFETIME_TICKS - 1,
            ..resting(ItemId::Dirt, 1, ON_FLOOR)
        });
        items.take_changes();
        items.step(&world, DELTA);
        assert!(items.is_empty());
        assert_eq!(items.take_changes().1, vec![(id, ItemRemoval::Gone)]);
    }

    #[test]
    fn items_burn_in_lava_and_fire_but_the_emberforged_gear_floats_up() {
        let mut world = floor();
        world.fill_box(IVec3::new(0, 64, 0), IVec3::new(1, 64, 0), BlockId::Lava);
        world.fill_box(IVec3::new(3, 64, 0), IVec3::new(3, 64, 0), BlockId::Fire);
        let mut items = DroppedItems::default();
        let dirt = items.spawn(resting(ItemId::Dirt, 3, ON_FLOOR));
        let burnt = items.spawn(resting(ItemId::Stick, 1, ON_FLOOR + Vec3::X * 3.0));
        let sword = items.spawn(resting(ItemId::EmberforgedSword, 1, ON_FLOOR + Vec3::X));
        let ember = items.spawn(resting(ItemId::MotherEmber, 4, ON_FLOOR + Vec3::X * 3.0));
        items.take_changes();
        for _ in 0..120 {
            items.step(&world, DELTA);
        }
        let removed = items.take_changes().1;
        assert!(removed.contains(&(dirt, ItemRemoval::Gone)));
        assert!(removed.contains(&(burnt, ItemRemoval::Gone)));
        assert!(items.get(ember).is_some(), "fireproof in fire");
        let floating = items.get(sword).expect("fireproof in lava");
        assert!(floating.position.y > 64.5, "{}", floating.position.y);
    }

    #[test]
    fn two_items_of_the_same_kind_merge_into_the_older_one() {
        let world = floor();
        let mut items = DroppedItems::default();
        let older = items.spawn(resting(ItemId::Dirt, 3, ON_FLOOR));
        let younger = items.spawn(resting(ItemId::Dirt, 2, ON_FLOOR + Vec3::X * 0.3));
        let other = items.spawn(resting(ItemId::Stone, 1, ON_FLOOR - Vec3::X * 0.3));
        items.take_changes();
        for _ in 0..MERGE_INTERVAL_TICKS {
            items.step(&world, DELTA);
        }

        assert_eq!(items.len(), 2);
        assert_eq!(items.get(older).unwrap().stack.nb, 5);
        assert_eq!(items.get(other).unwrap().stack.nb, 1);
        let (changed, removed) = items.take_changes();
        assert!(changed.contains(&older));
        assert_eq!(removed, vec![(younger, ItemRemoval::Merged(older))]);
    }

    #[test]
    fn items_that_would_overflow_a_stack_do_not_merge() {
        let world = floor();
        let mut items = DroppedItems::default();
        items.spawn(resting(ItemId::Dirt, 60, ON_FLOOR));
        items.spawn(resting(ItemId::Dirt, 5, ON_FLOOR + Vec3::X * 0.3));
        for _ in 0..MERGE_INTERVAL_TICKS {
            items.step(&world, DELTA);
        }
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn a_player_picks_up_an_item_within_reach_once_the_delay_is_over() {
        let mut players = player_at(7, ON_FLOOR + Vec3::new(1.2, 0.9, 0.0));
        let mut items = DroppedItems::default();
        let id = items.spawn(DroppedItem {
            age_ticks: PICKUP_DELAY_TICKS - 1,
            ..resting(ItemId::Dirt, 4, ON_FLOOR)
        });
        items.take_changes();

        items.pick_up(&mut players);
        assert_eq!(items.len(), 1, "picked up before the delay");

        items.step(&floor(), DELTA);
        items.pick_up(&mut players);
        assert!(items.is_empty());
        assert_eq!(players[&7].inventory.inner[&0], stack(ItemId::Dirt, 4));
        assert_eq!(items.take_changes().1, vec![(id, ItemRemoval::PickedUp(7))]);
    }

    /// Steps the world of `items` for `ticks`, as the systems of the server do.
    fn live(
        items: &mut DroppedItems,
        players: &mut HashMap<PlayerId, Player>,
        world: &ChunkMap,
        ticks: u32,
    ) {
        for _ in 0..ticks {
            items.attract_items(players, world);
            items.step(world, DELTA);
            items.pick_up(players);
        }
    }

    fn held(player: &Player, item_id: ItemId) -> u32 {
        player
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == item_id)
            .map(|stack| stack.nb)
            .sum()
    }

    #[test]
    fn a_block_broken_over_the_void_ends_in_the_inventory_of_its_breaker() {
        // A ledge the player stands at the edge of, the void east of it
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, 0, -16), IVec3::new(15, 79, 15));
        world.fill_box(
            IVec3::new(-16, 63, -16),
            IVec3::new(0, 63, 15),
            BlockId::Stone,
        );
        let feet = Vec3::new(0.7, 64.0, 0.5);
        let (mut broken_blocks, mut lost) = (0, Vec::new());
        for x in 1..=5 {
            for y in 62..=67 {
                for z in -3..=3 {
                    let position = IVec3::new(x, y, z);
                    let at = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
                    let eyes = player_at(7, at)[&7].eye_position();
                    let centre = position.as_vec3() + HALF_BLOCK;
                    if eyes.distance(centre) > INTERACTION_DISTANCE
                        || !line_of_sight(&world, eyes, centre)
                    {
                        continue;
                    }
                    for seed in 0..5 {
                        let mut players = player_at(7, at);
                        let mut items = DroppedItems::default();
                        let broken = BrokenBlock {
                            position,
                            block: BlockId::Dirt,
                            contents: None,
                            furnace: None,
                            harvested: true,
                        };
                        items.drop_mined(&broken, 7, &mut StdRng::seed_from_u64(seed));
                        live(&mut items, &mut players, &world, 60);
                        broken_blocks += 1;
                        if held(&players[&7], ItemId::Dirt) == 0 {
                            lost.push((position, seed));
                        }
                    }
                }
            }
        }
        assert!(broken_blocks > 0);
        // Almost always: one caught under the ledge now and then is no bug
        assert!(
            lost.len() * 50 <= broken_blocks,
            "{} of {broken_blocks}: {lost:?}",
            lost.len()
        );
    }

    #[test]
    fn an_item_flies_to_the_nearest_player_with_room_for_it() {
        let world = floor();
        let mut players = player_at(1, ON_FLOOR + Vec3::new(-2.6, 0.8, 0.0));
        players.extend(player_at(2, ON_FLOOR + Vec3::new(2.3, 0.8, 0.0)));
        let mut items = DroppedItems::default();
        items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR));
        live(&mut items, &mut players, &world, 40);
        assert_eq!(held(&players[&2], ItemId::Dirt), 1);
        // The nearest has no room left: the other gets the next one
        for slot in 0..MAX_INVENTORY_SLOTS {
            let full = stack(ItemId::Stone, ItemId::Stone.get_max_stack());
            let inventory = &mut players.get_mut(&2).unwrap().inventory;
            inventory.inner.insert(slot, full);
        }
        items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR));
        live(&mut items, &mut players, &world, 40);
        assert_eq!(held(&players[&1], ItemId::Dirt), 1);
        // Neither has: it stays where it lies
        players.remove(&1);
        let left = items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR));
        live(&mut items, &mut players, &world, 40);
        assert!(items.get(left).unwrap().position.distance(ON_FLOOR) < 0.01);
    }

    #[test]
    fn no_item_is_drawn_through_a_wall_off_a_conveyor_nor_from_a_mods_generator() {
        let mut world = floor();
        world.fill_box(IVec3::new(1, 64, -8), IVec3::new(1, 70, 8), BlockId::Stone);
        let mut players = player_at(7, ON_FLOOR + Vec3::new(2.3, 0.8, 0.0));
        let mut items = DroppedItems::default();
        let walled = items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR));
        live(&mut items, &mut players, &world, 40);
        assert!(items.get(walled).unwrap().position.distance(ON_FLOOR) < 0.01);

        let mut world = floor();
        world.set_block(
            IVec3::new(0, 64, 0),
            shared::world::BlockData::new(BlockId::Conveyor, shared::world::BlockDirection::Front),
        );
        let mut items = DroppedItems::default();
        let belt = ON_FLOOR + Vec3::Y * shared::world::logistics::CONVEYOR_HEIGHT;
        let carried = items.spawn(resting(ItemId::Dirt, 1, belt));
        items.attract_items(&players, &world);
        assert_eq!(items.get(carried).unwrap().velocity, Vec3::ZERO);

        let world = floor();
        let mut items = DroppedItems::default();
        let placed = items.spawn(DroppedItem {
            origin: ItemOrigin::Placed,
            ..resting(ItemId::Dirt, 1, ON_FLOOR)
        });
        live(&mut items, &mut players, &world, 40);
        assert!(items.get(placed).unwrap().position.distance(ON_FLOOR) < 0.01);
    }

    #[test]
    fn a_thrown_item_never_flies_back_to_its_thrower_but_to_a_friend() {
        let world = floor();
        let mut players = HashMap::from([(1, thrower())]);
        let mut items = DroppedItems::default();
        items.throw_from_player(stack(ItemId::Dirt, 1), &players[&1]);
        live(&mut items, &mut players, &world, 200);
        assert_eq!(held(&players[&1], ItemId::Dirt), 0);
        let lies = items.items.values().next().unwrap().position;
        players.extend(player_at(2, lies + Vec3::new(2.5, 0.8, 0.0)));
        live(&mut items, &mut players, &world, 40);
        assert_eq!(held(&players[&2], ItemId::Dirt), 1);
    }

    #[test]
    fn a_player_too_far_picks_nothing_up() {
        let mut players = player_at(7, ON_FLOOR + Vec3::new(3.0, 0.9, 0.0));
        let mut items = DroppedItems::default();
        items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR));
        items.pick_up(&mut players);
        assert_eq!(items.len(), 1);
        assert!(players[&7].inventory.inner.is_empty());
    }

    #[test]
    fn a_full_inventory_takes_what_fits_and_leaves_the_rest_on_the_ground() {
        let mut players = player_at(7, ON_FLOOR + Vec3::Y * 0.9);
        let inventory = &mut players.get_mut(&7).unwrap().inventory;
        for slot in 0..MAX_INVENTORY_SLOTS {
            inventory.inner.insert(slot, stack(ItemId::Stone, 64));
        }
        inventory.inner.insert(0, stack(ItemId::Dirt, 60));
        let mut items = DroppedItems::default();
        let id = items.spawn(resting(ItemId::Dirt, 10, ON_FLOOR));
        items.take_changes();

        items.pick_up(&mut players);

        assert_eq!(players[&7].inventory.inner[&0].nb, 64);
        assert_eq!(items.get(id).unwrap().stack.nb, 6);
        assert_eq!(items.take_changes().0, HashSet::from([id]));
    }

    #[test]
    fn a_client_is_told_how_many_portals_an_item_went_through() {
        let mut items = DroppedItems::default();
        let id = items.spawn(DroppedItem {
            passes: 2,
            ..resting(ItemId::Dirt, 1, ON_FLOOR)
        });
        let sent_chunks = HashSet::from([global_block_to_chunk_pos(&IVec3::new(0, 64, 0))]);
        let (changed, removed) = items.take_changes();
        let update = dropped_items_update(
            &items,
            &items.by_chunk(),
            &changed,
            &removed,
            &sent_chunks,
            &mut HashSet::new(),
        );
        assert_eq!(update.upserts.len(), 1);
        assert_eq!(update.upserts[0].0, id);
        assert_eq!(update.upserts[0].1.passes, 2);
    }

    #[test]
    fn a_client_is_told_of_the_items_in_its_chunks_only_and_of_their_removal() {
        let mut items = DroppedItems::default();
        let near = items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR));
        let far = items.spawn(resting(ItemId::Dirt, 1, ON_FLOOR + Vec3::X * 40.0));
        let sent_chunks = HashSet::from([global_block_to_chunk_pos(&IVec3::new(0, 64, 0))]);
        let mut sent_items = HashSet::new();

        let (changed, removed) = items.take_changes();
        let update = dropped_items_update(
            &items,
            &items.by_chunk(),
            &changed,
            &removed,
            &sent_chunks,
            &mut sent_items,
        );
        let upserted: Vec<_> = update.upserts.iter().map(|(id, _)| *id).collect();
        assert_eq!(upserted, vec![near]);
        assert_eq!(sent_items, HashSet::from([near]));

        // Nothing changed: nothing is sent
        let (changed, removed) = items.take_changes();
        let update = dropped_items_update(
            &items,
            &items.by_chunk(),
            &changed,
            &removed,
            &sent_chunks,
            &mut sent_items,
        );
        assert!(update.is_empty());

        // The client loses the chunk of the item
        let update = dropped_items_update(
            &items,
            &items.by_chunk(),
            &changed,
            &removed,
            &HashSet::new(),
            &mut sent_items,
        );
        assert_eq!(update.removals, vec![(near, ItemRemoval::Gone)]);

        // A removed item the client never had is not mentioned
        items.remove(far, ItemRemoval::Gone);
        let (changed, removed) = items.take_changes();
        let update = dropped_items_update(
            &items,
            &items.by_chunk(),
            &changed,
            &removed,
            &sent_chunks,
            &mut sent_items,
        );
        assert!(update.removals.is_empty());
    }

    #[test]
    fn saved_items_come_back_with_new_ids_and_unchanged() {
        let mut items = DroppedItems::default();
        items.spawn(resting(ItemId::Dirt, 3, ON_FLOOR));
        items.spawn(resting(ItemId::Stone, 1, ON_FLOOR + Vec3::X));
        let saved = items.to_saved();
        let loaded = DroppedItems::from_saved(saved.clone());
        assert_eq!(loaded.to_saved(), saved);
    }

    /// A survival player at `ON_FLOOR` holding a hotbar stack, a main stack, a cell of the
    /// crafting grid, the slot of the engraving table, boots and a cursor stack, with tables open.
    fn laden(game_mode: GameMode) -> Player {
        let mut player = Player::new(1, "p".into(), ON_FLOOR + Vec3::Y, Transform::default());
        player.game_mode = game_mode;
        let inventory = &mut player.inventory;
        inventory.inner.insert(0, stack(ItemId::IronSword, 1));
        inventory.inner.insert(20, stack(ItemId::Dirt, 40));
        inventory
            .inner
            .insert(CRAFTING_GRID_START, stack(ItemId::Stick, 2));
        inventory
            .inner
            .insert(ENGRAVING_SLOT, stack(ItemId::IronPickaxe, 1));
        inventory
            .inner
            .insert(ArmourPiece::Boots.slot(), stack(ItemId::LeatherBoots, 1));
        inventory.floating = Some(stack(ItemId::Cobblestone, 5));
        inventory.open_engraver = Some(IVec3::new(4, 64, 0));
        inventory.open_table = Some(IVec3::new(3, 64, 0));
        player
    }

    #[test]
    fn a_dead_survival_player_drops_its_whole_inventory_scattered_where_it_died() {
        let mut items = DroppedItems::default();
        let mut player = laden(GameMode::Survival);
        let mut rng = StdRng::seed_from_u64(3);
        // Alive, it keeps everything
        assert_eq!(items.drop_on_death(&mut player, &mut rng), 0);
        assert!(player.hurt(100, DamageSource::Fall));

        assert_eq!(items.drop_on_death(&mut player, &mut rng), 6);

        assert!(player.inventory.inner.is_empty());
        assert_eq!(player.inventory.floating, None);
        assert_eq!(player.inventory.open_table, None);
        assert_eq!(player.inventory.open_engraver, None);
        let mut dropped: Vec<_> = items.items.values().map(|item| item.stack).collect();
        dropped.sort_by_key(|stack| stack.item_id);
        let mut held = vec![
            stack(ItemId::IronSword, 1),
            stack(ItemId::Dirt, 40),
            stack(ItemId::Stick, 2),
            stack(ItemId::Cobblestone, 5),
            stack(ItemId::IronPickaxe, 1),
            stack(ItemId::LeatherBoots, 1),
        ];
        held.sort_by_key(|stack| stack.item_id);
        assert_eq!(dropped, held);
        for item in items.items.values() {
            assert_eq!(item.position, player.position);
            assert!(item.velocity.y > 0.0);
        }
        let directions: HashSet<_> = items
            .items
            .values()
            .map(|item| (item.velocity.x.to_bits(), item.velocity.z.to_bits()))
            .collect();
        assert_eq!(directions.len(), 6, "scattered");
        // Nothing is left to drop twice
        assert_eq!(items.drop_on_death(&mut player, &mut rng), 0);
        assert_eq!(items.len(), 6);
    }

    #[test]
    fn creative_never_drops_its_inventory() {
        let mut items = DroppedItems::default();
        let mut player = laden(GameMode::Creative);
        player.health = 0;
        assert_eq!(
            items.drop_on_death(&mut player, &mut StdRng::seed_from_u64(3)),
            0
        );
        assert!(items.is_empty());
        assert_eq!(player.inventory.inner.len(), 5);
    }

    #[test]
    fn a_dead_player_does_not_pick_its_items_back_up_and_its_respawned_self_does() {
        let world = floor();
        let mut items = DroppedItems::default();
        let mut players = player_at(1, ON_FLOOR + Vec3::Y * PLAYER_HEIGHT / 2.0);
        let player = players.get_mut(&1).unwrap();
        player.inventory.inner.insert(0, stack(ItemId::Dirt, 3));
        player.hurt(100, DamageSource::Lava);
        items.drop_on_death(player, &mut StdRng::seed_from_u64(1));
        let died_at = player.position;
        for _ in 0..40 {
            items.step(&world, DELTA);
            items.pick_up(&mut players);
        }
        assert_eq!(items.len(), 1, "still lying there");
        let item = items.items.values().next().unwrap();
        assert!(item.position.with_y(0.0).distance(died_at.with_y(0.0)) < 2.0);

        players.get_mut(&1).unwrap().respawn(item.position);
        items.pick_up(&mut players);
        assert!(items.is_empty());
        assert_eq!(players[&1].inventory.inner[&0], stack(ItemId::Dirt, 3));
    }

    #[test]
    fn a_dropped_item_lies_five_minutes() {
        assert_eq!(LIFETIME_TICKS as f32 * DELTA, 300.0);
    }

    #[test]
    fn orbs_merge_fly_to_a_living_player_give_their_points_and_are_left_at_death() {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        chunks.fill_box(
            IVec3::new(-8, 0, -8),
            IVec3::new(8, 0, 8),
            shared::world::BlockId::Stone,
        );
        let mut items = DroppedItems::default();
        let at = Vec3::new(4.0, 2.0, 0.0);
        items.spawn(DroppedItem::orb(6, at, Vec3::ZERO));
        items.spawn(DroppedItem::orb(5, at + Vec3::X * 0.5, Vec3::ZERO));
        let player = Player::new(1, "p".into(), Vec3::Y * 2.0, Transform::default());
        let mut players = HashMap::from([(1, player)]);
        for _ in 0..60 {
            items.attract_orbs(&players);
            items.step(&chunks, 1.0 / 20.0);
            items.pick_up(&mut players);
        }
        assert!(items.items.is_empty());
        let player = players.get_mut(&1).unwrap();
        assert_eq!((player.experience.level, player.experience.points), (1, 3));

        player.experience.gain(100);
        player.health = 0;
        let mut rng = StdRng::seed_from_u64(1);
        items.drop_on_death(player, &mut rng);
        items.drop_on_death(player, &mut rng);
        assert_eq!(player.experience.total(), 0);
        let orbs: Vec<u32> = items.items.values().map(|orb| orb.experience).collect();
        assert_eq!(orbs, [55]);
    }

    /// 600 items of a few kinds lying about the floor, some together, some orbs, some in the air.
    fn crowded(seed: u64) -> DroppedItems {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut items = DroppedItems::default();
        for i in 0..600 {
            let at = Vec3::new(
                rng.gen_range(-12.0..12.0),
                ON_FLOOR.y + if i % 7 == 0 { 1.5 } else { 0.0 },
                rng.gen_range(-12.0..12.0),
            );
            let id = [ItemId::Dirt, ItemId::Stone, ItemId::Diamond][i % 3];
            let mut item = resting(id, rng.gen_range(1..40), at);
            item.on_ground = i % 7 != 0;
            if i % 11 == 0 {
                item = DroppedItem {
                    age_ticks: PICKUP_DELAY_TICKS,
                    ..DroppedItem::orb(rng.gen_range(1..9), at, Vec3::ZERO)
                };
            }
            items.spawn(item);
        }
        items.take_changes();
        items
    }

    /// `DroppedItems::merge` as it was before its grid: every item against every younger one.
    fn merge_every_pair(items: &mut DroppedItems) {
        let mut ids: Vec<_> = items
            .items
            .iter()
            .filter(|(_, item)| item.on_ground || item.is_orb())
            .map(|(&id, _)| id)
            .collect();
        ids.sort_unstable();
        for (index, &into) in ids.iter().enumerate() {
            for &from in &ids[index + 1..] {
                let (Some(target), Some(source)) = (items.items.get(&into), items.items.get(&from))
                else {
                    continue;
                };
                let radius = if target.is_orb() {
                    ORB_MERGE_RADIUS
                } else {
                    MERGE_RADIUS
                };
                if target.position.distance(source.position) > radius || !target.can_merge(source) {
                    continue;
                }
                let wait = target
                    .ticks_before_pickup()
                    .max(source.ticks_before_pickup());
                let (nb, age) = (source.stack.nb, source.age_ticks);
                let points = source.experience;
                let target = items.items.get_mut(&into).unwrap();
                target.stack.nb += nb;
                target.experience = target.experience.saturating_add(points);
                target.age_ticks = target.age_ticks.min(age);
                target.pickup_delay_ticks = target.age_ticks + wait;
                items.changed.insert(into);
                items.remove(from, ItemRemoval::Merged(into));
            }
        }
    }

    #[test]
    fn the_items_merge_by_cells_as_every_one_against_every_other() {
        for seed in 0..4 {
            let (mut by_cells, mut every) = (crowded(seed), crowded(seed));
            by_cells.merge();
            merge_every_pair(&mut every);
            assert!(every.len() < 600, "some merge");
            assert_eq!(by_cells.items, every.items);
            assert_eq!(by_cells.take_changes(), every.take_changes());
        }
    }

    /// `DroppedItems::pick_up` as it was before its grid: every item against every player.
    fn pick_up_every_pair(items: &mut DroppedItems, players: &mut HashMap<PlayerId, Player>) {
        let mut player_ids: Vec<_> = players.keys().copied().collect();
        player_ids.sort_unstable();
        let mut item_ids: Vec<_> = items.items.keys().copied().collect();
        item_ids.sort_unstable();
        for id in item_ids {
            for player_id in &player_ids {
                let item = &items.items[&id];
                let player = players.get_mut(player_id).unwrap();
                if player.is_dead()
                    || !item.can_be_picked_up()
                    || !within_reach(player, item.position)
                {
                    continue;
                }
                if item.is_orb() {
                    player.experience.gain(item.experience);
                    items.remove(id, ItemRemoval::PickedUp(*player_id));
                    break;
                }
                let left = player.inventory.add_item_to_inventory(item.stack);
                if left == 0 {
                    items.remove(id, ItemRemoval::PickedUp(*player_id));
                    break;
                }
                if left != item.stack.nb {
                    items.items.get_mut(&id).unwrap().stack.nb = left;
                    items.changed.insert(id);
                }
            }
        }
    }

    #[test]
    fn the_items_are_picked_up_by_cells_as_every_one_by_every_player() {
        let mut players = HashMap::new();
        for id in 1..=8u64 {
            let at = Vec3::new(
                (id as f32 * 2.7) % 20.0 - 10.0,
                64.0 + PLAYER_HEIGHT / 2.0,
                (id as f32 * 4.1) % 20.0 - 10.0,
            );
            let mut player = Player::new(id, "p".into(), at, Transform::default());
            // full but for a few slots: some items are taken in part
            for slot in 0..MAX_INVENTORY_SLOTS - 2 {
                player
                    .inventory
                    .inner
                    .insert(slot, stack(ItemId::Cobblestone, 64));
            }
            players.insert(id, player);
        }
        let (mut by_cells, mut every) = (crowded(9), crowded(9));
        let mut every_players = players.clone();
        for _ in 0..3 {
            by_cells.pick_up(&mut players);
            pick_up_every_pair(&mut every, &mut every_players);
            assert_eq!(by_cells.items, every.items);
            assert_eq!(by_cells.take_changes(), every.take_changes());
            for (id, player) in &players {
                let other = &every_players[id];
                assert_eq!(player.inventory.inner, other.inventory.inner);
                assert_eq!(player.experience.total(), other.experience.total());
            }
        }
        assert!(by_cells.len() < 600, "some are picked up");
    }

    /// `dropped_items_update` as it was before the items by chunk: every item, in order.
    fn update_of_every_item(
        items: &DroppedItems,
        changed: &HashSet<DroppedItemId>,
        removed: &[(DroppedItemId, ItemRemoval)],
        sent_chunks: &HashSet<IVec3>,
        sent_items: &mut HashSet<DroppedItemId>,
    ) -> DroppedItemsUpdate {
        let mut update = DroppedItemsUpdate::default();
        for &(id, why) in removed {
            if sent_items.remove(&id) {
                update.removals.push((id, why));
            }
        }
        for id in items.ids() {
            let item = &items.items[&id];
            let chunk = world_position_to_chunk_position(item.position);
            if sent_chunks.contains(&chunk) {
                if sent_items.insert(id) || changed.contains(&id) {
                    update.upserts.push((
                        id,
                        DroppedItemState {
                            stack: item.stack,
                            position: item.position,
                            velocity: item.velocity,
                            passes: item.passes,
                            experience: item.experience,
                        },
                    ));
                }
            } else if sent_items.remove(&id) {
                update.removals.push((id, ItemRemoval::Gone));
            }
        }
        update
    }

    #[test]
    fn a_client_is_told_of_the_items_by_chunk_as_by_every_item() {
        let mut items = crowded(4);
        let mut rng = StdRng::seed_from_u64(4);
        let chunk = |x, z| IVec3::new(x, 4, z);
        let mut sent_items = HashSet::new();
        let mut every_sent = HashSet::new();
        let mut told = 0;
        for tick in 0..12 {
            // the client gains and loses chunks
            let sent_chunks: HashSet<IVec3> = [chunk(-1, -1), chunk(0, -1), chunk(-1, 0)]
                .into_iter()
                .chain((tick % 3 != 0).then_some(chunk(0, 0)))
                .skip(tick % 2)
                .collect();
            // some items move, across the chunk borders too, some go
            let ids = items.ids();
            for &id in ids.iter().step_by(5) {
                let item = items.get_mut(id).unwrap();
                item.position.x += rng.gen_range(-3.0..3.0);
            }
            for &id in ids.iter().skip(tick).step_by(37) {
                items.remove(id, ItemRemoval::Gone);
            }
            let (changed, removed) = items.take_changes();
            let update = dropped_items_update(
                &items,
                &items.by_chunk(),
                &changed,
                &removed,
                &sent_chunks,
                &mut sent_items,
            );
            let every =
                update_of_every_item(&items, &changed, &removed, &sent_chunks, &mut every_sent);
            assert_eq!(update, every, "tick {tick}");
            assert_eq!(sent_items, every_sent);
            told += update.upserts.len() + update.removals.len();
        }
        assert!(told > 600);
    }
}
