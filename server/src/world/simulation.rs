use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use rand::Rng;
use shared::{
    messages::{PlayerFrameInput, PlayerId},
    players::{
        air::Breath,
        blocks::{CallerType, SpawnedMob},
        effects::EffectKind,
        experience::smelting_experience,
        fire::{body_in_fire, body_in_lava, is_doused, stands_on_magma},
        game_mode::{impact_damage, landing_damage, DamageSource, REGENERATION_TICKS},
        melee::StruckKind,
        movement::fall_limit,
        progress::Achievement,
        simulation::start_player_actions,
        Player,
    },
    world::{
        depths::DepthTier, liquid::eye_in_liquid, BlockId, Chunk, ChunkMap, ChunkReach, ItemId,
        ServerMob, WeatherKind, WorldRules, WorldSeed,
    },
};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use crate::{
    init::ServerTime,
    mob::{
        arrow::arrow,
        combat::{self, MobWorld},
    },
    world::{
        block_numbers::SavedNumbers,
        chunk_files::{read_chunk, CHUNKS_DIR},
        container_files::{insert_with_contents, read_chunk_contents, ChunkContents},
        data::ServerWorldMap,
        dropped_items::random_points,
        generation::{WorldGeneration, WorldGenerator},
        portals::is_believable,
        weather::ServerWeather,
    },
};

use super::broadcast_world::{self, active_chunks, active_chunks_of};
use super::pool::generation_pool;
use crate::mob::birth::{self, Unborn};
use crate::mods::{floor_of, reserved_of, ModEvent, Mods};

#[derive(Message, Debug)]
pub struct PlayerInputsEvent {
    pub client_id: ClientId,
    pub input: PlayerFrameInput,
}

/// Chunks being loaded or generated in the background at most, for each thread of the
/// generation pool: a tick or two of work, which keeps the pool busy from a tick to the next
/// (a chunk of the surface takes 1 to 3 ms, one of air microseconds), and no more, so that the
/// chunks nearest to a player who moved are asked for at the next tick rather than behind
/// thousands of others. The tasks already spawned cannot be taken back: with 8192 in flight, a
/// player flying at 40 blocks/s at a render distance of 31 waited about 12 s for the chunks in
/// front of it, which the pool made after those it had left behind.
const CHUNKS_IN_FLIGHT_PER_THREAD: usize = 128;

/// Chunks made on one task of the pool.
const CHUNKS_PER_TASK: usize = 8;

/// Chunks being loaded or generated in the background at most (`CHUNKS_IN_FLIGHT_PER_THREAD`).
pub(crate) fn chunks_in_flight() -> usize {
    CHUNKS_IN_FLIGHT_PER_THREAD * super::pool::generation_threads()
}

/// A chunk that was not loaded, read from its file or generated, with whether animals are to
/// be born in it (`mob::birth`) and what its chests hold.
enum Made {
    Read(Chunk, ChunkContents),
    Generated(Chunk, bool, ChunkContents),
}

/// The folder of a saved world, and the numbers its blocks and its items are saved as; `None`
/// generates every chunk.
pub(super) type Saved<'a> = Option<(&'a Path, &'a Arc<SavedNumbers>)>;

/// The chunk at `chunk_pos`: from its file in the folder of the world `saved`, else generated.
fn make_chunk(
    chunk_pos: IVec3,
    saved: Saved<'_>,
    generator: &WorldGenerator,
    on_tick: bool,
) -> Made {
    use crate::perf::{tick_work, TickWork};
    if let Some((dir, numbers)) = saved {
        let _work = tick_work(TickWork::SyncRead, on_tick);
        shared::perf_scope!("server.chunks.read");
        if let Some(chunk) = read_chunk(&dir.join(CHUNKS_DIR), chunk_pos) {
            return Made::Read(
                numbers.blocks.read(chunk),
                numbers.read_contents(read_chunk_contents(dir, chunk_pos)),
            );
        }
    }
    let _work = tick_work(TickWork::SyncGenerate, on_tick);
    Made::Generated(
        generator.generate_chunk(chunk_pos),
        !generator.chunk_animals(chunk_pos).is_empty(),
        ChunkContents {
            chests: generator.chunk_containers(chunk_pos),
            ..ChunkContents::default()
        },
    )
}

/// Inserts a chunk just made. A generated chunk is dirty: it has to be saved, as inserting it
/// is not logged as a block change; but not one made of a single kind of cell, such as the air
/// above the ground, which is generated again at once, unless animals are to be born in it: they
/// would be again. A chunk read from its file is not dirty. A generated chunk with animals is
/// added to `unborn`, until a player comes near (`mob::birth`).
fn insert_made(
    chunks: &mut ChunkMap,
    dirty_chunks: &mut HashSet<IVec3>,
    unborn: &mut Unborn,
    chunk_pos: IVec3,
    made: Made,
) {
    match made {
        Made::Read(chunk, contents) => insert_with_contents(chunks, chunk_pos, chunk, contents),
        Made::Generated(chunk, animals, contents) => {
            if chunk.uniform().is_none() || animals {
                dirty_chunks.insert(chunk_pos);
            }
            // only the chunks of the villages and the dungeons hold chests and furnaces when generated
            let holds = chunk.may_hold(|block| {
                block.is_some_and(|block| block.id.is_container() || block.id == BlockId::Furnace)
            });
            if holds {
                insert_with_contents(chunks, chunk_pos, chunk, contents);
            } else {
                chunks.insert_chunk(chunk_pos, chunk);
            }
            if animals {
                unborn.insert(chunk_pos);
            }
        }
    }
}

/// Loads the chunks within `radius` of each of `players` that are missing, at once and on the
/// calling thread: from their files in the folder of the world `saved`, else generated. The
/// generated chunks with animals are added to `unborn`. The tick makes those next to the players
/// with `make_near_chunks`.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn generate_missing_chunks<'a>(
    players: impl IntoIterator<Item = (&'a PlayerId, &'a Player)>,
    radius: impl Fn(PlayerId) -> i32,
    chunks: &mut ChunkMap,
    dirty_chunks: &mut HashSet<IVec3>,
    unborn: &mut Unborn,
    saved: Saved<'_>,
    generator: &WorldGenerator,
) {
    let missing: Vec<IVec3> = active_chunks(players, radius, &Default::default())
        .filter(|c| !chunks.is_chunk_loaded(*c))
        .collect();
    if missing.is_empty() {
        return;
    }
    // made side by side on the generation pool, whose threads hold their instances of the
    // worldgen mods: the 27 chunks around a player who joins took 80 ms one after the other
    // through the lobby's worldgen
    let _work = crate::perf::tick_work(crate::perf::TickWork::SyncGenerate, true);
    let made = super::pool::generation_pool().scope(|scope| {
        for c in missing {
            scope.spawn(async move { (c, make_chunk(c, saved, generator, false)) });
        }
    });
    for (c, made) in made {
        insert_made(chunks, dirty_chunks, unborn, c, made);
    }
}

/// The chunks a player's simulation waits for (`movement::terrain_held_by`): its own and the
/// one its gravity pulls it toward, or the one a drifter goes toward, by its weight in its last
/// input.
fn held_by(player: &Player) -> [IVec3; 2] {
    shared::players::movement::terrain_held_by(player)
}

/// Loads the chunks next to each of `players` (a radius of 1) that are missing, which a player
/// who joined or came into another chunk is to have at once, but those `loader` is making
/// already, in the background: those come with the next ticks.
///
/// While the loader has no chunk in flight, as when a player joins, they are made at once, side
/// by side on the generation pool. While it has, the pool is busy with them, its threads at a
/// lower priority in an integrated server, and a chunk spawned on it waited behind them (and
/// the tick ran some of them as it waited): a tick of a flight crossing a chunk border took 15
/// to 46 ms, mostly to make again chunks that were in flight. Then only a player's own chunk and
/// the one it falls toward (`held_by`), which its simulation waits for, are made at once, on
/// the calling thread, even if in flight (the loader's copy is dropped when it comes,
/// `ChunkLoader::insert_wanted`); the loader is given the others, past its limit.
///
/// The generated chunks with animals are added to `unborn`.
fn make_near_chunks<'a>(
    players: impl IntoIterator<Item = (&'a PlayerId, &'a Player)>,
    loader: &mut ChunkLoader,
    chunks: &mut ChunkMap,
    dirty_chunks: &mut HashSet<IVec3>,
    unborn: &mut Unborn,
    saved: Saved<'_>,
) {
    let players: Vec<(&PlayerId, &Player)> = players.into_iter().collect();
    let held: Vec<IVec3> = players.iter().flat_map(|(_, p)| held_by(p)).collect();
    let mut missing: Vec<IVec3> =
        active_chunks(players.iter().copied(), |_| 1, &Default::default())
            .chain(held.iter().copied())
            .filter(|c| {
                !chunks.is_chunk_loaded(*c) && (!loader.in_flight.contains(c) || held.contains(c))
            })
            .collect();
    if missing.is_empty() {
        return;
    }
    missing.sort_unstable_by_key(|c| c.to_array());
    missing.dedup();
    let _work = crate::perf::tick_work(crate::perf::TickWork::SyncGenerate, true);
    let generator = loader.generator.clone();
    let made: Vec<(IVec3, Made)> = if loader.in_flight.is_empty() {
        // side by side on the generation pool, whose threads hold their instances of the
        // worldgen mods: the 27 chunks around a player who joins took 80 ms one after the
        // other through the lobby's worldgen
        let generator = &*generator;
        generation_pool().scope(|scope| {
            for c in missing {
                scope.spawn(async move { (c, make_chunk(c, saved, generator, false)) });
            }
        })
    } else {
        let (now, later): (Vec<IVec3>, Vec<IVec3>) =
            missing.into_iter().partition(|c| held.contains(c));
        loader.spawn(&later, saved);
        now.into_iter()
            .map(|c| (c, make_chunk(c, saved, &generator, false)))
            .collect()
    };
    for (c, made) in made {
        insert_made(chunks, dirty_chunks, unborn, c, made);
    }
}

/// Loads and generates the chunks within the reach of the players on the server pool, in the
/// background: a tick inserts the chunks made since the last one and asks for the next, and
/// the pool goes on between the ticks.
pub struct ChunkLoader {
    generator: Arc<WorldGenerator>,
    /// The chunks asked for and not inserted yet.
    in_flight: HashSet<IVec3>,
    sender: Sender<Vec<(IVec3, Made)>>,
    receiver: Receiver<Vec<(IVec3, Made)>>,
    /// Most chunks in flight.
    most_in_flight: usize,
}

impl ChunkLoader {
    /// The loader of a default world of `seed`.
    #[cfg(test)]
    pub fn new(seed: u32) -> Self {
        Self::with(WorldGenerator::new(seed))
    }

    /// The loader of the chunks `generator` makes.
    #[cfg(test)]
    pub fn with(generator: WorldGenerator) -> Self {
        Self::with_most_in_flight(generator, chunks_in_flight())
    }

    #[cfg(test)]
    fn with_most_in_flight(generator: WorldGenerator, most_in_flight: usize) -> Self {
        Self::of(Arc::new(generator), most_in_flight)
    }

    /// The loader of the chunks of the generator `generator`, shared.
    fn of(generator: Arc<WorldGenerator>, most_in_flight: usize) -> Self {
        let (sender, receiver) = channel();
        Self {
            generator,
            in_flight: HashSet::new(),
            sender,
            receiver,
            most_in_flight,
        }
    }

    pub fn generator(&self) -> &WorldGenerator {
        &self.generator
    }

    /// Inserts the chunks made since the last call, but those loaded meanwhile, by
    /// `generate_missing_chunks`: they may have changed since. The generated ones with animals
    /// are added to `unborn`.
    #[cfg(test)]
    pub(super) fn insert_made(
        &mut self,
        chunks: &mut ChunkMap,
        dirty_chunks: &mut HashSet<IVec3>,
        unborn: &mut Unborn,
    ) {
        self.insert_wanted(chunks, dirty_chunks, unborn, |_| true);
    }

