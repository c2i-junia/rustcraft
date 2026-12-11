use crate::init::{RealtimeTick, ServerTime};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::{KeptChunks, SentChunks, ServerWorldMap};
use crate::world::dropped_items::dropped_items_update;
use crate::world::pool::server_pool;
use crate::world::signal::is_plate;
use bevy::math::IVec3;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy_ecs::system::ResMut;
use bevy_renet::RenetServer;
use shared::messages::mob::{MobEnd, MobMotions, MobStates, MobUpdateEvent, MOTIONS_PER_MESSAGE};
use shared::messages::{
    BlockCrack, BlockUpdate, BlockUpdates, ItemMotion, ItemMotions, PlayerId,
    ServerToClientMessage, WorldUpdate,
};
use shared::players::Player;
use shared::world::{
    global_block_to_chunk_pos, vertical_render_distance, world_position_to_chunk_position, Chunk,
    ChunkMap, ChunkReach, DroppedItemId, MobId, MobTarget, Portals, ServerMob, TwinArea,
};
use shared::{
    game_message_to_payload, CHUNK_SIZE, MOB_VIEW_DISTANCE, MOB_VIEW_MARGIN,
    STC_CHUNK_DATA_CHANNEL, UNLOAD_MARGIN,
};
use std::sync::Arc;

/// Most chunks of varied cells sent to one client by one broadcast: 1280 a second, a steady
/// stream that a client decodes and meshes as it comes. With 1024 a broadcast, a client was sent
/// up to 19 000 chunks in a second, which took its threads for seconds, its frames waiting.
const MAX_CHUNKS_PER_BROADCAST: usize = 64;
/// Most chunks of one kind of cell (air, stone) sent to one client by one broadcast, on top of
/// the others: a few bytes each, but each one a chunk the client inserts.
const MAX_UNIFORM_CHUNKS_PER_BROADCAST: usize = 8 * MAX_CHUNKS_PER_BROADCAST;
/// The bytes on the channel of the chunks that a client has not acknowledged yet beyond which
/// no new chunk is sent to it, on a link that loses nothing: a client that falls behind (a slow
/// link) is not buried under chunks it receives seconds later. Its pace lowers it
/// (`ChunkPace`).
const MOST_CHUNK_BYTES_IN_FLIGHT: usize = 4 * 1024 * 1024;
/// The fewest chunks of varied cells a broadcast sends a client whose link is congested
/// (`ChunkPace`): 80 a second, its world still coming around it.
const MIN_CHUNKS_PER_BROADCAST: usize = 4;
/// The fewest bytes of chunks a client whose link is congested may have in flight.
const MIN_CHUNK_BYTES_IN_FLIGHT: usize = 256 * 1024;
/// The packet loss above which a link is taken as congested.
const CONGESTED_LOSS: f64 = 0.02;
/// How far above the shortest round trip seen, in seconds, a round trip is taken as a queue
/// building up on the path (as well as at twice the shortest).
const QUEUED_ROUND_TRIP: f64 = 0.1;
/// The broadcasts after a cut of the pace before it may be cut again for the same loss: renet
/// measures the loss over seconds, and a loss that already cut it must not cut it at every tick.
const PACE_CUT_COOLDOWN: u32 = 2 * shared::TICKS_PER_SECOND as u32;
/// What a broadcast on a clean link adds to the pace: a pace cut to its floor is back to full in
/// three seconds.
const PACE_STEP: f64 = 1.0;
const IN_FLIGHT_STEP: f64 = 64.0 * 1024.0;

/// How fast a client is sent chunks, following its link (`RenetServer::network_info`), as TCP
/// does its window: a loss above `CONGESTED_LOSS`, or a round trip that grew (a queue on the
/// path), halves the chunks per broadcast and the bytes in flight, down to their floors; each
/// broadcast on a clean link adds a little back, up to the most.
#[derive(Debug, Clone)]
pub struct ChunkPace {
    /// The most chunks of varied cells per broadcast.
    budget: f64,
    /// The most bytes of chunks in flight.
    in_flight: f64,
    /// The shortest round trip seen, in seconds.
    base_rtt: Option<f64>,
    /// The loss at the last cut: a loss that grows past it cuts again at once.
    cut_loss: f64,
    /// The broadcasts until the same loss may cut again.
    cooldown: u32,
}

impl Default for ChunkPace {
    fn default() -> Self {
        Self {
            budget: MAX_CHUNKS_PER_BROADCAST as f64,
            in_flight: MOST_CHUNK_BYTES_IN_FLIGHT as f64,
            base_rtt: None,
            cut_loss: 0.0,
            cooldown: 0,
        }
    }
}

impl ChunkPace {
    /// The most chunks of varied cells the next broadcast sends.
    pub fn budget(&self) -> usize {
        self.budget as usize
    }

    /// The bytes of chunks in flight past which none is sent.
    pub fn in_flight_cap(&self) -> usize {
        self.in_flight as usize
    }

    /// Follows the link at a broadcast: its round trip `rtt`, in seconds (0 until measured),
    /// and its packet `loss`, from 0 to 1.
    pub fn follow(&mut self, rtt: f64, loss: f64) {
        self.cooldown = self.cooldown.saturating_sub(1);
        if rtt > 0.0 {
            self.base_rtt = Some(self.base_rtt.map_or(rtt, |base| base.min(rtt)));
        }
        let queued = self
            .base_rtt
            .is_some_and(|base| rtt > (2.0 * base).max(base + QUEUED_ROUND_TRIP));
        let lossy = loss > CONGESTED_LOSS;
        if lossy || queued {
            if self.cooldown == 0 || loss > 2.0 * self.cut_loss.max(CONGESTED_LOSS) {
                self.budget = (self.budget / 2.0).max(MIN_CHUNKS_PER_BROADCAST as f64);
                self.in_flight = (self.in_flight / 2.0).max(MIN_CHUNK_BYTES_IN_FLIGHT as f64);
                self.cut_loss = loss;
                self.cooldown = PACE_CUT_COOLDOWN;
            }
        } else {
            self.budget = (self.budget + PACE_STEP).min(MAX_CHUNKS_PER_BROADCAST as f64);
            self.in_flight =
                (self.in_flight + IN_FLIGHT_STEP).min(MOST_CHUNK_BYTES_IN_FLIGHT as f64);
        }
    }
}
/// The chunks within its render distance a broadcast looks at for a client at most, nearest
/// first, past those it holds all of (`SentChunks::progress`): those the server has not made yet
/// are looked at again on each tick, and while it falls behind a player flying at a render
/// distance of 31, they were tens of thousands, 3 to 12 ms a tick. The server makes the
/// chunks nearest first too, so those it holds lie within the first ones.
const MOST_LOOKED_AT_PER_BROADCAST: usize = 16 * 1024;
/// Most of them that the chunks around the twins of the portals take (`ChunkReach`), the
/// player's own taking the rest: neither starves while the other is being sent.
const PORTAL_CHUNKS_PER_BROADCAST: usize = MAX_CHUNKS_PER_BROADCAST / 4;

/// Tells each client the blocks and the cracks changed since the last real-time tick, in the
/// chunks it has: at every tick, with the snapshot that acknowledges the inputs that made them,
/// so that a refused block goes the very tick its item comes back. The rest of the world is sent
/// at the world rate (`broadcast_world_state`), which runs after this on its ticks: a chunk sent
/// then holds the blocks as they are.
pub fn broadcast_block_changes_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    let world_map = world_map.as_mut();
    let chunks = &mut world_map.chunks;
    let changed = chunks.take_unsent_blocks();
    // The cracks changed, sent on their own: no block changes with them (`shared::world::mining`)
    let changed_cracks = crack_changes(chunks);
    if changed.is_empty() && changed_cracks.is_empty() {
        return;
    }
    // Mark changed chunks dirty at 60 Hz too, so an exit save between two world ticks
    // never drops a block edit made after the last world broadcast.
    world_map
        .dirty_chunks
        .extend(changed.iter().map(global_block_to_chunk_pos));
    shared::perf_scope!("server.broadcast.blocks");

    for client in server.clients_id() {
        let Some(player) = world_map.players.get(&client) else {
            continue;
        };
        let Some(sent_chunks) = world_map.sent_chunks.get(&client) else {
            continue;
        };
        // The updates of the blocks go on the gameplay channel, applied as they come, each on
        // the copy of its chunk it names (`BlockUpdate::generation`), never behind the chunks
        // They tell the last input of its player played (`BlockUpdates::ack_input_seq`): the
        // client's predicted edits up to it are settled by them (`client::world::prediction`)
        let updates = block_updates(
            chunks,
            &changed,
            &sent_chunks.chunks,
            &sent_chunks.generations,
        );
        if !updates.is_empty() {
            server.send_game_message(
                client,
                ServerToClientMessage::BlockUpdates(BlockUpdates {
                    ack_input_seq: player.last_input_seq,
                    updates,
                }),
            );
        }
        let cracks: Vec<BlockCrack> = changed_cracks
            .iter()
            .filter(|crack| {
                sent_chunks
                    .chunks
                    .contains(&global_block_to_chunk_pos(&crack.position))
            })
            .copied()
            .collect();
        if !cracks.is_empty() {
            server.send_game_message(client, ServerToClientMessage::BlockCracks(cracks));
        }
    }
}

pub fn broadcast_world_state(
    mut server: ResMut<RenetServer>,
    (time, realtime): (Res<ServerTime>, Option<Res<RealtimeTick>>),
    mut world_map: ResMut<ServerWorldMap>,
    mut last_changed: Local<HashSet<MobId>>,
    mut broadcasts: Local<u64>,
) {
    use crate::perf::{self, tick_work, TickWork};

    shared::perf_scope!("server.broadcast_world");
    // The mob and item messages are stamped with the real-time tick, the clock of the snapshots
    // of the players, not the day, which `/time set` moves back; a world without it (the
    // tests') counts its broadcasts
    *broadcasts += 1;
    let tick = realtime.map_or(*broadcasts, |realtime| realtime.0);
    let ts = shared::utils::unix_time_ms();

    let world_map = world_map.as_mut();

    let players = &world_map.players;
    let chunks = &mut world_map.chunks;

    // The clients were told at their own tick (`broadcast_block_changes_system`): these logs
    // are those of the systems of the world tick, which read them before this empties them
    let changed = chunks.take_changed_blocks();
    chunks.take_changed_cracks();
    // The only drain of the change log is also what tells the save which chunks to write. A
    // position the server only restated (`touch_block`) marks its chunk dirty too, which costs
    // one needless chunk write and is not worth telling apart.
    world_map
        .dirty_chunks
        .extend(changed.iter().map(global_block_to_chunk_pos));
    // A plate set after the signal's turn, which no longer sees its change
    world_map.plate_chunks.extend(
        changed
            .iter()
            .filter(|&&pos| is_plate(chunks.get_block(pos)))
            .map(global_block_to_chunk_pos),
    );
    // The contents of a chest and a furnace only reach the clients with the inventories
    // (`OwnInventory`), and the states of the electrical devices never, but their chunk must be
    // saved with them
    let changed_contents = [
        chunks.take_changed_containers(),
        chunks.take_changed_furnaces(),
        chunks.take_changed_power_cells(),
    ];
    world_map.dirty_chunks.extend(
        changed_contents
            .iter()
            .flatten()
            .map(global_block_to_chunk_pos),
    );
    let (mut changed_items, removed_items) = world_map.dropped_items.take_changes();
    // An item come to rest is sent whole, reliably: its last motion is not left to one packet
    let (moved_items, rested_items) = world_map.dropped_items.take_moves();
    changed_items.extend(rested_items);
    let changed_mobs = std::mem::take(&mut world_map.changed_mobs);
    let slain_mobs = std::mem::take(&mut world_map.slain_mobs);
    // The projectiles' motions of this tick go with the other mobs', their ends with their
    // removals (`broadcast_projectiles_system` sends those of the other real-time ticks)
    world_map.moved_projectiles.clear();
    let mob_ends = std::mem::take(&mut world_map.mob_ends);
    // Those that came near a player wake with the next tick (`mob::sleep`)
    world_map.awake_mobs.note_changed(&changed_mobs);
    // Those that changed last tick and no more: their last motion is sent once more, should the
    // first have been lost
    let rested: HashSet<MobId> = if batching() {
        last_changed.difference(&changed_mobs).copied().collect()
    } else {
        HashSet::new()
    };
    let mut looks = HashMap::new();
    // The mobs and the items by where they lie, listed on the first client, once for all
    let mut columns = None;
    let mut item_chunks = None;

    for client in server.clients_id() {
        let Some(player) = players.get(&client) else {
            continue;
        };

        let render_distance = world_map.render_distances.get(player.id);
        let reach = ChunkReach::of_player(player, render_distance, chunks.portals())
            .heading(world_map.headings.of(player.id))
            .wells(chunks.wells())
            .bodies(chunks.bodies());
        let mobs_scope = shared::perf::scope("server.broadcast.mobs");
        let columns = columns.get_or_insert_with(|| MobColumns::of(&world_map.mobs));
        let news = mob_news(
            &reach,
            &world_map.mobs,
            columns,
            MobChanges {
                changed: &changed_mobs,
                rested: &rested,
                looks: &mut looks,
            },
            world_map.sent_mobs.entry(player.id).or_default(),
        );
        for message in mob_messages(news, &world_map.mobs, (&slain_mobs, &mob_ends), tick) {
            server.send_game_message(client, message);
        }

        drop(mobs_scope);

        let chunks_scope = shared::perf::scope("server.broadcast.chunks");
        let sent_chunks = world_map.sent_chunks.entry(player.id).or_default();
        if let Ok(link) = server.network_info(client) {
            sent_chunks.pace.follow(link.rtt, link.packet_loss);
        }
        let in_flight = shared::CHANNEL_MAX_MEMORY
            .saturating_sub(server.channel_available_memory(client, STC_CHUNK_DATA_CHANNEL));
        // a client that keeps chunks is waited for, to say which
        let waiting = sent_chunks.kept.waits(std::time::Instant::now());
        let most = if in_flight > sent_chunks.pace.in_flight_cap() || waiting {
            0
        } else {
            sent_chunks.pace.budget()
        };
        let (unloads, new_map) = world_messages_within(chunks, &reach, sent_chunks, most);
        let generation = sent_chunks.broadcasts;
        let unchanged = std::mem::take(&mut sent_chunks.kept.unchanged);
        drop(chunks_scope);
        // A client is told of the items in the chunks it has, those sent now included
        let item_chunks = item_chunks.get_or_insert_with(|| world_map.dropped_items.by_chunk());
        let sent_items = world_map.sent_items.entry(player.id).or_default();
        let mut items = dropped_items_update(
            &world_map.dropped_items,
            item_chunks,
            &changed_items,
            &removed_items,
            &sent_chunks.chunks,
            sent_items,
        );
        if !items.is_empty() {
            items.tick = tick;
            server.send_game_message(client, ServerToClientMessage::DroppedItems(items));
        }
        // Those it has that only moved, unreliably
        let motions = item_motions(
            &world_map.dropped_items,
            &moved_items,
            &changed_items,
            sent_items,
        );
        for part in motions.chunks(ITEM_MOTIONS_PER_MESSAGE) {
            server.send_game_message(
                client,
                ServerToClientMessage::ItemMotions(ItemMotions {
                    tick,
                    items: part.to_vec(),
                }),
            );
        }

        // One channel carries the chunks and these, in this order: a chunk is unloaded before
        // it can be sent again
        if !unloads.is_empty() {
            server.send_game_message(client, ServerToClientMessage::ChunkUnloads(unloads));
        }
        if !unchanged.is_empty() {
            server.send_game_message(client, ServerToClientMessage::ChunksUnchanged(unchanged));
        }
        let sent_count = new_map.len();
        let payloads = {
            let _work = tick_work(TickWork::Encode, true);
            shared::perf_scope!("server.broadcast.encode");
            encode_world_updates(new_map, &reach, (time.0, generation), ts)
        };
        {
            let _work = tick_work(TickWork::Enqueue, true);
            perf::count_chunks_sent(sent_count, payloads.iter().map(Vec::len).sum());
            for payload in payloads {
                server.send_message(client, STC_CHUNK_DATA_CHANNEL, payload);
            }
        }
        if perf::enabled() {
            let queued = shared::CHANNEL_MAX_MEMORY
                .saturating_sub(server.channel_available_memory(client, STC_CHUNK_DATA_CHANNEL));
            perf::note_chunk_channel(in_flight.max(queued));
        }
    }
    *last_changed = changed_mobs;
}

