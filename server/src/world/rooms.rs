//! Sealed rooms on the server (`docs/rfcs/space-living.md`, 3): the rooms that matter and the
//! air they hold. Those are the rooms of the air generators and the pumps, and the one around
//! each player whose eyes are where the open air cannot be breathed; what seals and the fill are
//! shared (`shared::world::rooms`).
//!
//! Once a world tick, after every block change of the tick: a block that changed whether it
//! seals, in a room or beside one, makes that room stale, and a stale room is filled again (at
//! most `MAX_FILLS_PER_TICK` fills a tick, the rest wait). A room found again keeps its air,
//! shared by its cells when it was cut in two; two rooms joined add up theirs; a room no longer
//! sealed leaks: its air goes out, a hiss is heard at the breach and the dropped items in it are
//! pushed toward it for a second. A room whose fill goes into a chunk not loaded is not known:
//! kept with its air, it leaks none and nobody breathes in it, and it is filled again once that
//! chunk loads. Then the generators burn their ice into the air of their rooms, the air
//! regenerators turn into air the power their networks delivered them this tick
//! (`shared::world::power::regen`), and the pumps the signal powers move air from behind them
//! to in front.
//!
//! The rooms are not saved: they are found again with their chunks. Their air is, in the
//! furnace of their generators (`Furnace::cook`, which a generator does not cook with) and in
//! the cell of their regenerators, with the cell each breathed it through (`regen::keep_air`):
//! a room found anew takes the most they hold for it.

use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;
use shared::world::power::regen::{self, RegenRoom};
use shared::world::power::PowerKind;
use shared::world::rooms::{
    air_fuel_ticks, fill, generator_cell, is_air_generator, pump_cells, seals, AIR_PER_TICK,
};
use shared::world::{signal, BlockData, BlockId, ChunkMap, WorldRules};
use shared::TICKS_PER_SECOND;

use super::data::ServerWorldMap;
use crate::network::extensions::SendGameMessageExtension;

/// The most rooms filled in a tick: a fill costs up to a few hundred microseconds.
pub const MAX_FILLS_PER_TICK: usize = 8;
/// The ticks a leak pushes the dropped items of its room toward its breach: about a second.
const LEAK_TICKS: u32 = TICKS_PER_SECOND as u32;
/// The speed, in blocks a second, a leak pushes the dropped items at.
const LEAK_PUSH: f32 = 6.0;
/// The air below which a room that opens does not hiss: an airlock pumped empty opens quietly.
const HISS_AIR: f32 = 1.0;
/// How far from a breach the hiss of a leak is heard, in blocks.
const HISS_HEARD: f32 = 32.0;

/// The number of a room the server keeps.
pub type RoomId = u32;

/// A room the server keeps: its cells, whether it is sealed, and its air.
#[derive(Debug, Clone)]
pub struct Room {
    pub cells: HashSet<IVec3>,
    pub sealed: bool,
    /// Cells' worth of air, up to the cells of a sealed room; none in a room open to the void.
    pub air: f32,
    /// Found anew this tick, out of no room known: its air is that its generators saved.
    fresh: bool,
    /// The chunk not loaded its fill went into, if it did: whether it is sealed is not known
    /// until that chunk loads, when it is filled again. Not sealed meanwhile, it keeps the air
    /// it had, leaks none, takes none from its machines (which keep what they saved) and none
    /// from its pumps.
    unloaded: Option<IVec3>,
}

impl Room {
    /// Whether its fill ended in loaded chunks: it is sealed or open for sure.
    fn known(&self) -> bool {
        self.unloaded.is_none()
    }

    /// Its air over its cells: 1 when it is full.
    pub fn pressure(&self) -> f32 {
        if self.cells.is_empty() {
            return 0.0;
        }
        self.air / self.cells.len() as f32
    }

    /// Whether the air in it can be breathed: sealed, at a pressure of 1.
    pub fn pressurised(&self) -> bool {
        self.sealed && !self.cells.is_empty() && self.pressure() >= 1.0 - f32::EPSILON
    }
}

/// A room that opened, pushing its dropped items toward its breach.
#[derive(Debug, Clone)]
struct Leak {
    cells: HashSet<IVec3>,
    breach: Vec3,
    ticks_left: u32,
}

/// The rooms the server keeps, and the work they wait for.
#[derive(Resource, Default)]
pub struct Rooms {
    rooms: HashMap<RoomId, Room>,
    by_cell: HashMap<IVec3, RoomId>,
    next: RoomId,
    /// The rooms to fill again, with the blocks whose change made them stale.
    stale: HashMap<RoomId, Vec<IVec3>>,
    /// The pumps found beside the rooms, or placed.
    pumps: HashSet<IVec3>,
    /// The air regenerators: looked for among the devices once a second, as nothing tells of a
    /// chunk loaded, and those placed since. None until looked for.
    regenerators: Option<HashSet<IVec3>>,
    leaks: Vec<Leak>,
    /// The breaches that hissed this tick, for the clients.
    hisses: Vec<Vec3>,
}

impl Rooms {
    /// The room of the cell `cell`, if one is kept.
    pub fn room_at(&self, cell: IVec3) -> Option<&Room> {
        self.rooms.get(self.by_cell.get(&cell)?)
    }

    /// Whether the air at `position` is that of a pressurised room.
    pub fn pressurised_at(&self, position: Vec3) -> bool {
        self.room_at(position.floor().as_ivec3())
            .is_some_and(Room::pressurised)
    }

    /// Marks stale the rooms a change of the block at `pos` may change: those that hold `pos`
    /// when it seals now, those beside it when it lets the air through now.
    fn notice(&mut self, chunks: &ChunkMap, pos: IVec3) {
        if chunks
            .get_block(pos)
            .is_some_and(|b| b.id == BlockId::AirPump)
        {
            self.pumps.insert(pos);
        }
        if let Some(regenerators) = &mut self.regenerators {
            if is_regenerator(chunks, pos) {
                regenerators.insert(pos);
            }
        }
        let sealing = chunks.get_block(pos).is_some_and(seals);
        let mut stale = Vec::new();
        if let Some(&id) = self.by_cell.get(&pos) {
            if sealing {
                stale.push(id);
            }
        } else if !sealing {
            stale.extend(
                SIDES
                    .iter()
                    .filter_map(|&step| self.by_cell.get(&(pos + step))),
            );
        }
        for id in stale {
            self.stale.entry(id).or_default().push(pos);
        }
    }