    /// `insert_made`, but for the chunks `wanted` refuses, which no player needs any more: a
    /// player flying away left them behind while they were made. They are dropped as if never
    /// asked for: a chunk is made the same each time, and one read from its file is still there.
    /// A generated one dropped was not inserted, so its animals are not to be born yet either.
    pub(super) fn insert_wanted(
        &mut self,
        chunks: &mut ChunkMap,
        dirty_chunks: &mut HashSet<IVec3>,
        unborn: &mut Unborn,
        wanted: impl Fn(IVec3) -> bool,
    ) {
        let _work = crate::perf::tick_work(crate::perf::TickWork::CollectReady, true);
        let mut dropped = 0;
        for made in self.receiver.try_iter() {
            for (c, made) in made {
                self.in_flight.remove(&c);
                if chunks.is_chunk_loaded(c) {
                    continue;
                }
                if wanted(c) {
                    insert_made(chunks, dirty_chunks, unborn, c, made);
                } else {
                    dropped += 1;
                }
            }
        }
        crate::perf::set_generation_in_flight(self.in_flight.len());
        crate::perf::count_chunks_dropped(dropped);
    }

    /// `ask`, for the reaches of `players` with the render distance `radius`, listed anew.
    #[cfg(test)]
    pub(super) fn ask_players<'a>(
        &mut self,
        players: impl IntoIterator<Item = (&'a PlayerId, &'a Player)>,
        radius: impl Fn(PlayerId) -> i32,
        chunks: &ChunkMap,
        saved: Saved<'_>,
        asked: &mut usize,
    ) -> bool {
        let reaches: Vec<ChunkReach> = players
            .into_iter()
            .map(|(&id, player)| {
                ChunkReach::of_player(player, radius(id), chunks.portals())
                    .wells(chunks.wells())
                    .bodies(chunks.bodies())
            })
            .collect();
        let behind = broadcast_world::behind_portals(&reaches);
        let active: Vec<IVec3> = active_chunks_of(&reaches, behind).collect();
        self.ask(&active, saved, chunks, asked)
    }

    /// Asks for the missing chunks of `active`, the chunks within the reach of each player, the
    /// nearest to each player first, then those around the twins (`active_chunks_of`), listed
    /// once per reach (`LoadedAround::active`), past the first `asked` in that order, which are
    /// known to be loaded or in flight: those of a large render distance would otherwise be
    /// looked at again on every tick until the last is loaded. `asked` then counts those asked
    /// for now. Says whether every chunk within reach is loaded.
    #[cfg(test)]
    pub(super) fn ask(
        &mut self,
        active: &[IVec3],
        saved: Saved<'_>,
        chunks: &ChunkMap,
        asked: &mut usize,
    ) -> bool {
        self.ask_beyond(active, &[], saved, chunks, asked)
    }

    /// `ask`, but the chunks within one of the reaches `loaded` (`ChunkReach::within`), whose
    /// chunks were all loaded and which the server keeps since (`LoadedAround::loaded`), are
    /// taken as loaded, not looked up: a player walking into the next chunk at a render
    /// distance of 64 had the 300 000 chunks of its reach looked up again, 80 ms of a tick.
    pub(super) fn ask_beyond(
        &mut self,
        active: &[IVec3],
        loaded: &[ChunkReach],
        saved: Saved<'_>,
        chunks: &ChunkMap,
        asked: &mut usize,
    ) -> bool {
        let _work = crate::perf::tick_work(crate::perf::TickWork::RequestGeneration, true);
        let mut active = active.iter().copied().skip(*asked);
        let mut missing = Vec::new();
        let mut reached_all = false;
        while self.in_flight.len() + missing.len() < self.most_in_flight {
            let Some(c) = active.next() else {
                reached_all = true;
                break;
            };
            *asked += 1;
            if loaded.iter().any(|reach| reach.within(c, 0)) {
                continue;
            }
            if !chunks.is_chunk_loaded(c) && !self.in_flight.contains(&c) {
                missing.push(c);
            }
        }
        self.spawn(&missing, saved);
        reached_all && self.in_flight.is_empty()
    }

    /// Has the chunks `missing`, which are neither loaded nor in flight, made on the generation
    /// pool, in the background, in tasks of `CHUNKS_PER_TASK`.
    fn spawn(&mut self, missing: &[IVec3], saved: Saved<'_>) {
        for batch in missing.chunks(CHUNKS_PER_TASK) {
            self.in_flight.extend(batch);
            let batch = batch.to_vec();
            let generator = self.generator.clone();
            let sender = self.sender.clone();
            let saved = saved.map(|(dir, blocks)| (dir.to_path_buf(), Arc::clone(blocks)));
            generation_pool()
                .spawn(async move {
                    let made = batch
                        .into_iter()
                        .map(|c| {
                            let saved = saved.as_ref().map(|(dir, blocks)| (dir.as_path(), blocks));
                            let made = make_chunk(c, saved, &generator, false);
                            crate::perf::count_chunk_made(matches!(made, Made::Read(..)));
                            (c, made)
                        })
                        .collect();
                    // the loader is gone with its world: nobody waits for these
                    let _ = sender.send(made);
                })
                .detach();
        }
        crate::perf::set_generation_in_flight(self.in_flight.len());
    }
}

/// The reach of each player (its chunk, its render distance and the portals), with how many of
/// the chunks within their reach, in the order they are reached, are all loaded or in flight,
/// and whether they are all loaded. The server keeps the chunks within reach: while the players
/// stay in the same chunks and no portal changes, the hundreds of thousands of chunks of a
/// large render distance are not looked at again.
#[derive(Default)]
pub struct LoadedAround {
    around: Vec<(PlayerId, ChunkReach)>,
    /// The chunks within reach, each once, in the order they are asked for, those around the
    /// twins last (`active_chunks_of`): listed once per reach, not again on every tick until
    /// they are all loaded, with the hundreds of thousands of chunks of several players made
    /// unique again each time.
    active: Option<Vec<IVec3>>,
    asked: usize,
    complete: bool,
    /// The reaches before, when their chunks were all loaded: those within them and within the
    /// reaches now were kept, and are loaded still (`ChunkLoader::ask_beyond`).
    loaded: Vec<ChunkReach>,
}

/// The generator of the world being played, with the plans it has laid out.
#[derive(Resource)]
pub struct LoadedGenerator(pub Arc<WorldGenerator>);

/// Makes the generator of the world of `seed` made as `generation` says (the base game's
/// without), with the worldgen mods of `mods`, which read its own noises, sets the floor of
/// `chunks` to their regions, or to the lowest floor the world ever had (`Mods::lowest_floor`),
/// and gives `chunks` the bodies of its sky (`WorldGenerator::bodies`), with the sky wells, the
/// zones, the vault and the bodies its mods declare (`Mods::set_worldgen_on`).
/// The server makes it once, when it starts, before the first player
/// joins, who is sent the sky wells of the mods; a server that did not (the apps of the tests)
/// makes it when a player joins or sends inputs, whichever comes first.
pub fn load_generator(
    seed: u32,
    generation: Option<&WorldGeneration>,
    mods: Option<&mut Mods>,
    chunks: &mut ChunkMap,
) -> Arc<WorldGenerator> {
    // The noises are built once per seed, not once per chunk; the generation of the world does
    // not change while the server runs
    let generator = match generation {
        Some(generation) => generation.generator(seed),
        None => WorldGenerator::new(seed),
    };
    let bottom = generator.underground().bottom();
    // the sky islets, whose gravity the simulation reads
    chunks.set_bodies(generator.bodies().clone());
    let mut mods = mods;
    let worldgen = mods.as_mut().and_then(|mods| {
        let terrain = generator.terrain().clone();
        mods.worldgen(terrain, seed, bottom, reserved_of(&generator))
    });
    let floor = worldgen
        .as_ref()
        .map_or(bottom, |worldgen| floor_of(worldgen, bottom));
    chunks.set_floor(
        mods.as_ref()
            .map_or(floor, |mods| mods.lowest_floor(floor, bottom)),
    );
    let generator = Arc::new(match worldgen {
        Some(worldgen) => generator.with_mods(worldgen),
        None => generator,
    });
    if let Some(mods) = mods {
        mods.set_terrain(seed, Some(&generator));
        mods.set_worldgen_on(chunks);
    }
    prepare_generation_threads(&generator);
    generator
}

/// Has each thread of the generation pool make its instances of the worldgen mods of
/// `generator` now, in the background, rather than at its first chunk of their regions
/// (`WorldgenMods::prepare_thread`). Each task waits for the others once done, so that each
/// lands on a thread of its own.
fn prepare_generation_threads(generator: &Arc<WorldGenerator>) {
    if generator.mods().is_none() {
        return;
    }
    let generator = generator.clone();
    super::pool::on_each_generation_thread(move || {
        if let Some(mods) = generator.mods() {
            mods.prepare_thread();
        }
    });
}

/// The generator of the world of `seed`: the one loaded, else one made and inserted
/// (`load_generator`).
pub(crate) fn generator_of(
    commands: &mut Commands,
    loaded: Option<&LoadedGenerator>,
    seed: u32,
    generation: Option<&WorldGeneration>,
    mods: Option<&mut Mods>,
    chunks: &mut ChunkMap,
) -> Arc<WorldGenerator> {
    match loaded {
        Some(LoadedGenerator(generator)) if generator.seed() == seed => generator.clone(),
        _ => {
            let generator = load_generator(seed, generation, mods, chunks);
            commands.insert_resource(LoadedGenerator(generator.clone()));
            generator
        }
    }
}

/// The rewind time of the blow of `input` (`PlayerFrameInput::remote_tick`, the tick the client
/// drew the others at when it ran the step), placed back at the moment within the step its
/// action happened (`PlayerFrameInput::subtick_frac`): a click at the start of a step was seen a
/// tick before the step ran.
pub fn action_remote_tick(input: &PlayerFrameInput) -> Option<f64> {
    let into_step = if input.subtick_frac == 0 {
        1.0
    } else {
        f64::from(input.subtick_frac) / 256.0
    };
    input.remote_tick.map(|tick| tick - (1.0 - into_step))
}

