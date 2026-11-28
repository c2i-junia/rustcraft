//! The imports of the mods (`crates/modapi/wit/modapi.wit`), on the data of their store.

use std::collections::{HashSet, VecDeque};

use bevy::math::IVec3;
use bevy::prelude::*;
use shared::content::content;
use shared::world::{
    global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, ChunkMap, DroppedItem, ItemId,
    ItemStack, MobId, ServerMob, SEA_LEVEL,
};
use shared::MAX_INVENTORY_SLOTS;

use super::runtime::rustcraft::modapi::types::{BlockPos, PlayerId, Region, Vec3 as WitVec3};
use super::runtime::rustcraft::modapi::{
    client, content as wit_content, log, mobs, players, registry, terrain, types, world,
};
use super::runtime::{HostState, Outgoing, SharedImports};

/// The number of air in the contract.
pub(super) const AIR: u16 = 0xFFFF;
/// The largest radius `find-nearest` searches, in blocks; a larger one is clamped.
pub const FIND_NEAREST_RADIUS: u32 = 24;
/// The most cells `find-in-box` reads, and the most it returns; past them it stops.
pub const FIND_IN_BOX_CELLS: u64 = 262_144;
pub const FIND_IN_BOX_RESULTS: u32 = 1024;
/// The most cells `flood-remove` removes; a larger limit is clamped.
pub const FLOOD_REMOVE_CELLS: u32 = 4096;
/// How far from where it plays a sound of `play-sound` is sent, in blocks.
pub const SOUND_RADIUS: f32 = 48.0;
/// The most stacks `drop-item` and what `give-item` has no room for drop at once: a backpack,
/// as `/give`.
const DROPPED_STACKS: u32 = MAX_INVENTORY_SLOTS;

fn ivec(pos: BlockPos) -> IVec3 {
    IVec3::new(pos.x, pos.y, pos.z)
}

fn block_pos(pos: IVec3) -> BlockPos {
    BlockPos {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    }
}

fn vec3(at: WitVec3) -> Vec3 {
    Vec3::new(at.x, at.y, at.z)
}

/// The number of the block at `pos` in the contract, air for an empty cell; `None` where the
/// world is not loaded.
fn cell(chunks: &ChunkMap, pos: IVec3) -> Option<u16> {
    if !chunks.is_chunk_loaded(global_block_to_chunk_pos(&pos)) {
        return None;
    }
    Some(
        chunks
            .get_block(pos)
            .map_or(AIR, |block| block.id.index() as u16),
    )
}

/// The item of the number `item`, if the content has it.
fn item_of(item: u16) -> Option<ItemId> {
    (usize::from(item) < content().items.len()).then(|| ItemId::from_index(item))
}

/// `count` of `item`, in stacks, a backpack of them at most.
fn stacks(item: ItemId, count: u32) -> impl Iterator<Item = ItemStack> {
    let max_stack = item.get_max_stack().max(1);
    let mut left = count.min(max_stack * DROPPED_STACKS);
    std::iter::from_fn(move || {
        if left == 0 {
            return None;
        }
        let nb = left.min(max_stack);
        left -= nb;
        Some(ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb,
        })
    })
}

/// The imports both worlds have, `gameplay` and `worldgen`, on the data of the store `$state`,
/// which reaches them through `SharedImports`.
macro_rules! shared_imports {
    ($state:ty) => {
        impl types::Host for $state {}

        impl log::Host for $state {
            fn log(&mut self, level: log::Level, message: String) {
                let pack = self.pack();
                match level {
                    log::Level::Info => info!("Mod {pack}: {message}"),
                    log::Level::Warn => warn!("Mod {pack}: {message}"),
                    log::Level::Error => error!("Mod {pack}: {message}"),
                }
                self.keep_line(level, message);
            }
        }

        impl wit_content::Host for $state {
            fn block(&mut self, name: String) -> Option<u16> {
                content().block_named(&name).map(|id| id.index() as u16)
            }

            fn item(&mut self, name: String) -> Option<u16> {
                content().item_named(&name).map(|id| id.index() as u16)
            }

            fn mob(&mut self, name: String) -> Option<u16> {
                content().mob_named(&name).map(|kind| kind.index() as u16)
            }
        }

        impl terrain::Host for $state {
            fn seed(&mut self) -> u64 {
                u64::from(self.terrain().seed)
            }

            fn surface_height(&mut self, x: i32, z: i32) -> i32 {
                self.terrain().noises().column_shape(x, z).height
            }

            fn sea_level(&mut self) -> i32 {
                SEA_LEVEL
            }

            fn bottom(&mut self) -> i32 {
                self.terrain().bottom()
            }
        }
    };
}

