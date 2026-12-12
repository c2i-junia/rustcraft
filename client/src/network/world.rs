use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use web_time::{Duration, Instant};

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future};
use bevy_renet::RenetClient;
use shared::features::FeatureCodec;
use shared::messages::{
    mob::MobUpdateEvent, BlockUpdate, BlockUpdates, ClientToServerMessage, DroppedItemsUpdate,
    FeatureMessage, FullChatMessage, ItemMotions, PlayerId, PlayerSpawnEvent,
    ServerToClientMessage, WorldUpdate,
};
use shared::world::block_order::BlockOrder;

use crate::audio::PlayNamedSound;
use crate::camera::{frame_look, CameraController};
use crate::frame_work::{self, Work};
use crate::i18n::tr_lang;
use crate::mob::ClientMobs;
use crate::player::ghost::GhostUpdate;
use crate::player::interpolation::RemoteClock;
use crate::player::mod_rules::ModBuildZones;
use crate::player::PlayerNews;
use crate::portal::shot::ShotFired;
use crate::ui::credits::CreditsDue;
use crate::ui::hud::action_bar::ModActionBar;
use crate::ui::hud::boss::{ModBossBar, NearBoss};
use crate::ui::hud::chat_completion::ModCommands;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::minimap::cartography::Cartography;
use crate::ui::hud::progress::Earn;
use crate::ui::hud::recharge::ModCooldowns;
use crate::ui::hud::round_hud::{RoundHud, RoundSeries};
use crate::ui::hud::round_intro::RoundIntro;
use crate::ui::hud::sidebar::ModSidebar;
use crate::ui::hud::sign::SignToEdit;
use crate::ui::hud::title::ModTitle;
use crate::ui::hud::waiting_room::WaitingRoom;
use crate::ui::hud::TradeUpdated;
use crate::ui::menus::round_results::RoundResults;
use crate::world::prediction::BlockPredictionLedger;
use shared::players::blocks::PortalShot;
use shared::players::movement::Look;
use shared::world::SIX_OFFSETS;
use shared::{
    payload_to_game_message, STC_CHUNK_DATA_CHANNEL, STC_GAMEPLAY_CHANNEL, STC_SNAPSHOT_CHANNEL,
    STC_STANDARD_CHANNEL,
};

use crate::world::lightning::Strike;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::ClientWorldMap;

use crate::world::{BlockChanged, ChunkLoadEvent, WorldRenderRequestUpdateEvent};

use super::chunk_cache::CachedWorld;
use super::CachedChatConversation;
use super::SendGameMessageExtension;

/// The most chunks applied in a frame, give or take a message (of up to 32 chunks): the server
/// sends thousands of chunks of air or stone at once to a client with a large render distance,
/// and adding each to the map and asking for the meshes around it stalls the frame: 19 000
/// chunks arrived in a second of a flight at a render distance of 31, and 136 ms went to
/// applying the messages of one frame.
const CHUNKS_APPLIED_PER_FRAME: usize = 512;

/// The most chunks unloaded in a frame: the server unloads tens of thousands at once as a
/// player climbs out of the Abyss, and removing each from the map, asking for the meshes it
/// lit and updating the minimap and the held areas for it took 30 ms and more of one frame.
/// The rest of the message waits for the next frames, in its turn.
const CHUNKS_UNLOADED_PER_FRAME: usize = 2048;

/// The most time spent on the messages of the chunk channel in a frame, applying them, give or
/// take a message: the others wait for the next frame, in order.
const APPLY_TIME_PER_FRAME: Duration = Duration::from_millis(3);

/// A message of the chunk channel, waiting for its turn to be applied.
enum Pending {
    /// Decoded; none if it could not be.
    Decoded(Option<Box<ServerToClientMessage>>),
    /// Being decoded on a task, with the chunks said unchanged it could not read back.
    Decoding(Work<(Option<ServerToClientMessage>, Vec<IVec3>)>),
}

/// The messages of the chunk channel not applied yet, in the order they came: they are applied
/// in that order, a frame applying those its budget leaves room for (`ApplyBudget`).
#[derive(Resource, Default)]
pub struct DecodingChunkMessages {
    pending: VecDeque<Pending>,
    /// The chunks of the session's world kept on disk, which the chunks the server says are
    /// unchanged (`ChunksUnchanged`) are read from, on the decoding tasks.
    kept: Option<Arc<CachedWorld>>,
    /// The chunks said unchanged that could not be read back: the server is asked for them
    /// (`ResendChunks`).
    missing: Vec<IVec3>,
    /// The bytes received on the chunk channel in the session, as sent (compressed).
    received_bytes: u64,
    /// The copy of each chunk the client holds, and the updates of blocks that came on the
    /// gameplay channel before the copy they were made on (`BlockUpdate::generation`).
    order: BlockOrder,
}