/// Simulates the inputs of the real-time tick: one of each client's queue (`input_queue`), made
/// up when it is missing, and those the server made itself (the bots') or a test handed it
/// (`PlayerInputsEvent`), each as it comes. The chunks the players need are asked for at the
/// world ticks.
#[allow(clippy::too_many_arguments)]
pub fn handle_player_inputs_system(
    mut commands: Commands,
    mut events: MessageReader<PlayerInputsEvent>,
    mut world_map: ResMut<ServerWorldMap>,
    seed: Res<WorldSeed>,
    generation: Option<Res<WorldGeneration>>,
    mut loader: Local<Option<ChunkLoader>>,
    mut loaded_around: Local<LoadedAround>,
    (mods, loaded, rules, weather, trips, features): (
        Option<ResMut<Mods>>,
        Option<Res<LoadedGenerator>>,
        Option<Res<WorldRules>>,
        Option<Res<super::weather::ServerWeather>>,
        Option<Res<crate::mob::rewind::RoundTrips>>,
        Option<Res<shared::ActiveFeatures>>,
    ),
    (queues, realtime, mut taken_log, agent): (
        Option<ResMut<crate::network::input_queue::InputQueues>>,
        Option<Res<crate::init::RealtimeTick>>,
        Option<ResMut<crate::testing::TakenInputs>>,
        Option<ResMut<crate::agent::AgentBridge>>,
    ),
) {
    // the time the planets are at, and whether it runs
    let planets = world_map.chunks.planet_clock();
    let clock = (
        planets.at(realtime.as_deref().map_or(0, |tick| tick.0) as f64),
        planets.is_running(),
    );
    // The inputs of the tick, by client in the order of their ids, then the server's own
    // (the input, whether the server made it up for its client's, missing)
    let mut tick_inputs: Vec<(PlayerInputsEvent, bool)> = Vec::new();
    if let Some(mut queues) = queues {
        let mut ids: Vec<PlayerId> = queues.0.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let queue = queues.0.get_mut(&id).expect("listed");
            tick_inputs.extend(queue.take().into_iter().map(|taken| {
                let input = PlayerInputsEvent {
                    client_id: id,
                    input: taken.input,
                };
                (input, taken.made_up)
            }));
        }
    }
    tick_inputs.extend(events.read().map(|ev| {
        let input = PlayerInputsEvent {
            client_id: ev.client_id,
            input: ev.input.clone(),
        };
        (input, false)
    }));
    // What the agent does with the hands of its player goes into the player's inputs
    if let Some(mut agent) = agent {
        let map = &*world_map;
        agent.hands.lend(
            tick_inputs
                .iter_mut()
                .map(|(ev, _)| (ev.client_id, &mut ev.input)),
            &map.players,
            &map.chunks,
            &map.mobs,
        );
    }
    // Each input is simulated at the real-time tick its client predicted it at, within a few
    // ticks of the server's, which the movers stand at for it (`pushing`)
    let now = realtime.as_deref().map(|tick| tick.0);
    if let Some(now) = now {
        world_map.realtime = now;
        for (ev, _) in &mut tick_inputs {
            shared::vehicles::aboard::cross_input(&mut ev.input, &world_map.chunks);
            ev.input.sim_tick = Some(shared::world::movers::resolve_sim_tick(
                ev.input.sim_tick,
                now,
            ));
        }
    }
    let world_tick = realtime.is_none_or(|tick| tick.is_world_tick());
    let rules = super::rules::rules_of(rules.as_deref());
    // without magic, no spell is queued: `spells_system`, which takes them, does not run
    let magic = features.is_none_or(|features| features.is_enabled(shared::features::ids::MAGIC));
    let storm = weather.is_some_and(|weather| weather.kind == shared::world::WeatherKind::Thunder);
    let generator = generator_of(
        &mut commands,
        loaded.as_deref(),
        seed.0,
        generation.as_deref(),
        mods.map(ResMut::into_inner),
        &mut world_map.chunks,
    );
    if loader
        .as_ref()
        .is_none_or(|l| !Arc::ptr_eq(&l.generator, &generator))
    {
        *loader = Some(ChunkLoader::of(generator, chunks_in_flight()));
        *loaded_around = LoadedAround::default();
    }
    let loader = loader.as_mut().unwrap();
    let mut rng = rand::thread_rng();
    let world_map = world_map.as_mut();
    let spawn_reach = world_map.spawn_reach();
    let players = &mut world_map.players;
    let chunks = &mut world_map.chunks;
    let dropped_items = &mut world_map.dropped_items;
    let dirty_chunks = &mut world_map.dirty_chunks;
    let render_distances = &world_map.render_distances;
    let saved = world_map
        .saved
        .as_deref()
        .map(|dir| (dir, &world_map.numbers));
    let spawn = world_map.spawn;
    let floor = chunks.floor();
    let portal_shots = &mut world_map.portal_shots;
    let unborn = &mut world_map.unborn;
    // The animals of the chunks the players came near, and those hatched from spawn eggs
    let mut born = Vec::new();
    let mut mother_eggs = Vec::new();

    // The chunks around the players are asked for at the world rate: those under the feet of
    // a player come with each of its inputs (`generate_missing_chunks` below)
    let ask_scope = shared::perf::scope("server.chunks.ask");
    if world_tick {
        let headings = &mut world_map.headings;
        headings.update(players.values(), std::time::Instant::now());
        let mut around: Vec<_> = players
            .values()
            .map(|player| {
                let distance = render_distances.get(player.id);
                (
                    player.id,
                    ChunkReach::of_player(player, distance, chunks.portals())
                        .heading(headings.of(player.id))
                        .wells(chunks.wells())
                        .bodies(chunks.bodies()),
                )
            })
            .collect();
        // The chunks around the spawn of an ephemeral world, made as it starts and kept: last, as
        // if of the last player
        around.extend(spawn_reach.map(|reach| (PlayerId::MAX, reach)));
        around.sort_by_key(|(id, _)| *id);
        {
            let kept: Vec<_> = around
                .iter()
                .map(|(_, reach)| reach.kept(super::unload::KEPT_MARGIN))
                .collect();
            loader.insert_wanted(chunks, dirty_chunks, unborn, |c| {
                kept.iter().any(|kept| kept.contains(c))
            });
        }
        if loaded_around.around != around {
            let loaded = if loaded_around.complete {
                std::mem::take(&mut loaded_around.around)
                    .into_iter()
                    .map(|(_, reach)| reach)
                    .collect()
            } else {
                Vec::new()
            };
            *loaded_around = LoadedAround {
                around,
                loaded,
                ..default()
            };
            // A player who joined or came into another chunk gets the chunks next to it in this
            // tick, the rest of its render distance as it is made
            shared::perf_scope!("server.chunks.near");
            make_near_chunks(&*players, loader, chunks, dirty_chunks, unborn, saved);
        }
        if !loaded_around.complete {
            // In the order of their ids, which the count of the chunks asked for relies on
            let LoadedAround {
                around,
                active,
                asked,
                complete,
                loaded,
            } = &mut *loaded_around;
            let active = active.get_or_insert_with(|| {
                let reaches: Vec<ChunkReach> =
                    around.iter().map(|(_, reach)| reach.clone()).collect();
                let behind = broadcast_world::behind_portals(&reaches);
                active_chunks_of(&reaches, behind).collect()
            });
            *complete = loader.ask_beyond(active, loaded, saved, chunks, asked);
        }
    }
    drop(ask_scope);

    // The blows of the players on each other, landed once all the inputs are in, and the
    // slams of the Anvil Heels, the plunges of the duel and the gusts of the Gust Bellows, which
    // reach the other players
    let mut blows = Vec::new();
    // The arrows shot and the daggers thrown, flown ahead by the delay of their shooters once
    // the blows landed
    let mut shots = Vec::new();
    let mut slams = Vec::new();
    let mut plunges = Vec::new();
    let mut gusts = Vec::new();
    for (ev, made_up) in &tick_inputs {
        // An input already simulated, sent again with the next ones (`INPUT_REDUNDANCY`), is not
        // simulated twice, and costs nothing more
        if ev.input.seq != 0
            && players
                .get(&ev.client_id)
                .is_some_and(|player| ev.input.seq <= player.last_input_seq)
        {
            continue;
        }
        // A blow of the duel may strike with the left button up, and an axe hooks with the right
        let armed = players.get(&ev.client_id).is_some_and(|player| {
            player.fencing.may_strike()
                || ev
                    .input
                    .is_pressed(shared::messages::NetworkAction::RightClick)
                    && shared::players::melee::WeaponClass::of(shared::players::blocks::held_item(
                        player, &ev.input,
                    ))
                    .hooks()
        });
        // A blow goes back no further than the round trip of its client allows; a client whose
        // round trip is not measured yet, or a bot, gets the most. It is judged at the moment of
        // its click within the step (`action_remote_tick`)
        let rtt = trips.as_deref().and_then(|trips| trips.of(ev.client_id));
        let seen = action_remote_tick(&ev.input);
        let cap_ticks = crate::mob::rewind::rewind_cap_ticks(rtt, ev.input.interpolation_ms);
        let judged = PlayerFrameInput {
            remote_tick: seen,
            ..PlayerFrameInput::default()
        };
        let foes = combat::foes(
            players.values(),
            ev.client_id,
            &PlayerFrameInput {
                inputs: ev.input.inputs.clone(),
                ..judged
            },
            (&world_map.history, cap_ticks),
            armed,
        );
        // Its shots are flown ahead from what it saw (`rewind::fast_forward_secs`): its arrows
        // below, and the fireballs its mod launches for it
        world_map.history.note_view(
            ev.client_id,
            crate::mob::rewind::ShooterView {
                seen,
                cap_ticks,
                lead_secs: crate::mob::rewind::fast_forward_secs(rtt),
            },
        );
        let Some(player) = players.get_mut(&ev.client_id) else {
            warn!("Ignoring inputs from unknown player {}", ev.client_id);
            continue;
        };
        // How the player fights, which its input's blow already follows
        player.combat = rules.combat;
        let mut mob_world = MobWorld {
            mobs: &mut world_map.mobs,
            changed: &mut world_map.changed_mobs,
            slain: &mut world_map.slain_mobs,
            items: dropped_items,
            chunks,
            recharges: &mut world_map.recharges,
            feed_waits: &mut world_map.feed_waits,
            trades: &mut world_map.trades,
            foes: &foes,
            blows: &mut blows,
            scripted: &world_map.mod_events.mobs,
            scripted_uses: &mut world_map.mod_mob_uses,
            shockwaves: &mut plunges,
            shots: &mut shots,
            reports: &mut world_map.training_reports,
            rewind: combat::Rewind {
                history: Some(&world_map.history),
                seen,
                cap_ticks,
            },
        };
        // What the input aims at is judged as it comes; its clicks there are not for the block
        // behind, and the rest of the input sees them all, as the client's prediction does
        let aim = combat::Aim::of(player, &ev.input, &mob_world);
        let mut taken = combat::interact(player, &ev.input, &aim, &mut mob_world, &mut rng);
        taken.right |= crate::mob::leash::tie_to_post(
            player,
            &taken.spare(&ev.input),
            mob_world.mobs,
            mob_world.changed,
            mob_world.chunks,
        );
        crate::mob::fishing::use_rod(
            &mut world_map.fishing,
            player,
            &taken.spare(&ev.input),
            mob_world.mobs,
            mob_world.changed,
            mob_world.items,
            &mut rng,
        );
        let input = &ev.input;
        // The shots of the input are aimed before its move
        let (eyes, eyes_gravity) = (player.standing_eyes(), player.gravity);
        // The chest on the back of a donkey the player uses is lent to the map meanwhile
        let pack = crate::mob::pack::lend(player, input, mob_world.mobs, mob_world.chunks);
        // and so is its own ender chest; a chest kept for another team does not open
        let ender = super::private_chests::lend_ender(
            player,
            input,
            &world_map.ender_chests,
            mob_world.chunks,
        );
        let guarded = super::private_chests::guard_chests(
            player,
            input,
            &world_map.duels,
            &world_map.chest_teams,
            mob_world.chunks,
        );
        let input: &PlayerFrameInput = &guarded;
        // The items whose clicks go to the mods, as the clients are told them
        if player.scripted_items != world_map.mod_events.items {
            player
                .scripted_items
                .clone_from(&world_map.mod_events.items);
        }
        // A kit or a mod may forbid moves, which the client is told with the movement state,
        // and a thunderstorm charges the Storm Wings
        player.forbidden_moves = rules.forbidden_moves();
        player.pearl_cooldown_ms =
            rules.rift_pearl_cooldown * 1000 / shared::TICKS_PER_SECOND as u32;
        player.in_storm = storm;
        // The vehicle the player moves aboard, or boards, as the client saw it near enough
        let frame = shared::vehicles::aboard::checked_frame(player, input, mob_world.chunks);
        let framed;
        let input: &PlayerFrameInput = if frame == input.deck_frame {
            input
        } else {
            framed = PlayerFrameInput {
                deck_frame: frame,
                ..input.clone()
            };
            &framed
        };
        let started =
            start_player_actions(player, mob_world.chunks, input, taken, CallerType::Server);
        // The blow strikes once the fencing stepped, before the move
        combat::strike(
            player,
            input,
            &aim,
            started.swing(),
            &mut mob_world,
            &mut rng,
        );
        let outcome = started.finish(player, mob_world.chunks, input);
        // A Core placed in the world makes a vehicle, and a driver at its helm steers it
        crate::vehicles::helm::found_on_cores(
            mob_world.chunks,
            &outcome.placed_at,
            player.sky_anchor,
        );
        crate::vehicles::helm::steer(player, &guarded, mob_world.chunks, clock);
        // A chain of hits ends once its target is back on the ground and out of its hitstun
        if player.on_ground && player.fencing.hitstun_ms == 0 {
            player.chain_hits = 0;
        }
        // What the throw of a blow ended in, shown to the players near as a blow of its
        // thrower: a tech, which ends the chain too, or a wall splat
        let ended = if outcome.teched {
            player.chain_hits = 0;
            Some(StruckKind::Tech)
        } else if outcome.splatted {
            Some(StruckKind::Splat)
        } else {
            None
        };
        if let Some(kind) = ended {
            world_map
                .player_strikes
                .push(shared::messages::PlayerStruck {
                    striker: player.thrower.unwrap_or(player.id),
                    target: player.id,
                    kind,
                    at: player.position,
                });
        }
        crate::mob::pack::take_back(
            pack,
            &mut world_map.mobs,
            &mut world_map.changed_mobs,
            chunks,
        );
        super::private_chests::take_back_ender(
            ender,
            player.id,
            &mut world_map.ender_chests,
            chunks,
        );
        let home = &mut world_map.home;
        home.read
            .extend(outcome.signs.iter().map(|&pos| (ev.client_id, pos)));
        home.slept
            .extend(outcome.bedrolls.iter().map(|&pos| (ev.client_id, pos)));
        home.framed
            .extend(outcome.frames.iter().map(|&pos| (ev.client_id, pos)));
        home.photo_framed
            .extend(outcome.photo_frames.iter().map(|&pos| (ev.client_id, pos)));
        home.displayed
            .extend(outcome.displays.iter().map(|&pos| (ev.client_id, pos)));
        for &(at, patterns) in &outcome.banners {
            world_map.places.banners.insert(at, patterns);
            home.decorations_changed = true;
        }
        home.drawn
            .extend(outcome.drawn_maps.iter().map(|&slot| (ev.client_id, slot)));
        world_map
            .mod_uses
            .extend(outcome.used.iter().map(|&used| (ev.client_id, used)));
        world_map
            .mod_item_uses
            .extend(outcome.used_items.iter().map(|&used| (ev.client_id, used)));
        let mod_events = &mut world_map.mod_events;
        for broken in &outcome.broken {
            mod_events.push(ModEvent::BlockBroken {
                player: ev.client_id,
                pos: broken.position,
                block: broken.block,
            });
        }
        for &pos in &outcome.placed_at {
            if let Some(block) = chunks.get_block(pos) {
                mod_events.push(ModEvent::BlockPlaced {
                    player: ev.client_id,
                    pos,
                    block: block.id,
                });
            }
        }
        // Compost grows a sapling at once one time in two
        for &pos in &outcome.fertilized {
            if rng.gen_bool(0.5) {
                if let Some(sapling) = chunks
                    .get_block(pos)
                    .map(|block| block.id)
                    .filter(|&id| shared::world::growth::is_sapling(id))
                {
                    super::ticks::grow_tree(chunks, pos, sapling, rng.gen());
                }
            }
        }
        if !outcome.bedrolls.is_empty() {
            player.earn(Achievement::Bed);
        }
        player.learn_blocks(outcome.broken.iter().map(|b| b.block), &outcome.placed);
        player.mined(outcome.broken.len());
        for block in &outcome.broken {
            // A banner keeps its patterns
            if let Some(dropped) = super::decor::broken_banner(&mut world_map.places, block) {
                world_map.home.decorations_changed = true;
                if !dropped_items.off {
                    dropped_items.spawn(dropped);
                }
                continue;
            }
            dropped_items.drop_mined(block, player.id, &mut rng);
        }
        for &(item, nb) in &outcome.smelted {
            let points = random_points(smelting_experience(item) * nb, &mut rng);
            dropped_items.drop_orb(points, player.position, &mut rng);
        }
        for stack in outcome.dropped {
            dropped_items.drop_from_player(stack, player);
        }
        for stack in outcome.thrown {
            dropped_items.throw_from_player(stack, player);
        }
        for mob in &outcome.spawned {
            // the Ember Mother is summoned by the boss's system, which may refuse her
            if mob.kind.is_boss() {
                let feet = mob.position - Vec3::Y * (mob.kind.size().y / 2.0);
                mother_eggs.push((player.id, feet));
                continue;
            }
            born.push(hatch(chunks, mob));
        }
        portal_shots.extend(
            outcome
                .shots
                .iter()
                .filter(|shot| is_believable(shot, eyes))
                .map(|shot| (player.id, *shot)),
        );
        if let Some(thrown) = outcome.pearl {
            born.push(crate::mob::pearl::pearl(player.id, eyes, thrown));
        }
        if let Some(shot) = outcome.arrow {
            let mut shot = arrow(player.id, eyes, input.camera.forward().as_vec3(), shot);
            // below the eyes along its gravity, for a player turned by a crystal
            if eyes_gravity != shared::gravity::Gravity::Down {
                shot.position = eyes - eyes_gravity.up() * crate::mob::arrow::BELOW_EYES;
            }
            // its shooter, whose feathers it wears on the clients (the Workshop's)
            shot.owner = Some(player.name.clone());
            // flown ahead once every input of the tick is in (`arrow::fast_forward`)
            shots.push(shot);
        }
        if rules.hunger {
            player.exhaust(outcome.exhaustion);
        }
        if let Some(fallen) = outcome.fallen.filter(|_| rules.fall_damage) {
            let damage = player
                .inventory
                .cushioned_fall(landing_damage(fallen, player.jump_boost));
            player.hurt(rules.fall_hurt(damage), DamageSource::Fall);
        }
        if let Some(speed) = outcome.crashed.filter(|_| rules.fall_damage) {
            player.hurt(impact_damage(speed), DamageSource::Crash);
        }
        // The column of an ether rune stands for everyone
        if let Some(column) = outcome.cast.and_then(|cast| cast.raised) {
            chunks.ether_columns_mut().raise(column);
        }
        // So does a wizard's updraft; the rest of a spell is the spells' (`spells_system`)
        if let Some(casting) = outcome.spells.cast.filter(|_| magic) {
            if let Some(column) = casting.raised {
                chunks.ether_columns_mut().raise(column);
            }
            world_map.spells.cast.push(casting);
        }
        if let Some(glyph) = outcome.spells.learned {
            world_map.spells.learned.push((player.id, glyph));
        }
        if outcome.slammed {
            let feet = player.position - player.gravity.up() * (player.height / 2.0);
            slams.push((player.id, feet));
        }
        if let Some(fallen) = outcome.plunged {
            let feet = player.position - player.gravity.up() * (player.height / 2.0);
            plunges.push((combat::plunge_blow(player, input, fallen), feet));
        }
        if let Some(look) = outcome.gusted {
            gusts.push((player.id, player.eye_position(), look));
        }
        if let (Some(mover), Some(tick)) = (outcome.squeezed, ev.input.sim_tick) {
            world_map.squeezes.push(super::movers::Squeeze {
                tick,
                player: player.id,
                mover,
            });
        }
        if fell_out(player.position.y, floor) {
            fall_out_of_the_world(player, spawn);
        }

        player.last_input_processed = ev.input.time_ms;
        if ev.input.seq >= player.last_input_seq {
            player.last_input_tick = ev.input.sim_tick.unwrap_or_default();
        }
        player.last_input_seq = player.last_input_seq.max(ev.input.seq);
        if let Some(log) = taken_log.as_deref_mut().filter(|_| !made_up) {
            log.0.push((ev.client_id, ev.input.seq));
        }

        // The simulation holds a player still while its chunk or the one below is missing, and
        // a falling player can cross a chunk within one batch of inputs. The chunks next to
        // the player's are enough: the rest of the render distance waits for the next tick.
        // The other players did not move
        make_near_chunks(
            [(&ev.client_id, &*player)],
            loader,
            chunks,
            dirty_chunks,
            unborn,
            saved,
        );
    }

    for blow in &blows {
        let [Some(striker), Some(target)] = players.get_disjoint_mut([&blow.striker, &blow.target])
        else {
            continue;
        };
        let Some(kind) = combat::land(blow, striker, target, &world_map.duels) else {
            continue;
        };
        world_map
            .player_strikes
            .push(shared::messages::PlayerStruck {
                striker: blow.striker,
                target: blow.target,
                kind,
                at: target.position,
            });
        if kind == StruckKind::Kill {
            world_map.mod_events.push(ModEvent::Died {
                player: blow.target,
                killer: Some(blow.striker),
            });
        }
    }

    // The shockwaves of the plunges that landed and of the quakes, and the sweeps of the sliders
    let mut struck = Vec::new();
    for (blow, at) in plunges {
        struck.extend(combat::plunge(world_map, &blow, at, &mut rng));
    }
    if rules.combat == shared::world::CombatStyle::Crossed {
        struck.extend(combat::sweep_sliders(world_map));
    }
    for strike in struck {
        if strike.kind == StruckKind::Kill {
            world_map.mod_events.push(ModEvent::Died {
                player: strike.target,
                killer: Some(strike.striker),
            });
        }
        world_map.player_strikes.push(strike);
    }

    for (striker, eye, look) in gusts {
        combat::gust(world_map, striker, eye, look);
    }

    for (striker, at) in slams {
        for player in combat::slam(world_map, striker, at, &mut rng) {
            world_map.mod_events.push(ModEvent::Died {
                player,
                killer: Some(striker),
            });
        }
    }

    // An arrow (or a dagger thrown) of a lagged shooter starts where its shooter saw it leave,
    // having met on its way what its shooter saw there (`rewind`); one that hit on its way is no
    // mob
    for shot in shots {
        born.extend(crate::mob::arrow::fast_forward(shot, world_map, &mut rng));
    }

    world_map.boss.eggs.extend(mother_eggs);
    // the animals of the chunks come after the mobs of the players, which always come
    let hatched = born.len();
    birth::bear(world_map, loader.generator(), &mut born);
    if !rules.mob_spawning {
        born.truncate(hatched);
    }
    for mob in born {
        crate::mob::add_mob(&mut world_map.mobs, &mut world_map.changed_mobs, mob);
    }
}