/// The chunks a broadcast sends a client, by position: a map of std's, which a borrow of the
/// chunks may outlive (its drop does not use them), and a few a tick, not worth a faster hash.
type NewChunks<'a> = std::collections::HashMap<IVec3, &'a Chunk>;

/// The most chunks of varied cells in one `WorldUpdate`: the new chunks of a tick are split
/// into messages of this many, encoded in parallel, which the client decodes in parallel too.
const CHUNKS_PER_MESSAGE: usize = 32;
/// How many chunks of one kind of cell weigh as much in a message as one of varied cells: a
/// few bytes each against some 4 KiB before lz4 (`codec::wire_chunks`). Up to 256 of them make
/// one message, rather than the 16 messages of 32, each a task to encode and one to decode,
/// that the 512 of a broadcast took (`MAX_UNIFORM_CHUNKS_PER_BROADCAST`).
const UNIFORM_PER_VARIED: usize = MAX_UNIFORM_CHUNKS_PER_BROADCAST / MAX_CHUNKS_PER_BROADCAST;

/// What `chunk` weighs in a message, `CHUNKS_PER_MESSAGE * UNIFORM_PER_VARIED` at most.
fn message_weight(chunk: &Chunk) -> usize {
    if chunk.uniform().is_some() {
        1
    } else {
        UNIFORM_PER_VARIED
    }
}

/// `chunks` split, in order, into the parts that make one message each.
fn message_parts<'c, 'a>(chunks: &'c [(IVec3, &'a Chunk)]) -> Vec<&'c [(IVec3, &'a Chunk)]> {
    const MOST: usize = CHUNKS_PER_MESSAGE * UNIFORM_PER_VARIED;
    let mut parts = Vec::new();
    let (mut start, mut weight) = (0, 0);
    for (index, (_, chunk)) in chunks.iter().enumerate() {
        let chunk_weight = message_weight(chunk);
        if weight + chunk_weight > MOST {
            parts.push(&chunks[start..index]);
            (start, weight) = (index, 0);
        }
        weight += chunk_weight;
    }
    if start < chunks.len() {
        parts.push(&chunks[start..]);
    }
    parts
}

/// The messages that carry `new_map` to a client whose player is in `player_chunk`, encoded,
/// nearest chunks first, at the server's `tick`, as copies of `generation`, as many chunks in
/// each as `message_parts` puts. Each message copies its chunks and is encoded on its own task.
/// They carry no mobs: those are sent on their own (`mob_messages`).
fn encode_world_updates(
    new_map: NewChunks<'_>,
    reach: &ChunkReach,
    (tick, generation): (u64, u64),
    time: u64,
) -> Vec<Vec<u8>> {
    let mut chunks: Vec<(IVec3, &Chunk)> = new_map.into_iter().collect();
    // The player's own chunks first, nearest to it first, then those around the twins, nearest
    // to one first
    let twins = reach.twins();
    chunks.sort_by_key(|&(pos, _)| {
        let distance = |center: IVec3| (pos - center).length_squared();
        if reach.within(pos, 0) {
            (false, distance(reach.center))
        } else {
            let to_twin = twins.iter().map(|&twin| distance(twin)).min();
            (true, to_twin.unwrap_or_else(|| distance(reach.center)))
        }
    });
    let encode = |chunks: &[(IVec3, &Chunk)]| {
        game_message_to_payload(ServerToClientMessage::WorldUpdate(WorldUpdate {
            tick,
            generation,
            time,
            new_map: chunks
                .iter()
                .map(|&(pos, chunk)| (pos, chunk.clone()))
                .collect(),
            mobs: Default::default(),
        }))
    };
    match message_parts(&chunks).as_slice() {
        [] => Vec::new(),
        [part] => vec![encode(part)],
        parts => server_pool().scope(|scope| {
            for &part in parts {
                scope.spawn(async move { encode(part) });
            }
        }),
    }
}

/// The mobs that changed this tick (`ServerWorldMap::changed_mobs`), those that changed last
/// tick and no more, and the looks (`look_of`) of the mobs worked out this tick, for every client.
struct MobChanges<'a> {
    changed: &'a HashSet<MobId>,
    rested: &'a HashSet<MobId>,
    looks: &'a mut HashMap<MobId, u64>,
}

/// What a client is told of the mobs on a tick.
#[derive(Debug, Default)]
struct MobNews {
    /// Come into view, or their look changed: their whole state, reliably.
    states: Vec<MobId>,
    /// Only moved: where they are now, unreliably.
    motions: Vec<MobId>,
    out_of_view: Vec<MobId>,
    removed: Vec<MobId>,
}

/// The most mobs come into the view of a client sent on one tick, the nearest first, the others
/// on the next ones: joining by thousands of mobs spreads their states over a few ticks rather
/// than queueing them all on the reliable channel at once.
const MAX_NEW_MOBS_PER_TICK: usize = 256;
/// The most mobs in one `MobStates`: some 5 KiB, a few packets.
const STATES_PER_MESSAGE: usize = 32;
/// The most motions sent to a client on one tick, the nearest first, the others on the next
/// ones: 32 messages of one packet, some 35 KiB, which the first update of the connection after
/// the tick sends whole (`AVAILABLE_BYTES_PER_TICK`, 48 KiB, the channel of the motions first):
/// an unreliable message beyond the bytes of an update is dropped, not kept for the next.
const MAX_MOTIONS_PER_TICK: usize = 32 * MOTIONS_PER_MESSAGE;

/// What the client of a player of reach `reach` must be told of the mobs, given the mobs it
/// holds, `sent`, with the look it was last sent of each (`look_of`), which this updates. A mob
/// that came within view (`MobView`) is sent whole, at most `MAX_NEW_MOBS_PER_TICK` of them, the
/// nearest first. One within view that changed this tick, or the last, is sent whole again when
/// its look changed, else only its motion. One that left the view is taken back
/// (`MobOutOfView`), and one gone from the world is removed (`MobRemoved`).
///
/// The mobs it holds are looked at one by one, the others only in the chunk columns of its view
/// (`MobColumns`): not every mob of the world for every client.
fn mob_news(
    reach: &ChunkReach,
    mobs: &HashMap<MobId, ServerMob>,
    columns: &MobColumns,
    changes: MobChanges,
    sent: &mut HashMap<MobId, SentMob>,
) -> MobNews {
    let view = MobView::of(reach);
    let mut news = MobNews::default();
    let mut moved = Vec::new();
    sent.retain(|&id, held| {
        let Some(mob) = mobs.get(&id) else {
            news.removed.push(id);
            return false;
        };
        if !view.holds_mob(mob, MOB_VIEW_MARGIN) {
            news.out_of_view.push(id);
            return false;
        }
        if held.waiting > 0 || changes.changed.contains(&id) || changes.rested.contains(&id) {
            let look = *changes.looks.entry(id).or_insert_with(|| look_of(mob));
            if look == held.look {
                moved.push((held.waiting, view.distance(mob.position), id));
            } else {
                *held = SentMob { look, waiting: 0 };
                news.states.push(id);
            }
        }
        true
    });
    let mut newcomers = Vec::new();
    let mut come = |id: MobId| {
        let mob = &mobs[&id];
        if !sent.contains_key(&id) && view.holds_mob(mob, 0) {
            newcomers.push((view.distance(mob.position), id));
        }
    };
    columns.within(&view, &mut come);
    // the giants are seen from beyond the columns of the view
    for &id in &columns.giants {
        come(id);
    }
    // the others come on the next ticks
    first(&mut newcomers, MAX_NEW_MOBS_PER_TICK, |a, b| {
        a.0.total_cmp(&b.0)
    });
    for (_, id) in newcomers {
        let look = *changes
            .looks
            .entry(id)
            .or_insert_with(|| look_of(&mobs[&id]));
        sent.insert(id, SentMob { look, waiting: 0 });
        news.states.push(id);
    }
    // The motions beyond the budget are owed, and sent on the next ticks: those that waited
    // longest first, then the nearest, so that none waits more than a few ticks
    let owed = first(&mut moved, MAX_MOTIONS_PER_TICK, |a, b| {
        b.0.cmp(&a.0).then(a.1.total_cmp(&b.1))
    });
    for &(_, _, id) in &moved {
        sent.get_mut(&id).unwrap().waiting = 0;
    }
    for &(_, _, id) in &owed {
        sent.get_mut(&id).unwrap().waiting += 1;
    }
    news.motions = moved.into_iter().map(|(_, _, id)| id).collect();
    news
}

/// The mobs of the world by chunk column (x and z), listed once per broadcast for all the
/// clients: each client looks only at the columns of its view (`MobView`) for the mobs that
/// come into it, not at every mob of the world.
struct MobColumns {
    /// The column of each mob, and its id, sorted by column: all but the giants.
    mobs: Vec<(IVec2, MobId)>,
    /// The giants, seen from farther than the columns of a view (`MobView::holds_mob`).
    giants: Vec<MobId>,
    /// Where the mobs of each column lie in `mobs`.
    columns: bevy::platform::collections::HashMap<IVec2, std::ops::Range<usize>>,
}

impl MobColumns {
    fn of(mobs: &HashMap<MobId, ServerMob>) -> Self {
        let giants = mobs
            .iter()
            .filter(|(_, mob)| mob.kind.is_giant())
            .map(|(&id, _)| id)
            .collect();
        let mut listed: Vec<(IVec2, MobId)> = mobs
            .iter()
            .filter(|(_, mob)| !mob.kind.is_giant())
            .map(|(&id, mob)| (world_position_to_chunk_position(mob.position).xz(), id))
            .collect();
        listed.sort_unstable_by_key(|&(column, _)| (column.x, column.y));
        let mut columns = bevy::platform::collections::HashMap::default();
        let mut start = 0;
        for end in 1..=listed.len() {
            if end == listed.len() || listed[end].0 != listed[start].0 {
                columns.insert(listed[start].0, start..end);
                start = end;
            }
        }
        Self {
            mobs: listed,
            giants,
            columns,
        }
    }

    /// Calls `f` once with each mob in the columns `view` may hold without its margin: its own
    /// and those of the twins of its portals. Some outside it, too: `MobView::holds` tells.
    fn within(&self, view: &MobView, mut f: impl FnMut(MobId)) {
        // The boxes of columns, corners included: one more column around the player's disc,
        // whose centre is that of its chunk
        let mut boxes = vec![(
            view.column - IVec2::splat(view.radius.ceil() as i32 + 1),
            view.column + IVec2::splat(view.radius.ceil() as i32 + 1),
        )];
        boxes.extend(view.twins.iter().map(|area| {
            let twin = area.twin.xz();
            (twin - area.radius, twin + area.radius)
        }));
        let inside = |(low, high): (IVec2, IVec2), column: IVec2| {
            column.cmpge(low).all() && column.cmple(high).all()
        };
        let area: i64 = boxes
            .iter()
            .map(|(low, high)| {
                let side = (*high - *low + 1).max(IVec2::ZERO).as_i64vec2();
                side.x * side.y
            })
            .sum();
        let mut visit = |range: &std::ops::Range<usize>| {
            for &(_, id) in &self.mobs[range.clone()] {
                f(id);
            }
        };
        // Fewer columns hold mobs than the boxes have: each is looked at once
        if area > self.columns.len() as i64 {
            for (&column, range) in &self.columns {
                if boxes.iter().any(|&bounds| inside(bounds, column)) {
                    visit(range);
                }
            }
            return;
        }
        for (index, &(low, high)) in boxes.iter().enumerate() {
            for x in low.x..=high.x {
                for z in low.y..=high.y {
                    let column = IVec2::new(x, z);
                    // A column of two boxes is looked at with the first
                    if boxes[..index].iter().any(|&bounds| inside(bounds, column)) {
                        continue;
                    }
                    if let Some(range) = self.columns.get(&column) {
                        visit(range);
                    }
                }
            }
        }
    }
}

/// Keeps in `mobs` the `most` first by `order`, and returns the others; none when the mobs are
/// not sent in batches (`batching`).
fn first<T>(
    mobs: &mut Vec<T>,
    most: usize,
    order: impl FnMut(&T, &T) -> std::cmp::Ordering,
) -> Vec<T> {
    if !batching() || mobs.len() <= most {
        return Vec::new();
    }
    mobs.select_nth_unstable_by(most, order);
    mobs.split_off(most)
}

/// A mob a client holds: the look it was last sent of it (`look_of`), and for how many ticks its
/// motion is owed, which did not fit in the budget of a tick (`MAX_MOTIONS_PER_TICK`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SentMob {
    look: u64,
    waiting: u32,
}

/// The messages of `news` as of the server's real-time `tick` (`RealtimeTick`): the states of
/// the mobs in a few `MobStates`, their motions in `MobMotions` of one packet each, then one
/// message for each mob out of view or removed, killed (`MobSlain`) or gone otherwise
/// (`MobRemoved`, with where a projectile landed, of `ends`). With
/// `RUSTCRAFT_BENCH_MOB_BATCH=0` (to bench against), one whole `MobUpdate` for each mob sent, as
/// before the batches.
fn mob_messages(
    news: MobNews,
    mobs: &HashMap<MobId, ServerMob>,
    (slain, ends): (&HashSet<MobId>, &HashMap<MobId, MobEnd>),
    tick: u64,
) -> Vec<ServerToClientMessage> {
    let mut messages = Vec::new();
    if batching() {
        for part in news.states.chunks(STATES_PER_MESSAGE) {
            messages.push(ServerToClientMessage::MobStates(MobStates {
                tick,
                mobs: part
                    .iter()
                    .map(|&id| MobUpdateEvent {
                        id,
                        mob: wire_mob(&mobs[&id]),
                    })
                    .collect(),
            }));
        }
        let motions: Vec<_> = news
            .motions
            .iter()
            .map(|id| (*id, mobs[id].position, mobs[id].rotation))
            .collect();
        for part in motions.chunks(MOTIONS_PER_MESSAGE) {
            messages.push(ServerToClientMessage::MobMotions(MobMotions::new(
                tick, part,
            )));
        }
    } else {
        for id in news.states.into_iter().chain(news.motions) {
            messages.push(ServerToClientMessage::MobUpdate(MobUpdateEvent {
                id,
                mob: mobs[&id].clone(),
            }));
        }
    }
    messages.extend(
        news.out_of_view
            .into_iter()
            .map(ServerToClientMessage::MobOutOfView),
    );
    messages.extend(news.removed.into_iter().map(|id| {
        if slain.contains(&id) {
            ServerToClientMessage::MobSlain(id)
        } else {
            ServerToClientMessage::MobRemoved(id, ends.get(&id).copied())
        }
    }));
    messages
}

/// Sends, at each real-time tick that is not a world tick, the motions of the projectiles that
/// moved in it (`ServerWorldMap::moved_projectiles`) to the clients that hold them, and the ends
/// of those that landed (`MobRemoved` with its `MobEnd`): an arrow, a bolt, a pearl or a fireball
/// is drawn from states of every real-time tick, as the players are, not of one in three, and
/// reaches what it hit on the timeline the client draws everything on. On a world tick,
/// `broadcast_world_state` sends them with the other mobs.
pub fn broadcast_projectiles_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
    tick: Res<RealtimeTick>,
) {
    if tick.is_world_tick() {
        return;
    }
    let world_map = world_map.as_mut();
    let moved = std::mem::take(&mut world_map.moved_projectiles);
    let ends = std::mem::take(&mut world_map.mob_ends);
    if moved.is_empty() && ends.is_empty() {
        return;
    }
    let mut moved: Vec<MobId> = moved.into_iter().collect();
    moved.sort_unstable();
    let mut ends: Vec<(MobId, MobEnd)> = ends.into_iter().collect();
    ends.sort_unstable_by_key(|(id, _)| *id);
    for client in server.clients_id() {
        let Some(sent) = world_map.sent_mobs.get_mut(&client) else {
            continue;
        };
        let motions: Vec<(MobId, Vec3, Quat)> = moved
            .iter()
            .filter(|id| sent.contains_key(*id))
            .filter_map(|id| {
                let mob = world_map.mobs.get(id)?;
                Some((*id, mob.position, mob.rotation))
            })
            .collect();
        for part in motions.chunks(MOTIONS_PER_MESSAGE) {
            server.send_game_message(
                client,
                ServerToClientMessage::MobMotions(MobMotions::new(tick.0, part)),
            );
        }
        for &(id, end) in &ends {
            if sent.remove(&id).is_some() {
                server.send_game_message(client, ServerToClientMessage::MobRemoved(id, Some(end)));
            }
        }
    }
}