    /// Takes the room `id` out, with its cells.
    fn take(&mut self, id: RoomId) -> Option<Room> {
        let room = self.rooms.remove(&id)?;
        for cell in &room.cells {
            self.by_cell.remove(cell);
        }
        self.stale.remove(&id);
        Some(room)
    }

    /// Keeps `room`, and returns its number.
    fn keep(&mut self, room: Room) -> RoomId {
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        for &cell in &room.cells {
            self.by_cell.insert(cell, id);
        }
        self.rooms.insert(id, room);
        id
    }

    /// Fills the rooms from `seeds`, taking in the rooms `old` (already taken out) and every room
    /// a fill reaches: each new room gets the air of the old ones by the cells it took of
    /// them. A room that opened with air leaks toward the first of `changes` beside it; one whose
    /// fill went into a chunk not loaded is not known yet (`Room::unloaded`) and leaks nothing.
    /// Returns the fills made.
    fn refill(
        &mut self,
        chunks: &ChunkMap,
        mut seeds: Vec<IVec3>,
        mut old: Vec<Room>,
        changes: &[IVec3],
    ) -> usize {
        let mut assigned: HashSet<IVec3> = HashSet::new();
        let mut parts = Vec::new();
        while let Some(seed) = seeds.pop() {
            if assigned.contains(&seed) || chunks.get_block(seed).is_some_and(seals) {
                continue;
            }
            let part = fill(chunks, seed);
            if part.cells.is_empty() {
                continue;
            }
            // the rooms it reaches join it
            let met: HashSet<RoomId> = part
                .cells
                .iter()
                .filter_map(|cell| self.by_cell.get(cell).copied())
                .collect();
            for id in met {
                if let Some(room) = self.take(id) {
                    seeds.extend(room.cells.iter().copied());
                    old.push(room);
                }
            }
            assigned.extend(part.cells.iter().copied());
            parts.push(part);
        }
        let fills = parts.len();
        for part in parts {
            let cells: HashSet<IVec3> = part.cells.iter().copied().collect();
            // the pumps in its walls, those of a world loaded among them
            for cell in &part.cells {
                for step in SIDES {
                    let at = *cell + step;
                    if chunks
                        .get_block(at)
                        .is_some_and(|b| b.id == BlockId::AirPump)
                    {
                        self.pumps.insert(at);
                    }
                }
            }
            let air: f32 = old
                .iter()
                .filter(|room| !room.cells.is_empty())
                .map(|room| {
                    let shared = room.cells.iter().filter(|c| cells.contains(*c)).count();
                    room.air * shared as f32 / room.cells.len() as f32
                })
                .sum();
            let fresh = !old.iter().any(Room::known);
            if part.sealed || part.breach.is_some() {
                let air = air.min(cells.len() as f32);
                self.keep(Room {
                    cells,
                    sealed: part.sealed,
                    air,
                    fresh,
                    unloaded: part
                        .breach
                        .map(|at| shared::world::global_block_to_chunk_pos(&at)),
                });
                continue;
            }
            if air >= HISS_AIR {
                let beside = |pos: &IVec3| {
                    cells.contains(pos) || SIDES.iter().any(|step| cells.contains(&(*pos + *step)))
                };
                let breach = changes
                    .iter()
                    .copied()
                    .find(beside)
                    .unwrap_or(part.cells[0]);
                let breach = breach.as_vec3() + Vec3::splat(0.5);
                self.hisses.push(breach);
                self.leaks.push(Leak {
                    cells: cells.clone(),
                    breach,
                    ticks_left: LEAK_TICKS,
                });
            }
            self.keep(Room {
                cells,
                sealed: false,
                air: 0.0,
                fresh,
                unloaded: None,
            });
        }
        fills
    }

    /// Makes sure a room holds `cell`, a cell that lets the air through: fills it when none
    /// does and `budget` allows. Returns the room.
    fn ensure(&mut self, chunks: &ChunkMap, cell: IVec3, budget: &mut usize) -> Option<RoomId> {
        if let Some(&id) = self.by_cell.get(&cell) {
            return Some(id);
        }
        if *budget == 0 || chunks.get_block(cell).is_some_and(seals) {
            return None;
        }
        *budget -= 1;
        self.refill(chunks, vec![cell], Vec::new(), &[]);
        self.by_cell.get(&cell).copied()
    }
}

/// Whether the air at `at` can be breathed: anywhere with the rule `vacuum` off, else where the
/// open air can be (`ChunkMap::breathable_air_at`) or in a pressurised room of `rooms`.
pub fn breathable_at(chunks: &ChunkMap, vacuum: bool, rooms: Option<&Rooms>, at: Vec3) -> bool {
    !vacuum || chunks.breathable_air_at(at.y) || rooms.is_some_and(|rooms| rooms.pressurised_at(at))
}

/// Whether the block at `pos` is an air regenerator.
fn is_regenerator(chunks: &ChunkMap, pos: IVec3) -> bool {
    chunks
        .get_block(pos)
        .is_some_and(|b| b.id.power() == Some(PowerKind::Regenerator))
}

/// The six steps to the faces of a cell.
const SIDES: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];

/// A world tick of the rooms: see the module. Nothing while the rule `vacuum` is off, where
/// every air is breathed.
pub fn rooms_system(
    mut rooms: ResMut<Rooms>,
    mut world_map: ResMut<ServerWorldMap>,
    rules: Option<Res<WorldRules>>,
    time: Res<crate::init::ServerTime>,
    mut server: ResMut<RenetServer>,
) {
    shared::perf_scope!("server.rooms");
    if !super::rules::rules_of(rules.as_deref()).vacuum {
        return;
    }
    let check_unloaded = time.0.is_multiple_of(TICKS_PER_SECOND);
    tick_rooms(&mut rooms, &mut world_map, check_unloaded);
    for at in std::mem::take(&mut rooms.hisses) {
        let message = ServerToClientMessage::ModSound {
            name: "player/air_hiss".to_string(),
            at,
            volume: 1.0,
        };
        for player in world_map.players.values() {
            if player.position.distance(at) <= HISS_HEARD {
                server.send_game_message(player.id, message.clone());
            }
        }
    }
}