/// The mob a player hatched from a spawn egg: a hostile as strong as the depth makes it; a
/// guardian or a mob of a pack kind remembers where it was put (`ServerMob::hatched`), and lives
/// there, the guardian keeping to it as to its hall; a giant is of the size the egg says.
pub(crate) fn hatch(chunks: &ChunkMap, mob: &SpawnedMob) -> ServerMob {
    // a giant of the egg's size, its feet where the egg was put (`giants`)
    if mob.kind.is_giant() {
        let feet = mob.position - Vec3::Y * (mob.kind.size().y / 2.0);
        let size = mob.size.or(mob.kind.native_size()).unwrap_or(16.0);
        return ServerMob::new_giant(mob.kind, feet, shared::world::giants::clamp_size(size));
    }
    let tier =
        DepthTier::of(chunks, mob.position.floor().as_ivec3()).filter(|_| mob.kind.is_hostile());
    let mut hatched = ServerMob::new(mob.kind, mob.position).in_tier(tier);
    if mob.kind.is_guardian() || mob.kind.is_scripted() {
        hatched.hatched = Some(mob.position - Vec3::Y * (mob.kind.size().y / 2.0));
    }
    if mob.kind.is_guardian() {
        hatched.home = Some(mob.position);
    }
    hatched
}

/// Whether a player at the height `y` fell out of the world whose floor is `floor`: below
/// `fall_limit`.
pub fn fell_out(y: f32, floor: i32) -> bool {
    y < fall_limit(floor)
}

/// A player who `fell_out` is taken back to `spawn`, and dies on the way in survival: a
/// teleport (`Player::teleport`), which keeps what the rules and the game gave it.
fn fall_out_of_the_world(player: &mut Player, spawn: Vec3) {
    player.hurt(player.health, DamageSource::Void);
    player.teleport(spawn, shared::gravity::Gravity::Down);
}

/// Counts down the invulnerability of each player after a hit, and its memory of the last mob
/// that hit it. Runs first in the tick, so a hit lands again `INVULNERABILITY_TICKS` later.
pub fn tick_damage_timers_system(mut world_map: ResMut<ServerWorldMap>) {
    for player in world_map.players.values_mut() {
        player.tick_damage_timers();
    }
}