shared_imports!(HostState);
shared_imports!(super::worldgen::WorldgenState);

impl HostState {
    /// Fails outside `init`, the only time the registry is open.
    fn registry_open(&self) -> wasmtime::Result<()> {
        if !self.registering {
            wasmtime::bail!("the registry is open during init only");
        }
        Ok(())
    }
}

impl registry::Host for HostState {
    fn command(&mut self, name: String, usage: String) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.commands.push((name, usage));
        Ok(())
    }

    fn on_use(&mut self, block: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.uses.push(block);
        Ok(())
    }

    fn on_random_tick(&mut self, block: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.random_ticks.push(block);
        Ok(())
    }

    fn locate_place(&mut self, name: String) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.places.push(name);
        Ok(())
    }

    fn every(&mut self, ticks: u32) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.every = Some(ticks);
        Ok(())
    }

    fn think(&mut self, kind: u16) -> wasmtime::Result<()> {
        self.registry_open()?;
        self.registered.thinks.push(kind);
        Ok(())
    }
}

impl world::Host for HostState {
    fn now(&mut self) -> u64 {
        self.now
    }

    fn is_loaded(&mut self, pos: BlockPos) -> bool {
        self.world
            .chunks
            .is_chunk_loaded(global_block_to_chunk_pos(&ivec(pos)))
    }

    fn get_block(&mut self, pos: BlockPos) -> u16 {
        self.world
            .chunks
            .get_block(ivec(pos))
            .map_or(AIR, |block| block.id.index() as u16)
    }

    fn set_block(&mut self, pos: BlockPos, block: u16) -> bool {
        let pos = ivec(pos);
        let chunks = &mut self.world.chunks;
        if chunks.chunk(global_block_to_chunk_pos(&pos)).is_none() {
            return false;
        }
        if block == AIR {
            chunks.remove_block(pos);
        } else if usize::from(block) < content().blocks.len() {
            chunks.set_block(
                pos,
                BlockData::new(BlockId::from_index(block), BlockDirection::Front),
            );
        } else {
            return false;
        }
        true
    }

    fn find_nearest(&mut self, from: WitVec3, radius: u32, blocks: Vec<u16>) -> Option<BlockPos> {
        let from = vec3(from);
        let radius = radius.min(FIND_NEAREST_RADIUS) as i32;
        let centre = from.floor().as_ivec3();
        let mut nearest: Option<(f32, IVec3)> = None;
        for x in -radius..=radius {
            for y in -radius..=radius {
                for z in -radius..=radius {
                    let pos = centre + IVec3::new(x, y, z);
                    let distance = (pos.as_vec3() + Vec3::splat(0.5)).distance(from);
                    if distance > radius as f32 || nearest.is_some_and(|(best, _)| best <= distance)
                    {
                        continue;
                    }
                    if cell(&self.world.chunks, pos).is_some_and(|id| blocks.contains(&id)) {
                        nearest = Some((distance, pos));
                    }
                }
            }
        }
        nearest.map(|(_, pos)| block_pos(pos))
    }

