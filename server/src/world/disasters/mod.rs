//! The director of the natural disasters (`docs/rfcs/disasters.md`): it starts the disasters an
//! operator asks for (`/disaster`), steps each one at every world tick before the liquids flow,
//! changes the world through the budgeted edit stream (`edits`), flies the blocks they throw and
//! lands them, pushes the mobs and the items, and tells the players within reach
//! (`DisasterMsg`). A disaster stopped, or found in the record of a world that loads, settles at
//! once: the lava it laid cools, the sea it drew back comes back.

pub mod edits;
pub mod eruption;
pub mod record;
pub mod tornado;
pub mod tsunami;

use bevy::math::{IVec3, Vec2, Vec3};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use rand::Rng;
use shared::features::FeatureCodec;
use shared::messages::{LangText, PlayerId, ServerToClientMessage};
use shared::world::disasters::debris::{DebrisLaunch, DebrisMode, Flight, Landing};
use shared::world::disasters::net::DisasterMsg;
use shared::world::disasters::{
    ActiveDisaster, DisasterId, DisasterKind, DisasterSpec, DEFAULT_POWER, MAX_ACTIVE,
    MESSAGE_RANGE, POWER_MAX, POWER_MIN, STEP,
};
use shared::world::{global_block_to_chunk_pos, BlockId, BlockTransparency, ChunkMap};

use self::edits::{Edit, EditStream, Patch, BUDGET};
use crate::init::{RealtimeTick, ServerLobby};
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// The most blocks a disaster keeps in flight.
const MOST_FLYING: usize = 500;
/// How much farther than `MESSAGE_RANGE` a player must go for a disaster to leave its view.
const RANGE_SLACK: f32 = 64.0;

/// What an operator asks of the disasters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Start {
        kind: DisasterKind,
        power: Option<u32>,
        distance: Option<u32>,
        /// Started this many seconds ago: what it would have done by now is done at once (the
        /// cone grown), to see its peak without waiting.
        seconds_in: Option<u32>,
    },
    /// Settles every disaster at once.
    Stop,
    List,
}

#[derive(Debug, Clone, Copy)]
struct Request {
    author: PlayerId,
    order: Order,
    feet: Vec3,
    facing: Vec3,
}

/// A disaster that runs.
struct Running {
    spec: DisasterSpec,
    state: KindState,
    /// Its blocks in flight.
    flights: Vec<(DebrisLaunch, Flight)>,
    /// The number of its last block thrown.
    launched: u32,
    /// The blocks it threw this tick, to tell.
    thrown: Vec<DebrisLaunch>,
    /// The fires its volcanic bombs lit on themselves, put out when it settles.
    lit: Vec<IVec3>,
}

enum KindState {
    Tornado(tornado::TornadoState),
    Eruption(Box<eruption::EruptionState>),
    Tsunami(Box<tsunami::TsunamiState>),
}

impl Running {
    /// What must change for it to be settled now: lava cooled, fires put out, sea refilled.
    fn leftovers(&self) -> Vec<Patch> {
        let mut patches = match &self.state {
            KindState::Tornado(_) => Vec::new(),
            KindState::Eruption(state) => state.leftovers(),
            KindState::Tsunami(state) => state.leftovers(),
        };
        patches.extend(self.lit.iter().map(|&pos| Patch {
            base: pos,
            height: 1,
            to: None,
            only_if: Some(BlockId::Fire),
        }));
        patches
    }
}

/// The disasters of a world.
#[derive(Default)]
pub struct Disasters {
    requests: Vec<Request>,
    running: Vec<Running>,
    next_id: u32,
    pub edits: EditStream,
    /// The disasters each player was told of (`Begin`) and not yet of their end.
    told: HashMap<PlayerId, HashSet<DisasterId>>,
    /// The leftovers of the disasters settled, applied as their chunks load.
    settling: Vec<Patch>,
    /// Whether the record on disk is out of date (`record`).
    record_stale: bool,
    /// The world ticks since the record was last written.
    since_record: u32,
}

impl Disasters {
    /// Queues an order of `author`, whose feet are at `feet` and who looks along `facing`: it
    /// runs at the next world tick.
    pub fn request(&mut self, author: PlayerId, order: Order, feet: Vec3, facing: Vec3) {
        self.requests.push(Request {
            author,
            order,
            feet,
            facing,
        });
    }