/// Each player breathes for a tick: it loses air while its eyes are in a liquid or in the
/// vacuum, and drowns or suffocates with none left. Runs once the inputs of the tick moved the
/// players; the rooms it breathes in are those of the last tick (`rooms`). The pilot of a sealed
/// cockpit breathes whatever the air outside (`aboard::in_sealed_cockpit`).
pub fn breathe_system(
    mut world_map: ResMut<ServerWorldMap>,
    rules: Option<Res<WorldRules>>,
    rooms: Option<Res<super::rooms::Rooms>>,
) {
    let vacuum = super::rules::rules_of(rules.as_deref()).vacuum;
    let ServerWorldMap {
        chunks, players, ..
    } = &mut *world_map;
    for player in players.values_mut() {
        // a sealed cockpit holds air for its pilot, and fills the suit's bottle
        let breath = if shared::vehicles::aboard::in_sealed_cockpit(player, chunks) {
            Breath::Air
        } else {
            breath_at(chunks, vacuum, rooms.as_deref(), player.eye_position())
        };
        player.breathe(breath);
    }
}

/// What eyes at `eyes` breathe: a liquid, or with the rule `vacuum` on (`WorldRules::vacuum`)
/// nothing where the open air is too thin (`ChunkMap::breathable_air_at`) out of a pressurised
/// room of `rooms`, else air.
pub fn breath_at(
    chunks: &ChunkMap,
    vacuum: bool,
    rooms: Option<&super::rooms::Rooms>,
    eyes: Vec3,
) -> Breath {
    if eye_in_liquid(chunks, eyes) {
        Breath::Liquid
    } else if !super::rooms::breathable_at(chunks, vacuum, rooms, eyes) {
        Breath::Vacuum
    } else {
        Breath::Air
    }
}

/// Each player in lava is hurt by it and set burning, each player in a fire catches it, and a
/// burning player burns for a tick, unless water or the rain under the open sky puts it out,
/// which they do not while it is in lava. Runs once the inputs of the tick moved the players.
/// A player who joined in the tick, which a mod is yet to be told of, is left alone: it stands
/// where the server put it, over the origin in a void world, until the mod moves it to its
/// spawn, and the lobby's origin is the lava of its forge.
pub fn burn_system(mut world_map: ResMut<ServerWorldMap>, weather: Res<ServerWeather>) {
    let raining = weather.kind != WeatherKind::Clear;
    let ServerWorldMap {
        chunks,
        players,
        mod_events,
        ..
    } = &mut *world_map;
    for (id, player) in players.iter_mut() {
        if mod_events.queue.contains(&ModEvent::Joined(*id)) {
            continue;
        }
        let in_lava = body_in_lava(chunks, player);
        player.bathe_in_lava(in_lava);
        let in_fire = body_in_fire(chunks, player) || stands_on_magma(chunks, player);
        let doused = !in_lava && is_doused(chunks, player, raining);
        player.burn(in_fire, doused);
    }
}

/// A tick of the status effects of each player (`Player::tick_effects`): poison, burn and
/// regeneration change its health, and its slowness is set for its next inputs. Runs once the
/// inputs of the tick moved the players.
pub fn status_effects_system(mut world_map: ResMut<ServerWorldMap>) {
    let content = shared::content::content();
    let charms: Vec<(ItemId, EffectKind)> = CHARMS
        .iter()
        .filter_map(|&(name, effect)| Some((content.item_named(name)?, effect)))
        .collect();
    for player in world_map.players.values_mut() {
        for &(charm, effect) in &charms {
            wear_charm(player, charm, effect);
        }
        player.tick_effects();
    }
}

/// The charms the guardians leave (`mob::guardians`), and the effect each keeps up while
/// carried: the Ember Charm wards off the fire, the Castellan's Signet strengthens the blows,
/// the Tide Pearl lets breathe under water.
pub const CHARMS: [(&str, EffectKind); 3] = [
    ("ember_charm", EffectKind::FireResistance),
    ("castellan_signet", EffectKind::Strength),
    ("tide_pearl", EffectKind::WaterBreathing),
];

/// The `effect` a `charm` anywhere in the inventory of a player keeps up: renewed while it runs
/// low, so that it never runs out while carried.
pub fn wear_charm(player: &mut Player, charm: ItemId, effect: EffectKind) {
    let carried = player
        .inventory
        .inner
        .values()
        .any(|stack| stack.item_id == charm);
    let left = player
        .effects
        .0
        .iter()
        .find(|worn| worn.kind == effect)
        .map_or(0, |worn| worn.ticks_left);
    if carried && left < CHARM_RENEW_TICKS {
        player.take_effect(effect, 1, CHARM_TICKS);
    }
}

/// The effect of a charm: renewed to `CHARM_TICKS` when it has less than
/// `CHARM_RENEW_TICKS` left.
const CHARM_TICKS: u32 = 3 * shared::TICKS_PER_SECOND as u32;
const CHARM_RENEW_TICKS: u32 = shared::TICKS_PER_SECOND as u32;

/// Every `REGENERATION_TICKS`, each player's metabolism (`Player::metabolise`): a fed player
/// gets a point of health back, a starving one loses one.
///
/// Without hunger (`WorldRules::hunger`), the food of every player stays full; without
/// `WorldRules::natural_regen`, nothing heals but starving still hurts.
pub fn metabolism_system(
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    rules: Option<Res<WorldRules>>,
) {
    let rules = super::rules::rules_of(rules.as_deref());
    if !rules.hunger {
        for player in world_map.players.values_mut() {
            player.feed_fully();
        }
    }
    if !time.0.is_multiple_of(REGENERATION_TICKS) {
        return;
    }
    for player in world_map.players.values_mut() {
        player.metabolise_ruled(rules.natural_regen);
    }
}

