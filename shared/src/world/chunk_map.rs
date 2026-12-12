use bevy_platform::collections::{HashMap, HashSet};

use bevy::math::{bounding::Aabb3d, IVec3, Vec3, Vec3A};

use crate::world::blocks::FENCE;
use crate::world::crystals::Crystal;
use crate::world::depths::Underground;
use crate::world::power::{PowerCell, PowerLines};
use crate::world::{
    global_block_to_chunk_pos, to_global_pos, to_local_pos, BlockData, BlockHitbox, BlockId,
    BlockTransparency, Chunk, Container, Furnace, Portals, WellColumns, Ziplines,
};

/// The blocks of a world, on the server as on the client: the loaded chunks, and the global
/// positions of the blocks that changed since the last `take_changed_blocks`, which the systems
/// of the server's world tick read, and since the last `take_unsent_blocks`, which its clients
/// are told of at every tick.
///
/// It also holds the contents of the chests, by position. A container only exists where a chest
/// stands: replacing or removing the chest, or removing its chunk, drops it. The server holds
/// the contents of every chest, a client only those of the chest its player has open. The
/// furnaces are held the same way, where a furnace, lit or out, stands, and the states of the
/// electrical devices (`power::PowerCell`), where a block that keeps one stands.
///
/// And it holds the portals of the world, whose chunks need not be loaded, its ziplines and its
/// overhead power lines.
///
/// And it indexes the gravity crystals of the loaded chunks, lit or out, so that the gravity of
/// a body looks at the few near it rather than at the blocks (`crystals::select_gravity`).
///
/// Positions named `pos` are global block positions, `chunk_pos` are chunk coordinates.
#[derive(Default, Clone, Debug)]
pub struct ChunkMap {
    chunks: HashMap<IVec3, Chunk>,
    changed: HashSet<IVec3>,
    unsent: HashSet<IVec3>,
    containers: Held<Container>,
    furnaces: Held<Furnace>,
    power_cells: Held<PowerCell>,
    portals: Portals,
    /// The chunk columns of the sky wells, where the reach of a player goes deeper
    /// (`ChunkReach::wells`): none until the server sets them.
    wells: WellColumns,
    /// The zones the worldgen mods declare (`zones`): their gravity, read by
    /// `crystals::select_gravity`. None until the server or the client sets them.
    zones: crate::world::Zones,
    /// The bodies with a gravity of their own (`bodies`): the sky islets of the world's seed
    /// and those the worldgen mods declare, read by `crystals::select_pull`. None until the
    /// server or the client sets them.
    bodies: crate::world::Bodies,
    /// What time it is for the planets of the solar system.
    planet_clock: crate::world::solar::PlanetClock,
    /// Where the world's own weight fades with height (`world_pull`), as a worldgen mod
    /// declares it: none until the server or the client sets it, and in most worlds.
    vault: Option<crate::world::Vault>,
    /// The cables strung between zipline posts, whose chunks need not be loaded.
    ziplines: Ziplines,
    /// The overhead lines strung between power poles (`power::lines`), whose chunks need not be
    /// loaded.
    power_lines: PowerLines,
    /// The rising columns of the ether runes (`world::ether`), whose chunks need not be loaded.
    pub(crate) ether_columns: crate::world::ether::EtherColumns,
    /// The movers of the world (`movers`), blocks off the grid on paths known in advance.
    movers: crate::world::Movers,
    /// The slabs of ether bridges this map laid, which it takes away (`fade_ether_slabs`).
    pub(crate) ether_slabs: Vec<crate::world::ether::EtherSlab>,
    /// The gravity crystals of each loaded chunk that holds any, by chunk, ordered by cell.
    crystals: HashMap<IVec3, Vec<Crystal>>,
    /// The chunks of `crystals` and their neighbours: those whose cells may lie less than a
    /// chunk away from a crystal (`may_have_crystals_near`).
    crystal_reach: HashSet<IVec3>,
    /// How deep the world goes, which sets its depth tiers (`depths::DepthTier::of`).
    underground: Underground,
    /// The wind rivers of its sky (`wind`), by the seed of the world: none in a void world, nor
    /// until the server or the client sets them.
    wind_rivers: Option<crate::world::WindRivers>,
    /// The natural disasters running in the world (`disasters`), whose fields push the players
    /// in the shared movement step: none until the server or the client starts one.
    pub disasters: crate::world::disasters::ActiveDisasters,
    /// The lowest height of the world, under which a player or an item falls out of it: the
    /// engine's bottom, or lower where the worldgen mods declare regions under it; the deepest
    /// world's bottom until the server sets it (`floor`).
    floor: Option<i32>,
    /// What the chests on the backs of donkeys and mules hold, by mob (`ServerMob::pack`),
    /// while a player has one open: the server lends them here while it simulates the inputs
    /// of their player, a client keeps that of the pack its player has open.
    pub packs: HashMap<crate::world::MobId, Container>,
    /// The chests a client draws open as models of their own (`client::world::chest_lids`), by
    /// position, each half of a large chest: the chunk meshes leave their cells empty, and draw
    /// the faces of the blocks around them. Empty on the server.
    pub open_lids: HashSet<IVec3>,
    /// The chunks inserted since the last `take_loaded_chunks`, if the map keeps them: the
    /// server's signal evaluates the blocks of each chunk it loads (`signal::SignalSim`).
    loaded: Option<Vec<IVec3>>,
    /// The chunks inserted since the last `take_power_loaded_chunks`, if the map keeps them: a
    /// second log beside `loaded`, which the signal drains first, for the server's electricity
    /// (`power`), whose networks take in the devices of each chunk loaded.
    power_loaded: Option<Vec<IVec3>>,
    /// The blocks changed since the last `take_power_changed_blocks`, kept with `power_loaded`:
    /// the electricity runs before the TNT and the weather of a tick, whose changes are drained
    /// from `changed` before its next turn.
    power_changed: Option<HashSet<IVec3>>,
    /// The blocks changed since the last `take_journal`, each with the block there before it,
    /// in the order they changed, if the map keeps them: the server's replays draw the world as
    /// it was (`server::ghosts`).
    journal: Option<Vec<(IVec3, Option<BlockData>)>>,
    /// The cracks of the blocks being mined (`mining`), an overlay of the blocks: a hit
    /// changes no block. Never saved.
    cracks: crate::world::MiningCracks,
    /// The vehicles of the world (`crate::vehicles`): all of them on the server, those in view
    /// on a client. Empty in a vehicle's own grid.
    vehicles: crate::vehicles::Vehicles,
}

/// What blocks of one kind hold, by position, like the contents of the chests, and the
/// positions whose value changed, was added or was dropped since the last `take_changed`.
#[derive(Clone, Debug)]
struct Held<T> {
    values: HashMap<IVec3, T>,
    /// The positions of `values`, by chunk, so that the values of a chunk are found without
    /// looking at those of the whole world.
    by_chunk: HashMap<IVec3, Vec<IVec3>>,
    changed: HashSet<IVec3>,
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self {
            values: HashMap::default(),
            by_chunk: HashMap::default(),
            changed: HashSet::default(),
        }
    }
}

impl<T> Held<T> {
    /// The value at `pos`, to change: the position is recorded as changed.
    fn get_mut(&mut self, pos: IVec3) -> Option<&mut T> {
        let value = self.values.get_mut(&pos)?;
        self.changed.insert(pos);
        Some(value)
    }

    /// Stores the value at `pos`, replacing the one there. This is not a change.
    fn insert(&mut self, pos: IVec3, value: T) {
        if self.values.insert(pos, value).is_none() {
            self.by_chunk
                .entry(global_block_to_chunk_pos(&pos))
                .or_default()
                .push(pos);
        }
    }

    /// Removes the value at `pos` and returns it; the position is recorded if there was one.
    fn take(&mut self, pos: IVec3) -> Option<T> {
        let value = self.values.remove(&pos)?;
        let chunk_pos = global_block_to_chunk_pos(&pos);
        if let Some(positions) = self.by_chunk.get_mut(&chunk_pos) {
            positions.retain(|held| *held != pos);
            if positions.is_empty() {
                self.by_chunk.remove(&chunk_pos);
            }
        }
        self.changed.insert(pos);
        Some(value)
    }

    fn of_chunk(&self, chunk_pos: IVec3) -> impl Iterator<Item = (IVec3, &T)> + '_ {
        self.by_chunk
            .get(&chunk_pos)
            .into_iter()
            .flatten()
            .map(|pos| (*pos, &self.values[pos]))
    }

    fn take_changed(&mut self) -> Vec<IVec3> {
        self.changed.drain().collect()
    }

    /// Forgets the values of the chunk at `chunk_pos`, and their changes.
    fn remove_chunk(&mut self, chunk_pos: IVec3) {
        for pos in self.by_chunk.remove(&chunk_pos).unwrap_or_default() {
            self.values.remove(&pos);
        }
        if !self.changed.is_empty() {
            self.changed
                .retain(|pos| global_block_to_chunk_pos(pos) != chunk_pos);
        }
    }
}