    /// The disasters running.
    pub fn specs(&self) -> impl Iterator<Item = &DisasterSpec> {
        self.running.iter().map(|running| &running.spec)
    }

    /// Takes the leftovers of a record found at load (`record`): they settle as their chunks
    /// load.
    pub fn settle_from_record(&mut self, patches: Vec<Patch>) {
        self.settling.extend(patches);
        self.record_stale = true;
    }
}

fn lang(key: &str, args: Vec<String>) -> ServerToClientMessage {
    ServerToClientMessage::ModLangChat(LangText {
        key: key.to_string(),
        args,
    })
}

fn send(server: &mut RenetServer, id: PlayerId, msg: &DisasterMsg) {
    match msg.encode() {
        Ok(msg) => server.send_game_message(id, ServerToClientMessage::Feature(msg)),
        Err(err) => error!("{err}"),
    }
}

/// The compass word of a direction on the ground, for the lang keys (`disaster.dir.*`).
fn compass(direction: Vec2) -> &'static str {
    // +x is east, +z is south
    let angle = direction.y.atan2(direction.x).to_degrees();
    let names = ["e", "se", "s", "sw", "w", "nw", "n", "ne"];
    let index = (((angle + 360.0 + 22.5) % 360.0) / 45.0).floor() as usize % 8;
    names[index]
}

/// Runs the disasters for one world tick.
#[allow(clippy::too_many_arguments)]
pub fn disasters_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
    tick: Res<RealtimeTick>,
    rules: Option<Res<shared::world::WorldRules>>,
    generator: Option<Res<crate::world::simulation::LoadedGenerator>>,
) {
    shared::perf_scope!("server.disasters");
    let map = &mut *world_map;
    let now = tick.0;
    let rules = crate::world::rules::rules_of(rules.as_deref());
    let mut rng = rand::thread_rng();
    let mut disasters = std::mem::take(&mut map.disasters);

    // the orders of the operators
    for request in std::mem::take(&mut disasters.requests) {
        let terrain = generator
            .as_ref()
            .map(|generator| generator.0.terrain().as_ref());
        run_order(
            &mut disasters,
            map,
            &mut server,
            request,
            now,
            terrain,
            &mut rng,
        );
    }

    // each disaster's tick
    let mut ended = Vec::new();
    for running in &mut disasters.running {
        let seconds = running.spec.seconds_at(now as f64);
        if running.spec.phase_at(seconds).is_none() {
            ended.push(running.spec.id);
            continue;
        }
        step_disaster(
            running,
            map,
            &mut disasters.edits,
            seconds,
            now,
            &lobby,
            &mut server,
            &mut rng,
        );
        fly(running, map, &mut disasters.edits, &mut rng);
    }
    for id in ended {
        finish(&mut disasters, map, &mut server, id, false);
    }

    // the leftovers of the settled disasters whose chunks are there
    if !disasters.settling.is_empty() {
        let (ready, waiting): (Vec<Patch>, Vec<Patch>) = std::mem::take(&mut disasters.settling)
            .into_iter()
            .partition(|patch| patch.loaded(map));
        for patch in &ready {
            // lava cools at once, its waiting edits given up: the flow, which an eruption no
            // longer holds, would spread it before the stream came to it
            let at_once = patch.only_if == Some(BlockId::Lava);
            for (pos, edit) in patch.edits() {
                if at_once {
                    disasters.edits.apply_now(map, &rules, pos, edit, &mut rng);
                } else {
                    disasters.edits.push(pos, edit);
                }
            }
        }
        if !ready.is_empty() {
            disasters.record_stale = true;
        }
        disasters.settling = waiting;
    }

    disasters.edits.apply(map, &rules, BUDGET, &mut rng);
    push_bodies(map, now);
    tell_players(&mut disasters, map, &mut server, &lobby, now);

    // the record, at each change and every ten seconds while any runs
    disasters.since_record += 1;
    if disasters.record_stale || (!disasters.running.is_empty() && disasters.since_record >= 200) {
        let mut patches = disasters.settling.clone();
        for running in &disasters.running {
            patches.extend(running.leftovers());
        }
        record::save(map.saved.as_deref(), &patches);
        disasters.record_stale = false;
        disasters.since_record = 0;
    }
    map.disasters = disasters;
}