/// Sends every player's state to every client, once the tick has simulated the inputs and
/// given the players the items they picked up. A player is sent its own inventory and open
/// chest or furnace; the others only see it move.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::broadcast_world::get_all_active_chunks;
    use shared::messages::NetworkAction;
    use shared::players::game_mode::{DeathCause, GameMode, INVULNERABILITY_TICKS, MAX_HEALTH};
    use shared::players::{air::MAX_AIR, constants::EYE_HEIGHT, PLAYER_HEIGHT};
    use shared::world::BlockId;
    use shared::world::MobKind;

    #[test]
    fn the_vault_and_the_bodies_the_worldgen_mods_declare_reach_the_servers_map() {
        use crate::mods::{testing::fixture, ModLimits, Mods};
        use shared::gravity::Gravity;
        use shared::world::crystals::select_pull;
        // a folder of packs holding the probe's worldgen, which declares a vault and a body
        let packs = tempfile::tempdir().unwrap();
        let probe = packs.path().join("probe");
        std::fs::create_dir_all(&probe).unwrap();
        std::fs::copy(
            fixture("probe", "worldgen.wasm"),
            probe.join("worldgen.wasm"),
        )
        .unwrap();
        let seed = 42;
        let settings = shared::world::WorldGenSettings::default();
        let mut mods = Mods::start_with(Some(packs.path()), ModLimits::default(), seed, &settings);
        // without the mods: no vault, no declared body, the islets of the seed
        let mut chunks = ChunkMap::default();
        load_generator(seed, None, None, &mut chunks);
        assert_eq!(chunks.vault(), None);
        assert!(chunks.bodies().declared().is_empty());
        assert!(chunks.bodies().islets().is_some());

        load_generator(seed, None, Some(&mut mods), &mut chunks);
        assert!(mods.take_notices().is_empty());
        let vault = chunks.vault().expect("the probe's vault");
        assert_eq!(Some(vault), mods.vault());
        let declared = chunks.bodies().declared().to_vec();
        assert!(!declared.is_empty());
        assert_eq!(declared, mods.declared_bodies());
        assert!(chunks.bodies().islets().is_some(), "the islets kept");
        // the body pulls over its top, the world above the void weighs nothing, and under the
        // vault as it always did
        let body = declared[0].body;
        let over = body.middle() + Vec3::Y * (body.half + 1.0);
        assert_eq!(
            select_pull(&chunks, over, Gravity::Down),
            body.pull_at(over, Gravity::Down).unwrap()
        );
        let void = Vec3::new(
            body.middle().x + 3.0 * body.reach(),
            vault.void_bottom as f32 + 10.0,
            0.0,
        );
        assert_eq!(select_pull(&chunks, void, Gravity::Down).weight, 0.0);
        let ground = Vec3::new(0.0, vault.fade_bottom as f32 - 10.0, 0.0);
        assert_eq!(
            select_pull(&chunks, ground, Gravity::Down),
            shared::gravity::Pull::WORLD
        );
    }

    /// Two players a block and a half apart on a stone floor, the first looking at the second,
    /// whose blows go through the inputs system.
    fn duel_app(pvp: bool) -> App {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15)),
            ..Default::default()
        };
        world_map
            .chunks
            .fill_box(IVec3::new(-8, 0, -8), IVec3::new(8, 0, 8), BlockId::Stone);
        world_map.duels.pvp = pvp;
        world_map.mod_events.players = true;
        for (id, z) in [(1, 0.5), (2, -1.0)] {
            let position = Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0, z);
            let mut player = Player::new(id, format!("p{id}"), position, Transform::default());
            player.on_ground = true;
            world_map.players.insert(id, player);
        }
        let mut app = App::new();
        app.insert_resource(world_map)
            .insert_resource(WorldSeed(1))
            .add_message::<PlayerInputsEvent>()
            .add_systems(Update, handle_player_inputs_system);
        app
    }

    /// A left click of the first player of `duel_app`, at the eyes of the second.
    fn strike(app: &mut App) {
        let eyes = Vec3::new(0.5, 1.0 + PLAYER_HEIGHT / 2.0 + EYE_HEIGHT, 0.5);
        let input = PlayerFrameInput {
            time_ms: 50,
            delta_ms: 50,
            inputs: [NetworkAction::LeftClick].into_iter().collect(),
            camera: Transform::from_translation(eyes).looking_to(Vec3::NEG_Z, Vec3::Y),
            ..Default::default()
        };
        app.world_mut().write_message(PlayerInputsEvent {
            client_id: 1,
            input,
        });
        app.update();
    }

    #[test]
    fn an_egg_of_a_size_hatches_a_giant_of_that_size_on_the_cell_it_was_put_on() {
        let chunks = ChunkMap::default();
        let mut eggs = 0;
        for item in shared::world::ItemId::all() {
            let (Some(kind), Some(size)) = (item.spawned_mob(), item.spawned_size()) else {
                continue;
            };
            eggs += 1;
            let put = SpawnedMob {
                kind,
                position: ServerMob::standing_at(kind, 0.5, 1.0, 0.5),
                size: Some(size),
            };
            let giant = hatch(&chunks, &put);
            assert_eq!(giant.giant.as_ref().map(|giant| giant.size), Some(size));
            let feet = giant.position.y - giant.height / 2.0;
            assert!(
                (feet - 1.0).abs() < 1e-3,
                "{item:?} stands on the cell: {feet}"
            );
            assert_eq!(
                Vec3::new(giant.width, giant.height, giant.depth),
                giant.kind_box()
            );
            // the bigger, the stronger
            let native = ServerMob::new_giant(kind, Vec3::ZERO, kind.native_size().unwrap());
            assert_eq!(
                giant.max_health() > native.max_health(),
                size > kind.native_size().unwrap(),
                "{item:?}"
            );
        }
        assert!(eggs > 0, "the giants have their eggs");
    }

    #[test]
    fn a_blow_through_the_inputs_lands_on_the_player_aimed_at_while_pvp_is_on() {
        for pvp in [true, false] {
            let mut app = duel_app(pvp);
            app.world_mut()
                .resource_mut::<ServerWorldMap>()
                .players
                .get_mut(&2)
                .unwrap()
                .health = 1;
            strike(&mut app);
            let map = app.world().resource::<ServerWorldMap>();
            assert_eq!(map.players[&2].is_dead(), pvp, "pvp {pvp}");
            let told = map.mod_events.queue.contains(&ModEvent::Died {
                player: 2,
                killer: Some(1),
            });
            assert_eq!(told, pvp, "the mods are told who killed");
        }
    }

    #[test]
    fn the_damage_timers_count_down_every_tick() {
        let mut app = App::new();
        let mut world_map = ServerWorldMap::default();
        let mut player = Player::new(1, "hit".into(), Vec3::ZERO, Transform::default());
        player.hurt(1, DamageSource::Mob(MobKind::Wolf));
        world_map.players.insert(1, player);
        app.insert_resource(world_map)
            .add_systems(Update, tick_damage_timers_system);
        let player = |app: &App| app.world().resource::<ServerWorldMap>().players[&1].clone();

        app.update();
        assert_eq!(player(&app).invulnerable_ticks, INVULNERABILITY_TICKS - 1);
        for _ in 1..INVULNERABILITY_TICKS {
            app.update();
        }
        assert_eq!(player(&app).invulnerable_ticks, 0);
        assert!(player(&app).last_mob_hit.is_some());
    }

    #[test]
    fn a_player_whose_head_is_under_water_loses_air_and_one_with_wet_feet_does_not() {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15)),
            ..Default::default()
        };
        // A pool two blocks deep at x = 1, one block deep at x = 5, on stone
        world_map
            .chunks
            .fill_box(IVec3::ZERO, IVec3::new(15, 0, 15), BlockId::Stone);
        world_map
            .chunks
            .fill_box(IVec3::new(1, 1, 1), IVec3::new(1, 2, 1), BlockId::Water);
        world_map
            .chunks
            .fill_box(IVec3::new(5, 1, 1), IVec3::new(5, 1, 1), BlockId::Water);
        let standing_in = |id, x: f32| Player {
            id,
            position: Vec3::new(x, 1.0 + PLAYER_HEIGHT / 2.0, 1.5),
            ..Default::default()
        };
        world_map.players.insert(1, standing_in(1, 1.5));
        world_map.players.insert(2, standing_in(2, 5.5));
        let mut app = App::new();
        app.insert_resource(world_map)
            .add_systems(Update, breathe_system);

        for _ in 0..10 {
            app.update();
        }
        let players = &app.world().resource::<ServerWorldMap>().players;
        assert_eq!(players[&1].air, MAX_AIR - 10);
        assert_eq!(players[&2].air, MAX_AIR);
    }

    /// A world of Space's vault and four players, at the spawn, up in the void, up in the void
    /// in creative, and up in the void wearing the space suit, after `ticks` breaths under
    /// `rules`.
    fn breathing_under_the_vault(rules: WorldRules, ticks: u32) -> ServerWorldMap {
        let vault = shared::world::Vault::new(400, 1500).unwrap();
        let mut world_map = ServerWorldMap::default();
        world_map.chunks.set_vault(Some(vault));
        let at = |id, y: i32, game_mode| Player {
            id,
            position: Vec3::new(0.5, y as f32, 0.5),
            game_mode,
            ..Default::default()
        };
        let high = vault.void_bottom + 50;
        let survival = shared::players::game_mode::GameMode::Survival;
        let creative = shared::players::game_mode::GameMode::Creative;
        world_map.players.insert(1, at(1, 70, survival));
        world_map.players.insert(2, at(2, high, survival));
        world_map.players.insert(3, at(3, high, creative));
        let mut suited = at(4, high, survival);
        for item_id in [
            ItemId::SpaceHelmet,
            ItemId::SpaceSuit,
            ItemId::SpaceTrousers,
            ItemId::SpaceBoots,
        ] {
            let slot = item_id.worn_piece().unwrap().slot();
            let stack = shared::world::ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            suited.inventory.inner.insert(slot, stack);
        }
        world_map.players.insert(4, suited);
        let mut app = App::new();
        app.insert_resource(world_map)
            .insert_resource(rules)
            .add_systems(Update, breathe_system);
        for _ in 0..ticks {
            app.update();
        }
        app.world_mut().remove_resource::<ServerWorldMap>().unwrap()
    }

    #[test]
    fn a_player_runs_out_of_air_up_in_the_void_and_not_at_the_spawn_nor_in_creative() {
        let world_map = breathing_under_the_vault(WorldRules::default(), u32::from(MAX_AIR) + 60);
        let players = &world_map.players;
        assert_eq!(players[&1].air, MAX_AIR, "at the spawn");
        assert_eq!(players[&1].health, MAX_HEALTH);
        assert_eq!(players[&2].air, 0, "in the void");
        assert!(players[&2].health < MAX_HEALTH);
        assert_eq!(players[&3].air, MAX_AIR, "in creative");
        assert_eq!(players[&4].air, MAX_AIR, "breathing from its bottle");
        assert!(players[&4].bottle < shared::players::air::MAX_BOTTLE);
    }

    /// The bug caught: the pilot of a sealed cockpit, flying up through the void, suffocated in
    /// its seat, or its suit's bottle never filled there.
    #[test]
    fn the_pilot_of_a_sealed_cockpit_breathes_in_the_void_and_its_bottle_fills() {
        use shared::players::air::MAX_BOTTLE;
        use shared::vehicles::{Vehicle, VehicleId, VehiclePose};
        use shared::world::{BlockData, BlockDirection, BlockId};
        let vault = shared::world::Vault::new(400, 1500).unwrap();
        let high = (vault.void_bottom + 50) as f32;
        for (seat, breathes) in [
            (BlockId::VehicleCockpit, true),
            (BlockId::VehicleHelm, false),
        ] {
            let mut world_map = ServerWorldMap::default();
            world_map.chunks.set_vault(Some(vault));
            let mut vehicle = Vehicle::new(VehiclePose {
                translation: Vec3::new(0.0, high, 0.0),
                ..Default::default()
            });
            let at = IVec3::new(1, 1, 1);
            vehicle
                .set_block(at, Some(BlockData::new(seat, BlockDirection::Front)))
                .unwrap();
            world_map
                .chunks
                .vehicles_mut()
                .insert(VehicleId(1), vehicle);
            let mut pilot = Player {
                id: 1,
                game_mode: shared::players::game_mode::GameMode::Survival,
                ..Default::default()
            };
            for item_id in [
                ItemId::SpaceHelmet,
                ItemId::SpaceSuit,
                ItemId::SpaceTrousers,
                ItemId::SpaceBoots,
            ] {
                let slot = item_id.worn_piece().unwrap().slot();
                let stack = shared::world::ItemStack {
                    item_id,
                    item_type: item_id.get_default_type(),
                    nb: 1,
                };
                pilot.inventory.inner.insert(slot, stack);
            }
            pilot.bottle = MAX_BOTTLE / 2;
            assert!(shared::players::sitting::sit(
                &mut pilot,
                at,
                BlockDirection::Front
            ));
            let seated = shared::players::sitting::seated_centre(at, pilot.height);
            pilot.deck = Some(shared::vehicles::aboard::Deck {
                vehicle: VehicleId(1),
                position: seated,
                velocity: Vec3::ZERO,
            });
            // the seat is in the vehicle's grid, up in the void
            pilot.position = seated + Vec3::new(0.0, high, 0.0);
            world_map.players.insert(1, pilot);
            let mut app = App::new();
            app.insert_resource(world_map)
                .insert_resource(WorldRules::default())
                .add_systems(Update, breathe_system);
            for _ in 0..u32::from(MAX_AIR) {
                app.update();
            }
            let pilot = &app.world().resource::<ServerWorldMap>().players[&1];
            assert_eq!(pilot.air, MAX_AIR, "{seat:?}");
            if breathes {
                assert!(pilot.bottle > MAX_BOTTLE / 2, "{seat:?}: the bottle fills");
            } else {
                assert!(
                    pilot.bottle < MAX_BOTTLE / 2,
                    "{seat:?}: it breathes its bottle: {} at {}",
                    pilot.bottle,
                    pilot.eye_position()
                );
            }
        }
    }

    #[test]
    fn with_the_vacuum_off_the_void_is_breathed() {
        let rules = WorldRules {
            vacuum: false,
            ..Default::default()
        };
        let world_map = breathing_under_the_vault(rules, u32::from(MAX_AIR) + 60);
        for player in world_map.players.values() {
            assert_eq!(player.air, MAX_AIR, "{}", player.id);
            assert_eq!(player.health, MAX_HEALTH, "{}", player.id);
        }
    }

    #[test]
    fn a_player_breathes_again_once_back_under_the_thin_air() {
        let vault = shared::world::Vault::new(400, 1500).unwrap();
        let mut chunks = ChunkMap::default();
        chunks.set_vault(Some(vault));
        let mut player = Player {
            position: Vec3::new(0.5, (vault.void_bottom + 50) as f32, 0.5),
            ..Default::default()
        };
        for _ in 0..100 {
            player.breathe(breath_at(&chunks, true, None, player.eye_position()));
        }
        assert!(player.air < MAX_AIR);
        let short = player.air;
        player.position.y = (vault.fade_bottom - 10) as f32;
        player.breathe(breath_at(&chunks, true, None, player.eye_position()));
        assert!(player.air > short);
    }

    #[test]
    fn a_player_standing_in_a_fire_burns_unless_it_rains_on_it() {
        for (kind, burns) in [(WeatherKind::Clear, true), (WeatherKind::Rain, false)] {
            let mut world_map = ServerWorldMap {
                chunks: ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15)),
                ..Default::default()
            };
            world_map
                .chunks
                .fill_box(IVec3::ZERO, IVec3::new(15, 0, 15), BlockId::Stone);
            world_map
                .chunks
                .fill_box(IVec3::new(1, 1, 1), IVec3::new(1, 1, 1), BlockId::Fire);
            let player = Player {
                id: 1,
                position: Vec3::new(1.5, 1.0 + PLAYER_HEIGHT / 2.0, 1.5),
                ..Default::default()
            };
            world_map.players.insert(1, player);
            let mut weather = ServerWeather::new(&mut rand::thread_rng());
            weather.kind = kind;
            let mut app = App::new();
            app.insert_resource(world_map)
                .insert_resource(weather)
                .add_systems(Update, (tick_damage_timers_system, burn_system).chain());

            for _ in 0..21 {
                app.update();
            }
            let player = &app.world().resource::<ServerWorldMap>().players[&1];
            assert_eq!(player.is_burning(), burns, "{kind:?}");
            let health = if burns { MAX_HEALTH - 2 } else { MAX_HEALTH };
            assert_eq!(player.health, health, "{kind:?}");
        }
    }

    #[test]
    fn a_player_in_lava_burns_even_in_the_rain_and_takes_four_every_ten_ticks() {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15)),
            ..Default::default()
        };
        world_map
            .chunks
            .fill_box(IVec3::ZERO, IVec3::new(15, 0, 15), BlockId::Stone);
        world_map
            .chunks
            .fill_box(IVec3::new(1, 1, 1), IVec3::new(1, 1, 1), BlockId::Lava);
        let player = Player {
            id: 1,
            position: Vec3::new(1.5, 1.0 + PLAYER_HEIGHT / 2.0, 1.5),
            ..Default::default()
        };
        world_map.players.insert(1, player);
        let mut weather = ServerWeather::new(&mut rand::thread_rng());
        weather.kind = WeatherKind::Rain;
        let mut app = App::new();
        app.insert_resource(world_map)
            .insert_resource(weather)
            .add_systems(Update, (tick_damage_timers_system, burn_system).chain());

        for _ in 0..21 {
            app.update();
        }
        let player = &app.world().resource::<ServerWorldMap>().players[&1];
        assert!(player.is_burning());
        assert_eq!(player.health, MAX_HEALTH - 12);
    }

    #[test]
    fn a_player_put_in_lava_by_its_join_is_left_alone_until_the_mods_are_told_of_it() {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15)),
            ..Default::default()
        };
        world_map
            .chunks
            .fill_box(IVec3::new(1, 1, 1), IVec3::new(1, 2, 1), BlockId::Lava);
        let player = Player {
            id: 1,
            position: Vec3::new(1.5, 1.0 + PLAYER_HEIGHT / 2.0, 1.5),
            ..Default::default()
        };
        world_map.players.insert(1, player);
        world_map.mod_events.players = true;
        world_map.mod_events.push(ModEvent::Joined(1));
        let mut app = App::new();
        app.insert_resource(world_map)
            .insert_resource(ServerWeather::new(&mut rand::thread_rng()))
            .add_systems(Update, burn_system);

        app.update();
        let player = &app.world().resource::<ServerWorldMap>().players[&1];
        assert!(!player.is_burning());
        assert_eq!(player.health, MAX_HEALTH);

        // told, a mod could have moved it: still in lava, it burns
        app.world_mut()
            .resource_mut::<ServerWorldMap>()
            .mod_events
            .queue
            .clear();
        app.update();
        let player = &app.world().resource::<ServerWorldMap>().players[&1];
        assert!(player.is_burning());
        assert_eq!(player.health, MAX_HEALTH - 4);
    }

    /// The chunks around the spawn of an ephemeral world are made as it starts, with no player,
    /// and those of another world only once one comes.
    #[test]
    fn the_chunks_around_the_spawn_of_an_ephemeral_world_are_made_with_no_player() {
        for kept in [1, 0] {
            let mut app = App::new();
            app.insert_resource(ServerWorldMap {
                spawn: Vec3::new(0.5, 70.0, 0.5),
                kept_at_spawn: kept,
                ..Default::default()
            })
            .insert_resource(WorldSeed(1))
            .add_message::<PlayerInputsEvent>()
            .add_systems(Update, handle_player_inputs_system);
            let reach = ChunkReach::new(
                shared::world::world_position_to_chunk_position(Vec3::new(0.5, 70.0, 0.5)),
                1,
                &default(),
            );
            let around: Vec<IVec3> = reach.offsets().iter().map(|o| reach.center + *o).collect();
            let loaded = |app: &App| {
                let map = app.world().resource::<ServerWorldMap>();
                around
                    .iter()
                    .filter(|c| map.chunks.is_chunk_loaded(**c))
                    .count()
            };
            // with none kept, a few ticks: what would be made would be by then
            let started = std::time::Instant::now();
            let mut ticks = 0;
            while loaded(&app) < around.len()
                && started.elapsed().as_secs() < 30
                && (kept > 0 || ticks < 40)
            {
                app.update();
                ticks += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let expected = if kept > 0 { around.len() } else { 0 };
            assert_eq!(loaded(&app), expected, "kept at spawn {kept}");
            assert!(
                app.world()
                    .resource::<ServerWorldMap>()
                    .spawn_reach()
                    .is_some()
                    == (kept > 0)
            );
        }
    }

    #[test]
    fn a_player_falls_out_fifty_blocks_under_the_floor_of_its_world() {
        assert_eq!(
            [
                fell_out(-200.0, -256),
                fell_out(-307.0, -256),
                fell_out(-113.0, -64),
                fell_out(-115.0, -64)
            ],
            [false, true, false, true]
        );
    }

    #[test]
    fn a_player_out_of_the_world_comes_back_at_the_spawn_and_dies_in_survival() {
        let spawn = Vec3::new(0.5, 65.0, 0.5);
        for (mode, dies) in [(GameMode::Survival, true), (GameMode::Creative, false)] {
            let mut player = Player {
                game_mode: mode,
                position: Vec3::new(3.0, fall_limit(-64) - 1.0, 4.0),
                velocity: Vec3::new(0.0, -40.0, 0.0),
                ..Default::default()
            };
            fall_out_of_the_world(&mut player, spawn);
            assert_eq!(player.position, spawn);
            assert_eq!(player.velocity, Vec3::ZERO);
            assert_eq!(player.is_dead(), dies, "{mode:?}");
            if dies {
                assert_eq!(player.death_cause, Some(DeathCause::Void));
            }
        }
    }

    #[test]
    fn fed_players_get_their_health_back_point_by_point_and_starving_ones_lose_it() {
        let mut app = App::new();
        let mut world_map = ServerWorldMap::default();
        let mut hurt = Player::new(1, "hurt".into(), Vec3::ZERO, Transform::default());
        hurt.health = MAX_HEALTH - 2;
        let mut dead = Player::new(2, "dead".into(), Vec3::ZERO, Transform::default());
        dead.health = 0;
        let mut starving = Player::new(3, "starving".into(), Vec3::ZERO, Transform::default());
        starving.food = 0;
        let mut hungry = Player::new(4, "hungry".into(), Vec3::ZERO, Transform::default());
        hungry.food = 17;
        hungry.health = MAX_HEALTH - 2;
        world_map.players.insert(1, hurt);
        world_map.players.insert(2, dead);
        world_map.players.insert(3, starving);
        world_map.players.insert(4, hungry);
        app.insert_resource(world_map)
            .insert_resource(ServerTime(1))
            .add_systems(Update, metabolism_system);
        let health = |app: &App, id| app.world().resource::<ServerWorldMap>().players[&id].health;

        app.update();
        assert_eq!(health(&app, 1), MAX_HEALTH - 2, "not a regeneration tick");
        for tick in [
            REGENERATION_TICKS,
            2 * REGENERATION_TICKS,
            3 * REGENERATION_TICKS,
        ] {
            app.world_mut().resource_mut::<ServerTime>().0 = tick;
            app.update();
        }
        assert_eq!(health(&app, 1), MAX_HEALTH);
        assert_eq!(health(&app, 2), 0);
        assert_eq!(health(&app, 3), MAX_HEALTH - 3);
        assert_eq!(health(&app, 4), MAX_HEALTH - 2);
    }

    #[test]
    fn generated_chunks_are_dirty_and_existing_ones_and_the_uniform_ones_are_not() {
        let mut players = bevy::platform::collections::HashMap::new();
        players.insert(
            1,
            Player::new(1, "p".into(), Vec3::new(8., 8., 8.), Transform::default()),
        );
        // and one high in the air
        let air = IVec3::new(0, 20, 0);
        players.insert(
            2,
            Player::new(
                2,
                "q".into(),
                (air * shared::CHUNK_SIZE).as_vec3() + 8.,
                Transform::default(),
            ),
        );
        let mut chunks = ChunkMap::default();
        chunks.insert_chunk(IVec3::ZERO, shared::world::Chunk::new());
        let mut dirty = bevy::platform::collections::HashSet::new();
        generate_missing_chunks(
            &players,
            |_| 2,
            &mut chunks,
            &mut dirty,
            &mut Default::default(),
            None,
            &WorldGenerator::new(1),
        );

        assert!(!dirty.contains(&IVec3::ZERO));
        // The bedrock at the bottom of the chunk
        assert!(dirty.contains(&IVec3::X));
        // Air only
        assert!(chunks.is_chunk_loaded(air));
        assert!(!dirty.contains(&air));
        let active = get_all_active_chunks(&players, |_| 2);
        assert!(active.iter().all(|&c| chunks.is_chunk_loaded(c)));
        for c in active.into_iter().filter(|&c| c != IVec3::ZERO) {
            let uniform = chunks.chunk(c).unwrap().uniform().is_some();
            assert_eq!(dirty.contains(&c), !uniform, "{c}");
        }
    }

    /// Inserts what `loader` makes until nothing is in flight.
    fn insert_all_made(
        loader: &mut ChunkLoader,
        chunks: &mut ChunkMap,
        dirty: &mut HashSet<IVec3>,
    ) {
        let start = std::time::Instant::now();
        while !loader.in_flight.is_empty() {
            assert!(start.elapsed().as_secs() < 60, "the chunks are never made");
            loader.insert_made(chunks, dirty, &mut Default::default());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// The players of `world_map` reduced to one, at the middle of the column of chunks
    /// `column`.
    fn one_player_at(world_map: &mut ServerWorldMap, column: IVec2) {
        let position = Vec3::new(
            (column.x * shared::CHUNK_SIZE + 8) as f32,
            70.0,
            (column.y * shared::CHUNK_SIZE + 8) as f32,
        );
        world_map.players.clear();
        world_map.players.insert(
            1,
            Player::new(1, "p".into(), position, Transform::default()),
        );
    }

    #[test]
    fn the_animals_of_far_chunks_are_born_once_a_player_comes_near_and_once_only() {
        let generator = WorldGenerator::new(42);
        // A player 43 chunks away, its render distance generating the land of herds
        let land = IVec2::new(-16, 40);
        let mut generating = ServerWorldMap::default();
        one_player_at(&mut generating, land);
        let mut world_map = ServerWorldMap::default();
        generate_missing_chunks(
            &generating.players,
            |_| 2,
            &mut world_map.chunks,
            &mut world_map.dirty_chunks,
            &mut world_map.unborn,
            None,
            &generator,
        );
        let unborn = world_map.unborn.to_saved();
        assert!(!unborn.is_empty(), "herds on the land of seed 42");
        let animals: usize = unborn
            .iter()
            .map(|&chunk| generator.chunk_animals(chunk).len())
            .sum();
        // ... where no player is: none is born
        one_player_at(&mut world_map, IVec2::ZERO);
        let mut born = Vec::new();
        birth::bear(&mut world_map, &generator, &mut born);
        assert!(born.is_empty());
        assert!(unborn
            .iter()
            .all(|&chunk| world_map.dirty_chunks.contains(&chunk)));

        // saved and loaded again, they are still to be born
        world_map.unborn = Unborn::from_saved(world_map.unborn.to_saved());
        one_player_at(
            &mut world_map,
            land + IVec2::new(birth::MOB_BIRTH_DISTANCE + 3, 0),
        );
        birth::bear(&mut world_map, &generator, &mut born);
        assert!(born.is_empty(), "still too far");
        one_player_at(
            &mut world_map,
            land + IVec2::new(birth::MOB_BIRTH_DISTANCE - 3, 0),
        );
        birth::bear(&mut world_map, &generator, &mut born);
        assert_eq!(born.len(), animals);
        assert!(world_map.unborn.is_empty());

        // once only: not again after a save, nor when the player comes back
        world_map.unborn = Unborn::from_saved(world_map.unborn.to_saved());
        for column in [IVec2::ZERO, land] {
            one_player_at(&mut world_map, column);
            birth::bear(&mut world_map, &generator, &mut born);
        }
        assert_eq!(born.len(), animals);
    }

    fn player_at_the_origin() -> bevy::platform::collections::HashMap<PlayerId, Player> {
        let mut players = bevy::platform::collections::HashMap::new();
        players.insert(
            1,
            Player::new(1, "p".into(), Vec3::new(8., 8., 8.), Transform::default()),
        );
        players
    }

    #[test]
    fn the_chunks_next_to_a_player_are_made_at_once_while_the_loader_is_idle() {
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        let mut dirty = HashSet::new();
        let mut loader = ChunkLoader::new(1);
        make_near_chunks(
            &players,
            &mut loader,
            &mut chunks,
            &mut dirty,
            &mut Default::default(),
            None,
        );
        let near: Vec<IVec3> = active_chunks(&players, |_| 1, &Default::default()).collect();
        assert!(near.len() >= 27);
        assert!(near.iter().all(|&c| chunks.is_chunk_loaded(c)));
        assert!(loader.in_flight.is_empty());
    }

    #[test]
    fn a_busy_loader_keeps_the_chunks_it_makes_and_the_player_gets_those_it_stands_on_at_once() {
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        let mut dirty = HashSet::new();
        let mut loader = ChunkLoader::with_most_in_flight(WorldGenerator::new(1), 7);
        let mut asked = 0;
        // The chunk of the player and its six face neighbours in flight
        loader.ask_players(&players, |_| 2, &chunks, None, &mut asked);
        assert_eq!(loader.in_flight.len(), 7);
        make_near_chunks(
            &players,
            &mut loader,
            &mut chunks,
            &mut dirty,
            &mut Default::default(),
            None,
        );
        // Only the chunk of the player and the one it falls toward, in flight or not
        let mut loaded: Vec<IVec3> = chunks.chunk_positions().collect();
        loaded.sort_by_key(|c| c.y);
        assert_eq!(loaded, vec![IVec3::NEG_Y, IVec3::ZERO]);
        // the others are left to the loader, past its limit
        let near: Vec<IVec3> = active_chunks(&players, |_| 1, &Default::default()).collect();
        assert!(
            near.iter().all(|c| loader.in_flight.contains(c)),
            "{near:?}"
        );

        // what the player changed is not undone by the loader's copy
        let stone =
            shared::world::BlockData::new(BlockId::Stone, shared::world::BlockDirection::Front);
        chunks.set_block(IVec3::new(8, 15, 8), stone);
        insert_all_made(&mut loader, &mut chunks, &mut dirty);
        assert!(near.iter().all(|&c| chunks.is_chunk_loaded(c)));
        assert_eq!(chunks.get_block(IVec3::new(8, 15, 8)), Some(&stone));

        // nothing to make again
        make_near_chunks(
            &players,
            &mut loader,
            &mut chunks,
            &mut dirty,
            &mut Default::default(),
            None,
        );
        assert!(loader.in_flight.is_empty());
    }

    /// A player stepping into the next chunk once its reach is all loaded has only the chunks its
    /// reach gained looked up and asked for: those of the reach before are kept, so loaded.
    #[test]
    fn after_a_step_only_the_chunks_the_reach_gained_are_looked_for() {
        let before = ChunkReach::new(IVec3::ZERO, 2, &Default::default());
        let after = ChunkReach::new(IVec3::X, 2, &Default::default());
        let active: Vec<IVec3> =
            active_chunks_of(std::slice::from_ref(&after), Vec::new().into()).collect();
        let mut loader = ChunkLoader::with_most_in_flight(WorldGenerator::new(1), usize::MAX);
        let mut asked = 0;

        // none is loaded here: those within the reach before are taken as loaded all the same
        let chunks = ChunkMap::default();
        loader.ask_beyond(
            &active,
            std::slice::from_ref(&before),
            None,
            &chunks,
            &mut asked,
        );

        let gained: HashSet<IVec3> = active
            .iter()
            .copied()
            .filter(|&c| !before.within(c, 0))
            .collect();
        assert!(!gained.is_empty());
        assert_eq!(loader.in_flight, gained);
        assert_eq!(asked, active.len());
    }

    #[test]
    fn the_loader_asks_for_the_nearest_chunks_first_and_no_more_than_it_may_have_in_flight() {
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        let mut dirty = HashSet::new();
        let mut loader = ChunkLoader::with_most_in_flight(WorldGenerator::new(1), 7);
        let loaded = |chunks: &ChunkMap| chunks.chunk_positions().collect::<Vec<_>>();
        let mut asked = 0;

        assert!(!loader.ask_players(&players, |_| 2, &chunks, None, &mut asked));
        // The chunk of the player and its six face neighbours
        assert_eq!(asked, 7);
        assert!(!loader.ask_players(&players, |_| 2, &chunks, None, &mut asked));
        assert_eq!(asked, 7, "no room is left");
        insert_all_made(&mut loader, &mut chunks, &mut dirty);
        assert_eq!(loaded(&chunks).len(), 7);
        assert!(loaded(&chunks).iter().all(|c| c.abs().element_sum() <= 1));

        loader.ask_players(&players, |_| 2, &chunks, None, &mut asked);
        insert_all_made(&mut loader, &mut chunks, &mut dirty);
        assert_eq!(
            loaded(&chunks).len(),
            14,
            "the next ones are asked for where the last stopped"
        );
        assert!(loaded(&chunks).iter().all(|c| c.abs().max_element() <= 1));

        let within = active_chunks(&players, |_| 2, &Default::default()).count();
        for _ in 0..within {
            if loader.ask_players(&players, |_| 2, &chunks, None, &mut asked) {
                break;
            }
            insert_all_made(&mut loader, &mut chunks, &mut dirty);
        }
        assert_eq!(loaded(&chunks).len(), within);
    }

    /// Opens a pair of portals of the player 1: the blue one onto the chunk `blue`, the orange
    /// one onto `orange`.
    fn open_pair(chunks: &mut ChunkMap, blue: IVec3, orange: IVec3) {
        use shared::world::{FaceDirection, Portal, PortalColor};
        for (color, chunk) in [(PortalColor::Blue, blue), (PortalColor::Orange, orange)] {
            chunks.portals_mut().insert(Portal {
                owner: 1,
                color,
                anchor: chunk * shared::CHUNK_SIZE + IVec3::new(4, 4, 4),
                face: FaceDirection::PlusZ,
                up: FaceDirection::PlusY,
            });
        }
    }

    const FAR_TWIN: IVec3 = IVec3::new(40, 0, 0);

    #[test]
    fn the_chunks_around_a_twin_are_loaded_after_those_of_the_players() {
        use shared::world::{render_distance_offsets, within_render_distance, PORTAL_VIEW_RADIUS};
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        open_pair(&mut chunks, IVec3::X, FAR_TWIN);

        let active: Vec<IVec3> = active_chunks(&players, |_| 1, chunks.portals()).collect();
        let own = render_distance_offsets(1).len();
        assert!(active[..own]
            .iter()
            .all(|c| within_render_distance(*c, IVec3::ZERO, 1)));
        assert_eq!(active.len() - own, 9 * 9 * 9);
        assert!(active[own..].iter().all(|c| within_render_distance(
            *c,
            FAR_TWIN,
            PORTAL_VIEW_RADIUS
        )));

        let mut loader = ChunkLoader::new(1);
        let mut dirty = HashSet::new();
        let mut asked = 0;
        while !loader.ask_players(&players, |_| 1, &chunks, None, &mut asked) {
            insert_all_made(&mut loader, &mut chunks, &mut dirty);
        }
        assert!(active.iter().all(|c| chunks.is_chunk_loaded(*c)));
    }

    #[test]
    fn the_render_distance_of_an_approached_twin_is_loaded_after_the_players_own() {
        use shared::world::{render_distance_offsets, within_render_distance};
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        open_pair(&mut chunks, IVec3::X, FAR_TWIN);
        let distance = 6;

        let active: Vec<IVec3> = active_chunks(&players, |_| distance, chunks.portals()).collect();
        let own = render_distance_offsets(distance).len();
        assert_eq!(active.len(), 2 * own);
        assert!(active[own..]
            .iter()
            .all(|c| within_render_distance(*c, FAR_TWIN, distance)));
        assert_eq!(active[own], FAR_TWIN);
    }

    #[test]
    fn a_portal_opened_once_the_reach_is_loaded_has_the_chunks_around_its_twin_loaded() {
        let map = ServerWorldMap {
            players: player_at_the_origin(),
            ..default()
        };
        let mut app = App::new();
        app.insert_resource(map)
            .insert_resource(WorldSeed(1))
            .add_message::<PlayerInputsEvent>()
            .add_systems(Update, handle_player_inputs_system);
        let loaded = |app: &App, chunk: IVec3| {
            app.world()
                .resource::<ServerWorldMap>()
                .chunks
                .is_chunk_loaded(chunk)
        };
        let update_until = |app: &mut App, what: &str, done: &dyn Fn(&App) -> bool| {
            let start = std::time::Instant::now();
            while !done(app) {
                assert!(start.elapsed().as_secs() < 60, "never {what}");
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let corner = IVec3::splat(shared::MIN_RENDER_DISTANCE as i32);
        update_until(&mut app, "the reach", &|app| loaded(app, corner));
        assert!(!loaded(&app, FAR_TWIN));

        open_pair(
            &mut app.world_mut().resource_mut::<ServerWorldMap>().chunks,
            IVec3::X,
            FAR_TWIN,
        );
        let far_corner = FAR_TWIN + IVec3::splat(shared::world::PORTAL_VIEW_RADIUS);
        update_until(&mut app, "the twin's chunks", &|app| {
            loaded(app, FAR_TWIN) && loaded(app, far_corner)
        });
    }

    #[test]
    fn the_chunks_known_to_be_loaded_are_skipped_and_counted() {
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        let mut dirty = HashSet::new();
        let within = active_chunks(&players, |_| 2, &Default::default()).count();
        let mut loader = ChunkLoader::new(1);

        let mut asked = 0;
        assert!(!loader.ask_players(&players, |_| 2, &chunks, None, &mut asked));
        assert_eq!(asked, within);
        insert_all_made(&mut loader, &mut chunks, &mut dirty);
        // A chunk among the first, removed, is not looked for again
        chunks.remove_chunk(IVec3::ZERO);
        assert!(loader.ask_players(&players, |_| 2, &chunks, None, &mut asked));
        assert_eq!(asked, within);
        assert_eq!(chunks.chunk_positions().count(), within - 1);

        let mut asked = 0;
        assert!(!loader.ask_players(&players, |_| 2, &chunks, None, &mut asked));
        insert_all_made(&mut loader, &mut chunks, &mut dirty);
        assert!(chunks.is_chunk_loaded(IVec3::ZERO));
        assert!(loader.ask_players(&players, |_| 2, &chunks, None, &mut asked));
    }

    #[test]
    fn a_chunk_loaded_while_it_was_in_flight_is_kept() {
        let players = player_at_the_origin();
        let mut chunks = ChunkMap::default();
        let mut dirty = HashSet::new();
        let mut loader = ChunkLoader::new(1);

        loader.ask_players(&players, |_| 1, &chunks, None, &mut 0);
        // as by `generate_missing_chunks`, then changed by a player
        let mut changed = Chunk::new();
        changed.set(
            IVec3::ONE,
            shared::world::BlockData::new(
                shared::world::BlockId::Dirt,
                shared::world::BlockDirection::Front,
            ),
        );
        chunks.insert_chunk(IVec3::ZERO, changed.clone());
        insert_all_made(&mut loader, &mut chunks, &mut dirty);

        assert_eq!(chunks.chunk(IVec3::ZERO), Some(&changed));
        assert_eq!(chunks.chunk_positions().count(), 27);
    }

    #[test]
    fn a_saved_chunk_is_read_from_its_file_with_its_chests_and_furnaces_and_is_not_dirty() {
        use crate::world::chunk_files::write_chunk;
        use crate::world::container_files::{write_containers, CONTAINERS_DIR, FURNACES_DIR};
        use shared::world::{BlockData, BlockDirection, BlockId, Container, Furnace};

        let dir = tempfile::tempdir().unwrap();
        let mut saved = Chunk::new();
        saved.set(
            IVec3::new(1, 2, 3),
            BlockData::new(BlockId::Chest, BlockDirection::Front),
        );
        saved.set(
            IVec3::new(4, 5, 6),
            BlockData::new(BlockId::LitFurnace, BlockDirection::Back),
        );
        let burning = Furnace {
            burn_left: 50,
            burn_total: 1600,
            ..Default::default()
        };
        let furnaces_dir = dir.path().join(FURNACES_DIR);
        std::fs::create_dir_all(&furnaces_dir).unwrap();
        write_containers(
            &furnaces_dir,
            IVec3::ZERO,
            &vec![(IVec3::new(4, 5, 6), burning.clone())],
        )
        .unwrap();
        let chunks_dir = dir.path().join(CHUNKS_DIR);
        let containers_dir = dir.path().join(CONTAINERS_DIR);
        std::fs::create_dir_all(&chunks_dir).unwrap();
        std::fs::create_dir_all(&containers_dir).unwrap();
        write_chunk(&chunks_dir, IVec3::ZERO, &saved).unwrap();
        let mut held = Container::default();
        held.slots[3] = Some(shared::world::ItemStack {
            item_id: shared::world::ItemId::Dirt,
            item_type: shared::world::ItemId::Dirt.get_default_type(),
            nb: 5,
        });
        write_containers(
            &containers_dir,
            IVec3::ZERO,
            &vec![(IVec3::new(1, 2, 3), held.clone())],
        )
        .unwrap();

        let mut players = bevy::platform::collections::HashMap::new();
        players.insert(
            1,
            Player::new(1, "p".into(), Vec3::new(8., 8., 8.), Transform::default()),
        );
        let mut chunks = ChunkMap::default();
        let mut dirty = bevy::platform::collections::HashSet::new();
        generate_missing_chunks(
            &players,
            |_| 1,
            &mut chunks,
            &mut dirty,
            &mut Default::default(),
            Some((dir.path(), &Arc::new(SavedNumbers::default()))),
            &WorldGenerator::new(1),
        );

        assert_eq!(chunks.chunk(IVec3::ZERO), Some(&saved));
        assert_eq!(chunks.container(IVec3::new(1, 2, 3)), Some(&held));
        assert_eq!(chunks.furnace(IVec3::new(4, 5, 6)), Some(&burning));
        assert!(
            !dirty.contains(&IVec3::ZERO),
            "a chunk read is saved already"
        );
        assert_eq!(
            chunks.chunk_positions().count(),
            27,
            "the chunks without a file are generated"
        );
    }
}