/// What a frame may spend on the messages of the chunk channel: `CHUNKS_APPLIED_PER_FRAME`
/// chunks, `CHUNKS_UNLOADED_PER_FRAME` unloaded, `APPLY_TIME_PER_FRAME` of time.
struct ApplyBudget {
    start: Instant,
    chunks: usize,
    unloads: usize,
}

impl ApplyBudget {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            chunks: 0,
            unloads: 0,
        }
    }

    fn spent(&self) -> bool {
        self.chunks >= CHUNKS_APPLIED_PER_FRAME || self.start.elapsed() >= APPLY_TIME_PER_FRAME
    }
}

impl DecodingChunkMessages {
    /// Forgets the messages being decoded, those of a session that ended, and its world.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The bytes received on the chunk channel in the session, as sent (compressed).
    pub fn received_bytes(&self) -> u64 {
        self.received_bytes
    }

    /// Reads the chunks the server says are unchanged from `kept`.
    pub fn keep_from(&mut self, kept: Arc<CachedWorld>) {
        self.kept = Some(kept);
    }

    /// What waits to be applied: the chunks of the messages decoded, and the messages still
    /// being decoded (up to 32 chunks each). Read once a second by the performance report.
    pub fn backlog(&self) -> (usize, usize) {
        let mut chunks = 0;
        let mut decoding = 0;
        for pending in &self.pending {
            match pending {
                Pending::Decoded(Some(message)) => {
                    if let ServerToClientMessage::WorldUpdate(update) = &**message {
                        chunks += update.new_map.len();
                    }
                }
                Pending::Decoded(None) => {}
                Pending::Decoding(_) => decoding += 1,
            }
        }
        (chunks, decoding)
    }

    /// Takes every message that came on the chunk channel, in order, and starts decoding each
    /// on the IO task pool, whose threads are idle in a game, rather than on the compute pool,
    /// which runs the systems of each frame. Even the small ones: hundreds of messages of
    /// chunks of air come in a frame of a dive, and decoding them here took up to 9 ms of it.
    /// In a page, which has one thread, in the queue of the work beside the frames, ahead of the
    /// meshing that waits for them (`frame_work::spawn_first`), for a slice of each frame.
    fn receive(&mut self, client: &mut RenetClient) {
        while let Some(payload) = client.receive_message(STC_CHUNK_DATA_CHANNEL) {
            self.received_bytes += payload.len() as u64;
            let kept = self.kept.clone();
            self.pending
                .push_back(Pending::Decoding(frame_work::spawn_first(async move {
                    decode(&payload, kept.as_deref())
                })));
        }
    }

    /// The next message to apply, in order, while `budget` lasts and once it is decoded. The
    /// chunks it brings or unloads are counted against the budget: of a message unloading more
    /// than it leaves room for, the frame takes the first ones, and the rest waits at the front.
    fn next(&mut self, budget: &mut ApplyBudget) -> Option<ServerToClientMessage> {
        loop {
            if budget.spent() {
                return None;
            }
            let message = match self.pending.front_mut()? {
                Pending::Decoded(message) => message.take().map(|message| *message),
                Pending::Decoding(task) => {
                    let (message, missing) = block_on(future::poll_once(task))?;
                    self.missing.extend(missing);
                    message
                }
            };
            self.pending.pop_front();
            // one that could not be decoded is left out
            let Some(mut message) = message else {
                continue;
            };
            match &mut message {
                ServerToClientMessage::WorldUpdate(update) => {
                    budget.chunks += update.new_map.len();
                }
                ServerToClientMessage::ChunkUnloads(chunks) => {
                    let room = CHUNKS_UNLOADED_PER_FRAME.saturating_sub(budget.unloads);
                    if chunks.len() > room {
                        let rest = chunks.split_off(room);
                        self.pending.push_front(Pending::Decoded(Some(Box::new(
                            ServerToClientMessage::ChunkUnloads(rest),
                        ))));
                        if chunks.is_empty() {
                            return None;
                        }
                    }
                    budget.unloads += chunks.len();
                }
                _ => {}
            }
            return Some(message);
        }
    }
}

/// The message of `payload`. Chunks said unchanged (`ChunksUnchanged`) are read from `kept` and
/// given as a `WorldUpdate`, with those that could not be read back.
fn decode(
    payload: &[u8],
    kept: Option<&CachedWorld>,
) -> (Option<ServerToClientMessage>, Vec<IVec3>) {
    shared::perf_scope!("client.chunks.decode");
    let message = payload_to_game_message(payload)
        .inspect_err(|err| warn!("Error deserializing message: {err:?}"))
        .ok();
    let Some(ServerToClientMessage::ChunksUnchanged(positions)) = message else {
        return (message, Vec::new());
    };
    let (mut new_map, mut missing) = (HashMap::new(), Vec::new());
    for position in positions {
        match kept.and_then(|kept| kept.load(position)) {
            Some(chunk) => {
                new_map.insert(position, chunk);
            }
            None => missing.push(position),
        }
    }
    // the copies a client keeps are the copy 0 of their chunks
    let update = WorldUpdate {
        tick: 0,
        generation: 0,
        time: 0,
        new_map,
        mobs: HashMap::new(),
    };
    (Some(ServerToClientMessage::WorldUpdate(update)), missing)
}