    fn find_in_box(&mut self, area: Region, blocks: Vec<u16>, limit: u32) -> Vec<BlockPos> {
        let (a, b) = (ivec(area.min), ivec(area.max));
        let (min, max) = (a.min(b), a.max(b));
        let limit = limit.min(FIND_IN_BOX_RESULTS) as usize;
        let mut found = Vec::new();
        let mut read = 0;
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    if found.len() >= limit || read >= FIND_IN_BOX_CELLS {
                        return found;
                    }
                    read += 1;
                    let pos = IVec3::new(x, y, z);
                    if cell(&self.world.chunks, pos).is_some_and(|id| blocks.contains(&id)) {
                        found.push(block_pos(pos));
                    }
                }
            }
        }
        found
    }

    fn flood_remove(&mut self, start: BlockPos, blocks: Vec<u16>, limit: u32) -> u32 {
        let limit = limit.min(FLOOD_REMOVE_CELLS);
        let chunks = &mut self.world.chunks;
        let joins = |chunks: &ChunkMap, pos: IVec3| {
            cell(chunks, pos).is_some_and(|id| id != AIR && blocks.contains(&id))
        };
        let start = ivec(start);
        let mut removed = 0;
        let mut seen = HashSet::from([start]);
        let mut next = VecDeque::from([start]);
        while let Some(pos) = next.pop_front() {
            if removed >= limit {
                break;
            }
            if !joins(chunks, pos) {
                continue;
            }
            chunks.remove_block(pos);
            removed += 1;
            for step in [
                IVec3::X,
                IVec3::NEG_X,
                IVec3::Y,
                IVec3::NEG_Y,
                IVec3::Z,
                IVec3::NEG_Z,
            ] {
                if seen.insert(pos + step) {
                    next.push_back(pos + step);
                }
            }
        }
        removed
    }

    fn drop_item(&mut self, item: u16, count: u32, at: WitVec3) {
        let Some(item) = item_of(item) else {
            return;
        };
        for stack in stacks(item, count) {
            self.world
                .dropped_items
                .spawn(DroppedItem::new(stack, vec3(at), Vec3::ZERO));
        }
    }
}

impl players::Host for HostState {
    fn all(&mut self) -> Vec<PlayerId> {
        let mut ids: Vec<PlayerId> = self.world.players.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    fn name(&mut self, player: PlayerId) -> Option<String> {
        self.world.players.get(&player).map(|p| p.name.clone())
    }

    fn position(&mut self, player: PlayerId) -> Option<WitVec3> {
        self.world.players.get(&player).map(|p| WitVec3 {
            x: p.position.x,
            y: p.position.y,
            z: p.position.z,
        })
    }

    fn nearest(&mut self, from: WitVec3, radius: f32) -> Option<PlayerId> {
        let from = vec3(from);
        self.world
            .players
            .values()
            .map(|player| (player.position.distance(from), player.id))
            .filter(|(distance, _)| *distance <= radius)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    fn count_item(&mut self, player: PlayerId, item: u16) -> u32 {
        let (Some(player), Some(item)) = (self.world.players.get(&player), item_of(item)) else {
            return 0;
        };
        (0..MAX_INVENTORY_SLOTS)
            .filter_map(|slot| player.inventory.inner.get(&slot))
            .filter(|stack| stack.item_id == item)
            .map(|stack| stack.nb)
            .sum()
    }

    fn take_item(&mut self, player: PlayerId, item: u16, count: u32) -> u32 {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return 0;
        };
        let inventory = &mut player.inventory;
        let mut taken = 0;
        for slot in 0..MAX_INVENTORY_SLOTS {
            if taken == count {
                break;
            }
            if inventory
                .inner
                .get(&slot)
                .is_some_and(|stack| stack.item_id == item)
            {
                taken += inventory.remove_item_from_stack(slot, count - taken);
            }
        }
        taken
    }

    fn give_item(&mut self, player: PlayerId, item: u16, count: u32) {
        let (Some(player), Some(item)) = (self.world.players.get_mut(&player), item_of(item))
        else {
            return;
        };
        let left = player.inventory.add_item_to_inventory(ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb: count,
        });
        for stack in stacks(item, left) {
            self.world.dropped_items.drop_from_player(stack, player);
        }
    }

    fn tell(&mut self, player: PlayerId, message: String) {
        self.outbox.push(Outgoing::Tell {
            player,
            text: message,
        });
    }
}

/// The engine's id of the mob `mob`.
pub(super) fn mob_id(mob: types::MobId) -> MobId {
    (u128::from(mob.hi) << 64) | u128::from(mob.lo)
}