fn run_order(
    disasters: &mut Disasters,
    map: &mut ServerWorldMap,
    server: &mut RenetServer,
    request: Request,
    now: u64,
    terrain: Option<&shared::world::terrain::TerrainNoises>,
    rng: &mut impl Rng,
) {
    let author = request.author;
    match request.order {
        Order::List => {
            if disasters.running.is_empty() {
                server.send_game_message(author, lang("disaster.none", Vec::new()));
            }
            for running in &disasters.running {
                let spec = &running.spec;
                let seconds = spec.seconds_at(now as f64);
                let centre = ActiveDisaster::new(*spec).centre(seconds);
                let distance = centre.distance(request.feet.xz()).round();
                let progress = (100.0 * seconds / spec.total()).clamp(0.0, 100.0).round();
                let key = format!("disaster.list.{}", spec.kind.name());
                let args = vec![
                    spec.power.to_string(),
                    format!("{progress}"),
                    format!("{distance}"),
                ];
                server.send_game_message(author, lang(&key, args));
            }
        }
        Order::Stop => {
            if disasters.running.is_empty() {
                server.send_game_message(author, lang("disaster.none", Vec::new()));
                return;
            }
            let ids: Vec<DisasterId> = disasters.running.iter().map(|r| r.spec.id).collect();
            let count = ids.len();
            for id in ids {
                finish(disasters, map, server, id, true);
            }
            server.send_game_message(author, lang("disaster.settled", vec![count.to_string()]));
        }
        Order::Start {
            kind,
            power,
            distance,
            seconds_in,
        } => {
            if disasters.running.len() >= MAX_ACTIVE {
                server.send_game_message(author, lang("disaster.too_many", Vec::new()));
                return;
            }
            let power = power
                .map_or(DEFAULT_POWER, |power| power.min(u32::from(POWER_MAX)) as u8)
                .max(POWER_MIN);
            let facing = request.facing.xz().normalize_or(Vec2::X);
            disasters.next_id += 1;
            let id = DisasterId(disasters.next_id);
            let placed = match kind {
                DisasterKind::Tornado => {
                    let distance = distance.unwrap_or(140) as f32;
                    let at = request.feet.xz() + facing * distance;
                    let ground = tornado::ground_height(
                        &map.chunks,
                        at.x.floor() as i32,
                        at.y.floor() as i32,
                        request.feet.y as i32,
                    )
                    .map_or(request.feet.y as i32, |y| y + 1);
                    // back toward the issuer, passing beside them
                    let swerve: f32 = rng.gen_range(-0.45..0.45);
                    let back = -facing;
                    let heading = Vec2::new(
                        back.x * swerve.cos() - back.y * swerve.sin(),
                        back.x * swerve.sin() + back.y * swerve.cos(),
                    );
                    Some((IVec3::new(at.x as i32, ground, at.y as i32), heading))
                }
                DisasterKind::Eruption => {
                    let distance = distance.unwrap_or(120) as f32;
                    let at = request.feet.xz() + facing * distance;
                    // on the land, not on the trees
                    let feet = request.feet.y as i32;
                    let ground = eruption::terrain_top(
                        &map.chunks,
                        at.x.floor() as i32,
                        at.y.floor() as i32,
                        feet - 48,
                        feet + 48,
                    )
                    .map_or(feet, |(y, _)| y + 1);
                    Some((IVec3::new(at.x as i32, ground, at.y as i32), -facing))
                }
                DisasterKind::Tsunami => tsunami::place(
                    &map.chunks,
                    request.feet,
                    facing,
                    distance.map(|d| d as f32),
                ),
            };
            let Some((origin, heading)) = placed else {
                server.send_game_message(author, lang("disaster.no_sea", Vec::new()));
                return;
            };
            let spec = DisasterSpec {
                id,
                kind,
                seed: rng.gen(),
                origin,
                heading,
                power,
                start_tick: now as i64
                    - (f64::from(seconds_in.unwrap_or(0)) * shared::world::disasters::TICK_HZ)
                        as i64,
            };
            let state =
                match kind {
                    DisasterKind::Tornado => KindState::Tornado(tornado::TornadoState::default()),
                    DisasterKind::Eruption => KindState::Eruption(Box::new(
                        eruption::EruptionState::new(&spec, &map.chunks),
                    )),
                    DisasterKind::Tsunami => KindState::Tsunami(Box::new(
                        tsunami::TsunamiState::new(&spec, &map.chunks, terrain),
                    )),
                };
            map.chunks.disasters.insert(spec);
            disasters.running.push(Running {
                spec,
                state,
                flights: Vec::new(),
                launched: 0,
                thrown: Vec::new(),
                lit: Vec::new(),
            });
            disasters.record_stale = true;
            let offset = origin.as_vec3().xz() - request.feet.xz();
            let key = format!("disaster.started.{}", kind.name());
            let args = vec![
                power.to_string(),
                format!("{}", offset.length().round()),
                format!("disaster.dir.{}", compass(offset)),
            ];
            server.send_game_message(author, lang(&key, args));
            info!(
                "A {} of power {power} starts at {origin} (asked by {author})",
                kind.name()
            );
        }
    }
}