/// Sets the block of `update` in the map, which ignores one in a chunk it does not have.
fn apply_block_update(
    world: &mut ClientWorldMap,
    ev_block_changed: &mut MessageWriter<BlockChanged>,
    BlockUpdate {
        position, block, ..
    }: BlockUpdate,
) {
    let before = world.blocks.get_block(position).copied();
    match block {
        Some(block) => world.blocks.set_block(position, block),
        None => {
            world.blocks.remove_block(position);
        }
    }
    let after = world.blocks.get_block(position).copied();
    if after != before {
        ev_block_changed.write(BlockChanged {
            position,
            before,
            after,
            by_local_player: false,
        });
    }
}

/// Takes the arrival of a snapshot of the server's real-time tick `tick` into the clock the
/// others are drawn on (`RemoteClock`): those of the unreliable snapshot channel only, which no
/// resend holds back.
fn observe(clock: &mut Option<(&mut RemoteClock, f64)>, tick: u64) {
    if let Some((clock, now)) = clock {
        clock.observe(*now, tick);
    }
}

/// What the client predicted of its own edits, which the block updates and the cracks of the
/// server settle (`world::prediction`): its ledger (none in a test without it), the local
/// player, its last input, the last one the server acknowledged in the player's states
/// (`OwnSync::acknowledged`), and the box its moves were predicted in.
pub struct OwnEdits<'a> {
    pub ledger: Option<&'a mut BlockPredictionLedger>,
    pub me: Option<PlayerId>,
    pub last_seq: u32,
    pub acknowledged: u32,
    pub near: Option<bevy::math::bounding::Aabb3d>,
}