/// One world tick of `rooms` over `world_map`: the stale rooms filled again, the rooms of the
/// generators, pumps and players kept, the generators burnt, the pumps run and the leaks blown.
/// With `check_unloaded`, the rooms that lie in part in a chunk gone are forgotten.
pub fn tick_rooms(rooms: &mut Rooms, world_map: &mut ServerWorldMap, check_unloaded: bool) {
    let chunks = &mut world_map.chunks;
    let changed: Vec<IVec3> = chunks.changed_blocks().collect();
    for pos in changed {
        rooms.notice(chunks, pos);
    }
    if check_unloaded {
        let gone: Vec<RoomId> = rooms
            .rooms
            .iter()
            .filter(|(_, room)| {
                room.cells.iter().any(|cell| {
                    !chunks.is_chunk_loaded(shared::world::global_block_to_chunk_pos(cell))
                })
            })
            .map(|(&id, _)| id)
            .collect();
        for id in gone {
            rooms.take(id);
        }
    }
    // the rooms not known whose chunk loaded since, filled again
    let loaded: Vec<RoomId> = rooms
        .rooms
        .iter()
        .filter(|(_, room)| {
            room.unloaded
                .is_some_and(|chunk| chunks.is_chunk_loaded(chunk))
        })
        .map(|(&id, _)| id)
        .collect();
    for id in loaded {
        rooms.stale.entry(id).or_default();
    }
    let mut budget = MAX_FILLS_PER_TICK;
    // the stale rooms first, in a fixed order
    let mut stale: Vec<(RoomId, Vec<IVec3>)> = rooms.stale.drain().collect();
    stale.sort_by_key(|(id, _)| *id);
    for (id, changes) in stale {
        if budget == 0 {
            rooms.stale.insert(id, changes);
            continue;
        }
        let Some(room) = rooms.take(id) else {
            continue;
        };
        let seeds = room.cells.iter().copied().collect();
        budget = budget.saturating_sub(rooms.refill(chunks, seeds, vec![room], &changes).max(1));
    }

    let mut anchored: HashSet<RoomId> = HashSet::new();
    // the players where the open air cannot be breathed
    let mut eyes: Vec<IVec3> = world_map
        .players
        .values()
        .map(|player| player.eye_position())
        .filter(|eyes| !chunks.breathable_air_at(eyes.y))
        .map(|eyes| eyes.floor().as_ivec3())
        .collect();
    eyes.sort_by_key(|cell| cell.to_array());
    for cell in eyes {
        anchored.extend(rooms.ensure(chunks, cell, &mut budget));
    }

    // the generators
    let mut generators: Vec<IVec3> = chunks
        .furnace_positions()
        .filter(|&pos| {
            chunks
                .get_block(pos)
                .is_some_and(|b| is_air_generator(b.id))
        })
        .collect();
    generators.sort_by_key(|pos| pos.to_array());
    for pos in generators {
        let cell = generator_cell(chunks, pos);
        // under the open air that is breathed, a generator has no room to fill
        let id = cell
            .filter(|cell| !chunks.breathable_air_at(cell.y as f32 + 0.5))
            .and_then(|cell| rooms.ensure(chunks, cell, &mut budget));
        anchored.extend(id);
        burn(rooms, chunks, pos, cell, id);
    }

    // the air regenerators, which breathe as the generators do
    if check_unloaded {
        rooms.regenerators = None;
    }
    let found = rooms.regenerators.get_or_insert_with(|| {
        chunks
            .power_cell_positions()
            .filter(|&pos| is_regenerator(chunks, pos))
            .collect()
    });
    found.retain(|&pos| is_regenerator(chunks, pos));
    let mut regenerators: Vec<IVec3> = found.iter().copied().collect();
    regenerators.sort_by_key(|pos| pos.to_array());
    for pos in regenerators {
        let vent_room = generator_cell(chunks, pos)
            .filter(|cell| !chunks.breathable_air_at(cell.y as f32 + 0.5))
            .and_then(|vent| Some((vent, rooms.ensure(chunks, vent, &mut budget)?)));
        anchored.extend(vent_room.map(|(_, id)| id));
        regenerate(rooms, chunks, pos, vent_room);
    }

    // the pumps
    let mut pumps: Vec<IVec3> = rooms.pumps.iter().copied().collect();
    pumps.sort_by_key(|pos| pos.to_array());
    for pos in pumps {
        let Some(block) = chunks.get_block(pos).copied() else {
            rooms.pumps.remove(&pos);
            continue;
        };
        if block.id != BlockId::AirPump {
            rooms.pumps.remove(&pos);
            continue;
        }
        let (back, front) = pump_cells(&block, pos);
        let from = rooms.ensure(chunks, back, &mut budget);
        let to = rooms.ensure(chunks, front, &mut budget);
        anchored.extend(from);
        anchored.extend(to);
        if signal::power_at(chunks, pos) > 0 {
            pump(rooms, from, to);
        }
    }

    // the open rooms nothing holds are forgotten, and the sealed or not known ones left without
    // air
    rooms.rooms.retain(|id, room| {
        let kept = anchored.contains(id) || ((room.sealed || !room.known()) && room.air > 0.0);
        if !kept {
            for cell in &room.cells {
                rooms.by_cell.remove(cell);
            }
            rooms.stale.remove(id);
        }
        kept
    });
    for room in rooms.rooms.values_mut() {
        room.fresh = false;
    }

    blow_leaks(rooms, world_map);
}

/// Burns the fuel of the air generator at `pos`, which breathes into `cell`, in the room `id`:
/// it lights when its room wants air (open, or sealed and not full, above the open air that is
/// breathed), adds air to it while it burns, and keeps the room's air in its furnace.
fn burn(
    rooms: &mut Rooms,
    chunks: &mut ChunkMap,
    pos: IVec3,
    cell: Option<IVec3>,
    id: Option<RoomId>,
) {
    let Some(mut furnace) = chunks.furnace(pos).cloned() else {
        return;
    };
    let before = furnace.clone();
    let open_air = cell.is_none_or(|cell| chunks.breathable_air_at(cell.y as f32 + 0.5));
    let room = id
        .and_then(|id| rooms.rooms.get_mut(&id))
        .filter(|room| room.known());
    let wants = match &room {
        Some(room) => !open_air && !(room.sealed && room.pressurised()),
        None => false,
    };
    if let Some(room) = room {
        if room.fresh && room.sealed {
            room.air = room
                .air
                .max(f32::from(furnace.cook))
                .min(room.cells.len() as f32);
        }
        if furnace.burn_left == 0 && wants {
            if let Some(ticks) = furnace.fuel.and_then(|fuel| air_fuel_ticks(fuel.item_id)) {
                furnace.fuel = furnace.fuel.and_then(|fuel| {
                    (fuel.nb > 1).then_some(shared::world::ItemStack {
                        nb: fuel.nb - 1,
                        ..fuel
                    })
                });
                furnace.burn_left = ticks;
                furnace.burn_total = ticks;
            }
        }
        if furnace.burn_left > 0 {
            furnace.burn_left -= 1;
            if room.sealed {
                room.air = (room.air + AIR_PER_TICK).min(room.cells.len() as f32);
            }
        }
        furnace.cook = if room.sealed {
            room.air.round() as u16
        } else {
            0
        };
    } else if furnace.burn_left > 0 {
        // walled in, or its room not found or not known yet: it burns on for nothing
        furnace.burn_left -= 1;
    }
    if furnace != before {
        if let Some(stored) = chunks.furnace_mut(pos) {
            *stored = furnace.clone();
        }
    }
    let lit = if furnace.is_lit() {
        BlockId::LitAirGenerator
    } else {
        BlockId::AirGenerator
    };
    if let Some(block) = chunks.get_block(pos).copied().filter(|b| b.id != lit) {
        chunks.set_block(pos, BlockData { id: lit, ..block });
    }
}