/// The cells of a box, as a saved map holds them (`ChunkMap::lay_cells`): each by its number in
/// `palette`, the number of the cell `low + (x, y, z)` of the box at `first + x * steps[0] + y *
/// steps[1] + z * steps[2]` in `numbers`.
pub struct PalettedCells<'a> {
    pub palette: &'a [Option<BlockData>],
    pub numbers: &'a [u16],
    pub first: isize,
    pub steps: [isize; 3],
}

fn sorted(positions: impl Iterator<Item = IVec3>) -> Vec<IVec3> {
    let mut positions: Vec<IVec3> = positions.collect();
    positions.sort_by_key(|pos| (pos.x, pos.y, pos.z));
    positions
}

impl ChunkMap {
    /// How deep the world goes: deep unless told otherwise.
    pub fn underground(&self) -> Underground {
        self.underground
    }

    pub fn set_underground(&mut self, underground: Underground) {
        self.underground = underground;
    }

    /// The wind rivers of the sky, if it has any.
    pub fn wind_rivers(&self) -> Option<crate::world::WindRivers> {
        self.wind_rivers
    }

    pub fn set_wind_rivers(&mut self, rivers: Option<crate::world::WindRivers>) {
        self.wind_rivers = rivers;
    }

    /// The lowest height of the world: a player falls out of it `FALL_MARGIN` blocks under it,
    /// an item `VOID_MARGIN`, and the depth statistic counts down to it.
    pub fn floor(&self) -> i32 {
        self.floor.unwrap_or(crate::world::depths::WORLD_BOTTOM)
    }

    pub fn set_floor(&mut self, floor: i32) {
        self.floor = Some(floor);
    }

    /// Whether the chunk at `chunk_pos` is present in this map.
    pub fn is_chunk_loaded(&self, chunk_pos: IVec3) -> bool {
        self.chunks.contains_key(&chunk_pos)
    }

    /// Adds a chunk, replacing the one already at `chunk_pos`. This is not a block change.
    pub fn insert_chunk(&mut self, chunk_pos: IVec3, chunk: Chunk) {
        for log in [&mut self.loaded, &mut self.power_loaded]
            .into_iter()
            .flatten()
        {
            log.push(chunk_pos);
        }
        let mut bound = self.crystals.remove(&chunk_pos).is_some();
        if chunk.may_hold(|block| block.is_some_and(|b| b.id.is_gravity_crystal())) {
            let mut crystals: Vec<Crystal> = chunk
                .iter()
                .filter_map(|(local, block)| {
                    Crystal::of_block(to_global_pos(&chunk_pos, &local), block)
                })
                .collect();
            crystals.sort_by_key(|crystal| crystal.cell.to_array());
            if !crystals.is_empty() {
                self.crystals.insert(chunk_pos, crystals);
                bound = true;
            }
        }
        if bound {
            self.reach_crystals();
        }
        self.chunks.insert(chunk_pos, chunk);
    }

    /// Removes the chunk at `chunk_pos`, and the changes logged for its blocks: nobody is to
    /// hear about the blocks of a chunk that is gone. This is not a block change.
    pub fn remove_chunk(&mut self, chunk_pos: IVec3) -> Option<Chunk> {
        let chunk = self.chunks.remove(&chunk_pos)?;
        for log in [&mut self.changed, &mut self.unsent]
            .into_iter()
            .chain(self.power_changed.as_mut())
        {
            if !log.is_empty() {
                log.retain(|pos| global_block_to_chunk_pos(pos) != chunk_pos);
            }
        }
        if let Some(loaded) = &mut self.power_loaded {
            loaded.retain(|&pos| pos != chunk_pos);
        }
        self.containers.remove_chunk(chunk_pos);
        self.furnaces.remove_chunk(chunk_pos);
        self.power_cells.remove_chunk(chunk_pos);
        if self.crystals.remove(&chunk_pos).is_some() {
            self.reach_crystals();
        }
        self.cracks.remove_chunk(chunk_pos);
        Some(chunk)
    }

    pub fn chunk(&self, chunk_pos: IVec3) -> Option<&Chunk> {
        self.chunks.get(&chunk_pos)
    }

    pub fn portals(&self) -> &Portals {
        &self.portals
    }

    pub fn portals_mut(&mut self) -> &mut Portals {
        &mut self.portals
    }

    /// The movers of the world (`movers`).
    pub fn movers(&self) -> &crate::world::Movers {
        &self.movers
    }

    pub fn movers_mut(&mut self) -> &mut crate::world::Movers {
        &mut self.movers
    }

    pub fn wells(&self) -> &WellColumns {
        &self.wells
    }

    pub fn set_wells(&mut self, wells: WellColumns) {
        self.wells = wells;
    }

    pub fn zones(&self) -> &crate::world::Zones {
        &self.zones
    }

    pub fn set_zones(&mut self, zones: crate::world::Zones) {
        self.zones = zones;
    }

    pub fn bodies(&self) -> &crate::world::Bodies {
        &self.bodies
    }

    pub fn set_bodies(&mut self, bodies: crate::world::Bodies) {
        self.bodies = bodies;
    }

    pub fn vault(&self) -> Option<crate::world::Vault> {
        self.vault
    }

    pub fn set_vault(&mut self, vault: Option<crate::world::Vault>) {
        self.vault = vault;
    }

    /// The world's own pull at the height `y`, where no crystal, body nor zone pulls: down,
    /// whole, or as light as the vault makes it there (`Vault::weight_at`).
    pub fn world_pull(&self, y: f32) -> crate::gravity::Pull {
        match self.vault {
            Some(vault) => crate::gravity::Pull {
                gravity: crate::gravity::Gravity::Down,
                weight: vault.weight_at(y),
            },
            None => crate::gravity::Pull::WORLD,
        }
    }

    /// The way down at `point` for one whose gravity is `current`, crystals and zones aside: that
    /// of the body whose field holds it, else the world's; `current` still in the open space,
    /// where nothing pulls.
    pub fn way_down(
        &self,
        point: Vec3,
        current: crate::gravity::Gravity,
    ) -> crate::gravity::Gravity {
        self.bodies()
            .pull(point, current)
            .unwrap_or_else(|| self.world_pull_at(point, current))
            .gravity
    }

    /// `world_pull` at `point` for one whose gravity is `current`, which it keeps where a solar
    /// system leaves it weightless: there is no down there to turn to.
    pub fn world_pull_at(
        &self,
        point: Vec3,
        current: crate::gravity::Gravity,
    ) -> crate::gravity::Pull {
        let mut pull = self.world_pull(point.y);
        if pull.weight == 0.0 && self.solar().is_some() {
            pull.gravity = current;
        }
        pull
    }

    /// The solar system over the world, if a pack declares one (`world::solar`).
    pub fn solar(&self) -> Option<&std::sync::Arc<crate::world::Solar>> {
        self.bodies.solar()
    }

    pub fn planet_clock(&self) -> crate::world::solar::PlanetClock {
        self.planet_clock
    }

    pub fn set_planet_clock(&mut self, clock: crate::world::solar::PlanetClock) {
        self.planet_clock = clock;
    }

    /// Whether the chunk at `chunk_pos` is in this map, or in the open space, where there is
    /// nothing to wait for (`Solar::is_open`).
    pub fn is_chunk_known(&self, chunk_pos: IVec3) -> bool {
        self.is_chunk_loaded(chunk_pos)
            || self.solar().is_some_and(|solar| solar.is_open(chunk_pos))
    }

    /// The density of the open air at `at`: a planet's near its home (`Planet::air_at`), else 1
    /// without a vault, or as thin as the vault makes it at that height (`Vault::air_at`).
    /// Sealed rooms are not counted here.
    pub fn air_at(&self, at: Vec3) -> f32 {
        let Some(vault) = self.vault else {
            return 1.0;
        };
        // the planets hang over the vault
        let air = vault.air_at(at.y);
        if air > 0.0 {
            return air;
        }
        self.solar()
            .and_then(|solar| solar.planet_air(at))
            .unwrap_or(0.0)
    }

    /// Whether the open air at `at` can be breathed (`vault::BREATHABLE_AIR`).
    pub fn breathable_air_at(&self, at: Vec3) -> bool {
        self.air_at(at) >= crate::world::vault::BREATHABLE_AIR
    }

    pub fn ziplines(&self) -> &Ziplines {
        &self.ziplines
    }

    pub fn ziplines_mut(&mut self) -> &mut Ziplines {
        &mut self.ziplines
    }

    pub fn power_lines(&self) -> &PowerLines {
        &self.power_lines
    }

    pub fn power_lines_mut(&mut self) -> &mut PowerLines {
        &mut self.power_lines
    }

    pub fn vehicles(&self) -> &crate::vehicles::Vehicles {
        &self.vehicles
    }

    pub fn vehicles_mut(&mut self) -> &mut crate::vehicles::Vehicles {
        &mut self.vehicles
    }