pub fn update_world_from_network(
    commands: &mut Commands,
    client: &mut ResMut<RenetClient>,
    world: &mut ResMut<ClientWorldMap>,
    ev_render: &mut MessageWriter<WorldRenderRequestUpdateEvent>,
    ev_chunk_load: &mut MessageWriter<ChunkLoadEvent>,
    ev_player_spawn: &mut MessageWriter<PlayerSpawnEvent>,
    mobs: &mut ClientMobs,
    news: &mut PlayerNews,
    ev_block_changed: &mut MessageWriter<BlockChanged>,
    (ev_dropped_items, ev_item_motions): (
        &mut MessageWriter<DroppedItemsUpdate>,
        &mut MessageWriter<ItemMotions>,
    ),
    mut clock: Option<(&mut RemoteClock, f64)>,
    chat: &mut ResMut<CachedChatConversation>,
    client_time: &mut ResMut<ClientTime>,
    weather: &mut ClientWeather,
    ev_strike: &mut MessageWriter<Strike>,
    decoding: &mut DecodingChunkMessages,
    ev_shots: &mut MessageWriter<ShotFired>,
    mut own: OwnEdits,
    replays: &mut crate::replay::Replays,
) {
    shared::perf_scope!("client.net.apply_messages");
    // What a replay applies first (`crate::replay`): its frames due, or the world given back and
    // what came meanwhile; each kept on the tape or not
    let mut messages = replays.take_feed();
    // the players spawned before their snapshots
    for channel in [
        STC_GAMEPLAY_CHANNEL,
        STC_STANDARD_CHANNEL,
        STC_SNAPSHOT_CHANNEL,
    ] {
        while let Some(Ok(msg)) = client.receive_game_message_by_channel(channel) {
            // While a replay plays, the world it draws waits; the player of this client keeps
            // its own state, which its prediction needs
            if replays.plays() && crate::replay::tape::held_in_a_replay(&msg) {
                if let ServerToClientMessage::PlayerSnapshot(snapshot) = &msg {
                    if snapshot.own.is_some() {
                        messages.push((
                            ServerToClientMessage::PlayerSnapshot(
                                shared::messages::PlayerSnapshot {
                                    others: Vec::new(),
                                    ..snapshot.clone()
                                },
                            ),
                            false,
                        ));
                    }
                }
                replays.held.push(msg);
                continue;
            }
            let kept = !replays.plays();
            messages.push((msg, kept));
        }
    }
    decoding.receive(client);
    // The edits the server acknowledged long ago without restating their cells (their input
    // lost) are given up, with the server's word held on them
    if let Some(ledger) = own.ledger.as_deref_mut() {
        for update in ledger.give_up(own.acknowledged) {
            if let Some(update) = decoding.order.arrive(update) {
                apply_block_update(world, ev_block_changed, update);
            }
        }
    }
    // Those of the chunk channel after the others, each taken once the one before is applied,
    // while the frame's budget lasts, which counts the time of applying them: taken all
    // before, a frame applied what it took whatever that cost
    let mut messages = messages.into_iter();
    let mut budget = None;
    loop {
        let (msg, kept) = match messages.next() {
            Some(msg) => msg,
            None => {
                let Some(msg) = decoding.next(budget.get_or_insert_with(ApplyBudget::new)) else {
                    break;
                };
                if replays.plays() {
                    replays.held.push(msg);
                    continue;
                }
                (msg, true)
            }
        };
        crate::perf_report::count_message(&msg);
        if kept {
            replays.tape.record(&msg);
        }
        match msg {
            ServerToClientMessage::WorldUpdate(world_update) => {
                shared::perf_scope!("client.chunks.insert");
                trace!(
                    "Received world update, {} chunks received",
                    world_update.new_map.len()
                );

                for (pos, chunk) in world_update.new_map {
                    world.blocks.insert_chunk(pos, chunk);
                    ev_chunk_load.write(ChunkLoadEvent::Loaded(pos));
                    world.chunk_arrived(pos);
                    // The new chunk, and the neighbours whose faces toward it may now be hidden
                    ev_render.write(WorldRenderRequestUpdateEvent::ChunkToReload(pos));
                    for offset in SIX_OFFSETS {
                        ev_render.write(WorldRenderRequestUpdateEvent::ChunkToReload(pos + offset));
                    }
                    // the updates made on this copy that came before it
                    for update in decoding.order.install(pos, world_update.generation) {
                        apply_block_update(world, ev_block_changed, update);
                    }
                }

                for (id, mob) in world_update.mobs {
                    mobs.update(id, world_update.tick, mob);
                }
            }
            ServerToClientMessage::ChunkUnloads(chunks) => {
                shared::perf_scope!("client.chunks.unload");
                trace!("Unloading {} chunks", chunks.len());
                for chunk_pos in chunks {
                    let sky_as_before =
                        crate::world::lets_the_sky_down_as_before(&world.blocks, chunk_pos);
                    world.unload_chunk(chunk_pos, commands);
                    decoding.order.unload(chunk_pos);
                    ev_chunk_load.write(ChunkLoadEvent::Unloaded {
                        chunk: chunk_pos,
                        sky_as_before,
                    });
                }
            }
            // Applied as they come, each on the copy of its chunk it was made on: one whose
            // chunk is still on its channel, or being decoded, waits for it. Those of a cell the
            // client predicted an edit in wait for the edit to be acknowledged
            ServerToClientMessage::BlockUpdates(BlockUpdates {
                ack_input_seq,
                updates,
            }) => {
                let updates = match own.ledger.as_deref_mut() {
                    Some(ledger) => ledger.arrive(ack_input_seq, updates, &world.blocks, own.near),
                    None => updates,
                };
                for update in updates {
                    if let Some(update) = decoding.order.arrive(update) {
                        apply_block_update(world, ev_block_changed, update);
                    }
                }
            }
            // The cracks of the others, and those of the local player it no longer predicts
            ServerToClientMessage::BlockCracks(cracks) => {
                for crack in cracks {
                    let taken = own.ledger.as_deref_mut().is_none_or(|ledger| {
                        ledger.takes_crack(&crack, own.me, own.last_seq)
                    });
                    if taken {
                        world
                            .blocks
                            .set_crack(crack.position, crack.progress, crack.miner);
                    }
                }
            }
            ServerToClientMessage::PlayerSpawn(spawn_event) => {
                info!("Received SINGLE spawn event {:?}", spawn_event);
                ev_player_spawn.write(spawn_event);
            }
            // of no tick: a server before the batches sent no motions
            ServerToClientMessage::MobUpdate(MobUpdateEvent { id, mob }) => {
                mobs.update(id, 0, mob);
            }
            ServerToClientMessage::MobStates(states) => {
                for MobUpdateEvent { id, mob } in states.mobs {
                    mobs.update(id, states.tick, mob);
                }
            }
            ServerToClientMessage::MobMotions(motions) => {
                observe(&mut clock, motions.tick);
                for (id, position, rotation) in motions.iter() {
                    mobs.motion(id, motions.tick, position, rotation);
                }
            }
            ServerToClientMessage::MobRemoved(id, end) => {
                mobs.remove(id, end);
            }
            ServerToClientMessage::MobSlain(id) => {
                mobs.slain(id);
            }
            ServerToClientMessage::ChestLids(lids) => {
                commands.insert_resource(crate::world::chest_lids::OpenLids(lids));
            }
            ServerToClientMessage::MobOutOfView(id) => {
                mobs.out_of_view(id);
            }
            ServerToClientMessage::PlayerSnapshot(snapshot) => {
                // while a replay plays, the clock of the others follows its ticks, never those
                // of the state of this client's player that keeps coming
                if !(replays.plays() && snapshot.own.is_some()) {
                    observe(&mut clock, snapshot.tick);
                }
                news.snapshot(snapshot);
            }
            ServerToClientMessage::PlayerState(view) => {
                news.views.insert(view.id, view);
            }
            ServerToClientMessage::OwnInventory(inventory) => news.inventory = Some(inventory),
            ServerToClientMessage::OwnVitals(vitals) => news.vitals = Some(vitals),
            ServerToClientMessage::PlayerLeft(id) => {
                commands.queue(move |world: &mut World| crate::player::remove_player(world, id));
            }
            // on the authentication channel, which this does not read
            ServerToClientMessage::AuthRegisterResponse(_)
            // read from the chunks kept as it is decoded: a `WorldUpdate` by now
            | ServerToClientMessage::ChunksUnchanged(_)
            // no server of this protocol sends it
            | ServerToClientMessage::RetiredPlayerUpdate
            | ServerToClientMessage::RetiredDepthReached
            | ServerToClientMessage::Dismissed(_)
            | ServerToClientMessage::Transfer { .. }
            | ServerToClientMessage::AuthChallenge { .. } => {}
            ServerToClientMessage::BossBar(bar) => commands.insert_resource(NearBoss(bar)),
            ServerToClientMessage::ModBossBar(bar) => commands.insert_resource(ModBossBar(bar)),
            ServerToClientMessage::Spectating(players) => {
                commands.insert_resource(crate::camera::staging::Spectating(players));
            }
            ServerToClientMessage::Scenery(changes) => {
                commands.queue(move |world: &mut World| {
                    if let Some(mut scenery) = world.get_resource_mut::<crate::scenery::Scenery>() {
                        scenery.apply(changes);
                    }
                });
            }
            ServerToClientMessage::Replay(view) => {
                commands.insert_resource(crate::replay::ReplaySent(view));
            }
            ServerToClientMessage::CameraShot(shot) => {
                commands.insert_resource(crate::camera::shot::ShotSent(shot));
            }
            ServerToClientMessage::Victory => commands.insert_resource(CreditsDue(true)),
            ServerToClientMessage::Progress { progress, earned } => {
                commands.queue(Earn { progress, earned });
            }
            ServerToClientMessage::DroppedItems(update) => {
                ev_dropped_items.write(update);
            }
            ServerToClientMessage::ItemMotions(motions) => {
                observe(&mut clock, motions.tick);
                ev_item_motions.write(motions);
            }
            ServerToClientMessage::ChatMessage(message) => {
                chat.unread.push(message.into());
            }
            ServerToClientMessage::SystemChat(text) => {
                chat.unread.push(super::ChatEntry::System {
                    text: crate::i18n::tr_system(&text),
                    timestamp: shared::utils::unix_time_ms(),
                });
            }
            ServerToClientMessage::TimeSet(tick) => {
                client_time.0 = tick;
            }
            ServerToClientMessage::DayFrozen(frozen) => {
                if let Some(tick) = frozen {
                    client_time.0 = tick;
                }
                commands.insert_resource(crate::world::time::DayStill(frozen.is_some()));
            }
            ServerToClientMessage::TradeUpdate(update) => {
                commands.write_message(TradeUpdated(update));
            }
            ServerToClientMessage::EditSign { at, lines } => {
                commands.insert_resource(SignToEdit(Some((at, lines))));
            }
            ServerToClientMessage::Waypoints(view) => {
                commands.queue(move |world: &mut World| {
                    world.resource_mut::<Cartography>().set_waypoints(view);
                });
            }
            ServerToClientMessage::PaperMap { id, map } => {
                commands.queue(move |world: &mut World| {
                    world.resource_mut::<Cartography>().receive_map(id, map);
                });
            }
            ServerToClientMessage::Decorations(decorations) => {
                commands.queue(move |world: &mut World| {
                    world
                        .resource_mut::<crate::world::decor::ClientDecorations>()
                        .set(decorations);
                });
            }
            ServerToClientMessage::FramedMaps(frames) => {
                commands.queue(move |world: &mut World| {
                    world.resource_mut::<Cartography>().set_frames(frames);
                });
            }
            ServerToClientMessage::Content(content) => {
                commands.insert_resource(crate::world::content::ReceivedContent(content));
            }
            ServerToClientMessage::ModSound { name, at, volume } => {
                commands.write_message(PlayNamedSound {
                    name,
                    at: Some(at),
                    volume,
                    pitch: None,
                });
            }
            ServerToClientMessage::ModSoundHere {
                name,
                volume,
                pitch,
            } => {
                commands.write_message(PlayNamedSound {
                    name,
                    at: None,
                    volume,
                    pitch: Some(pitch),
                });
            }
            ServerToClientMessage::ModLook { yaw, pitch } => {
                commands.queue(move |world: &mut World| {
                    let mut cameras = world.query::<&mut CameraController>();
                    for mut camera in cameras.iter_mut(world) {
                        // The mod's look is in the world, the camera's in the player's frame
                        let look = frame_look(camera.gravity, Look { yaw, pitch });
                        camera.angle_x = look.yaw;
                        camera.angle_y = look.pitch;
                    }
                });
            }
            ServerToClientMessage::SelectSlot(slot) => {
                commands.queue(move |world: &mut World| {
                    let mut hotbars = world.query::<&mut Hotbar>();
                    for mut hotbar in hotbars.iter_mut(world) {
                        hotbar.selected = u32::from(slot);
                    }
                });
            }
            ServerToClientMessage::BuildZones(zones) => {
                commands.insert_resource(ModBuildZones(zones));
            }
            ServerToClientMessage::ItemCooldown { item, ticks } => {
                commands.queue(move |world: &mut World| {
                    let now = world.resource::<Time>().elapsed_secs_f64();
                    world.resource_mut::<ModCooldowns>().start(item, ticks, now);
                });
            }
            ServerToClientMessage::ModLangTitle { title, subtitle } => {
                let title = (tr_lang(&title), tr_lang(&subtitle));
                commands.insert_resource(ModTitle(Some(title)));
            }
            ServerToClientMessage::ModLangActionBar(text) => {
                commands.insert_resource(ModActionBar(Some(tr_lang(&text))));
            }
            ServerToClientMessage::ModLangChat(text) => {
                chat.unread.push(
                    FullChatMessage {
                        content: tr_lang(&text),
                        author: "Server".to_string(),
                        timestamp: shared::utils::unix_time_ms(),
                    }
                    .into(),
                );
            }
            ServerToClientMessage::ModSidebar { title, lines } => {
                let sidebar = (!lines.is_empty()).then_some((title, lines));
                commands.insert_resource(ModSidebar(sidebar));
            }
            ServerToClientMessage::ModActionBar { text } => {
                commands.insert_resource(ModActionBar(Some(text)));
            }
            ServerToClientMessage::WaitingRoom(room) => {
                commands.insert_resource(WaitingRoom(room));
            }
            ServerToClientMessage::Party(party) => {
                commands.insert_resource(crate::ui::hud::party::PartyPanel(party));
            }
            ServerToClientMessage::RoundIntro(intro) => {
                commands.insert_resource(RoundIntro(intro));
            }
            ServerToClientMessage::RoundHud(hud) => {
                commands.insert_resource(RoundHud(hud));
            }
            ServerToClientMessage::RoundSeries(series) => {
                commands.insert_resource(RoundSeries(series));
            }
            ServerToClientMessage::RoundResults(results) => {
                commands.insert_resource(RoundResults(results));
            }
            ServerToClientMessage::GameNight(night) => {
                commands.insert_resource(crate::ui::menus::game_night::GameNight(night));
            }
            ServerToClientMessage::GhostStart(view) => {
                commands.queue(move |world: &mut World| {
                    world.write_message(GhostUpdate::Start(view));
                });
            }
            ServerToClientMessage::GhostFrames(frames) => {
                commands.queue(move |world: &mut World| {
                    world.write_message(GhostUpdate::Frames(frames));
                });
            }
            ServerToClientMessage::GhostStop(id) => {
                commands.queue(move |world: &mut World| {
                    world.write_message(GhostUpdate::Stop(id));
                });
            }
            ServerToClientMessage::PlayerLevels(levels) => {
                commands.insert_resource(crate::ui::menus::profile::PlayerLevels(
                    levels.into_iter().collect(),
                ));
            }
            ServerToClientMessage::Profile(profile) => {
                commands.insert_resource(crate::ui::menus::profile::Profile(Some(profile)));
            }
            ServerToClientMessage::PlayerLooks(looks) => {
                commands.insert_resource(crate::player::cosmetics::PlayerLooks(
                    looks.into_iter().collect(),
                ));
            }
            ServerToClientMessage::Shop(shop) => {
                commands.queue(crate::ui::menus::shop::ShopUpdate(shop));
            }
            ServerToClientMessage::Workshop(workshop) => {
                commands.insert_resource(crate::ui::menus::workshop::Workshop(Some(workshop)));
            }
            ServerToClientMessage::Figures(figures) => {
                commands.queue(crate::player::figures::take_figures(figures));
            }
            ServerToClientMessage::ModTitle { title, subtitle } => {
                commands.insert_resource(ModTitle(Some((title, subtitle))));
            }
            ServerToClientMessage::ModCommands(names) => {
                commands.insert_resource(ModCommands(names));
            }
            // The levels ease towards it
            ServerToClientMessage::WeatherSet(kind) => {
                weather.kind = kind;
            }
            ServerToClientMessage::LightningStrike { at, seed } => {
                ev_strike.write(Strike { at, seed });
            }
            ServerToClientMessage::PlayerStruck(struck) => {
                commands.write_message(crate::mob::strikes::PlayerStruckSeen(struck));
            }
            ServerToClientMessage::PlayerSlain(slain) => {
                commands.write_message(crate::player::burst::PlayerSlainSeen(slain));
            }
            ServerToClientMessage::Blast { at, power } => {
                commands.write_message(crate::world::tnt::BlastSeen { at, power });
            }
            ServerToClientMessage::PrimedTnts(primed) => {
                commands.write_message(crate::world::tnt::PrimedTntsSeen(primed));
            }
            ServerToClientMessage::Ziplines(lines) => {
                // The server's ziplines win over those the client predicted
                world.blocks.ziplines_mut().replace(lines);
            }
            ServerToClientMessage::PlayerTeams(teams) => {
                commands.insert_resource(crate::player::PlayerTeams(teams.into_iter().collect()));
            }
            ServerToClientMessage::Vehicles(news) => {
                commands.write_message(crate::vehicles::VehicleNewsSeen(news));
            }
            ServerToClientMessage::VehicleMotions(motions) => {
                observe(&mut clock, motions.tick);
                commands.write_message(crate::vehicles::VehicleMotionsSeen(motions));
            }
            ServerToClientMessage::PlanetClock(clock) => {
                world.blocks.set_planet_clock(clock);
            }
            ServerToClientMessage::SpellCast(seen) => {
                commands.write_message(crate::spells::SeenCast(seen));
            }
            ServerToClientMessage::SpellImpact(impact) => {
                commands.write_message(crate::spells::SeenImpact(impact));
            }
            ServerToClientMessage::GlyphLearned(glyph) => {
                commands.write_message(crate::spells::LearnedGlyph(glyph));
            }
            ServerToClientMessage::EtherColumns(columns) => {
                // The server's rising columns win over the one the client predicted
                world.blocks.ether_columns_mut().replace(columns);
            }
            ServerToClientMessage::PortalUpdates(portals) => {
                // The server's portals win over those the client predicted; the portals drawn
                // and the walls under them follow
                world.blocks.portals_mut().replace(portals);
            }
            ServerToClientMessage::PortalShot {
                shooter,
                from,
                to,
                color,
                placed,
            } => {
                ev_shots.write(ShotFired {
                    shooter,
                    shot: PortalShot {
                        from,
                        to,
                        color,
                        placed,
                    },
                });
            }
            // The movers, which the prediction pushes the player by, are known at once
            ServerToClientMessage::Feature(msg)
                if msg.feature == <shared::world::MoversMessage as FeatureCodec>::FEATURE =>
            {
                match shared::world::MoversMessage::decode(&msg) {
                    Ok(movers) => world.blocks.movers_mut().apply(movers),
                    Err(err) => warn!("{err}"),
                }
            }
            ServerToClientMessage::Feature(msg) => {
                // The power lines, which the wire spool predicts, are known at once: the server
                // tells them as a player joins, before the game reads the features' messages
                if crate::world::power::lines::receive_lines(&mut world.blocks, &msg) {
                    continue;
                }
                debug!(
                    "Feature message {} (version {}, {} bytes)",
                    msg.feature,
                    msg.version,
                    msg.payload.len()
                );
                commands.write_message(IncomingFeatureMessage(msg));
            }
        }
    }
    if !decoding.missing.is_empty() {
        let missing = std::mem::take(&mut decoding.missing);
        warn!(
            "{} chunks kept could not be read back, asking for them",
            missing.len()
        );
        client.send_game_message(ClientToServerMessage::ResendChunks(missing));
    }
}