/// Turns into air for the room it breathes into, `vent_room` with its vent, what the air
/// regenerator at `pos` was delivered, and notes in its cell whether the room takes more, for
/// the next tick's want, and the room's air with its vent (`regen::keep_air`), as a generator
/// keeps it in its furnace. In no sealed room, it keeps the energy it holds; the air it kept is
/// gone only when its room was found open, and kept when none was found this tick (walled in,
/// its vent's chunk not loaded, the fills of the tick used up) or the one found is not known
/// (`Room::unloaded`).
fn regenerate(
    rooms: &mut Rooms,
    chunks: &mut ChunkMap,
    pos: IVec3,
    vent_room: Option<(IVec3, RoomId)>,
) {
    let Some(before) = chunks.power_cell(pos).copied() else {
        return;
    };
    let rate = chunks
        .get_block(pos)
        .map_or(0, |block| block.id.power_props().rate);
    let mut cell = before;
    let room = vent_room.and_then(|(vent, id)| {
        let room = rooms.rooms.get_mut(&id).filter(|room| room.known())?;
        Some((vent, room))
    });
    match room {
        Some((vent, room)) if room.sealed => {
            let cells = room.cells.len() as f32;
            if room.fresh {
                room.air = room.air.max(regen::kept_air(&cell, vent)).min(cells);
            }
            room.air = regen::breathe(&mut cell, rate, room.air, cells);
            let found = if room.pressurised() {
                RegenRoom::Full
            } else {
                RegenRoom::Takes
            };
            found.mark(&mut cell);
            regen::keep_air(&mut cell, vent, room.air);
        }
        Some((vent, _)) => {
            RegenRoom::NotSealed.mark(&mut cell);
            regen::keep_air(&mut cell, vent, 0.0);
        }
        None => RegenRoom::NotSealed.mark(&mut cell),
    }
    if cell != before {
        if let Some(stored) = chunks.power_cell_mut(pos) {
            *stored = cell;
        }
    }
}

/// Moves `AIR_PER_TICK` of air from the room `from` to the room `to`, as much as `from` holds
/// and a sealed `to` has room for; into a room open to the void it is lost. Nothing to or from a
/// room not known.
fn pump(rooms: &mut Rooms, from: Option<RoomId>, to: Option<RoomId>) {
    let (Some(from), Some(to)) = (from, to) else {
        return;
    };
    if from == to {
        return;
    }
    let Some(source) = rooms.rooms.get(&from).filter(|room| room.known()) else {
        return;
    };
    let mut moved = AIR_PER_TICK.min(source.air);
    let Some(target) = rooms.rooms.get_mut(&to).filter(|room| room.known()) else {
        return;
    };
    if target.sealed {
        moved = moved.min(target.cells.len() as f32 - target.air).max(0.0);
        target.air += moved;
    }
    if let Some(source) = rooms.rooms.get_mut(&from) {
        source.air -= moved;
    }
}