/// One world tick of a disaster's own work: its damage, its growth, its lightning.
#[allow(clippy::too_many_arguments)]
fn step_disaster(
    running: &mut Running,
    map: &mut ServerWorldMap,
    edits: &mut EditStream,
    seconds: f32,
    now: u64,
    lobby: &ServerLobby,
    server: &mut RenetServer,
    rng: &mut impl Rng,
) {
    let room = MOST_FLYING.saturating_sub(running.flights.len());
    let spec = running.spec;
    let mut strike = None;
    match &mut running.state {
        KindState::Tornado(state) => {
            shared::perf_scope!("server.disasters.tornado");
            let Some(path) = map
                .chunks
                .disasters
                .get(spec.id)
                .and_then(|disaster| disaster.path.clone())
            else {
                return;
            };
            tornado::step(
                &spec,
                &path,
                state,
                &map.chunks,
                seconds,
                now,
                room,
                edits,
                &mut running.thrown,
                &mut running.launched,
                rng,
            );
            strike = tornado::strike(&spec, &path, &map.chunks, seconds, rng);
        }
        KindState::Eruption(state) => {
            shared::perf_scope!("server.disasters.eruption");
            strike = state.step(
                &spec,
                map,
                seconds,
                now,
                room,
                edits,
                &mut running.thrown,
                &mut running.launched,
                rng,
            );
        }
        KindState::Tsunami(state) => {
            shared::perf_scope!("server.disasters.tsunami");
            state.step(
                &spec,
                map,
                seconds,
                now,
                room,
                edits,
                &mut running.thrown,
                &mut running.launched,
                rng,
            );
        }
    }
    for launch in &running.thrown {
        running.flights.push((*launch, Flight::of(launch)));
    }
    if let Some(at) = strike {
        let message = ServerToClientMessage::LightningStrike {
            at,
            seed: rng.gen(),
        };
        let struck = at.xz().as_vec2() + 0.5;
        for &id in lobby.players.keys() {
            let near = map.players.get(&id).is_some_and(|player| {
                player.position.xz().distance(struck) <= shared::world::weather::LIGHTNING_REACH
            });
            if near {
                server.send_game_message(id, message.clone());
            }
        }
    }
}

/// Flies the blocks of a disaster one step and lands those that came down: most as a block
/// where they rest (piles beside the scar), some as an item, some shattered. None lands outside
/// the disaster's footprint.
fn fly(
    running: &mut Running,
    map: &mut ServerWorldMap,
    edits: &mut EditStream,
    rng: &mut impl Rng,
) {
    if running.flights.is_empty() {
        return;
    }
    let Some(active) = map.chunks.disasters.get(running.spec.id).cloned() else {
        return;
    };
    let mut landed = Vec::new();
    for (index, (launch, flight)) in running.flights.iter_mut().enumerate() {
        if let Some(landing) = flight.step(launch, &map.chunks, &map.chunks.disasters) {
            landed.push((index, landing));
        }
        // a block in flight hurts the player it hits
        for player in map.players.values_mut() {
            let half = player.half_size() + Vec3::splat(0.5);
            let off = (flight.position - player.position).abs();
            let speed = flight.velocity.length();
            if off.x < half.x && off.y < half.y && off.z < half.z && speed > 8.0 {
                let damage = (speed / 6.0).clamp(1.0, 8.0) as u32;
                if player.hurt(damage, shared::players::game_mode::DamageSource::Blast) {
                    player.launch(flight.velocity * 0.3);
                }
            }
        }
    }
    for &(index, landing) in landed.iter().rev() {
        let (launch, flight) = running.flights.swap_remove(index);
        let lit = &mut running.lit;
        land(
            launch,
            flight,
            landing,
            &active,
            &map.chunks,
            edits,
            lit,
            rng,
        );
    }
}