impl mobs::Host for HostState {
    fn spawn(&mut self, kind: u16, at: WitVec3) -> Option<types::MobId> {
        let kind = content().mob_kind(usize::from(kind))?;
        if kind.is_projectile() || kind.is_boss() {
            return None;
        }
        let feet = vec3(at);
        if !self
            .world
            .chunks
            .is_chunk_loaded(global_block_to_chunk_pos(&feet.floor().as_ivec3()))
        {
            return None;
        }
        let mob = ServerMob::new(kind, ServerMob::standing_at(kind, feet.x, feet.y, feet.z));
        let world = &mut self.world;
        let id = crate::mob::add_mob(&mut world.mobs, &mut world.changed_mobs, mob);
        Some(types::MobId {
            hi: (id >> 64) as u64,
            lo: id as u64,
        })
    }

    fn remove(&mut self, mob: types::MobId) {
        let id = mob_id(mob);
        self.world.mobs.remove(&id);
        self.world.changed_mobs.remove(&id);
    }

    fn count(&mut self, kind: u16, around: WitVec3, radius: f32) -> u32 {
        let around = vec3(around);
        let count = self
            .world
            .mobs
            .values()
            .filter(|mob| mob.kind.index() == usize::from(kind))
            .filter(|mob| mob.position.distance(around) <= radius)
            .count();
        count as u32
    }
}

impl client::Host for HostState {
    fn play_sound(&mut self, name: String, at: WitVec3, volume: f32) {
        self.outbox.push(Outgoing::Sound {
            name,
            at: vec3(at),
            volume,
        });
    }