    /// The gravity crystals of the chunk at `chunk_pos`, lit or out, ordered by cell (x, then
    /// y, then z): none when it is not loaded.
    pub fn crystals_of_chunk(&self, chunk_pos: IVec3) -> &[Crystal] {
        self.crystals.get(&chunk_pos).map_or(&[], Vec::as_slice)
    }

    /// Whether a gravity crystal of the loaded chunks, lit or out, may lie less than a chunk
    /// away from `pos` on every axis: never false for one that does. One lookup, none while no
    /// chunk holds a crystal, so that the many bodies far from every crystal look up no chunk
    /// of them (`crystals::crystals_near`).
    pub fn may_have_crystals_near(&self, pos: IVec3) -> bool {
        !self.crystal_reach.is_empty()
            && self
                .crystal_reach
                .contains(&global_block_to_chunk_pos(&pos))
    }

    /// Sets `crystal_reach` from the chunks of `crystals`: few, and that change only as a chunk
    /// with a crystal comes or goes, or its first crystal is placed or its last broken.
    fn reach_crystals(&mut self) {
        self.crystal_reach.clear();
        for chunk_pos in self.crystals.keys() {
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        self.crystal_reach.insert(*chunk_pos + IVec3::new(x, y, z));
                    }
                }
            }
        }
    }

    /// Indexes the crystal `block` is at `pos`, or that none is there any more.
    fn index_crystal(&mut self, pos: IVec3, block: Option<&BlockData>) {
        let chunk_pos = global_block_to_chunk_pos(&pos);
        let crystal = block.and_then(|block| Crystal::of_block(pos, block));
        let had = self.crystals.contains_key(&chunk_pos);
        let crystals = self.crystals.entry(chunk_pos).or_default();
        let at = crystals.binary_search_by_key(&pos.to_array(), |c| c.cell.to_array());
        match (at, crystal) {
            (Ok(index), Some(crystal)) => crystals[index] = crystal,
            (Ok(index), None) => {
                crystals.remove(index);
            }
            (Err(index), Some(crystal)) => crystals.insert(index, crystal),
            (Err(_), None) => {}
        }
        if crystals.is_empty() {
            self.crystals.remove(&chunk_pos);
        }
        if had != self.crystals.contains_key(&chunk_pos) {
            self.reach_crystals();
        }
    }

    /// How many chunks are loaded.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// The positions of the loaded chunks, in no particular order.
    pub fn chunk_positions(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.chunks.keys().copied()
    }

    /// The block at `pos`: `None` for air and when its chunk is not loaded.
    pub fn get_block(&self, pos: IVec3) -> Option<&BlockData> {
        self.chunk(global_block_to_chunk_pos(&pos))?
            .get(to_local_pos(&pos))
    }

    /// Stores `block` at `pos`. Does nothing when the chunk of `pos` is not loaded: a block is
    /// never placed into unknown terrain. Storing the block already there is not a change.
    pub fn set_block(&mut self, pos: IVec3, block: BlockData) {
        let Some(chunk) = self.chunks.get_mut(&global_block_to_chunk_pos(&pos)) else {
            return;
        };
        let local = to_local_pos(&pos);
        let before = chunk.get(local).copied();
        if before == Some(block) {
            return;
        }
        chunk.set(local, block);
        if block.id.is_gravity_crystal() || before.is_some_and(|b| b.id.is_gravity_crystal()) {
            self.index_crystal(pos, Some(&block));
        }
        self.log_change(pos);
        if let Some(journal) = &mut self.journal {
            journal.push((pos, before));
        }
        if before.is_some_and(|before| before.id != block.id || before.level != block.level) {
            self.part_large_chest(pos, before);
        }
        // A block replaced takes its cracks with it
        if before.is_some_and(|before| before.id != block.id) {
            self.cracks.set(pos, 0, None);
        }
        if !block.id.is_container() {
            self.containers.take(pos);
        }
        // A furnace that lights or goes out keeps what it holds
        if !block.id.holds_furnace() {
            self.furnaces.take(pos);
        }
        // and so does a device that lights, goes out or cools down: one of another kind starts
        // from nothing
        let kind = |block: Option<BlockData>| block.and_then(|block| block.id.power());
        if !block.id.holds_power_cell() || kind(before) != kind(Some(block)) {
            self.power_cells.take(pos);
        }
    }

    /// Empties `pos` and returns the block that was there, if any. The contents of a chest
    /// there are dropped, and so are a furnace and a power cell: take them first with
    /// `take_container`, `take_furnace` and `take_power_cell`.
    pub fn remove_block(&mut self, pos: IVec3) -> Option<BlockData> {
        let chunk = self.chunks.get_mut(&global_block_to_chunk_pos(&pos))?;
        let removed = chunk.remove(to_local_pos(&pos))?;
        if removed.id.is_gravity_crystal() {
            self.index_crystal(pos, None);
        }
        self.log_change(pos);
        if let Some(journal) = &mut self.journal {
            journal.push((pos, Some(removed)));
        }
        self.containers.take(pos);
        self.furnaces.take(pos);
        self.power_cells.take(pos);
        self.cracks.set(pos, 0, None);
        self.part_large_chest(pos, Some(removed));
        Some(removed)
    }

    /// Puts the cells of `cells` into the box `low..=high`, which lies in one chunk, where they
    /// differ from those there (the breaking of a block aside): how many it wrote. Nothing when
    /// the chunk is not loaded. Built with `shared`, it goes through a box of a few hundred
    /// thousand cells, such as a saved map's, in a few milliseconds even in a dev build.
    pub fn lay_cells(&mut self, low: IVec3, high: IVec3, cells: &PalettedCells) -> u32 {
        let chunk_pos = global_block_to_chunk_pos(&low);
        debug_assert_eq!(
            chunk_pos,
            global_block_to_chunk_pos(&high),
            "within one chunk"
        );
        let Some(chunk) = self.chunks.get(&chunk_pos) else {
            return 0;
        };
        let corner = chunk_pos * crate::CHUNK_SIZE;
        let [step_x, step_y, step_z] = cells.steps;
        let mut differ = Vec::new();
        for x in 0..=high.x - low.x {
            for y in 0..=high.y - low.y {
                let row = cells.first + x as isize * step_x + y as isize * step_y;
                for z in 0..=high.z - low.z {
                    let number = cells.numbers[(row + z as isize * step_z) as usize];
                    let laid = cells.palette[usize::from(number)];
                    let at = low + IVec3::new(x, y, z);
                    let here = chunk.get(at - corner).map(|block| BlockData {
                        breaking_progress: 0,
                        ..*block
                    });
                    if here != laid {
                        differ.push((at, laid));
                    }
                }
            }
        }
        for &(at, laid) in &differ {
            match laid {
                Some(block) => self.set_block(at, block),
                None => {
                    self.remove_block(at);
                }
            }
        }
        differ.len() as u32
    }

    /// The cracks of the blocks being mined (`mining`).
    pub fn cracks(&self) -> &crate::world::MiningCracks {
        &self.cracks
    }

    /// The crack of the block at `pos`, if it has one.
    pub fn crack(&self, pos: IVec3) -> Option<crate::world::Crack> {
        self.cracks.get(pos)
    }

    /// Cracks the block at `pos` to `progress` by `miner`, 0 mending it. Does nothing where no
    /// block stands: a crack never brings a block back, nor stays on air.
    pub fn set_crack(
        &mut self,
        pos: IVec3,
        progress: u8,
        miner: Option<crate::messages::PlayerId>,
    ) {
        if progress > 0 && self.get_block(pos).is_none() {
            return;
        }
        self.cracks.set(pos, progress, miner);
    }

    /// The cells whose crack changed since the previous call, each once with the crack it had
    /// before the first change, sorted by `x`, then `y`, then `z`.
    pub fn take_changed_cracks(&mut self) -> Vec<(IVec3, Option<crate::world::Crack>)> {
        self.cracks.take_changed()
    }

    /// The cells whose crack changed since the last `take_changed_cracks`, in no order, left in
    /// the log.
    pub fn changed_cracks(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.cracks.changed()
    }

    /// Takes the cracks of `other`, as a copy of its blocks draws them (the client's meshing).
    pub fn clone_cracks_from(&mut self, other: &ChunkMap) {
        self.cracks.clone_from(&other.cracks);
    }

    /// The chest `before` at `pos` was replaced or removed: the chest it was joined to, if any
    /// (`container::join_placed_chest`), is a chest alone again, keeping what it holds.
    fn part_large_chest(&mut self, pos: IVec3, before: Option<BlockData>) {
        let Some(step) = before.as_ref().and_then(super::container::joined_side) else {
            return;
        };
        let other = pos + step;
        let Some(mut half) = self.get_block(other).copied() else {
            return;
        };
        if super::container::joined_side(&half) == Some(-step) {
            half.level = 0;
            self.set_block(other, half);
        }
    }

    /// The contents of the chest at `pos`, if this map holds them.
    pub fn container(&self, pos: IVec3) -> Option<&Container> {
        self.containers.values.get(&pos)
    }

    /// The contents of the chest at `pos`, to change: the chest is recorded as changed.
    pub fn container_mut(&mut self, pos: IVec3) -> Option<&mut Container> {
        self.containers.get_mut(pos)
    }

    /// Stores the contents of the chest at `pos`, replacing what this map held for it. Does
    /// nothing unless a chest stands at `pos`. This is not a change: it is how contents are
    /// loaded, and how a client takes those the server sends.
    pub fn insert_container(&mut self, pos: IVec3, container: Container) {
        if self
            .get_block(pos)
            .is_some_and(|block| block.id.is_container())
        {
            self.containers.insert(pos, container);
        }
    }

    /// Removes the contents of the chest at `pos` from this map and returns them; the chest is
    /// recorded as changed if this map held them.
    pub fn take_container(&mut self, pos: IVec3) -> Option<Container> {
        self.containers.take(pos)
    }

    /// The contents of the chests of the chunk at `chunk_pos`, with their global position.
    pub fn containers_of_chunk(
        &self,
        chunk_pos: IVec3,
    ) -> impl Iterator<Item = (IVec3, &Container)> + '_ {
        self.containers.of_chunk(chunk_pos)
    }

    /// The positions of the chests whose contents changed, were added or were dropped since the
    /// previous call, each once, in no order.
    pub fn take_changed_containers(&mut self) -> Vec<IVec3> {
        self.containers.take_changed()
    }

    /// The furnace at `pos`, if this map holds it.
    pub fn furnace(&self, pos: IVec3) -> Option<&Furnace> {
        self.furnaces.values.get(&pos)
    }

    /// The furnace at `pos`, to change: it is recorded as changed.
    pub fn furnace_mut(&mut self, pos: IVec3) -> Option<&mut Furnace> {
        self.furnaces.get_mut(pos)
    }

    /// Stores the furnace at `pos`, replacing what this map held for it. Does nothing unless a
    /// furnace, lit or out, stands at `pos`. This is not a change, as `insert_container`.
    pub fn insert_furnace(&mut self, pos: IVec3, furnace: Furnace) {
        if self
            .get_block(pos)
            .is_some_and(|block| block.id.holds_furnace())
        {
            self.furnaces.insert(pos, furnace);
        }
    }

    /// Removes the furnace at `pos` from this map and returns it; it is recorded as changed if
    /// this map held it.
    pub fn take_furnace(&mut self, pos: IVec3) -> Option<Furnace> {
        self.furnaces.take(pos)
    }

    /// The furnaces of the chunk at `chunk_pos`, with their global position.
    pub fn furnaces_of_chunk(&self, chunk_pos: IVec3) -> impl Iterator<Item = (IVec3, &Furnace)> {
        self.furnaces.of_chunk(chunk_pos)
    }

    /// The positions of the furnaces this map holds, in no order.
    pub fn furnace_positions(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.furnaces.values.keys().copied()
    }

    /// The positions of the furnaces that changed, were added or were dropped since the
    /// previous call, each once, in no order.
    pub fn take_changed_furnaces(&mut self) -> Vec<IVec3> {
        self.furnaces.take_changed()
    }

    /// The state of the electrical device at `pos`, if this map holds it.
    pub fn power_cell(&self, pos: IVec3) -> Option<&PowerCell> {
        self.power_cells.values.get(&pos)
    }

    /// The state of the electrical device at `pos`, to change: it is recorded as changed.
    pub fn power_cell_mut(&mut self, pos: IVec3) -> Option<&mut PowerCell> {
        self.power_cells.get_mut(pos)
    }

    /// Stores the state of the electrical device at `pos`, replacing what this map held for
    /// it. Does nothing unless a block that keeps one stands at `pos`
    /// (`BlockId::holds_power_cell`). This is not a change, as `insert_furnace`.
    pub fn insert_power_cell(&mut self, pos: IVec3, cell: PowerCell) {
        if self
            .get_block(pos)
            .is_some_and(|block| block.id.holds_power_cell())
        {
            self.power_cells.insert(pos, cell);
        }
    }

    /// Removes the state of the electrical device at `pos` from this map and returns it; it is
    /// recorded as changed if this map held it.
    pub fn take_power_cell(&mut self, pos: IVec3) -> Option<PowerCell> {
        self.power_cells.take(pos)
    }

    /// The positions of the electrical devices whose state this map holds, in no order.
    pub fn power_cell_positions(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.power_cells.values.keys().copied()
    }

    /// The states of the electrical devices of the chunk at `chunk_pos`, with their global
    /// position.
    pub fn power_cells_of_chunk(
        &self,
        chunk_pos: IVec3,
    ) -> impl Iterator<Item = (IVec3, &PowerCell)> {
        self.power_cells.of_chunk(chunk_pos)
    }

    /// The positions of the power cells that changed, were added or were dropped since the
    /// previous call, each once, in no order.
    pub fn take_changed_power_cells(&mut self) -> Vec<IVec3> {
        self.power_cells.take_changed()
    }

    /// Records `pos` as changed without changing it, so that whoever drains the log reports its
    /// current value. The server uses it when it refuses an interaction that a client may have
    /// predicted. Does nothing when the chunk of `pos` is not loaded.
    pub fn touch_block(&mut self, pos: IVec3) {
        if self.is_chunk_loaded(global_block_to_chunk_pos(&pos)) {
            self.log_change(pos);
        }
    }

    /// Records `pos` in both logs of the blocks.
    fn log_change(&mut self, pos: IVec3) {
        self.changed.insert(pos);
        self.unsent.insert(pos);
        if let Some(changed) = &mut self.power_changed {
            changed.insert(pos);
        }
    }

    /// Keeps the chunks inserted from now on, for `take_loaded_chunks`.
    pub fn keep_loaded_chunks(&mut self) {
        self.loaded.get_or_insert_with(Vec::new);
    }

    /// Whether the map keeps the chunks inserted (`keep_loaded_chunks`).
    pub fn keeps_loaded_chunks(&self) -> bool {
        self.loaded.is_some()
    }

    /// The chunks inserted since the last call, in order, if the map keeps them.
    pub fn take_loaded_chunks(&mut self) -> Vec<IVec3> {
        self.loaded.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Keeps the chunks inserted from now on, for `take_power_loaded_chunks`: a log of its own,
    /// which `take_loaded_chunks` does not empty; and the blocks changed, for
    /// `take_power_changed_blocks`.
    pub fn keep_power_loaded_chunks(&mut self) {
        self.power_loaded.get_or_insert_with(Vec::new);
        self.power_changed.get_or_insert_with(HashSet::new);
    }

    /// Whether the map keeps the chunks inserted for the power (`keep_power_loaded_chunks`).
    pub fn keeps_power_loaded_chunks(&self) -> bool {
        self.power_loaded.is_some()
    }

    /// The chunks inserted since the last call, in order, if the map keeps them for the power.
    pub fn take_power_loaded_chunks(&mut self) -> Vec<IVec3> {
        self.power_loaded
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The blocks changed since the last call, as `take_changed_blocks` gives them, if the map
    /// keeps them for the power (`keep_power_loaded_chunks`), from a log of its own.
    pub fn take_power_changed_blocks(&mut self) -> Vec<IVec3> {
        self.power_changed
            .as_mut()
            .map(|changed| sorted(changed.drain()))
            .unwrap_or_default()
    }

    /// The blocks changed since the last `take_power_changed_blocks`, sorted as it gives them,
    /// left in the log: those the power changed in its own turn, read at the end of it.
    pub fn power_changed_blocks(&self) -> Vec<IVec3> {
        self.power_changed
            .as_ref()
            .map(|changed| sorted(changed.iter().copied()))
            .unwrap_or_default()
    }

    /// Keeps, or stops keeping, the blocks changed from now on with the block before each, for
    /// `take_journal`.
    pub fn keep_journal(&mut self, keep: bool) {
        if !keep {
            self.journal = None;
        } else if self.journal.is_none() {
            self.journal = Some(Vec::new());
        }
    }

    /// The blocks changed since the last call, in the order they changed, each with the block
    /// there before it (`None` for air), if the map keeps them (`keep_journal`).
    pub fn take_journal(&mut self) -> Vec<(IVec3, Option<BlockData>)> {
        self.journal
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The positions of the chests whose contents changed since the last
    /// `take_changed_containers`, in no order, left in the log.
    pub fn changed_containers(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.containers.changed.iter().copied()
    }

    /// The positions of the blocks changed since the last `take_changed_blocks`, in no order,
    /// left in the log.
    pub fn changed_blocks(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.changed.iter().copied()
    }

    /// The positions of the blocks changed since the previous call, each once, sorted by
    /// `x`, then `y`, then `z`.
    pub fn take_changed_blocks(&mut self) -> Vec<IVec3> {
        sorted(self.changed.drain())
    }

    /// The positions of the blocks changed since the previous call, as `take_changed_blocks`
    /// gives them, from a log of its own: neither empties the other's.
    pub fn take_unsent_blocks(&mut self) -> Vec<IVec3> {
        sorted(self.unsent.drain())
    }

    /// `take_changed_cracks`, from a log of its own: neither empties the other's.
    pub fn take_unsent_cracks(&mut self) -> Vec<(IVec3, Option<crate::world::Crack>)> {
        self.cracks.take_unsent()
    }

    /// Empties the logs `take_unsent_blocks` and `take_unsent_cracks` read, for a map that sends
    /// nothing (the client's): left to grow, they made each `remove_chunk` walk every block
    /// changed since the world was entered.
    pub fn forget_unsent(&mut self) {
        if !self.unsent.is_empty() {
            self.unsent.clear();
        }
        self.cracks.forget_unsent();
    }

    /// Height of the highest block in the column of `position`, 0 for an empty column.
    pub fn get_height_ground(&self, position: Vec3) -> i32 {
        (0..256)
            .rev()
            .find(|&y| {
                self.get_block(IVec3::new(
                    position.x.floor() as i32,
                    y,
                    position.z.floor() as i32,
                ))
                .is_some()
            })
            .unwrap_or(0)
    }

    /// Whether `hitbox` overlaps the hitbox of a block.
    pub fn check_collision_box(&self, hitbox: &Aabb3d) -> bool {
        self.check_collision_box_except(hitbox, |_| false)
    }

    /// Whether `hitbox` overlaps the hitbox of a block, but in the cells `ignored` holds.
    pub fn check_collision_box_except(
        &self,
        hitbox: &Aabb3d,
        ignored: impl Fn(IVec3) -> bool,
    ) -> bool {
        // A fence of the cell below reaches into the lowest cells
        let mut feet = *hitbox;
        feet.min.y -= 1.0;
        feet.max.y = feet.min.y;
        let fence = cells_overlapped(&feet).any(|pos| {
            !ignored(pos)
                && self.get_block(pos).is_some_and(|block| block.id.is_tall())
                && hitbox.min.y <= pos.y as f32 + FENCE.max.y
        });
        fence
            || cells_overlapped(hitbox).any(|pos| {
                if ignored(pos) {
                    return false;
                }
                let Some(block) = self.get_block(pos) else {
                    return false;
                };
                let cell = pos.as_vec3a();
                let overlaps = |part: Aabb3d| {
                    let min = hitbox.min.max(part.min + cell);
                    let max = hitbox.max.min(part.max + cell);
                    min.cmple(max).all()
                };
                if block.get_second_hitbox().is_some_and(overlaps) {
                    return true;
                }
                match block.get_hitbox() {
                    BlockHitbox::FullBlock => true,
                    BlockHitbox::None => false,
                    // Its box is relative to its cell
                    BlockHitbox::Aabb(block_hitbox) => overlaps(block_hitbox),
                }
            })
    }

    /// The volume `hitbox` shares with the hitboxes of the blocks, but in the cells `ignored`
    /// holds.
    pub fn collision_volume_except(&self, hitbox: &Aabb3d, ignored: impl Fn(IVec3) -> bool) -> f32 {
        cells_overlapped(hitbox)
            .filter(|pos| !ignored(*pos))
            .map(|pos| {
                let Some(block) = self.get_block(pos) else {
                    return 0.0;
                };
                let cell = pos.as_vec3a();
                let (min, max) = match block.id.get_hitbox() {
                    BlockHitbox::FullBlock => (cell, cell + 1.0),
                    BlockHitbox::None => return 0.0,
                    BlockHitbox::Aabb(block_hitbox) => {
                        (block_hitbox.min + cell, block_hitbox.max + cell)
                    }
                };
                (hitbox.max.min(max) - hitbox.min.max(min))
                    .max(Vec3A::ZERO)
                    .element_product()
            })
            .sum()
    }

    /// Whether `hitbox` overlaps a cell that holds a liquid.
    pub fn touches_liquid(&self, hitbox: &Aabb3d) -> bool {
        cells_overlapped(hitbox).any(|pos| {
            self.get_block(pos)
                .is_some_and(|block| block.id.get_visibility() == BlockTransparency::Liquid)
        })
    }

    /// Whether `hitbox` overlaps a cell of falling water (`FALLING_LEVEL`).
    pub fn touches_falling_water(&self, hitbox: &Aabb3d) -> bool {
        use crate::world::liquid::{FALLING_LEVEL, WATER};
        cells_overlapped(hitbox).any(|pos| {
            self.get_block(pos)
                .is_some_and(|block| block.id == WATER.block && block.level == FALLING_LEVEL)
        })
    }

    /// Whether `hitbox` overlaps a cell that holds a block of `id`.
    pub fn touches_block(&self, hitbox: &Aabb3d, id: BlockId) -> bool {
        cells_overlapped(hitbox).any(|pos| self.get_block(pos).is_some_and(|block| block.id == id))
    }
}

/// The cells that `hitbox` overlaps.
fn cells_overlapped(hitbox: &Aabb3d) -> impl Iterator<Item = IVec3> {
    // Manual flooring is needed for negative coordinates
    let min = hitbox.min.floor().as_ivec3();
    let max = hitbox.max.floor().as_ivec3();
    (min.x..=max.x).flat_map(move |x| {
        (min.y..=max.y).flat_map(move |y| (min.z..=max.z).map(move |z| IVec3::new(x, y, z)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockDirection, BlockId, Furnace};

    #[test]
    fn the_floor_is_the_deepest_bottom_until_set() {
        assert_eq!(ChunkMap::default().floor(), -64);
        let mut map = ChunkMap::default();
        map.set_floor(-256);
        assert_eq!(map.floor(), -256);
    }

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    fn loaded(min: IVec3, max: IVec3) -> ChunkMap {
        ChunkMap::with_loaded_region(min, max)
    }

    #[test]
    fn blocks_round_trip_at_negative_coordinates() {
        let mut map = loaded(IVec3::splat(-17), IVec3::splat(-1));
        for pos in [
            IVec3::new(-1, -1, -1),
            IVec3::new(-16, -16, -16),
            IVec3::new(-17, -1, -16),
        ] {
            map.set_block(pos, block(BlockId::Stone));
            assert_eq!(map.get_block(pos), Some(&block(BlockId::Stone)), "{pos}");
        }
        // (-1, -1, -1) is the last cell of the chunk (-1, -1, -1)
        let chunk = map.chunk(IVec3::splat(-1)).unwrap();
        assert_eq!(chunk.get(IVec3::splat(15)), Some(&block(BlockId::Stone)));
        assert_eq!(
            map.remove_block(IVec3::splat(-1)),
            Some(block(BlockId::Stone))
        );
        assert_eq!(map.get_block(IVec3::splat(-1)), None);
    }

    #[test]
    fn neighbouring_blocks_across_a_chunk_border_live_in_different_chunks() {
        let mut map = loaded(IVec3::new(-1, 0, 0), IVec3::new(16, 0, 0));
        map.set_block(IVec3::new(15, 0, 0), block(BlockId::Dirt));
        map.set_block(IVec3::new(16, 0, 0), block(BlockId::Sand));
        map.set_block(IVec3::new(-1, 0, 0), block(BlockId::Glass));

        assert_eq!(
            map.get_block(IVec3::new(15, 0, 0)).unwrap().id,
            BlockId::Dirt
        );
        assert_eq!(
            map.get_block(IVec3::new(16, 0, 0)).unwrap().id,
            BlockId::Sand
        );
        assert_eq!(
            map.get_block(IVec3::new(-1, 0, 0)).unwrap().id,
            BlockId::Glass
        );
        assert_eq!(map.chunk(IVec3::ZERO).unwrap().iter().count(), 1);
        assert_eq!(map.chunk(IVec3::X).unwrap().iter().count(), 1);
        assert_eq!(
            map.chunk(IVec3::X).unwrap().get(IVec3::ZERO).unwrap().id,
            BlockId::Sand
        );
    }

    #[test]
    fn the_journal_keeps_each_change_with_the_block_before_it_once_asked() {
        let mut map = loaded(IVec3::ZERO, IVec3::ZERO);
        let at = IVec3::new(1, 2, 3);
        map.set_block(at, block(BlockId::Stone));
        assert!(map.take_journal().is_empty(), "not kept unless asked");
        map.keep_journal(true);
        map.set_block(at, block(BlockId::Dirt));
        map.set_block(at, block(BlockId::Dirt));
        map.remove_block(at);
        assert_eq!(
            map.take_journal(),
            vec![
                (at, Some(block(BlockId::Stone))),
                (at, Some(block(BlockId::Dirt)))
            ]
        );
        assert!(map.take_journal().is_empty());
        map.keep_journal(false);
        map.set_block(at, block(BlockId::Sand));
        assert!(map.take_journal().is_empty());
    }

    #[test]
    fn an_unloaded_chunk_reads_as_air_and_ignores_writes() {
        let mut map = loaded(IVec3::ZERO, IVec3::ZERO);
        let outside = IVec3::new(16, 0, 0);
        assert!(!map.is_chunk_loaded(IVec3::X));

        map.set_block(outside, block(BlockId::Stone));

        assert_eq!(map.get_block(outside), None);
        assert_eq!(map.remove_block(outside), None);
        assert!(!map.is_chunk_loaded(IVec3::X));
        assert_eq!(map.chunk_positions().count(), 1);
        assert!(map.take_changed_blocks().is_empty());
    }

    #[test]
    fn insert_chunk_loads_it_without_recording_a_change() {
        let mut map = ChunkMap::default();
        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(1, 2, 3), block(BlockId::Stone));
        map.insert_chunk(IVec3::new(2, -1, 0), chunk);

        assert!(map.is_chunk_loaded(IVec3::new(2, -1, 0)));
        assert_eq!(
            map.get_block(IVec3::new(33, -14, 3)),
            Some(&block(BlockId::Stone))
        );
        assert!(map.take_changed_blocks().is_empty());
    }

    #[test]
    fn remove_chunk_drops_it_and_the_changes_of_its_blocks_only() {
        let mut map = loaded(IVec3::ZERO, IVec3::new(31, 15, 15));
        let kept = IVec3::new(20, 1, 1);
        map.set_block(IVec3::new(3, 4, 5), block(BlockId::Stone));
        map.set_block(kept, block(BlockId::Dirt));

        assert!(map.remove_chunk(IVec3::ZERO).is_some());

        assert!(!map.is_chunk_loaded(IVec3::ZERO));
        assert!(map.is_chunk_loaded(IVec3::X));
        assert_eq!(map.get_block(kept), Some(&block(BlockId::Dirt)));
        assert_eq!(map.take_changed_blocks(), vec![kept]);
        assert!(map.remove_chunk(IVec3::ZERO).is_none());
    }

    #[test]
    fn forgetting_what_to_send_keeps_the_changes_to_draw() {
        let mut map = loaded(IVec3::ZERO, IVec3::new(15, 15, 15));
        let at = IVec3::new(3, 4, 5);
        map.set_block(at, block(BlockId::Stone));
        map.set_crack(at, 1, None);

        map.forget_unsent();

        assert!(map.take_unsent_blocks().is_empty());
        assert!(map.take_unsent_cracks().is_empty());
        assert_eq!(map.take_changed_blocks(), vec![at]);
        assert_eq!(map.take_changed_cracks().len(), 1);
        // and what changes next is logged to send again
        map.set_block(at, block(BlockId::Dirt));
        assert_eq!(map.take_unsent_blocks(), vec![at]);
    }

    fn holding(nb: u32) -> Container {
        let mut container = Container::default();
        container.slots[0] = Some(crate::world::ItemStack {
            item_id: crate::world::ItemId::Dirt,
            item_type: crate::world::ItemType::Block(BlockId::Dirt),
            nb,
        });
        container
    }

    /// A map with a chest at `pos` holding 3 dirt, and no change recorded.
    fn chest_at(pos: IVec3) -> ChunkMap {
        let mut map = loaded(IVec3::ZERO, IVec3::new(31, 15, 15));
        map.set_block(pos, block(BlockId::Chest));
        map.insert_container(pos, holding(3));
        map.take_changed_blocks();
        map
    }

    #[test]
    fn contents_are_only_stored_where_a_chest_stands() {
        let mut map = chest_at(IVec3::new(1, 2, 3));
        map.set_block(IVec3::new(4, 4, 4), block(BlockId::Stone));

        map.insert_container(IVec3::new(4, 4, 4), holding(1));
        map.insert_container(IVec3::new(5, 5, 5), holding(1));

        assert_eq!(map.container(IVec3::new(1, 2, 3)), Some(&holding(3)));
        assert_eq!(map.container(IVec3::new(4, 4, 4)), None);
        assert_eq!(map.container(IVec3::new(5, 5, 5)), None);
        assert!(map.take_changed_containers().is_empty());
    }

    #[test]
    fn replacing_or_removing_a_chest_drops_its_contents() {
        let pos = IVec3::new(1, 2, 3);
        let mut map = chest_at(pos);
        map.set_block(pos, block(BlockId::Stone));
        assert_eq!(map.container(pos), None);
        assert_eq!(map.take_changed_containers(), vec![pos]);

        let mut map = chest_at(pos);
        map.remove_block(pos);
        assert_eq!(map.container(pos), None);
        assert_eq!(map.take_changed_containers(), vec![pos]);
    }

    #[test]
    fn a_breaking_chest_keeps_its_contents() {
        let pos = IVec3::new(1, 2, 3);
        let mut map = chest_at(pos);
        map.set_block(
            pos,
            BlockData {
                breaking_progress: 4,
                ..block(BlockId::Chest)
            },
        );
        assert_eq!(map.container(pos), Some(&holding(3)));
        assert!(map.take_changed_containers().is_empty());
    }

    #[test]
    fn changing_or_taking_contents_records_the_chest() {
        let pos = IVec3::new(1, 2, 3);
        let mut map = chest_at(pos);
        map.container_mut(pos).unwrap().slots[1] = holding(5).slots[0];
        assert_eq!(map.take_changed_containers(), vec![pos]);
        assert!(map.take_changed_containers().is_empty());

        let mut expected = holding(3);
        expected.slots[1] = holding(5).slots[0];
        assert_eq!(map.take_container(pos), Some(expected));
        assert_eq!(map.container(pos), None);
        assert_eq!(map.take_changed_containers(), vec![pos]);
        assert!(map.take_changed_blocks().is_empty());
    }

    #[test]
    fn removing_a_chunk_drops_its_contents_only() {
        let (dropped, kept) = (IVec3::new(1, 2, 3), IVec3::new(20, 2, 3));
        let mut map = chest_at(dropped);
        map.set_block(kept, block(BlockId::Chest));
        map.insert_container(kept, holding(7));
        map.container_mut(dropped);

        map.remove_chunk(IVec3::ZERO);

        assert_eq!(map.container(dropped), None);
        assert_eq!(map.container(kept), Some(&holding(7)));
        assert!(map.take_changed_containers().is_empty());
        let listed: Vec<IVec3> = map.containers_of_chunk(IVec3::X).map(|(p, _)| p).collect();
        assert_eq!(listed, vec![kept]);
        assert_eq!(map.containers_of_chunk(IVec3::ZERO).count(), 0);
    }

    fn burning() -> Furnace {
        Furnace {
            burn_left: 7,
            ..Default::default()
        }
    }

    /// A map with a furnace at `pos`, burning, and no change recorded.
    fn furnace_at(pos: IVec3) -> ChunkMap {
        let mut map = loaded(IVec3::ZERO, IVec3::new(31, 15, 15));
        map.set_block(pos, block(BlockId::Furnace));
        map.insert_furnace(pos, burning());
        map.take_changed_blocks();
        map
    }

    #[test]
    fn a_furnace_is_only_stored_where_a_furnace_stands_lit_or_out() {
        let (out, lit) = (IVec3::new(1, 2, 3), IVec3::new(2, 2, 3));
        let mut map = furnace_at(out);
        map.set_block(lit, block(BlockId::LitFurnace));
        map.set_block(IVec3::new(4, 4, 4), block(BlockId::Chest));

        map.insert_furnace(lit, burning());
        map.insert_furnace(IVec3::new(4, 4, 4), burning());
        map.insert_furnace(IVec3::new(5, 5, 5), burning());

        assert_eq!(map.furnace(out), Some(&burning()));
        assert_eq!(map.furnace(lit), Some(&burning()));
        assert_eq!(map.furnace(IVec3::new(4, 4, 4)), None);
        assert_eq!(map.furnace(IVec3::new(5, 5, 5)), None);
        let mut positions: Vec<IVec3> = map.furnace_positions().collect();
        positions.sort_by_key(|pos| pos.x);
        assert_eq!(positions, vec![out, lit]);
        assert!(map.take_changed_furnaces().is_empty());
    }

    #[test]
    fn a_furnace_lighting_or_going_out_keeps_its_state() {
        let pos = IVec3::new(1, 2, 3);
        let mut map = furnace_at(pos);
        map.set_block(pos, block(BlockId::LitFurnace));
        assert_eq!(map.furnace(pos), Some(&burning()));
        map.set_block(pos, block(BlockId::Furnace));
        assert_eq!(map.furnace(pos), Some(&burning()));
        assert!(map.take_changed_furnaces().is_empty());
    }

    #[test]
    fn replacing_or_removing_a_furnace_drops_it() {
        let pos = IVec3::new(1, 2, 3);
        let mut map = furnace_at(pos);
        map.set_block(pos, block(BlockId::Chest));
        assert_eq!(map.furnace(pos), None);
        assert_eq!(map.take_changed_furnaces(), vec![pos]);

        let mut map = furnace_at(pos);
        map.remove_block(pos);
        assert_eq!(map.furnace(pos), None);
        assert_eq!(map.take_changed_furnaces(), vec![pos]);
    }

    #[test]
    fn changing_or_taking_a_furnace_records_it() {
        let pos = IVec3::new(1, 2, 3);
        let mut map = furnace_at(pos);
        map.furnace_mut(pos).unwrap().cook = 4;
        assert_eq!(map.take_changed_furnaces(), vec![pos]);
        assert!(map.take_changed_furnaces().is_empty());

        let expected = Furnace {
            cook: 4,
            ..burning()
        };
        assert_eq!(map.take_furnace(pos), Some(expected));
        assert_eq!(map.furnace(pos), None);
        assert_eq!(map.take_changed_furnaces(), vec![pos]);
        assert!(map.take_changed_containers().is_empty());
    }

    /// The values of `held` in the chunk at `chunk_pos`, as `of_chunk` lists them, and as a scan
    /// of every value finds them, each sorted.
    fn listed_and_scanned(
        held: &Held<u32>,
        chunk_pos: IVec3,
    ) -> (Vec<(IVec3, u32)>, Vec<(IVec3, u32)>) {
        let sorted = |mut list: Vec<(IVec3, u32)>| {
            list.sort_by_key(|(pos, _)| pos.to_array());
            list
        };
        let listed = held.of_chunk(chunk_pos).map(|(p, v)| (p, *v)).collect();
        let scanned = held
            .values
            .iter()
            .filter(|(pos, _)| global_block_to_chunk_pos(pos) == chunk_pos)
            .map(|(p, v)| (*p, *v))
            .collect();
        (sorted(listed), sorted(scanned))
    }

    #[test]
    fn held_values_stay_indexed_by_chunk() {
        let mut held = Held::<u32>::default();
        let (a, b, c) = (
            IVec3::new(1, 2, 3),
            IVec3::new(15, 0, 15),
            IVec3::new(-1, -5, 0),
        );
        let chunks = [IVec3::ZERO, IVec3::new(-1, -1, 0), IVec3::X];
        let consistent = |held: &Held<u32>| {
            for chunk_pos in chunks {
                let (listed, scanned) = listed_and_scanned(held, chunk_pos);
                assert_eq!(listed, scanned, "chunk {chunk_pos}");
            }
            let indexed: usize = held.by_chunk.values().map(Vec::len).sum();
            assert_eq!(indexed, held.values.len());
            assert!(held
                .by_chunk
                .values()
                .all(|positions| !positions.is_empty()));
        };

        held.insert(a, 1);
        held.insert(b, 2);
        held.insert(c, 3);
        consistent(&held);
        assert_eq!(
            listed_and_scanned(&held, IVec3::ZERO).0,
            vec![(a, 1), (b, 2)]
        );

        held.insert(a, 10);
        consistent(&held);
        assert_eq!(
            listed_and_scanned(&held, IVec3::ZERO).0,
            vec![(a, 10), (b, 2)]
        );

        assert_eq!(held.take(b), Some(2));
        assert_eq!(held.take(b), None);
        consistent(&held);
        assert_eq!(listed_and_scanned(&held, IVec3::ZERO).0, vec![(a, 10)]);

        held.insert(b, 4);
        held.remove_chunk(IVec3::ZERO);
        consistent(&held);
        assert_eq!(held.of_chunk(IVec3::ZERO).count(), 0);
        assert!(!held.changed.contains(&b));
        assert_eq!(
            listed_and_scanned(&held, IVec3::new(-1, -1, 0)).0,
            vec![(c, 3)]
        );

        held.remove_chunk(IVec3::X);
        held.remove_chunk(IVec3::new(-1, -1, 0));
        consistent(&held);
        assert!(held.values.is_empty() && held.by_chunk.is_empty());
    }

    #[test]
    fn removing_a_chunk_drops_its_furnaces_only() {
        let (dropped, kept) = (IVec3::new(1, 2, 3), IVec3::new(20, 2, 3));
        let mut map = furnace_at(dropped);
        map.set_block(kept, block(BlockId::LitFurnace));
        map.insert_furnace(kept, Furnace::default());
        map.furnace_mut(dropped);

        map.remove_chunk(IVec3::ZERO);

        assert_eq!(map.furnace(dropped), None);
        assert_eq!(map.furnace(kept), Some(&Furnace::default()));
        assert!(map.take_changed_furnaces().is_empty());
        let listed: Vec<IVec3> = map.furnaces_of_chunk(IVec3::X).map(|(p, _)| p).collect();
        assert_eq!(listed, vec![kept]);
        assert_eq!(map.furnaces_of_chunk(IVec3::ZERO).count(), 0);
    }

    #[test]
    fn chunk_positions_lists_the_loaded_chunks() {
        let map = loaded(IVec3::new(-1, 0, 0), IVec3::new(16, 0, 0));
        let mut positions: Vec<IVec3> = map.chunk_positions().collect();
        positions.sort_by_key(|p| (p.x, p.y, p.z));
        assert_eq!(positions, vec![IVec3::new(-1, 0, 0), IVec3::ZERO, IVec3::X]);
    }

    #[test]
    fn set_and_remove_record_the_changed_position_once() {
        let mut map = loaded(IVec3::ZERO, IVec3::splat(15));
        let pos = IVec3::new(3, 4, 5);

        map.set_block(pos, block(BlockId::Stone));
        map.set_block(pos, block(BlockId::Dirt));
        map.remove_block(pos);

        assert_eq!(map.take_changed_blocks(), vec![pos]);
    }

    #[test]
    fn storing_the_same_value_is_not_a_change() {
        let mut map = loaded(IVec3::ZERO, IVec3::splat(15));
        let pos = IVec3::new(3, 4, 5);
        map.set_block(pos, block(BlockId::Stone));
        map.take_changed_blocks();

        map.set_block(pos, block(BlockId::Stone));
        assert!(map.take_changed_blocks().is_empty());

        // a different direction or breaking progress is a different value
        map.set_block(pos, BlockData::new(BlockId::Stone, BlockDirection::Back));
        assert_eq!(map.take_changed_blocks(), vec![pos]);
        map.set_block(
            pos,
            BlockData {
                breaking_progress: 1,
                ..BlockData::new(BlockId::Stone, BlockDirection::Back)
            },
        );
        assert_eq!(map.take_changed_blocks(), vec![pos]);
    }

    #[test]
    fn touching_a_block_records_it_without_changing_it() {
        let mut map = loaded(IVec3::ZERO, IVec3::splat(15));
        let pos = IVec3::new(3, 4, 5);
        map.set_block(pos, block(BlockId::Stone));
        map.take_changed_blocks();

        map.touch_block(pos);
        map.touch_block(pos);
        map.touch_block(IVec3::new(7, 7, 7));

        assert_eq!(map.take_changed_blocks(), vec![pos, IVec3::new(7, 7, 7)]);
        assert_eq!(map.get_block(pos), Some(&block(BlockId::Stone)));
        assert_eq!(map.get_block(IVec3::new(7, 7, 7)), None);
    }

    #[test]
    fn touching_an_unloaded_chunk_records_nothing() {
        let mut map = loaded(IVec3::ZERO, IVec3::ZERO);
        map.touch_block(IVec3::new(16, 0, 0));
        assert!(map.take_changed_blocks().is_empty());
    }

    #[test]
    fn removing_air_is_not_a_change() {
        let mut map = loaded(IVec3::ZERO, IVec3::splat(15));
        assert_eq!(map.remove_block(IVec3::new(1, 1, 1)), None);
        assert!(map.take_changed_blocks().is_empty());
    }

    #[test]
    fn take_changed_blocks_drains_and_sorts_by_position() {
        let mut map = loaded(IVec3::splat(-16), IVec3::splat(16));
        let positions = [
            IVec3::new(5, 0, 0),
            IVec3::new(-3, 9, 1),
            IVec3::new(5, -2, 7),
            IVec3::new(5, 0, -1),
            IVec3::new(-3, 9, 0),
        ];
        for pos in positions {
            map.set_block(pos, block(BlockId::Stone));
        }

        assert_eq!(
            map.take_changed_blocks(),
            vec![
                IVec3::new(-3, 9, 0),
                IVec3::new(-3, 9, 1),
                IVec3::new(5, -2, 7),
                IVec3::new(5, 0, -1),
                IVec3::new(5, 0, 0),
            ]
        );
        assert!(map.take_changed_blocks().is_empty());
    }

    #[test]
    fn height_ground_is_the_highest_block_of_the_column() {
        let mut map = loaded(IVec3::new(-20, 0, -20), IVec3::new(20, 100, 20));
        map.fill_box(
            IVec3::new(-3, 0, -3),
            IVec3::new(-3, 70, -3),
            BlockId::Stone,
        );
        map.fill_box(IVec3::new(4, 10, 4), IVec3::new(4, 12, 4), BlockId::Stone);

        assert_eq!(map.get_height_ground(Vec3::new(-2.5, 0.0, -2.5)), 70);
        assert_eq!(map.get_height_ground(Vec3::new(4.2, 0.0, 4.9)), 12);
        assert_eq!(map.get_height_ground(Vec3::new(8.0, 0.0, 8.0)), 0);
    }

    #[test]
    fn collision_box_hits_full_blocks_only_where_they_are() {
        let mut map = loaded(IVec3::splat(-16), IVec3::splat(16));
        map.fill_box(IVec3::new(-1, 0, 0), IVec3::new(-1, 0, 0), BlockId::Stone);

        let unit_box = |center: Vec3| Aabb3d::new(center, Vec3::splat(0.4));
        assert!(map.check_collision_box(&unit_box(Vec3::new(-0.5, 0.5, 0.5))));
        assert!(map.check_collision_box(&unit_box(Vec3::new(-0.05, 0.5, 0.5))));
        assert!(!map.check_collision_box(&unit_box(Vec3::new(1.5, 0.5, 0.5))));
        assert!(!map.check_collision_box(&unit_box(Vec3::new(-0.5, 2.5, 0.5))));
    }

    /// A gravity crystal held by the block below it.
    fn crystal(id: BlockId) -> BlockData {
        BlockData {
            level: crate::world::signal::state::DOWN,
            ..block(id)
        }
    }

    fn indexed(map: &ChunkMap, chunk_pos: IVec3) -> Vec<(IVec3, bool)> {
        map.crystals_of_chunk(chunk_pos)
            .iter()
            .map(|crystal| {
                assert_eq!(crystal.pull, crate::gravity::Gravity::Down);
                (crystal.cell, crystal.lit)
            })
            .collect()
    }

    #[test]
    fn the_crystals_set_put_out_replaced_and_removed_are_indexed_by_chunk_and_cell() {
        let mut map = loaded(IVec3::ZERO, IVec3::new(31, 15, 15));
        let (a, b, other) = (
            IVec3::new(5, 1, 1),
            IVec3::new(2, 3, 4),
            IVec3::new(20, 1, 1),
        );
        map.set_block(a, crystal(BlockId::GravityCrystal));
        map.set_block(b, crystal(BlockId::GravityCrystalOut));
        map.set_block(other, crystal(BlockId::GravityCrystal));
        assert_eq!(indexed(&map, IVec3::ZERO), vec![(b, false), (a, true)]);
        assert_eq!(indexed(&map, IVec3::X), vec![(other, true)]);

        map.set_block(a, crystal(BlockId::GravityCrystalOut));
        map.set_block(b, crystal(BlockId::GravityCrystal));
        assert_eq!(indexed(&map, IVec3::ZERO), vec![(b, true), (a, false)]);

        map.set_block(a, block(BlockId::Stone));
        map.remove_block(b);
        assert!(indexed(&map, IVec3::ZERO).is_empty());
        assert_eq!(indexed(&map, IVec3::X), vec![(other, true)]);
    }

    #[test]
    fn the_crystals_of_a_chunk_are_indexed_as_it_loads_and_forgotten_as_it_goes() {
        let mut map = ChunkMap::default();
        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(1, 2, 3), crystal(BlockId::GravityCrystal));
        chunk.set(IVec3::new(0, 9, 9), crystal(BlockId::GravityCrystalOut));
        chunk.set(IVec3::new(4, 4, 4), block(BlockId::Stone));
        map.insert_chunk(IVec3::new(-1, 0, 2), chunk);
        assert_eq!(
            indexed(&map, IVec3::new(-1, 0, 2)),
            vec![
                (IVec3::new(-16, 9, 41), false),
                (IVec3::new(-15, 2, 35), true)
            ]
        );

        // a chunk inserted again replaces the crystals of the one before
        map.insert_chunk(IVec3::new(-1, 0, 2), Chunk::new());
        assert!(indexed(&map, IVec3::new(-1, 0, 2)).is_empty());

        let mut chunk = Chunk::new();
        chunk.set(IVec3::new(1, 2, 3), crystal(BlockId::GravityCrystal));
        map.insert_chunk(IVec3::new(-1, 0, 2), chunk);
        assert_eq!(indexed(&map, IVec3::new(-1, 0, 2)).len(), 1);
        map.remove_chunk(IVec3::new(-1, 0, 2));
        assert!(indexed(&map, IVec3::new(-1, 0, 2)).is_empty());
    }

    #[test]
    fn a_cocoa_pod_collides_only_through_its_box() {
        let pod = IVec3::new(2, 3, 4);
        let centre = pod.as_vec3() + 0.5;
        let small_box = |center: Vec3| Aabb3d::new(center, Vec3::splat(0.05));
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let mut map = loaded(IVec3::ZERO, IVec3::splat(15));
            map.set_block(pod, BlockData::new(BlockId::Cocoa, direction));
            let support = direction.offset().as_vec3();
            // the pod hangs on the side of its support, the other half of the cell is empty
            assert!(
                map.check_collision_box(&small_box(centre + support * 0.25)),
                "{direction:?}"
            );
            assert!(
                !map.check_collision_box(&small_box(centre - support * 0.4)),
                "{direction:?}"
            );
        }
    }

    #[test]
    fn a_power_cell_goes_with_its_block_and_stays_through_a_lit_swap() {
        let pos = IVec3::new(1, 2, 3);
        let charged = PowerCell {
            work: 7,
            ..Default::default()
        };
        let mut map = loaded(IVec3::ZERO, IVec3::new(31, 15, 15));
        map.set_block(pos, block(BlockId::CombustionGenerator));
        map.insert_power_cell(pos, charged);
        // only where a block that keeps one stands
        map.insert_power_cell(IVec3::new(4, 4, 4), charged);
        assert_eq!(map.power_cell(IVec3::new(4, 4, 4)), None);

        map.set_block(pos, block(BlockId::LitCombustionGenerator));
        assert_eq!(
            map.power_cell(pos),
            Some(&charged),
            "lit, it keeps its state"
        );
        map.set_block(pos, block(BlockId::Battery));
        assert_eq!(
            map.power_cell(pos),
            None,
            "another kind starts from nothing"
        );
        map.insert_power_cell(pos, charged);
        map.set_block(pos, block(BlockId::Stone));
        assert_eq!(map.power_cell(pos), None);

        map.set_block(pos, block(BlockId::Battery));
        map.insert_power_cell(pos, charged);
        map.remove_block(pos);
        assert_eq!(map.power_cell(pos), None, "broken");
        map.set_block(pos, block(BlockId::Battery));
        map.insert_power_cell(pos, charged);
        map.remove_chunk(IVec3::ZERO);
        assert_eq!(map.power_cell(pos), None, "unloaded");
    }

    #[test]
    fn the_power_log_of_loaded_chunks_is_its_own() {
        let mut map = ChunkMap::default();
        map.keep_loaded_chunks();
        map.keep_power_loaded_chunks();
        assert!(map.keeps_power_loaded_chunks());
        map.insert_chunk(IVec3::X, Chunk::new());
        assert_eq!(map.take_loaded_chunks(), vec![IVec3::X]);
        assert_eq!(map.take_power_loaded_chunks(), vec![IVec3::X]);
        assert!(map.take_power_loaded_chunks().is_empty());
        // a map that keeps none for the power
        let mut map = ChunkMap::default();
        map.keep_loaded_chunks();
        map.insert_chunk(IVec3::X, Chunk::new());
        assert!(map.take_power_loaded_chunks().is_empty());
    }

    #[test]
    fn the_power_log_of_changed_blocks_outlives_the_drain_of_the_tick() {
        let mut map = loaded(IVec3::ZERO, IVec3::new(15, 15, 15));
        map.set_block(IVec3::ONE, block(BlockId::Stone));
        assert!(map.take_power_changed_blocks().is_empty(), "not kept");
        map.keep_power_loaded_chunks();
        map.set_block(IVec3::new(2, 1, 1), block(BlockId::Stone));
        map.remove_block(IVec3::ONE);
        // the server drains the change log at the end of every tick
        map.take_changed_blocks();
        assert_eq!(
            map.take_power_changed_blocks(),
            vec![IVec3::ONE, IVec3::new(2, 1, 1)]
        );
        assert!(map.take_power_changed_blocks().is_empty());
    }

    #[test]
    fn the_power_hears_nothing_of_a_chunk_removed_before_its_turn() {
        // a drill whose chunk unloads with a change pending must not read as broken: its pipe
        // would be pulled when the chunk comes back
        let mut map = loaded(IVec3::ZERO, IVec3::new(15, 15, 15));
        map.keep_power_loaded_chunks();
        map.insert_chunk(IVec3::X, Chunk::new());
        map.set_block(IVec3::ONE, block(BlockId::Stone));
        map.remove_chunk(IVec3::ZERO);
        map.remove_chunk(IVec3::X);
        assert!(map.take_power_changed_blocks().is_empty());
        assert!(map.take_power_loaded_chunks().is_empty());
    }
}