/// Lays the block of a flight where it came down, on solid ground: one that crashed into a wall
/// slides down it rather than stay in the air beside it. The fire a volcanic bomb lights goes
/// to `lit`.
#[allow(clippy::too_many_arguments)]
fn land(
    launch: DebrisLaunch,
    flight: Flight,
    landing: Landing,
    active: &ActiveDisaster,
    world: &ChunkMap,
    edits: &mut EditStream,
    lit: &mut Vec<IVec3>,
    rng: &mut impl Rng,
) {
    let (cell, rests) = match landing {
        Landing::Rest(cell) => (cell, true),
        Landing::Crash(cell) => (cell, false),
        Landing::Lost => return,
    };
    let Landing::Rest(cell) = dropped(world, cell.as_vec3() + Vec3::splat(0.5)) else {
        return;
    };
    if !active.in_footprint(cell.as_vec3()) {
        return;
    }
    // a volcanic bomb lands as cinder, still molten now and then and alight. It digs no crater:
    // a cell taken from under the cone, or from a block beside it, left that block in the air.
    if launch.block == BlockId::Magma && launch.mode == DebrisMode::Ballistic {
        if rng.gen_bool(0.3) {
            edits.push(cell, Edit::put(BlockId::Magma).only_if(None));
            edits.push(cell + IVec3::Y, Edit::put(BlockId::Fire).only_if(None));
            lit.push(cell + IVec3::Y);
        } else {
            let cinder = BlockId::from_name("cinder").unwrap_or(BlockId::Basalt);
            edits.push(cell, Edit::put(cinder).only_if(None));
        }
        return;
    }
    // most rest as the block they are, the others shatter
    if rests && flight.velocity.length() < 45.0 && rng.gen_bool(0.75) {
        edits.push(cell, Edit::put(launch.block).only_if(None));
    }
}

/// Ends the disaster `id`: settled at once (its leftovers queued) when `settled`, else at the
/// end of its scar, where it has settled itself.
fn finish(
    disasters: &mut Disasters,
    map: &mut ServerWorldMap,
    server: &mut RenetServer,
    id: DisasterId,
    settled: bool,
) {
    let Some(index) = disasters.running.iter().position(|r| r.spec.id == id) else {
        return;
    };
    let mut running = disasters.running.swap_remove(index);
    let mut rng = rand::thread_rng();
    // the blocks still flying fall straight down
    if let Some(active) = map.chunks.disasters.get(id).cloned() {
        for (launch, flight) in &running.flights {
            let landing = dropped(&map.chunks, flight.position);
            land(
                *launch,
                *flight,
                landing,
                &active,
                &map.chunks,
                &mut disasters.edits,
                &mut running.lit,
                &mut rng,
            );
        }
    }
    disasters.settling.extend(running.leftovers());
    map.chunks.disasters.remove(id);
    disasters.record_stale = true;
    let msg = DisasterMsg::End { id, settled };
    for (&player, told) in &mut disasters.told {
        if told.remove(&id) {
            send(server, player, &msg);
        }
    }
    info!(
        "The disaster {id:?} ends{}",
        if settled { ", settled" } else { "" }
    );
}