/// A message of a feature module the server sent (`ServerToClientMessage::Feature`), for the
/// client side of its feature to read (`shared::features::FeatureCodec::decode`). Nothing reads
/// the messages of a feature the client does not know: they are dropped with the frame's.
#[derive(Message, Clone, Debug)]
#[allow(dead_code)]
pub struct IncomingFeatureMessage(pub FeatureMessage);

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_renet::renet::Bytes;
    use shared::messages::WorldUpdate;
    use shared::world::Chunk;

    /// A message of `count` chunks of air from `first` along x, as the server sends them.
    fn chunks_payload(first: i32, count: i32) -> Bytes {
        let update = WorldUpdate {
            new_map: (first..first + count)
                .map(|x| (IVec3::new(x, 0, 0), Chunk::new()))
                .collect(),
            ..Default::default()
        };
        Bytes::from(shared::game_message_to_payload(
            ServerToClientMessage::WorldUpdate(update),
        ))
    }

    #[test]
    fn chunks_said_unchanged_are_read_from_those_kept_and_the_others_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let paths = shared::GameFolderPaths {
            game_folder_path: dir.path().to_path_buf(),
            assets_folder_path: dir.path().join("assets"),
        };
        let mut chunk = Chunk::new();
        let stone = shared::world::BlockData::new(
            shared::world::BlockId::Stone,
            shared::world::BlockDirection::Front,
        );
        chunk.set(IVec3::new(1, 2, 3), stone);
        let kept_at = IVec3::new(4, 0, 0);
        super::super::chunk_cache::save_world(&paths, 7, None, vec![(kept_at, chunk.clone())])
            .unwrap();
        let kept = CachedWorld::open(&super::super::chunk_cache::world_folder(&paths, 7));

        let never_kept = IVec3::new(5, 0, 0);
        let payload =
            shared::game_message_to_payload(ServerToClientMessage::ChunksUnchanged(vec![
                kept_at, never_kept,
            ]));
        let (message, missing) = decode(&payload, Some(&kept));
        let Some(ServerToClientMessage::WorldUpdate(update)) = message else {
            panic!("not a world update: {message:?}");
        };
        assert_eq!(update.new_map.len(), 1);
        assert_eq!(update.new_map[&kept_at], chunk);
        assert_eq!(missing, [never_kept]);
        assert_eq!(kept.loaded(), 1);

        // without a world kept, all are asked again
        let (_, missing) = decode(&payload, None);
        assert_eq!(missing, [kept_at, never_kept]);
    }

    /// A message of `count` chunks unloaded from `first` along x.
    fn unloads(first: i32, count: i32) -> Pending {
        Pending::Decoded(Some(Box::new(ServerToClientMessage::ChunkUnloads(
            (first..first + count)
                .map(|x| IVec3::new(x, 0, 0))
                .collect(),
        ))))
    }

    #[test]
    fn a_frame_unloads_the_chunks_its_budget_leaves_room_for_and_the_rest_in_order_after() {
        let mut decoding = DecodingChunkMessages::default();
        // a climb out of the Abyss: 20 000 chunks unloaded at once, then chunks
        decoding.pending.push_back(unloads(0, 20_000));
        decoding.pending.push_back(Pending::Decoded(
            decode(&chunks_payload(0, 32), None).0.map(Box::new),
        ));
        decoding.pending.push_back(unloads(20_000, 10));
        let mut unloaded = Vec::new();
        let mut loaded_after = None;
        let mut frames = 0;
        while !decoding.pending.is_empty() {
            frames += 1;
            assert!(frames < 100);
            let mut budget = ApplyBudget::new();
            let mut in_frame = 0;
            while let Some(message) = decoding.next(&mut budget) {
                match message {
                    ServerToClientMessage::ChunkUnloads(chunks) => {
                        in_frame += chunks.len();
                        unloaded.extend(chunks.iter().map(|p| p.x));
                    }
                    ServerToClientMessage::WorldUpdate(_) => loaded_after = Some(unloaded.len()),
                    _ => panic!("an unload or a world update"),
                }
            }
            assert!(
                in_frame <= CHUNKS_UNLOADED_PER_FRAME,
                "{in_frame} in a frame"
            );
        }
        assert!(
            frames >= 20_000 / CHUNKS_UNLOADED_PER_FRAME,
            "{frames} frames"
        );
        // each chunk once, in order, and the chunks after every unload before them
        assert_eq!(unloaded, (0..20_010).collect::<Vec<_>>());
        assert_eq!(loaded_after, Some(20_000));
    }

    #[test]
    fn a_frame_applies_the_chunk_messages_its_budget_leaves_room_for_in_order() {
        let mut decoding = DecodingChunkMessages::default();
        // 2016 chunks came at once, in messages of 32 as the server sends them
        for message in 0..63 {
            decoding.pending.push_back(Pending::Decoded(
                decode(&chunks_payload(message * 32, 32), None)
                    .0
                    .map(Box::new),
            ));
        }
        assert_eq!(decoding.backlog(), (63 * 32, 0));
        let mut applied = Vec::new();
        let mut frames = 0;
        while !decoding.pending.is_empty() {
            frames += 1;
            let mut budget = ApplyBudget::new();
            let mut chunks = 0;
            while let Some(message) = decoding.next(&mut budget) {
                let ServerToClientMessage::WorldUpdate(update) = message else {
                    panic!("a world update");
                };
                chunks += update.new_map.len();
                applied.push(update.new_map.keys().map(|p| p.x).min().unwrap());
            }
            assert!(chunks <= CHUNKS_APPLIED_PER_FRAME, "{chunks} in a frame");
            assert!(frames < 100);
        }
        // over several frames, every message once, in the order they came
        assert!(frames >= 4, "{frames} frames");
        assert_eq!(applied, (0..63).map(|m| m * 32).collect::<Vec<_>>());
    }
}