/// Pushes the dropped items in each leaking room toward its breach, for its last ticks.
fn blow_leaks(rooms: &mut Rooms, world_map: &mut ServerWorldMap) {
    if rooms.leaks.is_empty() {
        return;
    }
    let items = &mut world_map.dropped_items;
    for leak in &mut rooms.leaks {
        for id in items.ids() {
            let Some(item) = items.get(id) else {
                continue;
            };
            if !leak.cells.contains(&item.position.floor().as_ivec3()) {
                continue;
            }
            let toward = (leak.breach - item.position).normalize_or_zero() * LEAK_PUSH;
            if let Some(item) = items.get_mut(id) {
                item.velocity = toward;
            }
        }
        leak.ticks_left = leak.ticks_left.saturating_sub(1);
    }
    rooms.leaks.retain(|leak| leak.ticks_left > 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockDirection, DroppedItem, Furnace, ItemId, ItemStack, Vault};

    /// The bottom of the void of the vault of the maps of these tests, where the open air
    /// can no longer be breathed.
    const VOID: i32 = 1500;

    /// A map whose open air cannot be breathed above `VOID`, loaded around a box of stone from
    /// `min` to `max`, hollow, up there.
    fn world(min: IVec3, max: IVec3) -> ServerWorldMap {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(min - IVec3::splat(20), max + IVec3::splat(20)),
            ..Default::default()
        };
        world_map.chunks.set_vault(Vault::new(VOID - 1100, VOID));
        wall(&mut world_map.chunks, min, max);
        world_map
    }

    fn put(chunks: &mut ChunkMap, pos: IVec3, id: BlockId) {
        chunks.set_block(pos, BlockData::new(id, BlockDirection::Front));
    }

    /// The walls, the floor and the roof of the box from `min` to `max`, in stone.
    fn wall(chunks: &mut ChunkMap, min: IVec3, max: IVec3) {
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    let pos = IVec3::new(x, y, z);
                    if pos.cmpeq(min).any() || pos.cmpeq(max).any() {
                        put(chunks, pos, BlockId::Stone);
                    }
                }
            }
        }
    }

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    /// An air generator at `pos` facing +X, holding `ice` ice blocks.
    fn generator(chunks: &mut ChunkMap, pos: IVec3, ice: u32) {
        chunks.set_block(
            pos,
            BlockData::new(BlockId::AirGenerator, BlockDirection::Right),
        );
        chunks.insert_furnace(
            pos,
            Furnace {
                fuel: Some(stack(ItemId::Ice, ice)),
                ..Default::default()
            },
        );
    }

    /// Runs `ticks` ticks of the rooms, each one's block changes forgotten after it as the
    /// broadcast does.
    fn run(rooms: &mut Rooms, world_map: &mut ServerWorldMap, ticks: u32) {
        for tick in 0..ticks {
            tick_rooms(rooms, world_map, tick % 20 == 0);
            world_map.chunks.take_changed_blocks();
        }
    }

    const MIN: IVec3 = IVec3::new(0, VOID + 10, 0);
    const MAX: IVec3 = IVec3::new(8, VOID + 14, 8);
    /// A cell inside the box.
    const INSIDE: IVec3 = IVec3::new(4, VOID + 12, 4);

    /// The box with a generator burning ice in it, run until its room is full.
    fn full_room() -> (Rooms, ServerWorldMap) {
        let mut world_map = world(MIN, MAX);
        generator(&mut world_map.chunks, MIN + IVec3::new(1, 1, 1), 16);
        let mut rooms = Rooms::default();
        // 7 x 3 x 7 cells, less the generator's, at 40 a second
        run(&mut rooms, &mut world_map, 200);
        (rooms, world_map)
    }

    #[test]
    fn a_generator_burning_ice_fills_its_sealed_room_until_it_is_breathed() {
        let mut world_map = world(MIN, MAX);
        generator(&mut world_map.chunks, MIN + IVec3::new(1, 1, 1), 16);
        let mut rooms = Rooms::default();
        run(&mut rooms, &mut world_map, 2);
        let room = rooms.room_at(INSIDE).expect("the generator's room is kept");
        assert!(room.sealed && !room.pressurised());
        let eyes = INSIDE.as_vec3() + Vec3::splat(0.5);
        assert!(!breathable_at(&world_map.chunks, true, Some(&rooms), eyes));
        assert!(world_map
            .chunks
            .get_block(MIN + IVec3::ONE)
            .is_some_and(|b| b.id == BlockId::LitAirGenerator));
        run(&mut rooms, &mut world_map, 200);
        assert!(breathable_at(&world_map.chunks, true, Some(&rooms), eyes));
        // a full room spares the ice
        let left = |world_map: &ServerWorldMap| {
            world_map
                .chunks
                .furnace(MIN + IVec3::ONE)
                .unwrap()
                .fuel
                .map_or(0, |f| f.nb)
        };
        let before = left(&world_map);
        run(&mut rooms, &mut world_map, 1000);
        assert_eq!(left(&world_map), before);
    }

    #[test]
    fn a_generator_in_a_room_with_a_hole_burns_for_nothing() {
        let mut world_map = world(MIN, MAX);
        world_map.chunks.remove_block(MAX - IVec3::new(4, 0, 4));
        generator(&mut world_map.chunks, MIN + IVec3::ONE, 16);
        let mut rooms = Rooms::default();
        run(&mut rooms, &mut world_map, 400);
        assert!(!rooms.pressurised_at(INSIDE.as_vec3()));
        assert!(
            world_map
                .chunks
                .furnace(MIN + IVec3::ONE)
                .unwrap()
                .fuel
                .unwrap()
                .nb
                < 16
        );
    }

    #[test]
    fn breaking_a_wall_empties_the_room_and_pushes_its_items_to_the_breach() {
        let (mut rooms, mut world_map) = full_room();
        assert!(rooms.pressurised_at(INSIDE.as_vec3()));
        let item = world_map.dropped_items.spawn(DroppedItem::new(
            stack(ItemId::Dirt, 1),
            INSIDE.as_vec3() + Vec3::splat(0.5),
            Vec3::ZERO,
        ));
        let breach = IVec3::new(MAX.x, INSIDE.y, INSIDE.z);
        world_map.chunks.remove_block(breach);
        run(&mut rooms, &mut world_map, 1);
        assert!(!rooms.pressurised_at(INSIDE.as_vec3()));
        assert_eq!(rooms.hisses.len(), 1, "the leak hisses once");
        let velocity = world_map.dropped_items.get(item).unwrap().velocity;
        assert!(velocity.x > 0.0, "pushed toward the breach: {velocity}");
        // the leak blows itself out
        run(&mut rooms, &mut world_map, 2 * LEAK_TICKS);
        assert!(rooms.leaks.is_empty());
    }

    #[test]
    fn a_closed_door_keeps_the_air_and_an_open_one_lets_it_out() {
        let (mut rooms, mut world_map) = full_room();
        let door = IVec3::new(MAX.x, MIN.y + 1, INSIDE.z);
        put(&mut world_map.chunks, door, BlockId::Door);
        put(&mut world_map.chunks, door + IVec3::Y, BlockId::DoorTop);
        run(&mut rooms, &mut world_map, 2);
        assert!(rooms.pressurised_at(INSIDE.as_vec3()));
        put(&mut world_map.chunks, door, BlockId::OpenDoor);
        put(&mut world_map.chunks, door + IVec3::Y, BlockId::OpenDoorTop);
        run(&mut rooms, &mut world_map, 1);
        assert!(!rooms.pressurised_at(INSIDE.as_vec3()));
    }

    #[test]
    fn two_rooms_joined_by_a_door_share_their_air() {
        // a full room, and an empty one beside it behind a shut door
        let (mut rooms, mut world_map) = full_room();
        let far = MAX + IVec3::new(8, 0, 0);
        wall(
            &mut world_map.chunks,
            IVec3::new(MAX.x, MIN.y, MIN.z),
            IVec3::new(far.x, MAX.y, MAX.z),
        );
        let door = IVec3::new(MAX.x, MIN.y + 1, INSIDE.z);
        put(&mut world_map.chunks, door, BlockId::Door);
        put(&mut world_map.chunks, door + IVec3::Y, BlockId::DoorTop);
        let beyond = IVec3::new(MAX.x + 4, INSIDE.y, INSIDE.z);
        // a player stands in the empty one, which is kept
        let mut player = shared::players::Player::new(
            1,
            "visitor".into(),
            beyond.as_vec3() + Vec3::new(0.5, -1.0, 0.5),
            Transform::default(),
        );
        player.position = beyond.as_vec3() + Vec3::new(0.5, -0.6, 0.5);
        world_map.players.insert(1, player);
        run(&mut rooms, &mut world_map, 2);
        let air = |rooms: &Rooms, cell| rooms.room_at(cell).map_or(0.0, |room| room.air);
        let total = air(&rooms, INSIDE) + air(&rooms, beyond);
        assert!(air(&rooms, beyond) < 1.0);
        put(&mut world_map.chunks, door, BlockId::OpenDoor);
        put(&mut world_map.chunks, door + IVec3::Y, BlockId::OpenDoorTop);
        run(&mut rooms, &mut world_map, 1);
        let joined = rooms.room_at(INSIDE).unwrap();
        assert!(joined.cells.contains(&beyond));
        assert!(joined.sealed);
        // the generator adds a little in the tick, never more than it burns
        assert!(joined.air >= total - 1.0 && joined.air <= total + 2.0 * AIR_PER_TICK);
    }

    #[test]
    fn a_powered_pump_moves_the_air_from_behind_it_to_in_front() {
        // two boxes side by side, a pump in their wall facing the second, the first full
        let (mut rooms, mut world_map) = full_room();
        let far = MAX + IVec3::new(8, 0, 0);
        wall(
            &mut world_map.chunks,
            IVec3::new(MAX.x, MIN.y, MIN.z),
            IVec3::new(far.x, MAX.y, MAX.z),
        );
        let at = IVec3::new(MAX.x, INSIDE.y, INSIDE.z);
        world_map
            .chunks
            .set_block(at, BlockData::new(BlockId::AirPump, BlockDirection::Right));
        let beyond = at + IVec3::new(4, 0, 0);
        run(&mut rooms, &mut world_map, 2);
        let air = |rooms: &Rooms, cell| rooms.room_at(cell).map_or(0.0, |room| room.air);
        // the server restarts: the rooms are found again with the pump in their wall, and the
        // first keeps the air its generator saved
        world_map.chunks.take_changed_blocks();
        let mut rooms = Rooms::default();
        run(&mut rooms, &mut world_map, 1);
        assert!(rooms.pressurised_at(INSIDE.as_vec3()));
        assert!(rooms.pumps.contains(&at));
        let outside = air(&rooms, beyond);
        // unpowered, it moves nothing
        run(&mut rooms, &mut world_map, 20);
        assert!(air(&rooms, beyond) <= outside);
        // a lever switched on behind it powers it
        world_map.chunks.set_block(
            at - IVec3::X,
            BlockData {
                level: signal::state::ON,
                ..BlockData::new(BlockId::Lever, BlockDirection::Front)
            },
        );
        run(&mut rooms, &mut world_map, 40);
        assert!(air(&rooms, beyond) > outside, "the room in front fills");
        assert!(rooms.room_at(beyond).is_some_and(|room| room.sealed));
    }

    use shared::world::global_block_to_chunk_pos;
    use shared::world::power::regen::REGEN_AIR_PER_TICK;
    use shared::world::power::{PowerCell, PowerContext, PowerSim, PowerStatus};

    /// A second of ticks: what a regenerator takes at most to find its room and ask, or a room
    /// to be found again.
    const SOON: u32 = TICKS_PER_SECOND as u32;

    /// The most ticks `regenerators` fed regenerators take to fill a room of `cells` cells, and
    /// a second more to find it and start.
    fn ticks_to_fill(cells: usize, regenerators: usize) -> u32 {
        (cells as f32 / (REGEN_AIR_PER_TICK * regenerators as f32)).ceil() as u32 + SOON
    }

    /// An air regenerator at `at` facing `facing`, and from the cell under it down the full
    /// batteries that give it its rate: their positions.
    fn regenerator(chunks: &mut ChunkMap, at: IVec3, facing: BlockDirection) -> Vec<IVec3> {
        chunks.set_block(at, BlockData::new(BlockId::AirRegenerator, facing));
        chunks.insert_power_cell(at, PowerCell::default());
        let battery = BlockId::Battery.power_props();
        let count = BlockId::AirRegenerator
            .power_props()
            .rate
            .div_ceil(battery.rate);
        (1..=count as i32)
            .map(|down| {
                let pos = at - IVec3::Y * down;
                put(chunks, pos, BlockId::Battery);
                chunks.insert_power_cell(
                    pos,
                    PowerCell {
                        energy: battery.capacity,
                        ..PowerCell::default()
                    },
                );
                pos
            })
            .collect()
    }

    /// The power networks and the rooms of a world, ticked as the server does: the power step,
    /// then the rooms, each tick's block changes forgotten after it.
    struct Powered {
        world_map: ServerWorldMap,
        rooms: Rooms,
        sim: PowerSim,
        tick: u64,
        /// The batteries filled again before each tick: a network that gives all it is asked.
        fed: Vec<IVec3>,
    }

    impl Powered {
        fn new(world_map: ServerWorldMap) -> Self {
            let mut sim = PowerSim::default();
            for chunk in world_map.chunks.chunk_positions().collect::<Vec<_>>() {
                sim.load_chunk(&world_map.chunks, chunk);
            }
            Self {
                world_map,
                rooms: Rooms::default(),
                sim,
                tick: 0,
                fed: Vec::new(),
            }
        }

        /// Runs until `done`, at most `most` ticks: whether it came.
        fn until(&mut self, most: u32, done: impl Fn(&Self) -> bool) -> bool {
            for _ in 0..most {
                if done(self) {
                    return true;
                }
                self.run(1);
            }
            done(self)
        }

        fn run(&mut self, ticks: u32) {
            for _ in 0..ticks {
                self.tick += 1;
                let chunks = &mut self.world_map.chunks;
                let capacity = BlockId::Battery.power_props().capacity;
                for &pos in &self.fed {
                    if let Some(cell) = chunks.power_cell_mut(pos) {
                        cell.energy = capacity;
                    }
                }
                let changed: Vec<IVec3> = chunks.changed_blocks().collect();
                for pos in changed {
                    self.sim.notify(chunks, pos);
                }
                self.sim.rebuild(chunks);
                let ctx = PowerContext {
                    tick: self.tick,
                    day: self.tick,
                    daylight: signal::MAX_POWER,
                    weather: shared::world::WeatherKind::Clear,
                    shields: Vec::new(),
                    drilling: true,
                    sockets: Default::default(),
                };
                self.sim.step(chunks, &ctx);
                tick_rooms(
                    &mut self.rooms,
                    &mut self.world_map,
                    self.tick.is_multiple_of(20),
                );
                self.world_map.chunks.take_changed_blocks();
            }
        }

        fn air(&self) -> f32 {
            self.rooms.room_at(INSIDE).map_or(0.0, |room| room.air)
        }

        fn energy(&self, pos: IVec3) -> u64 {
            self.world_map
                .chunks
                .power_cell(pos)
                .map_or(0, |cell| cell.energy)
        }

        /// What the `batteries` hold in all.
        fn stored(&self, batteries: &[IVec3]) -> u64 {
            batteries.iter().map(|&pos| self.energy(pos)).sum()
        }

        /// The cells of the room at `INSIDE`.
        fn cells(&self) -> usize {
            self.rooms
                .room_at(INSIDE)
                .expect("the room is kept")
                .cells
                .len()
        }

        fn status(&self, pos: IVec3) -> Option<PowerStatus> {
            self.sim.status(pos)
        }
    }

    /// Where the box's air regenerator stands, on its floor, its vent toward +X.
    const REGENERATOR: IVec3 = IVec3::new(MIN.x + 1, MIN.y + 1, MIN.z + 1);

    /// The box with an air regenerator at `REGENERATOR`, fed by its batteries under it.
    fn regenerated_box() -> Powered {
        let mut world_map = world(MIN, MAX);
        let fed = regenerator(&mut world_map.chunks, REGENERATOR, BlockDirection::Right);
        let mut box_ = Powered::new(world_map);
        box_.fed = fed;
        box_
    }

    #[test]
    fn a_powered_regenerator_fills_its_sealed_room_until_it_is_breathed() {
        let mut box_ = regenerated_box();
        assert!(box_.until(SOON, |box_| {
            box_.status(REGENERATOR) == Some(PowerStatus::Working)
        }));
        let room = box_
            .rooms
            .room_at(INSIDE)
            .expect("the regenerator's room is kept");
        assert!(room.sealed && !room.pressurised());
        let cells = room.cells.len();
        assert!(box_.air() > 0.0);
        let eyes = INSIDE.as_vec3() + Vec3::splat(0.5);
        let breathed =
            |box_: &Powered| breathable_at(&box_.world_map.chunks, true, Some(&box_.rooms), eyes);
        assert!(!breathed(&box_));
        assert!(box_.until(ticks_to_fill(cells, 1), breathed));
    }

    #[test]
    fn a_regenerator_draws_nothing_in_a_full_room_and_says_it_is_full() {
        let mut box_ = regenerated_box();
        box_.run(1);
        let cells = box_.cells();
        assert!(box_.until(ticks_to_fill(cells, 1), |box_| box_
            .rooms
            .pressurised_at(INSIDE.as_vec3())));
        // fed no more, its batteries say what it draws
        let batteries = std::mem::take(&mut box_.fed);
        let left = box_.stored(&batteries);
        box_.run(200);
        assert_eq!(box_.stored(&batteries), left);
        assert_eq!(box_.status(REGENERATOR), Some(PowerStatus::Full));
    }

    #[test]
    fn a_regenerator_in_a_room_with_a_hole_draws_nothing_and_says_it_is_not_sealed() {
        let mut box_ = regenerated_box();
        assert!(box_.until(SOON, |box_| {
            box_.status(REGENERATOR) == Some(PowerStatus::Working)
        }));
        let batteries = std::mem::take(&mut box_.fed);
        box_.world_map
            .chunks
            .remove_block(MAX - IVec3::new(4, 0, 4));
        // the tick the room opens, the regenerator asked as it was sealed
        box_.run(2);
        let left = box_.stored(&batteries);
        box_.run(200);
        assert!(!box_.rooms.pressurised_at(INSIDE.as_vec3()));
        assert_eq!(box_.stored(&batteries), left);
        assert_eq!(box_.status(REGENERATOR), Some(PowerStatus::NotSealed));
    }

    #[test]
    fn a_starved_regenerator_adds_less_air_than_a_fed_one_but_still_some() {
        let mut fed = regenerated_box();
        // the same, its batteries holding in all half of what it asks in a tick, and nothing to
        // charge them
        let mut starved = regenerated_box();
        let batteries = std::mem::take(&mut starved.fed);
        let half = BlockId::AirRegenerator.power_props().rate / 2;
        for (k, &pos) in batteries.iter().enumerate() {
            let cell = starved.world_map.chunks.power_cell_mut(pos).unwrap();
            cell.energy = if k == 0 { half } else { 0 };
        }
        assert!(starved.until(SOON, |box_| box_.stored(&batteries) == 0));
        assert_eq!(starved.status(REGENERATOR), Some(PowerStatus::Starved));
        fed.run(starved.tick as u32);
        assert!(starved.air() > 0.0);
        assert!(
            starved.air() < fed.air(),
            "{} >= {}",
            starved.air(),
            fed.air()
        );
    }

    #[test]
    fn a_regenerators_room_found_again_keeps_the_air_it_had() {
        let mut box_ = regenerated_box();
        assert!(box_.until(SOON, |box_| box_.air() > 0.0));
        let air = box_.air();
        // the server restarts: the room is found again, with the air its regenerator saved
        box_.rooms = Rooms::default();
        box_.run(1);
        assert!(box_.air() >= air - 1.0, "{} < {air}", box_.air());
    }

    /// A station across two chunks: a box of stone whose cells from x = 16 lie in the next
    /// chunk along +X.
    const STATION_MIN: IVec3 = IVec3::new(8, VOID + 10, 0);
    const STATION_MAX: IVec3 = IVec3::new(24, VOID + 14, 8);

    /// The station with a fed air regenerator at `at`, its vent toward +X, run until its room
    /// is full.
    fn full_station(at: IVec3) -> Powered {
        let mut world_map = world(STATION_MIN, STATION_MAX);
        let fed = regenerator(&mut world_map.chunks, at, BlockDirection::Right);
        let mut station = Powered::new(world_map);
        station.fed = fed;
        let vent = at + IVec3::X;
        station.run(1);
        let cells = station
            .rooms
            .room_at(vent)
            .expect("the regenerator's room is kept")
            .cells
            .len();
        assert!(station.until(ticks_to_fill(cells, 1), |station| {
            station.rooms.pressurised_at(vent.as_vec3())
        }));
        station
    }

    /// The server restarts while the chunk `far` is not loaded yet: the rooms are found again
    /// without it for a few ticks, then it loads.
    fn restart_without(station: &mut Powered, far: IVec3) {
        station.rooms = Rooms::default();
        let chunk = station
            .world_map
            .chunks
            .remove_chunk(far)
            .expect("the chunk is loaded");
        station.run(2);
        station.world_map.chunks.insert_chunk(far, chunk);
    }

    #[test]
    fn a_regenerator_whose_vent_is_in_a_chunk_not_loaded_keeps_its_rooms_air() {
        // at the edge of its chunk, its vent in the next one, which loads after it
        let at = IVec3::new(15, STATION_MIN.y + 1, 4);
        let vent = at + IVec3::X;
        let far = global_block_to_chunk_pos(&vent);
        assert_ne!(far, global_block_to_chunk_pos(&at));
        let mut station = full_station(at);
        restart_without(&mut station, far);
        assert!(station.until(SOON, |station| station
            .rooms
            .room_at(vent)
            .is_some_and(|room| room.sealed)));
        assert!(
            station.rooms.pressurised_at(vent.as_vec3()),
            "found again with the air it had: {:?}",
            station.rooms.room_at(vent).map(|room| room.air)
        );
    }

    #[test]
    fn a_room_cut_by_a_chunk_not_loaded_is_found_with_its_air_once_the_chunk_loads() {
        // the regenerator and a player in the first chunk, the room going on into the next
        let at = IVec3::new(9, STATION_MIN.y + 1, 4);
        let mut station = full_station(at);
        let far = global_block_to_chunk_pos(&(STATION_MAX - IVec3::ONE));
        assert_ne!(far, global_block_to_chunk_pos(&at));
        let cell = IVec3::new(12, STATION_MIN.y + 2, 4);
        let mut player = shared::players::Player::new(
            1,
            "visitor".into(),
            cell.as_vec3() + Vec3::new(0.5, -1.0, 0.5),
            Transform::default(),
        );
        player.position = cell.as_vec3() + Vec3::new(0.5, -0.6, 0.5);
        let eyes = player.eye_position();
        station.world_map.players.insert(1, player);
        restart_without(&mut station, far);
        assert!(station.until(SOON, |station| station
            .rooms
            .room_at(cell)
            .is_some_and(|room| room.sealed)));
        let breathes = breathable_at(&station.world_map.chunks, true, Some(&station.rooms), eyes);
        assert!(
            breathes,
            "found again with the air it had: {:?}",
            station.rooms.room_at(cell).map(|room| room.air)
        );
    }

    #[test]
    fn a_regenerator_turned_toward_another_room_gives_it_none_of_the_air_it_kept() {
        // in the wall between two boxes, its vent in the first, which it fills; the second,
        // behind it, is empty and nothing holds it
        let mut world_map = world(MIN, MAX);
        let far = IVec3::new(MAX.x + 8, MAX.y, MAX.z);
        wall(&mut world_map.chunks, IVec3::new(MAX.x, MIN.y, MIN.z), far);
        let at = IVec3::new(MAX.x, INSIDE.y, INSIDE.z);
        let fed = regenerator(&mut world_map.chunks, at, BlockDirection::Left);
        let mut boxes = Powered::new(world_map);
        boxes.fed = fed;
        let (vent, behind) = (at - IVec3::X, at + IVec3::X);
        boxes.run(1);
        let cells = boxes
            .rooms
            .room_at(vent)
            .expect("its room is kept")
            .cells
            .len();
        assert!(boxes.until(ticks_to_fill(cells, 1), |boxes| boxes
            .rooms
            .pressurised_at(vent.as_vec3())));
        assert!(boxes.rooms.room_at(behind).is_none());
        // its vent walled up, it breathes into the second
        put(&mut boxes.world_map.chunks, vent, BlockId::Stone);
        boxes.run(1);
        let air = boxes.rooms.room_at(behind).expect("its room is kept").air;
        // what it held and a tick of its rate at most
        assert!(air <= 2.0 * REGEN_AIR_PER_TICK, "{air}");
    }

    #[test]
    fn a_regenerator_whose_chunk_loads_after_the_rooms_started_is_found() {
        let mut box_ = regenerated_box();
        box_.world_map.chunks.take_changed_blocks();
        let at = global_block_to_chunk_pos(&REGENERATOR);
        let chunks = &mut box_.world_map.chunks;
        let cells: Vec<(IVec3, PowerCell)> = chunks
            .power_cells_of_chunk(at)
            .map(|(pos, cell)| (pos, *cell))
            .collect();
        let chunk = chunks.remove_chunk(at).unwrap();
        box_.run(2);
        // loaded with its devices, which is no block change
        let chunks = &mut box_.world_map.chunks;
        chunks.insert_chunk(at, chunk);
        for (pos, cell) in cells {
            chunks.insert_power_cell(pos, cell);
        }
        assert!(box_.until(SOON + 1, |box_| box_
            .rooms
            .room_at(REGENERATOR + IVec3::X)
            .is_some()));
    }

    #[test]
    fn two_regenerators_in_one_room_add_up() {
        let mut one = regenerated_box();
        let mut two = regenerated_box();
        let second = REGENERATOR + 2 * IVec3::Z;
        let fed = regenerator(&mut two.world_map.chunks, second, BlockDirection::Right);
        two.fed.extend(fed);
        one.run(1);
        two.run(1);
        // as long as neither room is full
        let ticks = (two.cells() as f32 / (4.0 * REGEN_AIR_PER_TICK)) as u32;
        one.run(ticks);
        two.run(ticks);
        assert!(!two.rooms.pressurised_at(INSIDE.as_vec3()));
        assert!(one.air() > 0.0);
        assert!(
            (two.air() - 2.0 * one.air()).abs() < 1e-3,
            "{} for {}",
            two.air(),
            one.air()
        );
    }

    #[test]
    fn a_regenerator_beside_an_air_generator_burning_ice_adds_to_its_air() {
        let beside = REGENERATOR + IVec3::Z;
        let mut regenerated = regenerated_box();
        let mut burnt = Powered::new(world(MIN, MAX));
        generator(&mut burnt.world_map.chunks, beside, 16);
        let mut both = regenerated_box();
        generator(&mut both.world_map.chunks, beside, 16);
        both.run(1);
        // as long as the room is not full
        let ticks = both.cells() as f32 / (4.0 * (AIR_PER_TICK + REGEN_AIR_PER_TICK));
        both.run(ticks as u32);
        regenerated.run(1 + ticks as u32);
        burnt.run(1 + ticks as u32);
        assert!(!both.rooms.pressurised_at(INSIDE.as_vec3()));
        assert!(regenerated.air() > 0.0 && burnt.air() > 0.0);
        assert!(
            (both.air() - regenerated.air() - burnt.air()).abs() < 1e-3,
            "{} for {} and {}",
            both.air(),
            regenerated.air(),
            burnt.air()
        );
    }
}