/// Where a block at `position` comes down when it falls straight from there: on the first solid
/// block under it, leaves aside (a fire or a pyroclastic flow takes them away, which would leave
/// it in the air); lost in a liquid, over unloaded land or inside a block.
fn dropped(world: &ChunkMap, position: Vec3) -> Landing {
    let visibility = |cell: IVec3| world.get_block(cell).map(|block| block.id.get_visibility());
    let mut cell = position.floor().as_ivec3();
    if visibility(cell) == Some(BlockTransparency::Solid) {
        return Landing::Lost;
    }
    while cell.y > world.floor() {
        let under = cell - IVec3::Y;
        if !world.is_chunk_loaded(global_block_to_chunk_pos(&under)) {
            return Landing::Lost;
        }
        match world.get_block(under) {
            Some(block) if eruption::is_leaves(block.id) => cell = under,
            Some(block) => match block.id.get_visibility() {
                BlockTransparency::Solid => return Landing::Rest(cell),
                BlockTransparency::Liquid => return Landing::Lost,
                _ => cell = under,
            },
            None => cell = under,
        }
    }
    Landing::Lost
}

/// Pushes the mobs and the dropped items by the disasters' fields; the players are pushed by
/// their own movement (`shared::world::disasters::push_player`).
fn push_bodies(map: &mut ServerWorldMap, now: u64) {
    if map.chunks.disasters.is_empty() {
        return;
    }
    let disasters = map.chunks.disasters.clone();
    let grip = (0.9 * STEP).min(1.0);
    for (&id, mob) in map.mobs.iter_mut() {
        if mob.kind.is_projectile() || mob.kind.is_vehicle() || mob.kind.is_boss() || mob.pinned {
            continue;
        }
        let wind = disasters.wind_at(mob.position, now as f64);
        if wind.length_squared() < 4.0 {
            continue;
        }
        mob.velocity += (wind - mob.velocity) * grip;
        if wind.y > 6.0 {
            mob.on_ground = false;
        }
        map.changed_mobs.insert(id);
    }
    for id in map.dropped_items.ids() {
        let Some(position) = map.dropped_items.get(id).map(|item| item.position) else {
            continue;
        };
        let wind = disasters.wind_at(position, now as f64);
        if wind.length_squared() < 4.0 {
            continue;
        }
        if let Some(item) = map.dropped_items.get_mut(id) {
            item.velocity += (wind - item.velocity) * grip;
            item.on_ground = false;
        }
    }
}