    fn show_title(&mut self, player: PlayerId, title: String, subtitle: String) {
        self.outbox.push(Outgoing::Title {
            player,
            title,
            subtitle,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::ModLimits;
    use shared::players::Player;

    /// The data of a store over a world of empty chunks around the origin, from -16 to 31.
    fn state() -> HostState {
        let mut state = HostState::new("probe", &ModLimits::default());
        state.world.chunks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(31));
        state
    }

    fn number(id: BlockId) -> u16 {
        id.index() as u16
    }

    fn at(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    fn put(state: &mut HostState, pos: BlockPos, id: BlockId) {
        state.world.chunks.fill_box(ivec(pos), ivec(pos), id);
    }

    #[test]
    fn find_nearest_gives_the_closest_of_the_listed_blocks_and_clamps_its_radius() {
        let mut state = state();
        put(&mut state, at(5, 0, 0), BlockId::Stone);
        put(&mut state, at(0, 3, 0), BlockId::Glass);
        put(&mut state, at(0, 0, -2), BlockId::Dirt);
        put(&mut state, at(30, 0, 0), BlockId::Sand);
        let from = WitVec3 {
            x: 0.5,
            y: 0.5,
            z: 0.5,
        };
        let find = |state: &mut HostState, radius, blocks: &[BlockId]| {
            let blocks = blocks.iter().copied().map(number).collect();
            world::Host::find_nearest(state, from, radius, blocks).map(ivec)
        };

        let listed = [BlockId::Stone, BlockId::Glass];
        assert_eq!(
            find(&mut state, 10, &listed),
            Some(IVec3::new(0, 3, 0)),
            "dirt is not listed"
        );
        assert_eq!(find(&mut state, 2, &listed), None, "within the radius only");
        // 30 blocks away: past the 24 a radius is clamped to
        assert_eq!(find(&mut state, 1000, &[BlockId::Sand]), None);
        put(&mut state, at(24, 0, 0), BlockId::Sand);
        assert_eq!(
            find(&mut state, 1000, &[BlockId::Sand]),
            Some(IVec3::new(24, 0, 0))
        );
    }

    #[test]
    fn find_in_box_stops_at_its_limit() {
        let mut state = state();
        state
            .world
            .chunks
            .fill_box(IVec3::ZERO, IVec3::new(9, 0, 9), BlockId::Stone);
        let stone = vec![number(BlockId::Stone)];
        let area = Region {
            min: at(9, 0, 9),
            max: at(0, 0, 0),
        };

        let find = |state: &mut HostState, limit| -> Vec<IVec3> {
            let found = world::Host::find_in_box(state, area, stone.clone(), limit);
            found.into_iter().map(ivec).collect()
        };
        let all = find(&mut state, 1000);
        assert_eq!(all.len(), 100, "the corners may come in any order");
        assert_eq!(all[0], IVec3::ZERO);
        assert_eq!(find(&mut state, 7), all[..7]);
        assert_eq!(find(&mut state, u32::MAX).len(), 100);

        // A box of more cells than are read: 1024 a step along x, so past x = 255 it stops
        for chunk_x in 0..=17 {
            for (y, z) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let chunk_pos = IVec3::new(chunk_x, y, z);
                if !state.world.chunks.is_chunk_loaded(chunk_pos) {
                    state
                        .world
                        .chunks
                        .insert_chunk(chunk_pos, Default::default());
                }
            }
        }
        put(&mut state, at(255, 31, 31), BlockId::Glass);
        put(&mut state, at(256, 0, 0), BlockId::Glass);
        let glass = vec![number(BlockId::Glass)];
        let long = Region {
            min: at(0, 0, 0),
            max: at(270, 31, 31),
        };
        let found = world::Host::find_in_box(&mut state, long, glass, u32::MAX);
        assert_eq!(
            found.into_iter().map(ivec).collect::<Vec<_>>(),
            [IVec3::new(255, 31, 31)]
        );
    }

    #[test]
    fn flood_remove_takes_the_connected_cells_only_and_at_most_its_limit() {
        let mut state = state();
        // the seal: a 3x3 disc, and one cell two cells away from it
        let seal = BlockId::Stone;
        state
            .world
            .chunks
            .fill_box(IVec3::ZERO, IVec3::new(2, 0, 2), seal);
        put(&mut state, at(4, 0, 0), seal);
        put(&mut state, at(1, 1, 1), BlockId::Glass);
        state.world.chunks.take_changed_blocks();

        let removed = world::Host::flood_remove(&mut state, at(1, 0, 1), vec![number(seal)], 4096);

        assert_eq!(removed, 9);
        let block = |state: &HostState, x, y, z| {
            state
                .world
                .chunks
                .get_block(IVec3::new(x, y, z))
                .map(|b| b.id)
        };
        assert_eq!(block(&state, 0, 0, 0), None);
        assert_eq!(block(&state, 4, 0, 0), Some(seal), "the far one stays");
        assert_eq!(block(&state, 1, 1, 1), Some(BlockId::Glass), "not listed");
        assert_eq!(state.world.chunks.take_changed_blocks().len(), 9, "logged");

        // A wall of 48x48x3 cells, of which 4096 at most go
        state
            .world
            .chunks
            .fill_box(IVec3::new(-16, -16, 0), IVec3::new(31, 31, 2), seal);
        let removed =
            world::Host::flood_remove(&mut state, at(0, 0, 0), vec![number(seal)], u32::MAX);
        assert_eq!(removed, FLOOD_REMOVE_CELLS);
        let removed = world::Host::flood_remove(&mut state, at(0, 0, 0), vec![number(seal)], 5);
        assert_eq!(removed, 0, "where it started is gone");
    }

    #[test]
    fn take_item_takes_what_the_player_has_and_says_how_many() {
        let mut state = state();
        let mut player = Player::new(1, "steve".into(), Vec3::ZERO, Default::default());
        for (slot, nb) in [(0, 5), (4, 3)] {
            player.inventory.inner.insert(
                slot,
                ItemStack {
                    item_id: ItemId::Stone,
                    item_type: ItemId::Stone.get_default_type(),
                    nb,
                },
            );
        }
        state.world.players.insert(1, player);
        let stone = ItemId::Stone.index() as u16;
        let dirt = ItemId::Dirt.index() as u16;

        assert_eq!(players::Host::count_item(&mut state, 1, stone), 8);
        assert_eq!(players::Host::take_item(&mut state, 1, stone, 6), 6);
        assert_eq!(players::Host::count_item(&mut state, 1, stone), 2);
        assert_eq!(players::Host::take_item(&mut state, 1, stone, 10), 2);
        assert_eq!(players::Host::take_item(&mut state, 1, stone, 1), 0);
        assert_eq!(players::Host::take_item(&mut state, 1, dirt, 1), 0);
        assert_eq!(
            players::Host::take_item(&mut state, 2, stone, 1),
            0,
            "no such player"
        );
        assert!(state.world.players[&1].inventory.inner.is_empty());
    }
}