/// The most dropped items in one `ItemMotions`: some 1,100 bytes, one packet.
const ITEM_MOTIONS_PER_MESSAGE: usize = 48;

/// Where the items of `moved` that a client has (`sent`) are, but those it is sent whole this
/// tick (`changed`, reliably), in the order of their ids.
fn item_motions(
    items: &crate::world::dropped_items::DroppedItems,
    moved: &HashSet<DroppedItemId>,
    changed: &HashSet<DroppedItemId>,
    sent: &HashSet<DroppedItemId>,
) -> Vec<ItemMotion> {
    let mut motions: Vec<ItemMotion> = moved
        .iter()
        .filter(|id| sent.contains(*id) && !changed.contains(*id))
        .filter_map(|&id| {
            let item = items.get(id)?;
            Some(ItemMotion {
                id,
                position: item.position,
                passes: item.passes,
            })
        })
        .collect();
    motions.sort_unstable_by_key(|motion| motion.id);
    motions
}

/// A mob as a client is sent it: the contents of the chest on a donkey's back stay on the
/// server, which sends them to the player who opens it; the client only shows the chest.
fn wire_mob(mob: &ServerMob) -> ServerMob {
    let mut wire = mob.clone();
    if let Some(pack) = &mut wire.pack {
        **pack = Default::default();
    }
    wire
}

/// What a client draws of a mob but its motion, hashed: a mob whose look is the same as the
/// one a client was last sent of it is only sent its motion. Its position, rotation, velocity,
/// footing, target and the ticks of its action are left out, its growth and its love only
/// count as whether they go on: the client draws none of those otherwise.
fn look_of(mob: &ServerMob) -> u64 {
    use bincode::Options;
    use std::hash::{Hash, Hasher};
    let look = ServerMob {
        target: MobTarget::None,
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        velocity: Vec3::ZERO,
        on_ground: false,
        action_ticks: 0,
        growing: mob.growing.min(1),
        in_love: mob.in_love.min(1),
        ..wire_mob(mob)
    };
    let bytes = bincode::options()
        .serialize(&look)
        .expect("a mob serializes to memory");
    let mut hasher = std::hash::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Whether the mobs are sent in batches: unless `RUSTCRAFT_BENCH_MOB_BATCH=0`, which the rim
/// bench sets to compare with one message for each mob.
fn batching() -> bool {
    static BATCHING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BATCHING.get_or_init(|| std::env::var("RUSTCRAFT_BENCH_MOB_BATCH").as_deref() != Ok("0"))
}

/// `MOB_VIEW_DISTANCE`, or `RUSTCRAFT_BENCH_MOB_VIEW` chunks for the rim bench, which raises it
/// to see thousands of mobs.
fn mob_view_distance() -> i32 {
    static VIEW: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *VIEW.get_or_init(|| {
        std::env::var("RUSTCRAFT_BENCH_MOB_VIEW")
            .ok()
            .and_then(|view| view.parse().ok())
            .unwrap_or(MOB_VIEW_DISTANCE)
    })
}

/// Where the client of a reach is told of the mobs, whatever its render distance: within
/// `MOB_VIEW_DISTANCE` chunks of its player (the render distance when smaller), and around the
/// twins of the portals it sees, as far, or their own radius when smaller.
///
/// Around the player it is a cylinder: the distance along x and z from the centre of the
/// player's chunk, and above and below as far as the client's chunks reach, a mob over chunks
/// the client lacks being drawn over nothing. A distance in three dimensions would take the
/// mobs of a deep shaft (the Abyss) below the player away first, though its chunks are sent,
/// and every animal stands within a few chunks of the ground anyway. Taken from the chunk, not
/// the player, it only changes when the reach does.
struct MobView {
    center: Vec2,
    /// The player's chunk column.
    column: IVec2,
    radius: f32,
    /// The player's chunk along y, and how far above and below it the view reaches.
    level: i32,
    vertical: i32,
    twins: Vec<TwinArea>,
    /// The client's render distance, in chunks: how far it sees the giants
    /// (`giants::view_distance`).
    render_distance: i32,
}

impl MobView {
    fn of(reach: &ChunkReach) -> Self {
        let chunks = reach.distance.min(mob_view_distance());
        let center = (reach.center * CHUNK_SIZE).as_vec3() + Vec3::splat(CHUNK_SIZE as f32 / 2.0);
        Self {
            center: center.xz(),
            column: reach.center.xz(),
            radius: chunks as f32,
            level: reach.center.y,
            vertical: vertical_render_distance(reach.distance),
            // At most `MOB_VIEW_DISTANCE` around each: a twin approached gets the player's
            // render distance (`ChunkReach::areas`), which its mobs must not follow
            twins: reach
                .areas()
                .into_iter()
                .map(|area| TwinArea {
                    radius: area.radius.min(mob_view_distance()),
                    ..area
                })
                .collect(),
            render_distance: reach.distance,
        }
    }

    /// Whether `mob` is within the view grown by `margin` chunks: a giant as far as the
    /// client's render distance and its size (`giants::view_distance`), at any height.
    fn holds_mob(&self, mob: &ServerMob, margin: i32) -> bool {
        match mob.giant.as_ref().filter(|_| mob.kind.is_giant()) {
            Some(giant) => {
                let reach = crate::mob::giants::view_distance(self.render_distance, giant.size)
                    + (margin * CHUNK_SIZE) as f32;
                mob.position.is_finite() && self.distance(mob.position) < reach
            }
            None => self.holds(mob.position, margin),
        }
    }

    /// How far a mob at `position` is from the centre of the view along x and z, in blocks.
    fn distance(&self, position: Vec3) -> f32 {
        (position.xz() - self.center).length()
    }

    /// Whether a mob at `position` is within the view grown by `margin` chunks.
    fn holds(&self, position: Vec3, margin: i32) -> bool {
        let chunk = world_position_to_chunk_position(position);
        let horizontal = (position.xz() - self.center).length() / CHUNK_SIZE as f32;
        (horizontal < self.radius + margin as f32
            && (chunk.y - self.level).abs() <= self.vertical + margin)
            || self.twins.iter().any(|area| area.contains(chunk, margin))
    }
}

/// What the client of a player of reach `reach` must be sent on a world tick: the updates of
/// the chunks it has (`broadcast_block_changes_system`), then the chunks it must forget, then
/// the chunks within the reach it lacks: its own, within the render distance, and those around
/// the twins of the portals, which take at most `PORTAL_CHUNKS_PER_BROADCAST`.
///
/// While the reach stays the same, the chunks of its own a client holds all of, nearest first,
/// are not looked at again (`SentChunks::progress`): with a large render distance, they are
/// hundreds of thousands. Nothing is unloaded then, as nothing went out of reach. The same goes
/// for the chunks around the twins (`SentChunks::portal_progress`), listed once per reach: the
/// render distance of an approached twin is thousands.
#[cfg(test)]
pub(super) fn world_messages_around<'a>(
    chunks: &'a ChunkMap,
    changed: &[IVec3],
    reach: &ChunkReach,
    sent: &mut SentChunks,
) -> (Vec<IVec3>, Vec<BlockUpdate>, NewChunks<'a>) {
    let updates = block_updates(chunks, changed, &sent.chunks, &sent.generations);
    let (unloads, new_chunks) =
        world_messages_within(chunks, reach, sent, MAX_CHUNKS_PER_BROADCAST);
    (unloads, updates, new_chunks)
}

/// The unloads and the new chunks of `world_messages_around`, with at most `most` new chunks of
/// varied cells (and `MAX_UNIFORM_CHUNKS_PER_BROADCAST` of one kind), a quarter of them at most
/// around the twins: none while the client is behind on the chunks already sent.
fn world_messages_within<'a>(
    chunks: &'a ChunkMap,
    reach: &ChunkReach,
    sent: &mut SentChunks,
    most: usize,
) -> (Vec<IVec3>, NewChunks<'a>) {
    sent.broadcasts += 1;
    let generation = sent.broadcasts;
    let (unloads, held, offsets) = match sent.progress.take() {
        Some((then, held, offsets)) if then == *reach => (Vec::new(), held, offsets),
        _ => (
            take_chunks_to_unload(reach, &mut sent.chunks),
            0,
            reach.offsets(),
        ),
    };
    for chunk in &unloads {
        sent.generations.remove(chunk);
    }
    let (portal_chunks, portal_held) = match sent.portal_progress.take() {
        Some((then, list, held)) if then == *reach => (list, held),
        _ => (Arc::from(reach.portal_chunks()), 0),
    };
    let lacking = || offsets[held..].iter().map(|&offset| reach.center + offset);
    let looked_at = || lacking().take(MOST_LOOKED_AT_PER_BROADCAST);
    let portal_lacking = || portal_chunks[portal_held..].iter().copied();
    let mut new_chunks = NewChunks::new();
    let portal_varied = add_chunks_to_send(
        chunks,
        portal_lacking(),
        &mut sent.chunks,
        most * PORTAL_CHUNKS_PER_BROADCAST / MAX_CHUNKS_PER_BROADCAST,
        (&mut new_chunks, &mut sent.kept),
        (&mut sent.generations, generation),
    );
    add_chunks_to_send(
        chunks,
        looked_at(),
        &mut sent.chunks,
        most - portal_varied,
        (&mut new_chunks, &mut sent.kept),
        (&mut sent.generations, generation),
    );
    let now_held = lacking()
        .take_while(|chunk| sent.chunks.contains(chunk))
        .count();
    sent.progress = Some((reach.clone(), held + now_held, offsets));
    let portal_now_held = portal_lacking()
        .take_while(|chunk| sent.chunks.contains(chunk))
        .count();
    sent.portal_progress = Some((reach.clone(), portal_chunks, portal_held + portal_now_held));
    (unloads, new_chunks)
}

/// The chunks of `sent` more than `UNLOAD_MARGIN` chunks beyond `reach` (`ChunkReach::kept`),
/// in no order. They are removed from `sent`, so that they are sent again once the player comes
/// back. The chunks of the margin are kept but never sent first: walking to and fro across a
/// chunk border neither unloads nor sends anything. A lowered render distance, or a portal
/// that closed or moved, unloads the same way.
fn take_chunks_to_unload(reach: &ChunkReach, sent: &mut HashSet<IVec3>) -> Vec<IVec3> {
    let mut unloads = Vec::new();
    let keeps = reach.kept(UNLOAD_MARGIN);
    sent.retain(|&chunk| {
        let kept = keeps.contains(chunk);
        if !kept {
            unloads.push(chunk);
        }
        kept
    });
    unloads
}

/// The cracks of `chunks` changed since the last broadcast, as they are now: one mended is sent
/// as 0, tagged with the miner it had. One gone with its block is not sent: the update of the
/// block takes it on the clients too (`ChunkMap::remove_block`).
fn crack_changes(chunks: &mut ChunkMap) -> Vec<BlockCrack> {
    chunks
        .take_unsent_cracks()
        .into_iter()
        .filter_map(|(position, before)| {
            let now = chunks.crack(position);
            if now.is_none() && chunks.get_block(position).is_none() {
                return None;
            }
            Some(BlockCrack {
                position,
                progress: now.map_or(0, |crack| crack.progress),
                miner: now.or(before).and_then(|crack| crack.miner),
            })
        })
        .collect()
}

/// The current state of the blocks of `changed` in the chunks of `sent`, each on the copy of its
/// chunk the client was sent (`generations`).
fn block_updates(
    chunks: &ChunkMap,
    changed: &[IVec3],
    sent: &HashSet<IVec3>,
    generations: &HashMap<IVec3, u64>,
) -> Vec<BlockUpdate> {
    changed
        .iter()
        .filter_map(|&position| {
            let chunk = global_block_to_chunk_pos(&position);
            sent.contains(&chunk).then(|| BlockUpdate {
                position,
                block: chunks.get_block(position).copied(),
                generation: generations.get(&chunk).copied(),
            })
        })
        .collect()
}

/// Adds to `map` the chunks of `active_chunks`, in their order, that a client has not received
/// yet, at most `most` of varied cells: a chunk of one kind of cell, such as air or stone,
/// weighs a few bytes on the wire, so those among them do not count, but for
/// `MAX_UNIFORM_CHUNKS_PER_BROADCAST` of them at most; none at all when `most` is 0. They are
/// recorded in `sent`, as copies of `generation`. Says how many varied ones it added. One the
/// client keeps with the same cells (`KeptChunks::held`) goes to `KeptChunks::unchanged`
/// instead, as the copy 0, and counts as one of a single kind of cell: its position is all that
/// is sent.
fn add_chunks_to_send<'a>(
    chunks: &'a ChunkMap,
    active_chunks: impl IntoIterator<Item = IVec3>,
    sent: &mut HashSet<IVec3>,
    most: usize,
    (map, kept): (&mut NewChunks<'a>, &mut KeptChunks),
    (generations, generation): (&mut HashMap<IVec3, u64>, u64),
) -> usize {
    let mut varied = 0;
    let mut uniform = 0;

    for c in active_chunks {
        if varied >= most || uniform >= MAX_UNIFORM_CHUNKS_PER_BROADCAST {
            break;
        }

        // Only chunks that exist and that the client has not received
        let Some(chunk) = chunks.chunk(c) else {
            continue;
        };
        if sent.insert(c) {
            if kept
                .held
                .remove(&c)
                .is_some_and(|hash| hash == chunk.content_hash())
            {
                kept.unchanged.push(c);
                generations.insert(c, 0);
                uniform += 1;
                continue;
            }
            generations.insert(c, generation);
            if chunk.uniform().is_none() {
                varied += 1;
            } else {
                uniform += 1;
            }
            map.insert(c, chunk);
        }
    }

    varied
}

/// The chunks within the `radius` of each player, each listed once, in the order the players
/// reach them.
#[cfg(test)]
pub fn get_all_active_chunks<'a>(
    players: impl IntoIterator<Item = (&'a PlayerId, &'a Player)>,
    radius: impl Fn(PlayerId) -> i32,
) -> Vec<IVec3> {
    active_chunks(players, radius, &Default::default()).collect()
}

/// The chunks within the `radius` of each player, each once, in the order the players reach
/// them, as they are asked for: the hundreds of thousands of a large render distance are not
/// all listed when the first few are enough. Then those around the twins of the open portals
/// within the radius of each player (`behind_portals`).
pub fn active_chunks<'a>(
    players: impl IntoIterator<Item = (&'a PlayerId, &'a Player)>,
    radius: impl Fn(PlayerId) -> i32,
    portals: &Portals,
) -> impl Iterator<Item = IVec3> {
    let reaches: Vec<ChunkReach> = players
        .into_iter()
        .map(|(&id, player)| ChunkReach::of_player(player, radius(id), portals))
        .collect();
    let behind = behind_portals(&reaches);
    active_chunks_of(&reaches, behind)
}

/// The chunks around the twins of the open portals within the reach of each of `reaches`
/// (`ChunkReach::portal_chunks`) that none has within its render distance, each once: up to
/// thousands around an approached twin (`MAX_APPROACHED_EXTRA_CHUNKS`), to be listed once per
/// reach, not on every tick. Each chunk is tested only against the reaches that come near the
/// twins of its own, and remembered, so as to be listed once, only if the area of another
/// reach comes near them too: against every reach and all remembered, 8 players each by a
/// portal cost 4.4 ms each time one came into another chunk, 1.1 ms now
/// (`bench_portal_players`).
pub fn behind_portals(reaches: &[ChunkReach]) -> Arc<[IVec3]> {
    // Whether the boxes of two areas, or of a reach and an area, meet
    let meet = |a: IVec3, a_radius: i32, b: IVec3, b_radius: i32| {
        let gap = (a - b).abs();
        gap.x.max(gap.z) <= a_radius + b_radius
            && gap.y <= vertical_render_distance(a_radius) + vertical_render_distance(b_radius)
    };
    let areas: Vec<Vec<TwinArea>> = reaches.iter().map(ChunkReach::areas).collect();
    let mut seen = HashSet::new();
    let mut behind = Vec::new();
    for (index, reach) in reaches.iter().enumerate() {
        let own = &areas[index];
        let near: Vec<&ChunkReach> = reaches
            .iter()
            .enumerate()
            .filter(|&(other, other_reach)| {
                other != index
                    && own.iter().any(|area| {
                        meet(
                            other_reach.center,
                            other_reach.distance,
                            area.twin,
                            area.radius,
                        )
                    })
            })
            .map(|(_, other)| other)
            .collect();
        let shared = areas.iter().enumerate().any(|(other, theirs)| {
            other != index
                && own.iter().any(|area| {
                    theirs
                        .iter()
                        .any(|their| meet(area.twin, area.radius, their.twin, their.radius))
                })
        });
        // Its own render distance holds none of them already
        behind.extend(reach.portal_chunks().into_iter().filter(|&chunk| {
            !near.iter().any(|other| other.within(chunk, 0)) && (!shared || seen.insert(chunk))
        }));
    }
    behind.into()
}