/// Tells each player of the disasters that come within its reach and of those that leave it,
/// and of the blocks thrown by those it knows.
fn tell_players(
    disasters: &mut Disasters,
    map: &ServerWorldMap,
    server: &mut RenetServer,
    lobby: &ServerLobby,
    now: u64,
) {
    disasters
        .told
        .retain(|id, _| lobby.players.contains_key(id));
    for &player_id in lobby.players.keys() {
        let Some(player) = map.players.get(&player_id) else {
            continue;
        };
        let told = disasters.told.entry(player_id).or_default();
        for running in &mut disasters.running {
            let spec = &running.spec;
            let seconds = spec.seconds_at(now as f64);
            let centre = map
                .chunks
                .disasters
                .get(spec.id)
                .map_or(spec.origin.as_vec3().xz(), |active| active.centre(seconds));
            let distance = centre.distance(player.position.xz());
            let knows = told.contains(&spec.id);
            if !knows && distance <= MESSAGE_RANGE {
                send(server, player_id, &DisasterMsg::Begin(*spec));
                if let KindState::Tsunami(state) = &running.state {
                    for msg in state.catch_up(spec) {
                        send(server, player_id, &msg);
                    }
                }
                let flying: Vec<DebrisLaunch> = running
                    .flights
                    .iter()
                    .map(|(launch, _)| *launch)
                    .filter(|launch| !running.thrown.contains(launch))
                    .collect();
                if !flying.is_empty() {
                    send(server, player_id, &DisasterMsg::Debris(flying));
                }
                told.insert(spec.id);
            } else if knows && distance > MESSAGE_RANGE + RANGE_SLACK {
                send(
                    server,
                    player_id,
                    &DisasterMsg::End {
                        id: spec.id,
                        settled: false,
                    },
                );
                told.remove(&spec.id);
            }
        }
    }
    for running in &mut disasters.running {
        let mut news = Vec::new();
        if !running.thrown.is_empty() {
            news.push(DisasterMsg::Debris(std::mem::take(&mut running.thrown)));
        }
        if let KindState::Tsunami(state) = &mut running.state {
            news.extend(state.news(&running.spec, now));
        }
        if news.is_empty() {
            continue;
        }
        for (&player_id, told) in &disasters.told {
            if told.contains(&running.spec.id) {
                for msg in &news {
                    send(server, player_id, msg);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_flying_when_its_disaster_ends_comes_down_on_the_ground_under_it() {
        let ground = 4;
        let mut world = ChunkMap::with_loaded_region(IVec3::new(-8, 0, -8), IVec3::new(15, 63, 15));
        world.fill_box(
            IVec3::new(-8, 0, -8),
            IVec3::new(15, ground, 15),
            BlockId::Stone,
        );
        world.fill_box(
            IVec3::new(8, ground + 1, 8),
            IVec3::new(15, ground + 1, 15),
            BlockId::Water,
        );
        let high = ground as f32 + 30.5;
        // over land it rests on the ground, not where it was in the air
        assert_eq!(
            dropped(&world, Vec3::new(0.5, high, 0.5)),
            Landing::Rest(IVec3::new(0, ground + 1, 0))
        );
        // over water it sinks, it does not float
        assert_eq!(dropped(&world, Vec3::new(10.5, high, 10.5)), Landing::Lost);
    }

    #[test]
    fn a_bomb_that_crashes_into_a_wall_comes_down_at_its_foot_and_its_fire_goes_out_when_settled() {
        let ground = 4;
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-8, 0, -8), IVec3::new(15, 63, 15)),
            ..Default::default()
        };
        map.chunks.fill_box(
            IVec3::new(-8, 0, -8),
            IVec3::new(15, ground, 15),
            BlockId::Stone,
        );
        // a wall at x = 4, ten blocks high
        map.chunks.fill_box(
            IVec3::new(4, ground + 1, -8),
            IVec3::new(4, ground + 10, 15),
            BlockId::Stone,
        );
        let spec = DisasterSpec {
            id: DisasterId(1),
            kind: DisasterKind::Eruption,
            seed: 1,
            origin: IVec3::new(0, ground + 1, 0),
            heading: Vec2::X,
            power: 1,
            start_tick: 0,
        };
        let launch = DebrisLaunch {
            id: 1,
            disaster: spec.id,
            block: BlockId::Magma,
            from: Vec3::ZERO,
            velocity: Vec3::X,
            spin: Vec3::ZERO,
            tick: 0,
            mode: DebrisMode::Ballistic,
        };
        let rules = shared::world::WorldRules::default();
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(3);
        let mut lit = Vec::new();
        let mut edits = EditStream::default();
        // many bombs crash into the wall well above the ground, beside it
        for z in -6..14 {
            let beside = IVec3::new(3, ground + 6, z);
            land(
                launch,
                Flight::of(&launch),
                Landing::Crash(beside),
                &ActiveDisaster::new(spec),
                &map.chunks,
                &mut edits,
                &mut lit,
                &mut rng,
            );
        }
        while !edits.is_empty() {
            edits.apply(&mut map, &rules, BUDGET, &mut rng);
        }
        for z in -6..14 {
            let foot = IVec3::new(3, ground + 1, z);
            assert!(map.chunks.get_block(foot).is_some(), "nothing at the foot");
            for y in ground + 3..ground + 10 {
                let air = map.chunks.get_block(IVec3::new(3, y, z));
                assert!(air.is_none(), "a block in the air at {y}");
            }
        }
        assert!(!lit.is_empty(), "no bomb lit a fire");
        // settled: their fires go out
        let running = Running {
            spec,
            state: KindState::Tornado(tornado::TornadoState::default()),
            flights: Vec::new(),
            launched: 0,
            thrown: Vec::new(),
            lit,
        };
        for patch in running.leftovers() {
            for (pos, edit) in patch.edits() {
                edits.push(pos, edit);
            }
        }
        while !edits.is_empty() {
            edits.apply(&mut map, &rules, BUDGET, &mut rng);
        }
        for z in -6..14 {
            let above = map.chunks.get_block(IVec3::new(3, ground + 2, z));
            assert!(
                above.is_none_or(|block| block.id != BlockId::Fire),
                "a fire left"
            );
        }
    }
}