/// `active_chunks`, of the reaches `reaches`, with the chunks `behind_portals` of them.
pub fn active_chunks_of(
    reaches: &[ChunkReach],
    behind_portals: Arc<[IVec3]>,
) -> impl Iterator<Item = IVec3> {
    let behind = (0..behind_portals.len()).map(move |i| behind_portals[i]);
    let around: Vec<(IVec3, std::sync::Arc<[IVec3]>)> = reaches
        .iter()
        .map(|reach| (reach.center, reach.offsets()))
        .collect();
    // A single player reaches each chunk once
    let mut seen = (around.len() > 1).then(HashSet::new);
    around
        .into_iter()
        .flat_map(|(chunk, offsets)| (0..offsets.len()).map(move |i| chunk + offsets[i]))
        .filter(move |chunk| seen.as_mut().is_none_or(|seen| seen.insert(*chunk)))
        .chain(behind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_renet::renet::ClientId;
    use shared::world::render_distance_offsets;
    use shared::world::{
        chunk_distance, BlockData, BlockDirection, BlockId, FaceDirection, MobAction, Portal,
        PortalColor, PORTAL_APPROACH_RADIUS, PORTAL_VIEW_RADIUS,
    };

    fn stone() -> BlockData {
        BlockData::new(BlockId::Stone, BlockDirection::Front)
    }

    /// `behind_portals` as it was first written: every chunk tested against every reach.
    fn behind_portals_of_every_reach(reaches: &[ChunkReach]) -> Vec<IVec3> {
        let mut seen = (reaches.len() > 1).then(HashSet::new);
        reaches
            .iter()
            .flat_map(ChunkReach::portal_chunks)
            .filter(|&chunk| match seen.as_mut() {
                Some(seen) => {
                    !reaches.iter().any(|reach| reach.within(chunk, 0)) && seen.insert(chunk)
                }
                None => true,
            })
            .collect()
    }

    /// The chunks behind the portals are tested only against the reaches that come near the
    /// twins: the same chunks, in the same order, as against every reach, whether the players
    /// stand far apart, in each other's render distance, or by each other's twins.
    #[test]
    fn the_chunks_behind_the_portals_are_those_no_reach_holds_whoever_stands_near() {
        let portal = |owner, color, chunk: IVec3, face| Portal {
            owner,
            color,
            anchor: chunk * CHUNK_SIZE + IVec3::new(4, 4, 4),
            face,
            up: FaceDirection::PlusY,
        };
        let mut portals = Portals::default();
        for (owner, z) in [(1, 0), (2, 100), (3, 6)] {
            portals.insert(portal(
                owner,
                PortalColor::Blue,
                IVec3::new(1, 4, z),
                FaceDirection::PlusX,
            ));
            portals.insert(portal(
                owner,
                PortalColor::Orange,
                IVec3::new(21, 4, z),
                FaceDirection::MinusX,
            ));
        }
        // Far apart, overlapping, one standing by another's twin, one beyond every twin
        let centres = [
            IVec3::new(0, 4, 0),
            IVec3::new(0, 4, 100),
            IVec3::new(0, 4, 6),
            IVec3::new(24, 4, 2),
            IVec3::new(-60, 4, -60),
        ];
        for count in 1..=centres.len() {
            let reaches: Vec<ChunkReach> = centres[..count]
                .iter()
                .map(|&centre| ChunkReach::new(centre, 4, &portals))
                .collect();
            let listed = behind_portals(&reaches);
            assert!(!listed.is_empty());
            assert_eq!(*listed, *behind_portals_of_every_reach(&reaches), "{count}");
        }
    }

    /// Loaded chunks at x in `0..count`, on the line y = z = 0.
    fn row_of_chunks(count: i32) -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::new(count * CHUNK_SIZE - 1, 0, 0))
    }

    fn active_row(count: i32) -> Vec<IVec3> {
        (0..count).map(|x| IVec3::new(x, 0, 0)).collect()
    }

    /// The chunks of `active_chunks` a client has not received yet, as `world_messages_around`
    /// adds them: at most `MAX_CHUNKS_PER_BROADCAST` of varied cells (`add_chunks_to_send`).
    fn get_world_map_chunks_to_send<'a>(
        chunks: &'a ChunkMap,
        active_chunks: impl IntoIterator<Item = IVec3>,
        sent: &mut HashSet<IVec3>,
    ) -> NewChunks<'a> {
        let mut map = NewChunks::new();
        add_chunks_to_send(
            chunks,
            active_chunks,
            sent,
            MAX_CHUNKS_PER_BROADCAST,
            (&mut map, &mut KeptChunks::default()),
            (&mut HashMap::new(), 1),
        );
        map
    }

    /// What one client must be sent, in the order of `world_messages_around`: the updates of
    /// the changed blocks in the chunks it has, computed before the new chunks are recorded in
    /// `sent`, then the chunks it lacks. A chunk sent now already holds the changes, so the
    /// client never misses one and is never sent an update for a chunk it lacks.
    fn client_world_messages<'a>(
        chunks: &'a ChunkMap,
        changed: &[IVec3],
        active_chunks: impl IntoIterator<Item = IVec3>,
        sent: &mut HashSet<IVec3>,
    ) -> (Vec<BlockUpdate>, NewChunks<'a>) {
        let updates = block_updates(chunks, changed, sent, &HashMap::new());
        let new_chunks = get_world_map_chunks_to_send(chunks, active_chunks, sent);
        (updates, new_chunks)
    }

    #[test]
    fn a_chunk_is_sent_once_to_a_client() {
        let chunks = row_of_chunks(3);
        let mut sent = HashSet::new();

        let first = get_world_map_chunks_to_send(&chunks, active_row(3), &mut sent);
        let second = get_world_map_chunks_to_send(&chunks, active_row(3), &mut sent);

        assert_eq!(first.len(), 3);
        assert!(second.is_empty());
    }

    #[test]
    fn chunks_that_do_not_exist_are_skipped_and_sent_once_they_do() {
        let mut chunks = row_of_chunks(1);
        let mut sent = HashSet::new();

        let first = get_world_map_chunks_to_send(&chunks, active_row(2), &mut sent);
        assert_eq!(first.keys().copied().collect::<Vec<_>>(), vec![IVec3::ZERO]);

        chunks.insert_chunk(IVec3::X, Chunk::new());
        let second = get_world_map_chunks_to_send(&chunks, active_row(2), &mut sent);
        assert_eq!(second.keys().copied().collect::<Vec<_>>(), vec![IVec3::X]);
    }

    /// `row_of_chunks`, with a block in each chunk.
    fn row_of_full_chunks(count: i32) -> ChunkMap {
        let mut chunks = row_of_chunks(count);
        for x in 0..count {
            chunks.set_block(IVec3::new(x * CHUNK_SIZE, 0, 0), stone());
        }
        // As generated: no change logged
        chunks.take_changed_blocks();
        chunks
    }

    #[test]
    fn a_chunk_the_client_keeps_with_the_same_cells_is_sent_as_its_position() {
        let mut chunks = row_of_full_chunks(3);
        let hash = |chunks: &ChunkMap, x| chunks.chunk(IVec3::new(x, 0, 0)).unwrap().content_hash();
        // held as they are: 0 and 1; 2 held, but changed since
        let mut kept = KeptChunks {
            held: (0..3)
                .map(|x| (IVec3::new(x, 0, 0), hash(&chunks, x)))
                .collect(),
            ..Default::default()
        };
        let before = hash(&chunks, 2);
        chunks.set_block(IVec3::new(2 * CHUNK_SIZE + 1, 0, 0), stone());
        assert_ne!(hash(&chunks, 2), before, "a change forgets the hash");
        kept.held.insert(IVec3::new(2, 0, 0), before);

        let mut map = NewChunks::new();
        let mut sent = HashSet::new();
        let mut generations = HashMap::new();
        add_chunks_to_send(
            &chunks,
            active_row(3),
            &mut sent,
            MAX_CHUNKS_PER_BROADCAST,
            (&mut map, &mut kept),
            (&mut generations, 5),
        );
        assert_eq!(kept.unchanged, [IVec3::new(0, 0, 0), IVec3::new(1, 0, 0)]);
        // the copies the client keeps are the copy 0, the one sent the copy of this broadcast
        assert_eq!(generations[&IVec3::new(0, 0, 0)], 0);
        assert_eq!(generations[&IVec3::new(2, 0, 0)], 5);
        assert_eq!(
            map.keys().copied().collect::<Vec<_>>(),
            [IVec3::new(2, 0, 0)]
        );
        // all are the client's now
        assert_eq!(sent.len(), 3);
        assert!(kept.held.is_empty());
    }

    #[test]
    fn a_client_that_keeps_chunks_is_waited_for_a_moment_only() {
        let now = std::time::Instant::now();
        let mut kept = KeptChunks {
            waiting_until: Some(now + crate::world::data::KEPT_CHUNKS_WAIT),
            ..Default::default()
        };
        assert!(kept.waits(now));
        assert!(!kept.waits(now + crate::world::data::KEPT_CHUNKS_WAIT));
        assert_eq!(kept.waiting_until, None);
    }

    #[test]
    fn at_most_the_limit_of_chunks_are_sent_per_call_nearest_first() {
        const MAX: i32 = MAX_CHUNKS_PER_BROADCAST as i32;
        let chunks = row_of_full_chunks(2 * MAX + 5);
        let mut sent = HashSet::new();

        let first = get_world_map_chunks_to_send(&chunks, active_row(2 * MAX + 5), &mut sent);
        let second = get_world_map_chunks_to_send(&chunks, active_row(2 * MAX + 5), &mut sent);

        assert_eq!(first.len(), MAX_CHUNKS_PER_BROADCAST);
        assert!((0..MAX).all(|x| first.contains_key(&IVec3::new(x, 0, 0))));
        assert_eq!(second.len(), MAX_CHUNKS_PER_BROADCAST);
        assert!((MAX..2 * MAX).all(|x| second.contains_key(&IVec3::new(x, 0, 0))));
    }

    #[test]
    fn chunks_of_one_kind_of_cell_do_not_count_towards_the_limit() {
        const MAX: i32 = MAX_CHUNKS_PER_BROADCAST as i32;
        // Chunks of air or of stone only at even x, chunks with a block at odd x
        let mut chunks = row_of_chunks(4 * MAX);
        for x in (1..4 * MAX).step_by(2) {
            chunks.set_block(IVec3::new(x * CHUNK_SIZE, 0, 0), stone());
        }
        for x in (0..4 * MAX).step_by(4) {
            chunks.insert_chunk(IVec3::new(x, 0, 0), Chunk::filled(stone()));
        }
        let mut sent = HashSet::new();

        let first = get_world_map_chunks_to_send(&chunks, active_row(4 * MAX), &mut sent);

        // The limit of chunks with a block, at x = 1 to 2 * MAX - 1, and the others among them
        assert_eq!(
            first.values().filter(|c| c.uniform().is_none()).count(),
            MAX_CHUNKS_PER_BROADCAST
        );
        assert_eq!(xs(first.keys()), (0..2 * MAX).collect::<Vec<_>>());
    }

    /// What a client holds: the chunks and updates it received, applied in order.
    fn deliver(client: &mut ChunkMap, (updates, new_chunks): (Vec<BlockUpdate>, NewChunks<'_>)) {
        for update in updates {
            match update.block {
                Some(block) => client.set_block(update.position, block),
                None => {
                    client.remove_block(update.position);
                }
            }
        }
        for (pos, chunk) in new_chunks {
            client.insert_chunk(pos, chunk.clone());
        }
    }

    #[test]
    fn a_changed_block_is_sent_as_an_update_to_every_client_that_has_its_chunk() {
        let mut chunks = row_of_chunks(2);
        let active = active_row(2);
        let mut sent_chunks: HashMap<PlayerId, HashSet<IVec3>> = HashMap::new();
        for client in [1, 2, 3] {
            get_world_map_chunks_to_send(
                &chunks,
                active.iter().copied(),
                sent_chunks.entry(client).or_default(),
            );
        }

        let pos = IVec3::new(CHUNK_SIZE + 4, 2, 2);
        chunks.set_block(pos, stone());
        let changed = chunks.take_changed_blocks();

        for client in [1, 2, 3] {
            let (updates, new_chunks) = client_world_messages(
                &chunks,
                &changed,
                active.iter().copied(),
                sent_chunks.entry(client).or_default(),
            );
            assert_eq!(
                updates,
                vec![BlockUpdate {
                    position: pos,
                    block: Some(stone()),
                    generation: None,
                }],
                "client {client}"
            );
            assert!(new_chunks.is_empty(), "client {client}");
        }

        // nothing changed since: nothing to send
        let changed = chunks.take_changed_blocks();
        let (updates, new_chunks) = client_world_messages(
            &chunks,
            &changed,
            active.iter().copied(),
            sent_chunks.entry(1).or_default(),
        );
        assert!(updates.is_empty() && new_chunks.is_empty());
    }

    #[test]
    fn a_removed_block_is_sent_as_air() {
        let mut chunks = row_of_chunks(1);
        let active = active_row(1);
        let mut sent = HashSet::new();
        get_world_map_chunks_to_send(&chunks, active.iter().copied(), &mut sent);
        let pos = IVec3::new(1, 2, 3);
        chunks.set_block(pos, stone());
        chunks.take_changed_blocks();
        chunks.remove_block(pos);

        let changed = chunks.take_changed_blocks();
        let (updates, _) =
            client_world_messages(&chunks, &changed, active.iter().copied(), &mut sent);

        assert_eq!(
            updates,
            vec![BlockUpdate {
                position: pos,
                block: None,
                generation: None,
            }]
        );
    }

    #[test]
    fn a_touched_block_is_restated_with_its_true_value() {
        let mut chunks = row_of_chunks(1);
        let active = active_row(1);
        let mut sent = HashSet::new();
        get_world_map_chunks_to_send(&chunks, active.iter().copied(), &mut sent);

        chunks.touch_block(IVec3::new(5, 5, 5));
        let changed = chunks.take_changed_blocks();
        let (updates, _) =
            client_world_messages(&chunks, &changed, active.iter().copied(), &mut sent);

        assert_eq!(
            updates,
            vec![BlockUpdate {
                position: IVec3::new(5, 5, 5),
                block: None,
                generation: None,
            }]
        );
    }

    #[test]
    fn changes_in_chunks_the_client_lacks_are_not_sent_as_updates() {
        let mut chunks = row_of_chunks(2);
        let mut sent = HashSet::from([IVec3::ZERO]);
        chunks.set_block(IVec3::new(1, 0, 0), stone());
        chunks.set_block(IVec3::new(CHUNK_SIZE + 1, 0, 0), stone());

        let changed = chunks.take_changed_blocks();
        let (updates, new_chunks) =
            client_world_messages(&chunks, &changed, active_row(2), &mut sent);

        let positions: Vec<IVec3> = updates.iter().map(|u| u.position).collect();
        assert_eq!(positions, vec![IVec3::new(1, 0, 0)]);
        // the chunk it lacks comes whole, with the change in it
        assert_eq!(
            new_chunks.keys().copied().collect::<Vec<_>>(),
            vec![IVec3::X]
        );
        assert_eq!(new_chunks[&IVec3::X].iter().count(), 1);
    }

    #[test]
    fn a_chunk_held_back_by_the_limit_is_sent_whole_with_the_change_and_no_update() {
        const LAST: i32 = MAX_CHUNKS_PER_BROADCAST as i32 + 1;
        let mut chunks = row_of_full_chunks(LAST + 1);
        let active = active_row(LAST + 1);
        let mut sent = HashSet::new();
        let first = get_world_map_chunks_to_send(&chunks, active.iter().copied(), &mut sent);
        assert!(!first.contains_key(&IVec3::new(LAST, 0, 0)));

        // the last chunk is still waiting for its turn when one of its blocks changes
        let pos = IVec3::new(LAST * CHUNK_SIZE + 1, 2, 3);
        chunks.set_block(pos, stone());
        let changed = chunks.take_changed_blocks();
        let (updates, new_chunks) =
            client_world_messages(&chunks, &changed, active.iter().copied(), &mut sent);

        assert!(updates.is_empty());
        assert_eq!(
            new_chunks[&IVec3::new(LAST, 0, 0)].get(IVec3::new(1, 2, 3)),
            Some(&stone())
        );
    }

    #[test]
    fn a_broadcast_marks_the_chunks_of_the_changed_blocks_dirty() {
        let mut app = App::new();
        app.insert_resource(RenetServer::new(shared::get_shared_renet_config()))
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                chunks: row_of_chunks(3),
                ..default()
            });
        {
            let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
            map.chunks.set_block(IVec3::new(1, 2, 3), stone());
            map.chunks
                .set_block(IVec3::new(2 * CHUNK_SIZE + 1, 0, 0), stone());
            assert!(map.dirty_chunks.is_empty());
        }

        app.add_systems(Update, broadcast_world_state);
        app.update();

        let map = app.world().resource::<ServerWorldMap>();
        assert_eq!(
            map.dirty_chunks,
            HashSet::from([IVec3::ZERO, IVec3::new(2, 0, 0)])
        );
    }

    #[test]
    fn a_broadcast_marks_the_chunk_of_a_changed_chest_dirty_and_sends_no_update() {
        let mut app = App::new();
        app.insert_resource(RenetServer::new(shared::get_shared_renet_config()))
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                chunks: row_of_chunks(3),
                ..default()
            });
        let chest = IVec3::new(CHUNK_SIZE + 1, 0, 0);
        {
            let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
            map.chunks
                .set_block(chest, BlockData::new(BlockId::Chest, BlockDirection::Front));
            map.chunks
                .insert_container(chest, shared::world::Container::default());
            map.chunks.take_changed_blocks();
            map.chunks.container_mut(chest);
        }

        app.add_systems(Update, broadcast_world_state);
        app.update();

        let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
        assert_eq!(map.dirty_chunks, HashSet::from([IVec3::X]));
        assert!(map.chunks.take_changed_containers().is_empty());
    }

    #[test]
    fn a_broadcast_marks_the_chunk_of_a_changed_furnace_dirty() {
        let mut app = App::new();
        app.insert_resource(RenetServer::new(shared::get_shared_renet_config()))
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                chunks: row_of_chunks(3),
                ..default()
            });
        let furnace = IVec3::new(2 * CHUNK_SIZE + 1, 0, 0);
        {
            let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
            map.chunks.set_block(
                furnace,
                BlockData::new(BlockId::Furnace, BlockDirection::Front),
            );
            map.chunks
                .insert_furnace(furnace, shared::world::Furnace::default());
            map.chunks.take_changed_blocks();
            map.chunks.furnace_mut(furnace);
        }

        app.add_systems(Update, broadcast_world_state);
        app.update();

        let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
        assert_eq!(map.dirty_chunks, HashSet::from([IVec3::new(2, 0, 0)]));
        assert!(map.chunks.take_changed_furnaces().is_empty());
    }

    #[test]
    fn a_broadcast_without_clients_empties_the_change_log() {
        let mut app = App::new();
        app.insert_resource(RenetServer::new(shared::get_shared_renet_config()))
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                chunks: row_of_chunks(1),
                ..default()
            });
        app.world_mut()
            .resource_mut::<ServerWorldMap>()
            .chunks
            .set_block(IVec3::new(1, 2, 3), stone());

        app.add_systems(Update, broadcast_world_state);
        app.update();

        let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
        assert!(map.chunks.take_changed_blocks().is_empty());
    }

    #[test]
    fn a_client_ends_with_the_true_blocks_whatever_the_interleaving() {
        // The client receives the chunk at the first broadcast; the block changes before,
        // during, or after it, for every broadcast index.
        for change_at in 0..4 {
            let mut chunks = row_of_chunks(1);
            let active = active_row(1);
            let mut sent = HashSet::new();
            let mut client = ChunkMap::default();
            let pos = IVec3::new(2, 3, 4);

            for broadcast in 0..4 {
                if broadcast == change_at {
                    chunks.set_block(pos, stone());
                }
                let changed = chunks.take_changed_blocks();
                // the chunk is only sent at the second broadcast: it is not active before
                let active_now: &[IVec3] = if broadcast >= 1 { &active } else { &[] };
                deliver(
                    &mut client,
                    client_world_messages(&chunks, &changed, active_now.iter().copied(), &mut sent),
                );
                if broadcast >= 1 {
                    assert_eq!(
                        client.get_block(pos),
                        chunks.get_block(pos),
                        "change at {change_at}, after broadcast {broadcast}"
                    );
                }
            }
        }
    }

    /// Loaded chunks at x in `min..=max`, on the line y = z = 0.
    fn chunks_between(min: i32, max: i32) -> ChunkMap {
        ChunkMap::with_loaded_region(
            IVec3::new(min * CHUNK_SIZE, 0, 0),
            IVec3::new((max + 1) * CHUNK_SIZE - 1, 0, 0),
        )
    }

    /// The chunks of each message of `payloads`.
    fn decoded_updates(payloads: &[Vec<u8>]) -> Vec<WorldUpdate> {
        payloads
            .iter()
            .map(
                |payload| match shared::payload_to_game_message(payload).unwrap() {
                    ServerToClientMessage::WorldUpdate(update) => update,
                    other => panic!("not a world update: {other:?}"),
                },
            )
            .collect()
    }

    #[test]
    fn new_chunks_are_split_into_messages_nearest_first() {
        let mut varied = Chunk::new();
        varied.set(IVec3::ONE, stone());
        let new_map: NewChunks<'_> = (0..70).map(|x| (IVec3::new(x, 0, 0), &varied)).collect();

        let reach = ChunkReach::new(IVec3::ZERO, 70, &Default::default());
        let updates = decoded_updates(&encode_world_updates(new_map, &reach, (3, 1), 4));
        let sizes: Vec<usize> = updates.iter().map(|u| u.new_map.len()).collect();
        assert_eq!(
            sizes,
            [
                CHUNKS_PER_MESSAGE,
                CHUNKS_PER_MESSAGE,
                70 - 2 * CHUNKS_PER_MESSAGE
            ]
        );
        assert_eq!(xs(updates[0].new_map.keys()), (0..32).collect::<Vec<_>>());
        assert!(updates.iter().all(|u| u.mobs.is_empty()));
        assert!(updates.iter().all(|u| (u.tick, u.time) == (3, 4)));
        assert!(updates
            .iter()
            .flat_map(|u| u.new_map.values())
            .all(|chunk| *chunk == varied));
    }

    #[test]
    fn chunks_of_one_kind_of_cell_weigh_an_eighth_of_a_message_slot() {
        let air = Chunk::new();
        let mut varied = Chunk::new();
        varied.set(IVec3::ONE, stone());
        // Those beyond its render distance come after, nearest first too
        let reach = ChunkReach::new(IVec3::ZERO, 70, &Default::default());

        // A whole broadcast of them in two messages
        let new_map: NewChunks<'_> = (0..MAX_UNIFORM_CHUNKS_PER_BROADCAST as i32)
            .map(|x| (IVec3::new(x, 0, 0), &air))
            .collect();
        let updates = decoded_updates(&encode_world_updates(new_map, &reach, (0, 0), 0));
        let sizes: Vec<usize> = updates.iter().map(|u| u.new_map.len()).collect();
        assert_eq!(sizes, [256, 256]);
        assert_eq!(xs(updates[0].new_map.keys()), (0..256).collect::<Vec<_>>());

        // In order, mixed: 16 of varied cells and 128 of air fill one
        let new_map: NewChunks<'_> = (0..300)
            .map(|x| (IVec3::new(x, 0, 0), if x % 9 == 0 { &varied } else { &air }))
            .collect();
        let updates = decoded_updates(&encode_world_updates(new_map, &reach, (0, 0), 0));
        let weights: Vec<usize> = updates
            .iter()
            .map(|u| u.new_map.values().map(message_weight).sum())
            .collect();
        assert!(weights.iter().all(|&w| w <= 256), "{weights:?}");
        assert!(weights[..weights.len() - 1].iter().all(|&w| w > 256 - 8));
        let order: Vec<i32> = updates.iter().flat_map(|u| xs(u.new_map.keys())).collect();
        assert_eq!(order, (0..300).collect::<Vec<_>>());
        for update in &updates {
            for (pos, chunk) in &update.new_map {
                assert_eq!(chunk.uniform().is_none(), pos.x % 9 == 0, "{pos}");
            }
        }
    }

    /// The ids of the mobs `news` tells of (whole or their motion), of those it takes out of
    /// view, and of those it removes from the world.
    fn told(news: &MobNews) -> (Vec<MobId>, Vec<MobId>, Vec<MobId>) {
        let mut sent: Vec<MobId> = news.states.iter().chain(&news.motions).copied().collect();
        let (mut out, mut removed) = (news.out_of_view.clone(), news.removed.clone());
        sent.sort();
        out.sort();
        removed.sort();
        (sent, out, removed)
    }

    /// A sheep `chunks` chunks along x from the centre of the chunk at the origin, and `below`
    /// chunks below it.
    fn sheep(chunks: f32, below: i32) -> ServerMob {
        let half = CHUNK_SIZE as f32 / 2.0;
        let at = Vec3::new(half + chunks * CHUNK_SIZE as f32, half, half)
            - Vec3::Y * (below * CHUNK_SIZE) as f32;
        ServerMob::new(shared::world::MobKind::Sheep, at)
    }

    /// What a client of a player in the chunk at the origin, of render distance `distance`, is
    /// told of `mobs`, `changed` this tick, given the mobs it holds, `sent`.
    fn mobs_told(
        distance: i32,
        portals: &Portals,
        mobs: &HashMap<MobId, ServerMob>,
        changed: &[MobId],
        sent: &mut HashMap<MobId, SentMob>,
    ) -> (Vec<MobId>, Vec<MobId>, Vec<MobId>) {
        told(&news_of(distance, portals, mobs, changed, &[], sent))
    }

    /// `mob_news` for a client of a player in the chunk at the origin, of render distance
    /// `distance`, the mobs of `changed` changed this tick and those of `rested` the last.
    fn news_of(
        distance: i32,
        portals: &Portals,
        mobs: &HashMap<MobId, ServerMob>,
        changed: &[MobId],
        rested: &[MobId],
        sent: &mut HashMap<MobId, SentMob>,
    ) -> MobNews {
        let changed = changed.iter().copied().collect();
        let rested = rested.iter().copied().collect();
        let reach = ChunkReach::new(IVec3::ZERO, distance, portals);
        let changes = MobChanges {
            changed: &changed,
            rested: &rested,
            looks: &mut HashMap::new(),
        };
        mob_news(&reach, mobs, &MobColumns::of(mobs), changes, sent)
    }

    #[test]
    fn a_giant_beyond_the_view_of_the_mobs_is_sent_as_far_as_the_render_distance_and_its_size() {
        use shared::world::MobKind;
        let distance = MOB_VIEW_DISTANCE * 2;
        let size = 2.0 * CHUNK_SIZE as f32;
        let giant = |chunks: f32, below: i32| {
            let at = sheep(chunks, below).position;
            ServerMob::new_giant(MobKind::Titan, at, size)
        };
        // past the view of the mobs, within the render distance and its size
        let far = distance as f32 + 1.0;
        let out = distance as f32 + size / CHUNK_SIZE as f32 + MOB_VIEW_MARGIN as f32 + 1.0;
        let mobs = HashMap::from([
            (1, sheep(far, 0)),
            (2, giant(far, 0)),
            // far below, as in a shaft: at any height
            (3, giant(far, 2 * distance)),
            (4, giant(out, 0)),
        ]);
        let mut sent = HashMap::new();
        let told = mobs_told(distance, &Portals::default(), &mobs, &[], &mut sent);
        assert_eq!(told, (vec![2, 3], vec![], vec![]));
        // it walks away out of it, and is taken back
        let mobs = HashMap::from([(2, giant(out, 0)), (3, giant(far, 0))]);
        let told = mobs_told(distance, &Portals::default(), &mobs, &[2, 3], &mut sent);
        assert_eq!(told, (vec![3], vec![2], vec![]));
    }

    #[test]
    fn a_mob_is_sent_when_it_comes_within_view_or_changes_and_taken_back_when_it_leaves() {
        let edge = RENDER_DISTANCE as f32;
        let mut mobs = HashMap::from([(1, sheep(0.3, 0)), (2, sheep(edge + 0.3, 0))]);
        let mut sent = HashMap::new();
        let portals = Portals::default();
        let told = |mobs: &_, changed: &[MobId], sent: &mut _| {
            mobs_told(RENDER_DISTANCE, &portals, mobs, changed, sent)
        };

        // the near one is sent, once, then again only when it changes
        assert_eq!(told(&mobs, &[1, 2], &mut sent), (vec![1], vec![], vec![]));
        assert_eq!(told(&mobs, &[], &mut sent), (vec![], vec![], vec![]));
        assert_eq!(told(&mobs, &[1], &mut sent), (vec![1], vec![], vec![]));
        // the far one comes within view, the near one leaves it
        mobs.insert(1, sheep(edge + MOB_VIEW_MARGIN as f32 + 0.1, 0));
        mobs.insert(2, sheep(0.1, 0));
        assert_eq!(told(&mobs, &[1, 2], &mut sent), (vec![2], vec![1], vec![]));
        // a mob gone from the world is removed
        mobs.remove(&2);
        assert_eq!(told(&mobs, &[], &mut sent), (vec![], vec![], vec![2]));
        assert!(sent.is_empty());
    }

    #[test]
    fn a_mob_killed_is_told_slain_and_one_gone_otherwise_removed() {
        let mut mobs = HashMap::from([(1, sheep(0.3, 0)), (2, sheep(0.6, 0))]);
        let mut sent = HashMap::new();
        let portals = Portals::default();
        news_of(RENDER_DISTANCE, &portals, &mobs, &[1, 2], &[], &mut sent);
        mobs.clear();
        let news = news_of(RENDER_DISTANCE, &portals, &mobs, &[], &[], &mut sent);
        let mut messages = mob_messages(news, &mobs, (&HashSet::from([1]), &HashMap::new()), 7);
        messages.sort_by_key(|message| format!("{message:?}"));
        assert!(matches!(
            messages[..],
            [
                ServerToClientMessage::MobRemoved(2, None),
                ServerToClientMessage::MobSlain(1)
            ]
        ));
    }

    #[test]
    fn mobs_are_sent_within_the_mob_view_distance_whatever_a_larger_render_distance() {
        let view = MOB_VIEW_DISTANCE as f32;
        let mobs = HashMap::from([
            (1, sheep(view - 0.5, 0)),
            (2, sheep(view + 0.5, 0)),
            (3, sheep(20.0, 0)),
        ]);
        let told = |distance| {
            let mut sent = HashMap::new();
            mobs_told(distance, &Portals::default(), &mobs, &[], &mut sent).0
        };
        assert_eq!(told(32), [1]);
        assert_eq!(told(64), [1]);
        // a smaller render distance is the view: no mob is drawn over chunks the client lacks
        let near = HashMap::from([(1, sheep(5.5, 0)), (2, sheep(6.5, 0))]);
        let mut sent = HashMap::new();
        assert_eq!(
            mobs_told(6, &Portals::default(), &near, &[], &mut sent).0,
            [1]
        );
    }

    #[test]
    fn the_mob_view_reaches_as_deep_as_the_chunks_of_the_client() {
        let view = MOB_VIEW_DISTANCE as f32;
        let vertical = vertical_render_distance(32);
        // Near the edge and deep down: farther than the view in three dimensions, still sent
        let mobs = HashMap::from([
            (1, sheep(view - 1.0, vertical)),
            (2, sheep(0.0, vertical + 1)),
        ]);
        let mut sent = HashMap::new();
        assert_eq!(
            mobs_told(32, &Portals::default(), &mobs, &[], &mut sent).0,
            [1]
        );
    }

    #[test]
    fn a_mob_on_the_border_of_the_view_is_taken_back_only_beyond_the_margin() {
        let view = MOB_VIEW_DISTANCE as f32;
        let margin = MOB_VIEW_MARGIN as f32;
        let mut mobs = HashMap::from([(1, sheep(view - 0.1, 0))]);
        let mut sent = HashMap::new();
        let portals = Portals::default();
        let mut walk = |chunks: f32, sent: &mut _| {
            mobs.insert(1, sheep(chunks, 0));
            mobs_told(32, &portals, &mobs, &[1], sent)
        };
        assert_eq!(walk(view - 0.1, &mut sent), (vec![1], vec![], vec![]));
        // Out of the view but within the margin: still held, still told
        assert_eq!(walk(view + 0.1, &mut sent), (vec![1], vec![], vec![]));
        assert_eq!(
            walk(view + margin - 0.1, &mut sent),
            (vec![1], vec![], vec![])
        );
        assert_eq!(
            walk(view + margin + 0.1, &mut sent),
            (vec![], vec![1], vec![])
        );
        // Back within the margin, it is not sent again until it is within the view
        assert_eq!(walk(view + 0.1, &mut sent), (vec![], vec![], vec![]));
        assert_eq!(walk(view - 0.1, &mut sent), (vec![1], vec![], vec![]));
    }

    #[test]
    fn a_mob_by_the_far_twin_of_a_portal_within_reach_is_sent_and_removed_once_it_closes() {
        let mut chunks = ChunkMap::default();
        open_pair(&mut chunks, 1);
        let by_twin = (FAR_TWIN * CHUNK_SIZE).as_vec3() + Vec3::new(4.5, 5.0, 9.0);
        let mobs = HashMap::from([(
            1,
            shared::world::ServerMob::new(shared::world::MobKind::Sheep, by_twin),
        )]);
        let mut sent = HashMap::new();
        let told = |chunks: &ChunkMap, sent: &mut _| {
            mobs_told(RENDER_DISTANCE, chunks.portals(), &mobs, &[], sent)
        };
        assert_eq!(told(&chunks, &mut sent), (vec![1], vec![], vec![]));
        assert_eq!(told(&chunks, &mut sent), (vec![], vec![], vec![]));
        chunks.portals_mut().remove(1, PortalColor::Orange);
        assert_eq!(told(&chunks, &mut sent), (vec![], vec![1], vec![]));
    }

    #[test]
    fn the_mobs_by_a_twin_are_sent_within_its_view_radius_at_a_large_render_distance() {
        // A portal beyond the approach: its twin, 40 chunks off, shows its view radius
        let mut chunks = ChunkMap::default();
        open_pair(&mut chunks, PORTAL_APPROACH_RADIUS + 1);
        let twin = FAR_TWIN.x as f32;
        let radius = PORTAL_VIEW_RADIUS as f32;
        let mobs = HashMap::from([
            (1, sheep(twin + radius - 0.5, 0)),
            (2, sheep(twin + radius + 2.0, 0)),
        ]);
        let mut sent = HashMap::new();
        assert_eq!(
            mobs_told(32, chunks.portals(), &mobs, &[], &mut sent).0,
            [1]
        );
        // Approached, a twin's area is the player's render distance, but its mobs stay within
        // the mob view distance of it
        let reach = ChunkReach::new(IVec3::ZERO, 64, chunks.portals()).approaching(8);
        assert!(reach
            .areas()
            .iter()
            .any(|area| area.radius > PORTAL_VIEW_RADIUS));
        assert!(MobView::of(&reach)
            .twins
            .iter()
            .all(|area| area.radius <= MOB_VIEW_DISTANCE));
    }

    /// Mobs scattered over 50 chunks around the origin and up and down, a few hundred of them
    /// by `FAR_TWIN`, moved by `shift` blocks along x.
    fn scattered(shift: f32) -> HashMap<MobId, ServerMob> {
        let count = 4000;
        (0..count)
            .map(|id| {
                let angle = id as f32 * 2.399;
                let radius = (id as f32 / count as f32).sqrt() * 50.0 * CHUNK_SIZE as f32;
                let y = ((id % 13) as f32 - 6.0) * 20.0;
                let mut at = Vec3::new(angle.cos() * radius, y, angle.sin() * radius);
                if id % 10 == 0 {
                    at = at / 10.0 + (FAR_TWIN * CHUNK_SIZE).as_vec3();
                }
                at.x += shift;
                (id, ServerMob::new(shared::world::MobKind::Sheep, at))
            })
            .collect()
    }

    #[test]
    fn the_mobs_by_columns_are_those_of_a_look_at_every_mob() {
        let mut chunks = ChunkMap::default();
        open_pair(&mut chunks, 1);
        for distance in [2, 8, 32] {
            let reach = ChunkReach::new(IVec3::ZERO, distance, chunks.portals());
            let view = MobView::of(&reach);
            let mut sent = HashMap::new();
            for shift in [0.0, 37.0, 140.0, -300.0] {
                let mobs = scattered(shift);
                // enough ticks for every newcomer
                for _ in 0..20 {
                    news_of(distance, chunks.portals(), &mobs, &[], &[], &mut sent);
                }
                let within = mobs
                    .iter()
                    .filter(|(_, mob)| view.holds(mob.position, 0))
                    .count();
                assert!(within > 0, "{distance} {shift}");
                for (id, mob) in &mobs {
                    let held = sent.contains_key(id);
                    if view.holds(mob.position, 0) {
                        assert!(held, "{distance} {shift}: {id} in view");
                    } else if !view.holds(mob.position, MOB_VIEW_MARGIN) {
                        assert!(!held, "{distance} {shift}: {id} out of view");
                    }
                }
            }
        }
    }

    #[test]
    fn a_mob_that_only_moved_is_sent_its_motion_and_one_whose_look_changed_its_state() {
        let mut mobs = HashMap::from([(1, sheep(0.3, 0))]);
        let mut sent = HashMap::new();
        let portals = Portals::default();
        let mut news = |mobs: &HashMap<MobId, ServerMob>, changed: &[MobId], rested: &[MobId]| {
            let news = news_of(RENDER_DISTANCE, &portals, mobs, changed, rested, &mut sent);
            (news.states, news.motions)
        };
        assert_eq!(news(&mobs, &[], &[]), (vec![1], vec![]));
        // it walks, turns, falls, its action counts down, it grows: its motion only
        let sheep = mobs.get_mut(&1).unwrap();
        sheep.position += Vec3::new(0.2, -0.1, 0.0);
        sheep.rotation = Quat::from_rotation_y(1.0);
        sheep.velocity = Vec3::X;
        sheep.on_ground = true;
        sheep.action_ticks = 7;
        sheep.target = MobTarget::Position(Vec3::ONE);
        assert_eq!(news(&mobs, &[1], &[]), (vec![], vec![1]));
        // it stopped changing: its last motion once more, then nothing
        assert_eq!(news(&mobs, &[], &[1]), (vec![], vec![1]));
        assert_eq!(news(&mobs, &[], &[]), (vec![], vec![]));
        // hurt, sheared, grazing: what the client draws changed, its whole state
        for change in [
            (|mob: &mut ServerMob| mob.damage += 1) as fn(&mut ServerMob),
            |mob| mob.sheared = true,
            |mob| mob.action = MobAction::Graze,
            |mob| mob.leash = Some(shared::world::Leash::Post(IVec3::ONE)),
            |mob| mob.owner = Some("Ann".into()),
            |mob| mob.in_love = 600,
        ] {
            change(mobs.get_mut(&1).unwrap());
            assert_eq!(news(&mobs, &[1], &[]), (vec![1], vec![]));
            assert_eq!(news(&mobs, &[1], &[]), (vec![], vec![1]));
        }
        // its love counting down is no change, its end is
        mobs.get_mut(&1).unwrap().in_love = 1;
        assert_eq!(news(&mobs, &[1], &[]), (vec![], vec![1]));
        mobs.get_mut(&1).unwrap().in_love = 0;
        assert_eq!(news(&mobs, &[1], &[]), (vec![1], vec![]));
    }

    #[test]
    fn the_chest_of_a_donkey_is_sent_empty_and_its_contents_are_no_change() {
        let mut donkey = ServerMob::new(shared::world::MobKind::Donkey, Vec3::ZERO);
        donkey.pack = Some(Box::default());
        let empty = look_of(&donkey);
        let stack = diamonds(3);
        donkey.pack.as_mut().unwrap().slots[0] = Some(stack);
        assert_eq!(look_of(&donkey), empty);
        assert_eq!(wire_mob(&donkey).pack.as_deref(), Some(&Default::default()));
        donkey.pack = None;
        assert_ne!(look_of(&donkey), empty);
    }

    #[test]
    fn many_moving_mobs_are_sent_in_a_few_messages_of_one_packet_each() {
        let count = 100;
        let mut mobs: HashMap<MobId, ServerMob> = (0..count)
            .map(|id| (id, sheep(id as f32 / count as f32, 0)))
            .collect();
        let ids: Vec<MobId> = mobs.keys().copied().collect();
        let mut sent = HashMap::new();
        news_of(
            RENDER_DISTANCE,
            &Portals::default(),
            &mobs,
            &[],
            &[],
            &mut sent,
        );
        for mob in mobs.values_mut() {
            mob.position.y += 0.3;
        }
        let news = news_of(
            RENDER_DISTANCE,
            &Portals::default(),
            &mobs,
            &ids,
            &[],
            &mut sent,
        );
        let messages = mob_messages(news, &mobs, (&HashSet::new(), &HashMap::new()), 42);
        let batches: Vec<&MobMotions> = messages
            .iter()
            .map(|message| match message {
                ServerToClientMessage::MobMotions(motions) => motions,
                other => panic!("not a motion: {other:?}"),
            })
            .collect();
        assert_eq!(
            batches.len(),
            (count as usize).div_ceil(MOTIONS_PER_MESSAGE)
        );
        let mut told: Vec<MobId> = Vec::new();
        for batch in &batches {
            assert_eq!(batch.tick, 42);
            for (id, position, _) in batch.iter() {
                assert!(position.distance(mobs[&id].position) < 0.01);
                told.push(id);
            }
            let message = ServerToClientMessage::MobMotions((*batch).clone());
            assert!(shared::game_message_to_payload(message).len() <= 1200);
        }
        told.sort();
        assert_eq!(told, (0..count).collect::<Vec<_>>());
    }

    #[test]
    fn mobs_come_into_view_by_hundreds_a_tick_the_nearest_first() {
        let count = 3 * MAX_NEW_MOBS_PER_TICK as u128 + 10;
        let mobs: HashMap<MobId, ServerMob> = (0..count)
            .map(|id| (id, sheep(id as f32 / count as f32 * 10.0, 0)))
            .collect();
        let mut sent = HashMap::new();
        let mut ticks = 0;
        let mut told = Vec::new();
        while told.len() < count as usize {
            let news = news_of(32, &Portals::default(), &mobs, &[], &[], &mut sent);
            assert!(news.states.len() <= MAX_NEW_MOBS_PER_TICK);
            let messages = mob_messages(news, &mobs, (&HashSet::new(), &HashMap::new()), ticks);
            for message in &messages {
                let ServerToClientMessage::MobStates(states) = message else {
                    panic!("not states: {message:?}");
                };
                assert!(states.mobs.len() <= STATES_PER_MESSAGE);
                told.extend(states.mobs.iter().map(|update| update.id));
            }
            ticks += 1;
        }
        assert_eq!(ticks, 4);
        // the ids grow with the distance
        assert!(told[..MAX_NEW_MOBS_PER_TICK]
            .iter()
            .all(|&id| id < MAX_NEW_MOBS_PER_TICK as u128));
    }

    #[test]
    fn a_client_joining_by_thousands_of_mobs_gets_them_all_and_stays_connected() {
        let count = 3000u128;
        // donkeys carrying full chests, within 11 chunks
        let stack = diamonds(64);
        let mobs: HashMap<MobId, ServerMob> = (0..count)
            .map(|id| {
                let angle = id as f32 * 2.399;
                let radius = (id as f32 / count as f32).sqrt() * 11.0 * CHUNK_SIZE as f32;
                let at = Vec3::new(angle.cos() * radius, 10.0, angle.sin() * radius);
                let mut donkey = ServerMob::new(shared::world::MobKind::Donkey, at);
                let mut pack = shared::world::Container::default();
                pack.slots.fill(Some(stack));
                donkey.pack = Some(Box::new(pack));
                (id << 64 | id, donkey)
            })
            .collect();
        let ids: Vec<MobId> = mobs.keys().copied().collect();
        let mut render_distances = crate::world::data::RenderDistances::default();
        render_distances.set(1, 32, 32);
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        server.add_connection(1);
        let mut client = bevy_renet::renet::RenetClient::new(shared::get_shared_renet_config());
        client.set_connected();
        let mut app = App::new();
        app.insert_resource(server)
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                players: HashMap::from([(
                    1,
                    Player::new(1, "p".into(), Vec3::new(0.5, 10.0, 0.5), default()),
                )]),
                render_distances,
                mobs: mobs.clone(),
                ..default()
            });
        app.add_systems(Update, broadcast_world_state);

        let mut held: HashSet<MobId> = HashSet::new();
        let mut moved: HashSet<MobId> = HashSet::new();
        let mut most_queued = 0;
        for tick in 0..40 {
            // from tick 20, every mob walks
            if tick >= 20 {
                let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
                for mob in map.mobs.values_mut() {
                    mob.position.x += 0.1;
                }
                map.changed_mobs.extend(ids.iter().copied());
            }
            app.world_mut().resource_mut::<ServerTime>().0 = tick;
            app.update();
            let mut server = app.world_mut().resource_mut::<RenetServer>();
            let queued = MAX_MEMORY_OF_A_CHANNEL
                - server.channel_available_memory(1, shared::STC_GAMEPLAY_CHANNEL);
            most_queued = most_queued.max(queued);
            // the server's loop turns 12 times a tick
            for _ in 0..12 {
                let step = std::time::Duration::from_millis(4);
                server.update(step);
                client.update(step);
                server.process_local_client(1, &mut client).unwrap();
            }
            assert!(client.is_connected(), "dropped on tick {tick}");
            for channel in [shared::STC_GAMEPLAY_CHANNEL, shared::STC_SNAPSHOT_CHANNEL] {
                while let Some(payload) = client.receive_message(channel) {
                    match shared::payload_to_game_message(&payload).unwrap() {
                        ServerToClientMessage::MobStates(states) => {
                            held.extend(states.mobs.iter().map(|update| update.id));
                        }
                        ServerToClientMessage::MobMotions(motions) => {
                            moved.extend(motions.iter().map(|(id, ..)| id));
                        }
                        other => panic!("unexpected {other:?}"),
                    }
                }
            }
        }
        assert_eq!(held.len(), count as usize);
        assert_eq!(moved.len(), count as usize);
        // a few ticks' worth of states at most waits on the reliable channel
        assert!(most_queued < 256 * 1024, "{most_queued} bytes queued");
    }

    fn diamonds(nb: u32) -> shared::world::ItemStack {
        let item_id = shared::world::ItemId::Diamond;
        shared::world::ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    /// `channels::MAX_MEMORY`, which renet's channels start with.
    const MAX_MEMORY_OF_A_CHANNEL: usize = 128 * 1024 * 1024;

    fn xs<'a>(chunks: impl IntoIterator<Item = &'a IVec3>) -> Vec<i32> {
        let mut xs: Vec<i32> = chunks.into_iter().map(|chunk| chunk.x).collect();
        xs.sort();
        xs
    }

    /// The render distance of the players of these tests.
    const RENDER_DISTANCE: i32 = 2;
    /// The farthest a chunk a client has may be from its player.
    const KEPT: i32 = RENDER_DISTANCE + UNLOAD_MARGIN;

    /// What the client of a player in the chunk `(x, 0, 0)` is sent when no block changed.
    fn walk_to<'a>(
        chunks: &'a ChunkMap,
        x: i32,
        sent: &mut SentChunks,
    ) -> (Vec<IVec3>, NewChunks<'a>) {
        let reach = ChunkReach::new(IVec3::new(x, 0, 0), RENDER_DISTANCE, chunks.portals());
        let (unloads, updates, new_chunks) = world_messages_around(chunks, &[], &reach, sent);
        assert!(updates.is_empty());
        (unloads, new_chunks)
    }

    /// Each update of a block names the copy of its chunk the client was sent, the number of
    /// the broadcast that sent it: a chunk unloaded and sent again is a later copy.
    #[test]
    fn a_block_update_names_the_copy_of_its_chunk_the_client_has() {
        let mut chunks = chunks_between(-KEPT - 2, KEPT + 8);
        let mut sent = SentChunks::default();
        let (_, first) = walk_to(&chunks, 0, &mut sent);
        assert!(first.contains_key(&IVec3::ZERO));
        assert_eq!(sent.generations[&IVec3::ZERO], 1);
        let reach = ChunkReach::new(IVec3::ZERO, RENDER_DISTANCE, chunks.portals());
        let at = IVec3::new(1, 2, 3);
        chunks.set_block(at, stone());
        let changed = chunks.take_changed_blocks();
        let (_, updates, _) = world_messages_around(&chunks, &changed, &reach, &mut sent);
        assert_eq!(
            updates,
            vec![BlockUpdate {
                position: at,
                block: Some(stone()),
                generation: Some(1),
            }]
        );

        // Away beyond the margin, then back: sent again, a later copy
        walk_to(&chunks, KEPT + 5, &mut sent);
        assert!(!sent.generations.contains_key(&IVec3::ZERO));
        let (_, again) = walk_to(&chunks, 0, &mut sent);
        assert!(again.contains_key(&IVec3::ZERO));
        let generation = sent.generations[&IVec3::ZERO];
        assert!(generation > 1, "{generation}");
        chunks.remove_block(at);
        let changed = chunks.take_changed_blocks();
        let (_, updates, _) = world_messages_around(&chunks, &changed, &reach, &mut sent);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].generation, Some(generation));
    }

    /// A loss halves the chunks a client is sent and the bytes it may have in flight, once
    /// while renet measures the same loss, again after the cooldown or when the loss grows, down
    /// to the floors; a clean link brings them back to the most in three seconds.
    #[test]
    fn the_chunk_pace_halves_on_loss_and_grows_back_on_a_clean_link() {
        let mut pace = ChunkPace::default();
        for _ in 0..100 {
            pace.follow(0.05, 0.0);
        }
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST);
        assert_eq!(pace.in_flight_cap(), MOST_CHUNK_BYTES_IN_FLIGHT);

        pace.follow(0.05, 0.03);
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST / 2);
        assert_eq!(pace.in_flight_cap(), MOST_CHUNK_BYTES_IN_FLIGHT / 2);
        for _ in 1..PACE_CUT_COOLDOWN {
            pace.follow(0.05, 0.03);
        }
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST / 2);
        // a loss that doubles cuts at once
        pace.follow(0.05, 0.07);
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST / 4);
        // a loss that stays cuts after each cooldown, down to the floors
        for _ in 0..20 * PACE_CUT_COOLDOWN {
            pace.follow(0.05, 0.07);
        }
        assert_eq!(pace.budget(), MIN_CHUNKS_PER_BROADCAST);
        assert_eq!(pace.in_flight_cap(), MIN_CHUNK_BYTES_IN_FLIGHT);

        for _ in 0..3 * shared::TICKS_PER_SECOND {
            pace.follow(0.05, 0.0);
        }
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST);
        assert_eq!(pace.in_flight_cap(), MOST_CHUNK_BYTES_IN_FLIGHT);
    }

    /// A round trip that grew well past the shortest seen is a queue on the path: the pace is
    /// cut before anything is lost. One not measured yet (0) is no signal.
    #[test]
    fn a_round_trip_that_grows_cuts_the_chunk_pace() {
        let mut pace = ChunkPace::default();
        for _ in 0..10 {
            pace.follow(0.0, 0.0);
            pace.follow(0.04, 0.0);
            pace.follow(0.07, 0.0);
        }
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST);
        pace.follow(0.3, 0.0);
        assert_eq!(pace.budget(), MAX_CHUNKS_PER_BROADCAST / 2);
    }

    #[test]
    fn the_chunks_beyond_the_margin_are_unloaded_and_forgotten() {
        let kept = [
            IVec3::ZERO,
            IVec3::new(KEPT, 0, 0),
            IVec3::new(KEPT, KEPT, -KEPT),
        ];
        let far = [IVec3::new(KEPT + 1, 0, 0), IVec3::new(0, -KEPT - 1, 0)];
        let mut sent: HashSet<IVec3> = kept.into_iter().chain(far).collect();

        let reach = ChunkReach::new(IVec3::ZERO, RENDER_DISTANCE, &Default::default());
        let mut unloads = take_chunks_to_unload(&reach, &mut sent);

        unloads.sort_by_key(|c| (c.x, c.y, c.z));
        assert_eq!(unloads, vec![far[1], far[0]]);
        assert_eq!(sent, HashSet::from(kept));
    }

    #[test]
    fn only_the_render_distance_is_sent_and_the_margin_is_kept_but_never_sent_first() {
        let chunks = chunks_between(-KEPT - 2, KEPT + 2);
        let mut sent = SentChunks::default();

        let (unloads, new_chunks) = walk_to(&chunks, 0, &mut sent);
        assert!(unloads.is_empty());
        assert_eq!(
            xs(new_chunks.keys()),
            (-RENDER_DISTANCE..=RENDER_DISTANCE).collect::<Vec<_>>()
        );

        // one chunk east: the westmost chunk falls in the margin and stays
        let (unloads, new_chunks) = walk_to(&chunks, 1, &mut sent);
        assert!(unloads.is_empty());
        assert_eq!(xs(new_chunks.keys()), vec![RENDER_DISTANCE + 1]);

        // one more: it is now beyond the margin
        let (unloads, new_chunks) = walk_to(&chunks, 2, &mut sent);
        assert_eq!(xs(&unloads), vec![-RENDER_DISTANCE]);
        assert_eq!(xs(new_chunks.keys()), vec![RENDER_DISTANCE + 2]);
        assert!(!sent.chunks.contains(&IVec3::new(-RENDER_DISTANCE, 0, 0)));
    }

    #[test]
    fn walking_to_and_fro_across_a_border_neither_unloads_nor_sends() {
        let chunks = chunks_between(-KEPT - 2, KEPT + 2);
        let mut sent = SentChunks::default();
        walk_to(&chunks, 0, &mut sent);
        walk_to(&chunks, 1, &mut sent);

        for x in [0, 1, 0, 1, 0] {
            let (unloads, new_chunks) = walk_to(&chunks, x, &mut sent);
            assert!(unloads.is_empty() && new_chunks.is_empty(), "at {x}");
        }
    }

    #[test]
    fn an_unloaded_chunk_is_sent_again_when_the_player_comes_back() {
        let chunks = chunks_between(-KEPT - 2, KEPT + 2);
        let west = IVec3::new(-RENDER_DISTANCE, 0, 0);
        let mut sent = SentChunks::default();
        walk_to(&chunks, 0, &mut sent);

        let (unloads, _) = walk_to(&chunks, UNLOAD_MARGIN + 1, &mut sent);
        assert_eq!(unloads, vec![west]);

        let (unloads, new_chunks) = walk_to(&chunks, 0, &mut sent);
        assert!(new_chunks.contains_key(&west));
        // the chunks the walk east brought are in the margin again, or beyond it
        assert!(unloads.iter().all(|c| c.x > KEPT));
    }

    #[test]
    fn a_client_holding_its_render_distance_is_only_sent_updates_until_its_player_moves() {
        // Every chunk within 1 of the origin but one, which is generated later
        let missing = IVec3::new(1, 1, 1);
        let mut chunks = ChunkMap::default();
        for x in -2..=2 {
            for y in -2..=2 {
                for z in -2..=2 {
                    if IVec3::new(x, y, z) != missing {
                        chunks.insert_chunk(IVec3::new(x, y, z), Chunk::new());
                    }
                }
            }
        }
        let mut sent = SentChunks::default();
        // The positions of the new chunks
        let mut around = |chunks: &ChunkMap, changed: &[IVec3], player_chunk| {
            let reach = ChunkReach::new(player_chunk, 1, chunks.portals());
            let (unloads, updates, new_chunks) =
                world_messages_around(chunks, changed, &reach, &mut sent);
            (unloads, updates, new_chunks.into_keys().collect::<Vec<_>>())
        };

        assert_eq!(around(&chunks, &[], IVec3::ZERO).2.len(), 26);
        chunks.insert_chunk(missing, Chunk::new());
        let (_, _, new_chunks) = around(&chunks, &[], IVec3::ZERO);
        assert_eq!(new_chunks, vec![missing]);

        // Complete: a change still comes as an update
        let pos = IVec3::new(3, 2, 1);
        chunks.set_block(pos, stone());
        let changed = chunks.take_changed_blocks();
        let (unloads, updates, new_chunks) = around(&chunks, &changed, IVec3::ZERO);
        assert!(unloads.is_empty() && new_chunks.is_empty());
        assert_eq!(updates.len(), 1);

        // Another chunk: the chunks a step further are sent
        let (_, _, new_chunks) = around(&chunks, &[], IVec3::NEG_X);
        assert_eq!(new_chunks.len(), 9);
    }

    #[test]
    fn a_walking_client_holds_what_the_server_thinks_and_no_update_misses_its_chunk() {
        let mut chunks = chunks_between(-KEPT - 4, KEPT + 4);
        let mut sent = SentChunks::default();
        let mut client = ChunkMap::default();

        for (step, x) in [0, 1, 2, 3, 2, 1, 0, -1, -2, -1, 0].into_iter().enumerate() {
            // a block changes in every chunk of the row, those about to be unloaded included
            for chunk_x in -KEPT - 4..=KEPT + 4 {
                let pos = IVec3::new(chunk_x * CHUNK_SIZE + step as i32 % CHUNK_SIZE, 0, 0);
                chunks.set_block(pos, stone());
            }
            let changed = chunks.take_changed_blocks();
            let reach = ChunkReach::new(IVec3::new(x, 0, 0), RENDER_DISTANCE, chunks.portals());
            let (unloads, updates, new_chunks) =
                world_messages_around(&chunks, &changed, &reach, &mut sent);

            // the updates, then the unloads and the chunks, as a world tick sends them
            for update in &updates {
                let chunk = global_block_to_chunk_pos(&update.position);
                assert!(client.is_chunk_loaded(chunk), "step {step}: {chunk}");
            }
            deliver(&mut client, (updates, NewChunks::new()));
            for chunk in unloads {
                assert!(client.remove_chunk(chunk).is_some(), "step {step}: {chunk}");
            }
            deliver(&mut client, (Vec::new(), new_chunks));

            let held: HashSet<IVec3> = client.chunk_positions().collect();
            assert_eq!(held, sent.chunks, "step {step}");
            for chunk in &held {
                assert_eq!(client.chunk(*chunk), chunks.chunk(*chunk), "step {step}");
                assert!(chunk_distance(*chunk, IVec3::new(x, 0, 0)) <= KEPT);
            }
        }
    }

    #[test]
    fn a_lowered_render_distance_unloads_and_a_raised_one_sends_more() {
        let chunks = chunks_between(-6, 6);
        let mut sent = SentChunks::default();
        let around = |distance, sent: &mut SentChunks| {
            let reach = ChunkReach::new(IVec3::ZERO, distance, chunks.portals());
            let (unloads, _, new_chunks) = world_messages_around(&chunks, &[], &reach, sent);
            (xs(&unloads), xs(new_chunks.keys()))
        };
        around(4, &mut sent);

        // down to 1: the margin keeps the chunks at 2
        let (unloads, new_chunks) = around(1, &mut sent);
        assert_eq!(unloads, vec![-4, -3, 3, 4]);
        assert!(new_chunks.is_empty());

        // up to 3: the chunks at 2 are still there, those at 3 come again
        let (unloads, new_chunks) = around(3, &mut sent);
        assert!(unloads.is_empty());
        assert_eq!(new_chunks, vec![-3, 3]);
    }

    /// The messages of the chunk channel the server queued for `client`.
    fn received_world_messages(
        server: &mut RenetServer,
        client: ClientId,
    ) -> Vec<ServerToClientMessage> {
        let mut connection = bevy_renet::renet::RenetClient::new(shared::get_shared_renet_config());
        for packet in server.get_packets_to_send(client).unwrap() {
            connection.process_packet(&packet);
        }
        std::iter::from_fn(|| connection.receive_message(shared::STC_CHUNK_DATA_CHANNEL))
            .map(|payload| shared::payload_to_game_message(&payload).unwrap())
            .collect()
    }

    #[test]
    fn each_client_is_sent_the_chunks_within_its_own_render_distance_of_its_own_player() {
        let far = 10;
        // client: (chunk of its player, render distance)
        let clients = [(1, (0, 2)), (2, (far, 1))];
        let mut players = HashMap::new();
        let mut render_distances = crate::world::data::RenderDistances::default();
        for (id, (chunk_x, distance)) in clients {
            render_distances.set(id, distance, 6);
            let position = Vec3::new((chunk_x * CHUNK_SIZE) as f32 + 0.5, 0.5, 0.5);
            players.insert(
                id,
                Player::new(id, "p".into(), position, Transform::default()),
            );
        }
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        server.add_connection(1);
        server.add_connection(2);
        let mut app = App::new();
        app.insert_resource(server)
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                chunks: chunks_between(-KEPT, far + KEPT),
                players,
                render_distances,
                ..default()
            });

        app.add_systems(Update, broadcast_world_state);
        app.update();

        let mut server = app.world_mut().resource_mut::<RenetServer>();
        for (client, (center, distance)) in clients {
            let chunks: Vec<IVec3> = received_world_messages(&mut server, client)
                .into_iter()
                .flat_map(|message| match message {
                    ServerToClientMessage::WorldUpdate(update) => {
                        update.new_map.into_keys().collect::<Vec<_>>()
                    }
                    other => panic!("client {client}: unexpected {other:?}"),
                })
                .collect();
            let distance = distance as i32;
            let expected: Vec<i32> = (center - distance..=center + distance).collect();
            assert_eq!(xs(&chunks), expected, "client {client}");
        }
    }

    /// Where the portal pair of the tests opens: the blue portal onto the chunk `(x, 0, 0)`, the
    /// orange one onto `FAR_TWIN`.
    fn open_pair(chunks: &mut ChunkMap, x: i32) {
        for (color, chunk) in [
            (PortalColor::Blue, IVec3::new(x, 0, 0)),
            (PortalColor::Orange, FAR_TWIN),
        ] {
            chunks.portals_mut().insert(Portal {
                owner: 1,
                color,
                anchor: chunk * CHUNK_SIZE + IVec3::new(4, 4, 4),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }
    }

    /// The chunk the orange portal of the tests opens onto, far from the players.
    const FAR_TWIN: IVec3 = IVec3::new(40, 0, 0);

    /// The chunks along x around `FAR_TWIN`, which the blue portal shows.
    fn around_twin() -> Vec<i32> {
        (FAR_TWIN.x - PORTAL_VIEW_RADIUS..=FAR_TWIN.x + PORTAL_VIEW_RADIUS).collect()
    }

    /// The x of the chunks of `chunks` around `FAR_TWIN`, sorted.
    fn far_xs<'a>(chunks: impl IntoIterator<Item = &'a IVec3>) -> Vec<i32> {
        xs(chunks.into_iter().filter(|chunk| chunk.x > KEPT + 1))
    }

    #[test]
    fn a_far_twins_chunks_are_sent_once_its_portal_is_within_reach_and_unloaded_after() {
        let mut chunks = chunks_between(-KEPT - 2, FAR_TWIN.x + PORTAL_VIEW_RADIUS + 2);
        // The blue portal opens onto the chunk at 4, two chunks beyond the render distance
        open_pair(&mut chunks, RENDER_DISTANCE + 2);
        let mut sent = SentChunks::default();

        let (_, new_chunks) = walk_to(&chunks, 0, &mut sent);
        assert!(far_xs(new_chunks.keys()).is_empty());

        // Within the render distance: what it shows is sent, past the player's own chunks
        let (unloads, new_chunks) = walk_to(&chunks, 2, &mut sent);
        assert!(far_xs(&unloads).is_empty());
        assert_eq!(far_xs(new_chunks.keys()), around_twin());

        // Within the margin: kept, nothing sent again
        let (unloads, new_chunks) = walk_to(&chunks, 1, &mut sent);
        assert!(far_xs(&unloads).is_empty() && far_xs(new_chunks.keys()).is_empty());

        // Beyond it: unloaded
        let (unloads, _) = walk_to(&chunks, 0, &mut sent);
        assert_eq!(far_xs(&unloads), around_twin());
        assert!(far_xs(&sent.chunks).is_empty());
    }

    /// A pair opened far from the player, by another player say, is no part of its reach: its
    /// chunks are not walked again, nor the list of those around the twins it sees made anew.
    #[test]
    fn a_pair_opened_far_off_leaves_what_a_client_holds_unwalked() {
        let mut chunks = chunks_between(-KEPT - 2, FAR_TWIN.x + PORTAL_VIEW_RADIUS + 2);
        open_pair(&mut chunks, 1);
        let mut sent = SentChunks::default();
        walk_to(&chunks, 0, &mut sent);
        let (then, ..) = sent.progress.clone().unwrap();
        let (_, list, _) = sent.portal_progress.clone().unwrap();
        // Another player's pair, 10 000 blocks away
        for (color, x) in [(PortalColor::Blue, 600), (PortalColor::Orange, 640)] {
            chunks.portals_mut().insert(Portal {
                owner: 2,
                color,
                anchor: IVec3::new(x, 0, 0) * CHUNK_SIZE + IVec3::new(4, 4, 4),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }
        let (unloads, new_chunks) = walk_to(&chunks, 0, &mut sent);
        assert!(unloads.is_empty() && new_chunks.is_empty());
        assert_eq!(sent.progress.as_ref().unwrap().0, then);
        let (now, kept, _) = sent.portal_progress.as_ref().unwrap();
        assert_eq!(*now, then);
        assert!(Arc::ptr_eq(kept, &list), "the list was made anew");
    }

    #[test]
    fn a_portal_that_closes_unloads_the_chunks_around_its_twin() {
        let mut chunks = chunks_between(-KEPT - 2, FAR_TWIN.x + PORTAL_VIEW_RADIUS + 2);
        open_pair(&mut chunks, 1);
        let mut sent = SentChunks::default();
        let (_, new_chunks) = walk_to(&chunks, 0, &mut sent);
        assert_eq!(far_xs(new_chunks.keys()), around_twin());

        chunks.portals_mut().remove(1, PortalColor::Orange);
        let (unloads, new_chunks) = walk_to(&chunks, 0, &mut sent);
        assert_eq!(far_xs(&unloads), around_twin());
        assert!(new_chunks.is_empty());
    }

    #[test]
    fn the_chunks_around_a_twin_take_at_most_a_quarter_of_a_broadcast_and_come_after_the_own() {
        // Every chunk within 6 of the origin and within the view radius of the twin, each with a
        // block: far more than a broadcast
        let distance = 6;
        let mut chunks = ChunkMap::default();
        let cube = |center: IVec3, radius: i32| {
            (-radius..=radius).flat_map(move |x| {
                (-radius..=radius).flat_map(move |y| {
                    (-radius..=radius).map(move |z| center + IVec3::new(x, y, z))
                })
            })
        };
        for chunk in cube(IVec3::ZERO, distance).chain(cube(FAR_TWIN, PORTAL_VIEW_RADIUS)) {
            let mut filled = Chunk::new();
            filled.set(IVec3::ZERO, stone());
            chunks.insert_chunk(chunk, filled);
        }
        open_pair(&mut chunks, 1);
        let reach = ChunkReach::new(IVec3::ZERO, distance, chunks.portals());
        let mut sent = SentChunks::default();

        let (_, _, new_chunks) = world_messages_around(&chunks, &[], &reach, &mut sent);
        let far = new_chunks.keys().filter(|c| c.x > distance).count();
        assert_eq!(far, MAX_CHUNKS_PER_BROADCAST / 4);
        assert_eq!(new_chunks.len(), MAX_CHUNKS_PER_BROADCAST);

        // On the wire, the player's own chunks first, nearest to it first
        let payloads = encode_world_updates(new_chunks, &reach, (0, 1), 0);
        let order: Vec<IVec3> = payloads
            .iter()
            .flat_map(
                |payload| match shared::payload_to_game_message(payload).unwrap() {
                    ServerToClientMessage::WorldUpdate(update) => {
                        let mut chunks: Vec<IVec3> = update.new_map.into_keys().collect();
                        // Within a message, the order is lost: sorted again the same way
                        chunks
                            .sort_by_key(|c| (c.x > distance, (*c - IVec3::ZERO).length_squared()));
                        chunks
                    }
                    other => panic!("not a world update: {other:?}"),
                },
            )
            .collect();
        let first_far = order.iter().position(|c| c.x > distance).unwrap();
        assert!(order[first_far..].iter().all(|c| c.x > distance));
        assert_eq!(order[0], IVec3::ZERO);

        // Until the view is all sent, every broadcast carries a quarter of it
        let mut far_total = far;
        while far_total < 9 * 9 * 9 {
            let (_, _, new_chunks) = world_messages_around(&chunks, &[], &reach, &mut sent);
            let far = new_chunks.keys().filter(|c| c.x > distance).count();
            assert!(far > 0 && far <= MAX_CHUNKS_PER_BROADCAST / 4);
            far_total += far;
        }
        assert_eq!(far_total, 9 * 9 * 9);
    }

    /// Chunks with a block each, those within `radius` of each of `centers`.
    fn varied_cubes(centers: &[(IVec3, i32)]) -> ChunkMap {
        let mut chunks = ChunkMap::default();
        for &(center, radius) in centers {
            for chunk in shared::world::render_distance_offsets(radius)
                .iter()
                .map(|offset| center + *offset)
            {
                let mut filled = Chunk::new();
                filled.set(IVec3::ZERO, stone());
                chunks.insert_chunk(chunk, filled);
            }
        }
        chunks
    }

    #[test]
    fn an_approached_twins_render_distance_comes_nearest_first_within_a_quarter_of_each_broadcast()
    {
        use shared::world::render_distance_offsets;
        let distance = 6;
        let mut chunks = varied_cubes(&[(IVec3::ZERO, distance), (FAR_TWIN, distance)]);
        // The blue portal right by the player
        open_pair(&mut chunks, 1);
        let reach = ChunkReach::new(IVec3::ZERO, distance, chunks.portals());
        let order = reach.portal_chunks();
        let area = render_distance_offsets(distance).len();
        assert_eq!(order.len(), area);
        let mut sent = SentChunks::default();

        let (_, _, new_chunks) = world_messages_around(&chunks, &[], &reach, &mut sent);
        let far: HashSet<IVec3> = new_chunks
            .keys()
            .filter(|c| c.x > distance)
            .copied()
            .collect();
        // The player's own are not starved, and the nearest to the twin come first
        assert_eq!(far.len(), PORTAL_CHUNKS_PER_BROADCAST);
        assert_eq!(new_chunks.len(), MAX_CHUNKS_PER_BROADCAST);
        assert_eq!(
            far,
            order[..PORTAL_CHUNKS_PER_BROADCAST]
                .iter()
                .copied()
                .collect()
        );

        let mut far_total = far.len();
        let mut broadcasts = 1;
        while far_total < area {
            let (_, _, new_chunks) = world_messages_around(&chunks, &[], &reach, &mut sent);
            let far = new_chunks.keys().filter(|c| c.x > distance).count();
            assert!(far > 0 && far <= PORTAL_CHUNKS_PER_BROADCAST);
            far_total += far;
            broadcasts += 1;
        }
        assert_eq!(far_total, area);
        assert_eq!(broadcasts, area.div_ceil(PORTAL_CHUNKS_PER_BROADCAST));
        // Nothing more, and the list is no longer looked at
        let (_, _, new_chunks) = world_messages_around(&chunks, &[], &reach, &mut sent);
        assert!(new_chunks.is_empty());
        let (_, list, held) = sent.portal_progress.as_ref().unwrap();
        assert_eq!(*held, list.len());
    }

    /// Broadcasts to the client of `reach` until it is sent no new chunk, and returns the
    /// chunks it was told to unload meanwhile.
    fn settle(chunks: &ChunkMap, reach: &ChunkReach, sent: &mut SentChunks) -> Vec<IVec3> {
        let mut unloaded = Vec::new();
        for _ in 0..10_000 {
            let (unloads, _, new_chunks) = world_messages_around(chunks, &[], reach, sent);
            unloaded.extend(unloads);
            if new_chunks.is_empty() {
                return unloaded;
            }
        }
        panic!("still sending chunks after 10 000 broadcasts");
    }

    /// A player by a sky well is sent the chunks down it as far as its render distance, nearest
    /// first among the others, and those beside it as far as the vertical render distance.
    #[test]
    fn the_chunks_down_a_well_are_sent_as_deep_as_the_render_distance() {
        use bevy::math::IVec2;
        use shared::world::{SkyWell, WellColumns};
        let distance = 10;
        let mut chunks = varied_cubes(&[(IVec3::ZERO, distance)]);
        for x in -2..=3 {
            for y in -12..=-9 {
                for z in -2..=2 {
                    let mut filled = Chunk::new();
                    filled.set(IVec3::ZERO, stone());
                    chunks.insert_chunk(IVec3::new(x, y, z), filled);
                }
            }
        }
        let mut surfaces = vec![SkyWell::KEEP; 4];
        surfaces[0] = -256;
        chunks.set_wells(WellColumns::of(&[SkyWell {
            zones: Vec::new(),
            min: IVec2::ZERO,
            size: IVec2::new(2, 2),
            surfaces,
            veil: None,
        }]));
        let reach = ChunkReach::new(IVec3::ZERO, distance, chunks.portals()).wells(chunks.wells());
        let mut sent = SentChunks::default();
        assert!(settle(&chunks, &reach, &mut sent).is_empty());
        let lowest = |x: i32| {
            sent.chunks
                .iter()
                .filter(|c| c.x == x && c.z == 0)
                .map(|c| c.y)
                .min()
        };
        assert_eq!(lowest(0), Some(-distance));
        assert_eq!(lowest(1), Some(-distance));
        assert_eq!(lowest(2), Some(-8));
        // The 9 columns of the well and its walls, 2 chunks deeper each
        assert_eq!(
            sent.chunks.len(),
            render_distance_offsets(distance).len() + 9 * 2
        );
        // Nothing more to send or to unload while the player stays
        let (unloads, _, new_chunks) = world_messages_around(&chunks, &[], &reach, &mut sent);
        assert!(unloads.is_empty() && new_chunks.is_empty());
    }

    #[test]
    fn a_twin_beyond_the_approach_has_only_its_view_radius_sent() {
        let distance = 6;
        let chunks = {
            let mut chunks = varied_cubes(&[(IVec3::ZERO, distance), (FAR_TWIN, distance)]);
            open_pair(&mut chunks, shared::world::PORTAL_APPROACH_RADIUS + 1);
            chunks
        };
        let reach = ChunkReach::new(IVec3::ZERO, distance, chunks.portals());
        let mut sent = SentChunks::default();
        settle(&chunks, &reach, &mut sent);
        let far = sent.chunks.iter().filter(|c| c.x > distance).count();
        assert_eq!(far, 9 * 9 * 9);
    }

    #[test]
    fn a_player_in_a_flying_sprint_has_the_render_distance_of_a_twin_sent_from_farther() {
        let distance = 6;
        let chunks = {
            let mut chunks = varied_cubes(&[(IVec3::ZERO, distance), (FAR_TWIN, distance)]);
            open_pair(&mut chunks, 5);
            chunks
        };
        let mut player = Player::new(1, "PlayerOne".into(), Vec3::splat(8.0), default());
        let far_sent = |player: &Player| {
            let reach = ChunkReach::of_player(player, distance, chunks.portals());
            let mut sent = SentChunks::default();
            settle(&chunks, &reach, &mut sent);
            sent.chunks.iter().filter(|c| c.x > distance).count()
        };
        // On foot, 5 chunks from the portal: the view radius
        assert_eq!(far_sent(&player), 9 * 9 * 9);
        // In a flying sprint, the whole render distance
        player.is_flying = true;
        player.is_sprinting = true;
        assert_eq!(far_sent(&player), render_distance_offsets(distance).len());
    }

    #[test]
    fn releasing_a_sprint_or_landing_by_a_portal_unloads_nothing_of_its_twin() {
        let distance = 6;
        let chunks = {
            let mut chunks = varied_cubes(&[(IVec3::ZERO, distance), (FAR_TWIN, distance)]);
            open_pair(&mut chunks, 5);
            chunks
        };
        let mut player = Player::new(1, "PlayerOne".into(), Vec3::splat(8.0), default());
        player.is_flying = true;
        player.is_sprinting = true;
        let mut sent = SentChunks::default();
        let far_unloaded = |player: &Player, sent: &mut SentChunks| {
            let reach = ChunkReach::of_player(player, distance, chunks.portals());
            let unloaded = settle(&chunks, &reach, sent)
                .iter()
                .filter(|c| c.x > distance)
                .count();
            (
                unloaded,
                sent.chunks.iter().filter(|c| c.x > distance).count(),
            )
        };
        let area = render_distance_offsets(distance).len();
        assert_eq!(far_unloaded(&player, &mut sent), (0, area));
        // Sprint released, then landed: the portal is no longer approached, nothing goes
        player.is_sprinting = false;
        assert_eq!(far_unloaded(&player, &mut sent), (0, area));
        player.is_flying = false;
        assert_eq!(far_unloaded(&player, &mut sent), (0, area));
    }

    #[test]
    fn the_render_distance_of_a_twin_unloads_once_left_past_the_margin_but_its_view_radius() {
        use shared::world::{MAX_PORTAL_APPROACH_RADIUS, PORTAL_VIEW_RADIUS};
        // Past the widest approach and the margin, the portal still within the render distance
        let distance = MAX_PORTAL_APPROACH_RADIUS + 2;
        let mut chunks = ChunkMap::default();
        for chunk in render_distance_offsets(distance + 2)
            .iter()
            .flat_map(|offset| [*offset, FAR_TWIN + *offset])
        {
            chunks.insert_chunk(chunk, Chunk::new());
        }
        open_pair(&mut chunks, 0);
        let mut sent = SentChunks::default();
        let walk = |x: i32, sent: &mut SentChunks| {
            let reach = ChunkReach::new(IVec3::new(x, 0, 0), distance, chunks.portals());
            let unloads = settle(&chunks, &reach, sent);
            let far = |c: &&IVec3| c.x > 20;
            (
                unloads.iter().filter(far).count(),
                sent.chunks.iter().filter(far).count(),
            )
        };
        let area = render_distance_offsets(distance).len();
        let view = render_distance_offsets(PORTAL_VIEW_RADIUS).len();
        assert_eq!(walk(0, &mut sent), (0, area));
        // Within the widest approach and the margin: nothing goes, whatever the player's speed
        assert_eq!(
            walk(-MAX_PORTAL_APPROACH_RADIUS - UNLOAD_MARGIN, &mut sent),
            (0, area)
        );
        // Past them: all but the view radius and the margin
        let around = PORTAL_VIEW_RADIUS + UNLOAD_MARGIN;
        let kept =
            (2 * around + 1) as usize * (2 * around + 1) as usize * (2 * around + 1) as usize;
        let (unloaded, held) = walk(-MAX_PORTAL_APPROACH_RADIUS - UNLOAD_MARGIN - 1, &mut sent);
        assert_eq!((unloaded, held), (area - kept, kept));
        assert!(kept > view);
        // Back by the portal: the area comes again
        walk(0, &mut sent);
        assert_eq!(walk(0, &mut sent), (0, area));
    }

    #[test]
    fn a_client_is_sent_the_chunks_around_the_twin_of_a_portal_in_reach() {
        let mut chunks = chunks_between(-KEPT, FAR_TWIN.x + PORTAL_VIEW_RADIUS + 2);
        open_pair(&mut chunks, 1);
        let mut players = HashMap::new();
        let mut render_distances = crate::world::data::RenderDistances::default();
        render_distances.set(1, RENDER_DISTANCE as u32, 6);
        players.insert(
            1,
            Player::new(1, "p".into(), Vec3::splat(0.5), Transform::default()),
        );
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        server.add_connection(1);
        let mut app = App::new();
        app.insert_resource(server)
            .insert_resource(ServerTime(0))
            .insert_resource(ServerWorldMap {
                chunks,
                players,
                render_distances,
                ..default()
            });

        app.add_systems(Update, broadcast_world_state);
        app.update();

        let mut server = app.world_mut().resource_mut::<RenetServer>();
        let chunks: Vec<IVec3> = received_world_messages(&mut server, 1)
            .into_iter()
            .flat_map(|message| match message {
                ServerToClientMessage::WorldUpdate(update) => {
                    update.new_map.into_keys().collect::<Vec<_>>()
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        let mut expected: Vec<i32> = (-RENDER_DISTANCE..=RENDER_DISTANCE).collect();
        expected.extend(around_twin());
        assert_eq!(xs(&chunks), expected);
    }

    #[test]
    fn active_chunks_of_several_players_have_no_duplicates() {
        let mut players = HashMap::new();
        for (id, x) in [(1, 0.0), (2, 20.0)] {
            players.insert(
                id,
                Player::new(
                    id,
                    "p".into(),
                    bevy::math::Vec3::new(x, 0.0, 0.0),
                    Transform::default(),
                ),
            );
        }
        let active = get_all_active_chunks(&players, |_| 1);
        let unique: HashSet<&IVec3> = active.iter().collect();
        assert_eq!(active.len(), unique.len());
        // chunk columns -1..=1 and 0..=2 around the two players, three chunks high and deep
        assert_eq!(unique.len(), 4 * 9);
    }
}
