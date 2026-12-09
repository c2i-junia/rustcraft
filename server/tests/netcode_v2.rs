//! Netcode v2 (`docs/design/netcode-v2.md`): a deterministic simulator of a network path
//! (`NetPipe`) and the baselines that Phases 1 to 5 tighten.
//!
//! `NetPipe` carries packets one way with a one-way delay, a seeded jitter, a seeded loss and,
//! when allowed, reordering, either as renet's `Unreliable` (a lost packet is gone) or as its
//! `ReliableOrdered` (a lost packet is sent again after a resend time, and the ones after it wait
//! for it: head-of-line blocking). The same seed always gives the same run.
//!
//! The scenarios drive a server without a network (`server::testing`) through two pipes, the
//! client's inputs going up and the server's states coming down. The duels send them as the
//! protocol does: the inputs unreliable, each packet carrying the last `INPUT_REDUNDANCY + 1`,
//! into the server's queue of the inputs, and the states unreliable, at 60 Hz. The walker sends
//! them as it did before Phase 2, on reliable ordered channels, its inputs handed straight to
//! the simulation. The client
//! side is mirrored here, from the code of `client` (which the server's tests cannot depend on):
//! its estimate of the server's clock (`RemoteClock`), its interpolation of a remote player
//! (`RemoteMotion`) and its prediction, which runs the very `simulate_player_movement` the server
//! runs.
//!
//! What a scenario measures today is printed. Its assertions hold on the current `main`: they
//! check the harness and guard the baseline against getting worse. The phases of the design turn
//! the measures marked `Phase N` into strict assertions as they land.
//!
//! The scenarios of Phase 2 run the server's very channels instead: a client linked to it in
//! memory through renet (`Link`), each way losing its share of the packets, for the inputs and
//! the snapshots sent unreliable, the states sent when they change, the block edits against a
//! late chunk and the pace of the chunks.
//!
//! The server runs at the real-time rate of Phase 3 (`server::testing::realtime_tick_app`): an
//! update is a real-time tick, one in `WORLD_TICK_RATIO` of them a world tick, and a simulated
//! client sends an input of one fixed step (`shared::fixed_step_ms`) per tick.

use std::collections::VecDeque;

use bevy::math::bounding::Aabb3d;
use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use std::time::Duration;

use bevy_renet::{RenetClient, RenetServer};
use rand::{rngs::StdRng, Rng, SeedableRng};
use server::testing::{
    chunk_pace, connect_local, push_inputs, realtime_tick, realtime_tick_app, record_inputs,
    send_input, TakenInputs, INPUT_BUFFER_TARGET, MAX_COAST_TICKS, REALTIME_TICK, STC_READ_ORDER,
};
use server::ServerWorldMap;
use shared::messages::{
    BlockUpdate, ClientToServerMessage, NetworkAction, PlayerFrameInput, PlayerSnapshot,
    ServerToClientMessage,
};
use shared::players::constants::EYE_HEIGHT;
use shared::players::game_mode::MAX_HEALTH;
use shared::players::melee::REACH;
use shared::players::movement::simulate_player_movement;
use shared::players::{MovementState, Player, ViewMode, PLAYER_HEIGHT};
use shared::world::block_order::BlockOrder;
use shared::world::{
    aabb_ray_hit, BlockId, ChunkMap, FaceDirectionExt, ItemId, ItemStack, WorldRules,
};
use shared::world::{BlockData, BlockDirection};
use shared::{
    fixed_step_ms, game_message_to_payload, payload_to_game_message, ChannelResolvableExt,
    INPUT_REDUNDANCY,
};

/// The ms of a real-time tick of the server, and of a fixed step of the simulated clients.
const TICK_MS: f64 = 1000.0 / shared::REALTIME_TICKS_PER_SECOND as f64;
/// The real-time ticks of a world tick, which the moves of the scripted players last a number
/// of.
const WORLD_TICK: u32 = shared::WORLD_TICK_RATIO as u32;
/// renet's resend time of the reliable channels before Phase 2 (`shared::channels`), in ms.
const CURRENT_RESEND_MS: f64 = 300.0;

// ---------------------------------------------------------------------------------------------
// The network path
// ---------------------------------------------------------------------------------------------

/// How a pipe treats a lost packet.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Delivery {
    /// renet's `SendType::Unreliable`: a lost packet is gone.
    Unreliable,
    /// renet's `SendType::ReliableOrdered`: a lost packet is sent again `resend_ms` later, and
    /// each packet sent after it is delivered after it.
    ReliableOrdered { resend_ms: f64 },
}

/// One way of a network path.
#[derive(Clone, Copy, Debug)]
struct PipeConfig {
    /// The base one-way delay, in ms.
    owd_ms: f64,
    /// The most a packet is late beyond `owd_ms`, in ms: each packet draws its delay evenly
    /// within it.
    jitter_ms: f64,
    /// The share of the packets lost, each send of a reliable packet drawn again, in percent.
    loss_pct: f64,
    /// Whether a packet may overtake one sent before it. Without it, a late packet holds those
    /// after it (FIFO). A reliable ordered pipe never reorders.
    reorder: bool,
    delivery: Delivery,
}

impl PipeConfig {
    /// A path without delay, jitter nor loss.
    const CLEAN: Self = Self {
        owd_ms: 0.0,
        jitter_ms: 0.0,
        loss_pct: 0.0,
        reorder: false,
        delivery: Delivery::Unreliable,
    };

    fn unreliable(owd_ms: f64, jitter_ms: f64, loss_pct: f64) -> Self {
        Self {
            owd_ms,
            jitter_ms,
            loss_pct,
            reorder: true,
            delivery: Delivery::Unreliable,
        }
    }

    /// A reliable ordered channel as today's (`CURRENT_RESEND_MS`).
    fn reliable(owd_ms: f64, jitter_ms: f64, loss_pct: f64) -> Self {
        Self {
            owd_ms,
            jitter_ms,
            loss_pct,
            reorder: false,
            delivery: Delivery::ReliableOrdered {
                resend_ms: CURRENT_RESEND_MS,
            },
        }
    }
}

/// What a pipe did so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PipeStats {
    /// The packets handed to the pipe.
    sent: u64,
    /// The sends lost: a reliable packet lost twice counts twice.
    lost: u64,
    delivered: u64,
    /// The packets delivered after one sent later than them.
    reordered: u64,
}

/// A deterministic one-way network path carrying packets of type `T`.
struct NetPipe<T> {
    config: PipeConfig,
    rng: StdRng,
    next_id: u64,
    /// The packets on their way: when each is delivered, its order of sending, and itself.
    in_flight: Vec<(f64, u64, T)>,
    /// When the last packet of an ordered pipe is delivered: none is delivered before.
    last_delivery: f64,
    highest_delivered: Option<u64>,
    stats: PipeStats,
}

impl<T> NetPipe<T> {
    fn new(config: PipeConfig, seed: u64) -> Self {
        Self {
            config,
            rng: StdRng::seed_from_u64(seed),
            next_id: 0,
            in_flight: Vec::new(),
            last_delivery: f64::NEG_INFINITY,
            highest_delivered: None,
            stats: PipeStats::default(),
        }
    }

    /// Hands `payload` to the pipe at `now_ms`. Returns when it will be delivered, or None when
    /// it is lost for good.
    fn send(&mut self, now_ms: f64, payload: T) -> Option<f64> {
        self.stats.sent += 1;
        let id = self.next_id;
        self.next_id += 1;
        let mut departs = now_ms;
        // Every send draws its loss then its jitter, whatever the outcome: a seed always gives
        // the same run
        let arrives = loop {
            let lost = self.rng.gen::<f64>() * 100.0 < self.config.loss_pct;
            let jitter = if self.config.jitter_ms > 0.0 {
                self.rng.gen_range(0.0..self.config.jitter_ms)
            } else {
                0.0
            };
            if !lost {
                break departs + self.config.owd_ms + jitter;
            }
            self.stats.lost += 1;
            match self.config.delivery {
                Delivery::Unreliable => return None,
                Delivery::ReliableOrdered { resend_ms } => departs += resend_ms,
            }
        };
        let ordered = !self.config.reorder
            || matches!(self.config.delivery, Delivery::ReliableOrdered { .. });
        let at = if ordered {
            arrives.max(self.last_delivery)
        } else {
            arrives
        };
        self.last_delivery = self.last_delivery.max(at);
        self.in_flight.push((at, id, payload));
        Some(at)
    }

    /// The packets delivered by `now_ms`, in their order of delivery, each with its time.
    fn recv(&mut self, now_ms: f64) -> Vec<(f64, T)> {
        let (mut due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.in_flight)
            .into_iter()
            .partition(|(at, _, _)| *at <= now_ms);
        self.in_flight = kept;
        due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, id, _) in &due {
            if self.highest_delivered.is_some_and(|highest| *id < highest) {
                self.stats.reordered += 1;
            }
            self.highest_delivered = self.highest_delivered.max(Some(*id));
        }
        self.stats.delivered += due.len() as u64;
        due.into_iter()
            .map(|(at, _, payload)| (at, payload))
            .collect()
    }
}

/// The value below which `q` (0 to 1) of `values` are.
fn quantile(values: &[f64], q: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

#[test]
fn a_clean_pipe_delivers_every_packet_after_the_one_way_delay_in_order() {
    let mut pipe = NetPipe::new(
        PipeConfig {
            owd_ms: 40.0,
            ..PipeConfig::CLEAN
        },
        1,
    );
    for i in 0..100u32 {
        assert_eq!(pipe.send(i as f64 * 10.0, i), Some(i as f64 * 10.0 + 40.0));
    }
    assert!(pipe.recv(39.9).is_empty());
    let first = pipe.recv(40.0);
    assert_eq!(first, vec![(40.0, 0)]);
    let rest: Vec<u32> = pipe.recv(1e9).into_iter().map(|(_, i)| i).collect();
    assert_eq!(rest, (1..100).collect::<Vec<_>>());
    assert_eq!(
        pipe.stats,
        PipeStats {
            sent: 100,
            lost: 0,
            delivered: 100,
            reordered: 0
        }
    );
}

#[test]
fn the_same_seed_gives_the_same_losses_and_arrivals() {
    let run = |seed| {
        let mut pipe = NetPipe::new(PipeConfig::unreliable(30.0, 25.0, 15.0), seed);
        let arrivals: Vec<Option<f64>> = (0..500).map(|i| pipe.send(i as f64 * 5.0, i)).collect();
        (arrivals, pipe.recv(1e9), pipe.stats)
    };
    assert_eq!(run(7), run(7));
    assert_ne!(run(7).0, run(8).0);
}

#[test]
fn loss_drops_close_to_the_configured_share() {
    for loss_pct in [0.0, 2.0, 10.0, 30.0] {
        let mut pipe = NetPipe::new(PipeConfig::unreliable(20.0, 0.0, loss_pct), 3);
        let sent = 20_000;
        for i in 0..sent {
            pipe.send(i as f64, ());
        }
        let delivered = pipe.recv(1e9).len();
        let lost = 100.0 * (sent - delivered) as f64 / sent as f64;
        println!("loss {loss_pct} %: {lost:.2} % lost");
        assert!((lost - loss_pct).abs() < 1.0, "{loss_pct} %: {lost} % lost");
        assert_eq!(pipe.stats.lost as usize, sent - delivered);
    }
}

#[test]
fn jitter_stays_within_its_bound_and_reorders_only_when_allowed() {
    let (owd, jitter) = (40.0, 30.0);
    for reorder in [true, false] {
        let mut pipe = NetPipe::new(
            PipeConfig {
                reorder,
                ..PipeConfig::unreliable(owd, jitter, 0.0)
            },
            5,
        );
        // At 60 Hz, a jitter of 30 ms is nearly two packets
        let period = 1000.0 / 60.0;
        let mut delays = Vec::new();
        for i in 0..2000 {
            let now = i as f64 * period;
            let at = pipe.send(now, now).unwrap();
            delays.push(at - now);
        }
        let delivered = pipe.recv(1e9);
        let order: Vec<f64> = delivered.iter().map(|(_, sent)| *sent).collect();
        let in_order = order.windows(2).all(|w| w[0] <= w[1]);
        println!(
            "reorder {reorder}: delay p50 {:.1} ms, p99 {:.1} ms, {} reordered",
            quantile(&delays, 0.5),
            quantile(&delays, 0.99),
            pipe.stats.reordered
        );
        if reorder {
            assert!(delays.iter().all(|d| (owd..owd + jitter).contains(d)));
            assert!(pipe.stats.reordered > 100, "{:?}", pipe.stats);
            assert!(!in_order);
        } else {
            // a late packet holds the next ones: never earlier than its own delay
            assert!(delays.iter().all(|d| *d >= owd && *d < owd + 2.0 * jitter));
            assert_eq!(pipe.stats.reordered, 0);
            assert!(in_order);
        }
    }
}

#[test]
fn a_reliable_ordered_pipe_loses_nothing_but_stalls_behind_each_loss() {
    let owd = 40.0;
    let mut pipe = NetPipe::new(PipeConfig::reliable(owd, 5.0, 2.0), 9);
    let period = TICK_MS;
    let mut sent_at = Vec::new();
    for i in 0..4000u32 {
        let now = i as f64 * period;
        pipe.send(now, i);
        sent_at.push(now);
    }
    let delivered = pipe.recv(1e9);
    let ids: Vec<u32> = delivered.iter().map(|(_, i)| *i).collect();
    assert_eq!(ids, (0..4000).collect::<Vec<_>>());
    let delays: Vec<f64> = delivered
        .iter()
        .map(|(at, i)| at - sent_at[*i as usize])
        .collect();
    let stalled = delays.iter().filter(|d| **d > owd + 5.0).count();
    println!(
        "reliable ordered at 2 % loss: delay p50 {:.0} ms, p99 {:.0} ms, max {:.0} ms; {} of \
         {} packets held behind a loss ({} resends)",
        quantile(&delays, 0.5),
        quantile(&delays, 0.99),
        quantile(&delays, 1.0),
        stalled,
        delays.len(),
        pipe.stats.lost
    );
    // Each loss holds the packets of a whole resend time behind it, not only itself
    assert!(stalled as u64 > pipe.stats.lost);
    assert!(quantile(&delays, 1.0) >= owd + CURRENT_RESEND_MS);
}

/// A model of Phase 1's `InputPacket`: each 60 Hz tick sends the inputs of its sequence and of
/// the `REDUNDANCY` before it on an unreliable channel. Compared with one input per packet,
/// unreliable, and with today's reliable ordered channel.
#[test]
fn redundant_unreliable_inputs_cover_losses_without_head_of_line_blocking() {
    const REDUNDANCY: u32 = 4;
    const TICKS: u32 = 6000;
    let period = 1000.0 / 60.0;
    let (owd, jitter, loss) = (40.0, 10.0, 10.0);
    let mut redundant = NetPipe::new(PipeConfig::unreliable(owd, jitter, loss), 21);
    let mut single = NetPipe::new(PipeConfig::unreliable(owd, jitter, loss), 21);
    let mut reliable = NetPipe::new(PipeConfig::reliable(owd, jitter, loss), 21);
    for seq in 0..TICKS {
        let now = seq as f64 * period;
        let window: Vec<u32> = (seq.saturating_sub(REDUNDANCY)..=seq).collect();
        redundant.send(now, window);
        single.send(now, vec![seq]);
        reliable.send(now, vec![seq]);
    }
    // When each input first reaches the server, after it was taken
    let first_arrivals = |pipe: &mut NetPipe<Vec<u32>>| {
        let mut first = vec![None; TICKS as usize];
        for (at, seqs) in pipe.recv(1e9) {
            for seq in seqs {
                let slot: &mut Option<f64> = &mut first[seq as usize];
                if slot.is_none_or(|t| at < t) {
                    *slot = Some(at - seq as f64 * period);
                }
            }
        }
        let missing = first.iter().filter(|t| t.is_none()).count();
        let delays: Vec<f64> = first.into_iter().flatten().collect();
        (missing, quantile(&delays, 0.99))
    };
    let (redundant_missing, redundant_p99) = first_arrivals(&mut redundant);
    let (single_missing, single_p99) = first_arrivals(&mut single);
    let (reliable_missing, reliable_p99) = first_arrivals(&mut reliable);
    println!(
        "inputs at {loss} % loss: redundant x{} {redundant_missing} missing, p99 \
         {redundant_p99:.0} ms; single {single_missing} missing, p99 {single_p99:.0} ms; \
         reliable ordered {reliable_missing} missing, p99 {reliable_p99:.0} ms",
        REDUNDANCY + 1
    );
    // Five copies: one input in 10^5 lost at 10 % loss
    assert!(redundant_missing <= 1);
    assert!(single_missing as f64 > 0.08 * TICKS as f64);
    assert_eq!(reliable_missing, 0);
    // A lost copy is made up by the next packet, a tick later, not a resend time later
    assert!(redundant_p99 < owd + jitter + REDUNDANCY as f64 * period);
    assert!(reliable_p99 >= owd + CURRENT_RESEND_MS);
}

// ---------------------------------------------------------------------------------------------
// The client side, mirrored from `client/src/player/interpolation.rs`
// ---------------------------------------------------------------------------------------------

/// `RemoteClock`, in ms: a loop locked onto the arrivals of the snapshots, which follows their
/// phase both ways and the rate of the server, and the interpolation delay, two ticks plus 2.5
/// times the jitter of the arrivals past the part of a frame, between two ticks and 120 ms,
/// which grows by 50 ms a second at most and shrinks by 10. Of several updates read in one frame,
/// only the newest counts.
#[derive(Default)]
struct ClientClock {
    lock: Option<ClockLock>,
    before: Option<ClockLock>,
    frame: f64,
}

/// The lock of `ClientClock`, in seconds and ticks.
#[derive(Clone, Copy)]
struct ClockLock {
    at: f64,
    tick: f64,
    rate: f64,
    jitter: f64,
    delay: f64,
    wanted: f64,
    last_tick: u64,
    last_arrival: f64,
}

/// The ticks a second the server runs at, nominally.
const NOMINAL_RATE: f64 = shared::REALTIME_TICKS_PER_SECOND as f64;

impl ClockLock {
    fn start(now: f64, tick: u64) -> Self {
        Self {
            at: now,
            tick: tick as f64,
            rate: NOMINAL_RATE,
            jitter: 0.0,
            delay: shared::MIN_INTERPOLATION_DELAY_SECS,
            wanted: shared::MIN_INTERPOLATION_DELAY_SECS,
            last_tick: tick,
            last_arrival: now,
        }
    }

    fn estimate(&self, now: f64) -> f64 {
        self.tick + self.rate * (now - self.at)
    }

    fn delay_at(&self, now: f64) -> f64 {
        let since = (now - self.at).max(0.0);
        if self.wanted > self.delay {
            (self.delay + 0.05 * since).min(self.wanted)
        } else {
            (self.delay - 0.01 * since).max(self.wanted)
        }
    }

    fn observed(self, now: f64, tick: u64) -> Self {
        let (min, max) = (
            shared::MIN_INTERPOLATION_DELAY_SECS,
            shared::MAX_INTERPOLATION_DELAY_SECS,
        );
        let predicted = self.estimate(now);
        let error = tick as f64 - predicted;
        let delay = self.delay_at(now);
        if (error / self.rate).abs() > 1.0 {
            return Self {
                jitter: self.jitter,
                delay,
                wanted: self.wanted,
                ..Self::start(now, tick)
            };
        }
        let gap = (now - self.at).clamp(0.0, 0.25);
        let spacing = (now - self.last_arrival) - (tick - self.last_tick) as f64 / self.rate;
        let jitter = self.jitter + (spacing.abs().min(1.0) - self.jitter) / 16.0;
        let step = (3.0 * gap * error).clamp(-0.1, 0.1);
        let rate = (self.rate + 2.25 * gap * error.clamp(-2.0, 2.0))
            .clamp(0.8 * NOMINAL_RATE, 1.2 * NOMINAL_RATE);
        let wanted = (min + 2.5 * (jitter - 0.0055).max(0.0)).clamp(min, max);
        Self {
            at: now,
            tick: predicted + step,
            rate,
            jitter,
            delay,
            wanted,
            last_tick: tick,
            last_arrival: now,
        }
    }
}

impl ClientClock {
    fn observe(&mut self, now_ms: f64, tick: u64) {
        let now = now_ms / 1000.0;
        let Some(lock) = self.lock else {
            self.lock = Some(ClockLock::start(now, tick));
            self.before = None;
            self.frame = now;
            return;
        };
        if tick <= lock.last_tick {
            return;
        }
        if now != self.frame {
            self.before = Some(lock);
            self.frame = now;
        }
        self.lock = Some(match self.before {
            Some(before) => before.observed(now, tick),
            None => ClockLock::start(now, tick),
        });
    }

    /// The time drawn at `now_ms`, in ticks of the server.
    fn render_tick(&self, now_ms: f64) -> Option<f64> {
        let lock = self.lock?;
        let now = now_ms / 1000.0;
        Some(lock.estimate(now) - lock.delay_at(now) * lock.rate)
    }

    /// The interpolation delay, in whole ms, as the client tells it with its inputs.
    fn delay_ms(&self) -> u8 {
        let delay = self
            .lock
            .map_or(shared::MIN_INTERPOLATION_DELAY_SECS, |lock| lock.delay);
        (delay * 1000.0).round().clamp(0.0, 255.0) as u8
    }
}

/// `RemoteMotion`: the states a client has of a remote player's box middle, and where it draws
/// it at a time: between the two around it, or ahead of the last one by a tick at most.
#[derive(Default)]
struct Track(VecDeque<(u64, Vec3)>);

impl Track {
    /// Takes a state, unless it is older than the last one (an unreliable channel reorders).
    fn push(&mut self, tick: u64, position: Vec3) {
        if self.0.back().is_some_and(|(last, _)| *last >= tick) {
            return;
        }
        self.0.push_back((tick, position));
        if self.0.len() > 32 {
            self.0.pop_front();
        }
    }

    fn sample(&self, render_tick: f64) -> Option<Vec3> {
        let &(first_tick, first) = self.0.front()?;
        let &(last_tick, last) = self.0.back()?;
        if render_tick <= first_tick as f64 {
            return Some(first);
        }
        if render_tick >= last_tick as f64 {
            let Some(&(before_tick, before)) = self.0.len().checked_sub(2).map(|i| &self.0[i])
            else {
                return Some(last);
            };
            let velocity = (last - before) / (last_tick - before_tick).max(1) as f32;
            let ahead = (render_tick - last_tick as f64).min(1.0);
            return Some(last + velocity * ahead as f32);
        }
        let after = self.0.iter().position(|(t, _)| *t as f64 > render_tick)?;
        let (from, to) = (self.0[after - 1], self.0[after]);
        let t = ((render_tick - from.0 as f64) / (to.0 - from.0) as f64) as f32;
        Some(from.1.lerp(to.1, t))
    }
}

// ---------------------------------------------------------------------------------------------
// The server side
// ---------------------------------------------------------------------------------------------

fn standing(x: f32, z: f32) -> Vec3 {
    Vec3::new(x, 1.0 + PLAYER_HEIGHT / 2.0, z)
}

fn stack(item_id: ItemId, nb: u32) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    }
}

/// A server whose world is a stone floor with its top at y = 1 over the cells `min..=max` (x and
/// z), with `players` on it, no creature and no fall damage.
fn arena(min: IVec3, max: IVec3, players: Vec<Player>) -> App {
    let mut chunks = ChunkMap::with_loaded_region(min.with_y(-16), max.with_y(15));
    chunks.set_underground(shared::world::depths::Underground::Shallow);
    chunks.fill_box(min.with_y(-16), max.with_y(0), BlockId::Stone);
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "netcode".into(),
        chunks,
        ..Default::default()
    };
    for player in players {
        world_map.players.insert(player.id, player);
    }
    let mut app = realtime_tick_app(world_map, 1000);
    let mut rules = WorldRules::default();
    rules.set("mob_spawning", false);
    rules.set("fall_damage", false);
    rules.set("natural_regen", false);
    app.insert_resource(rules);
    app
}

fn player(app: &App, id: u64) -> &Player {
    &app.world().resource::<ServerWorldMap>().players[&id]
}

fn player_mut(app: &mut App, id: u64) -> &mut Player {
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .into_inner()
        .players
        .get_mut(&id)
        .unwrap()
}

/// The real-time tick the next update of `app` runs.
fn tick_of(app: &App) -> u64 {
    realtime_tick(app)
}

// ---------------------------------------------------------------------------------------------
// Hit registration over the pipes
// ---------------------------------------------------------------------------------------------

const STRIKER: u64 = 1;
const TARGET: u64 = 2;
/// The frames between two clicks, 800 ms: the sword recharged and the target's invulnerability
/// over.
const CLICK_EVERY: u64 = 48;

/// How the target moves in a duel.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// Strafes left and right in front of the striker, switching every 3 to 8 world ticks, and
    /// sometimes jumps, keeping 1.7 to 2.3 blocks from it.
    Strafe,
    /// Stands, and is thrown by each blow: the striker sprints after it (a knockback combo).
    Thrown,
    /// Sprints away once the striker comes within 2.5 blocks, and is thrown by each blow: the
    /// striker sprints after it.
    Retreat,
}

/// How far back the server judges a blow of a client of round trip `ping_ms` at most, in ticks:
/// the round trip, the interpolation delay the client told with the input of the blow
/// (`interpolation_ms`, within the bounds of a client's), the wait in the queue of the inputs
/// (`INPUT_BUFFER_TARGET` ticks) and 30 ms of jitter, between 100 and 250 ms; 250 ms for a round
/// trip not known (§4).
fn cap_ticks(ping_ms: Option<f64>, interpolation_ms: u8) -> f64 {
    let interpolation = (f64::from(interpolation_ms) / 1000.0).clamp(
        shared::MIN_INTERPOLATION_DELAY_SECS,
        shared::MAX_INTERPOLATION_DELAY_SECS,
    ) * 1000.0;
    let ms = ping_ms.map_or(250.0, |ping| {
        let queued = INPUT_BUFFER_TARGET as f64 * TICK_MS;
        (ping + interpolation + queued + 30.0).clamp(100.0, 250.0)
    });
    ms / TICK_MS
}

/// A striker whose client sees the target through `down` and clicks through `up`, as the client
/// does: the target drawn at the time of its `ClientClock`, the striker's own move predicted at
/// one numbered input a fixed step, each blow aimed at a point of the box drawn. Each packet
/// carries the last `INPUT_REDUNDANCY + 1` inputs to the server's queue of the striker's inputs,
/// which its client keeps `INPUT_BUFFER_TARGET` inputs ahead of, as its nudged clock does.
struct Duel {
    app: App,
    target: Target,
    up: NetPipe<Vec<PlayerFrameInput>>,
    down: NetPipe<(u64, Vec3)>,
    /// The inputs of the striker's client, the newest last, as many as a packet carries.
    sent: VecDeque<PlayerFrameInput>,
    /// The blows clicked that the server did not judge yet: the `seq` of their input, the tick
    /// their target was drawn at, and the interpolation delay told with it.
    clicks: VecDeque<(u32, Option<f64>, u8)>,
    clock: ClientClock,
    track: Track,
    /// The striker as its client predicts it, in its copy of the world.
    me: Player,
    world: ChunkMap,
    moves: StdRng,
    aim: StdRng,
    strafe_left: bool,
    strafe_ticks: u32,
    frame: u64,
    last_click: u64,
    /// The blows clicked on what the striker's screen showed, and those the server refused.
    seen: usize,
    refused: usize,
    /// Those of them whose target was, as the tick that judged them began, more than a block
    /// past the reach of the striker's eyes (which `PRESENT_LEEWAY` refused before Phase 1).
    far: usize,
    /// The round trip the server measured of the striker's client, which the cap of the rewind
    /// of its blows follows (`rewind_cap_ticks`), and the blows whose click came later than that
    /// cap, judged at that limit.
    ping_ms: Option<f64>,
    late: usize,
}

impl Duel {
    fn new(target: Target, up: PipeConfig, down: PipeConfig, seed: u64) -> Self {
        let (min, max, target_at) = match target {
            Target::Strafe => (
                IVec3::new(-48, 0, -48),
                IVec3::new(47, 0, 47),
                standing(0.5, -1.5),
            ),
            // Thrown north blow after blow, chased north
            Target::Thrown | Target::Retreat => (
                IVec3::new(-32, 0, -320),
                IVec3::new(31, 0, 31),
                standing(0.5, -1.5),
            ),
        };
        let mut striker = Player::new(
            STRIKER,
            "striker".into(),
            standing(0.5, 0.5),
            Transform::default(),
        );
        striker
            .inventory
            .inner
            .insert(0, stack(ItemId::IronSword, 1));
        let target_player = Player::new(TARGET, "target".into(), target_at, Transform::default());
        let me = striker.clone();
        let mut app = arena(min, max, vec![striker, target_player]);
        record_inputs(&mut app);
        let world = app.world().resource::<ServerWorldMap>().chunks.clone();
        // On their feet
        for _ in 0..30 {
            app.update();
        }
        let me = Player {
            position: player(&app, STRIKER).position,
            ..me
        };
        Self {
            app,
            target,
            up: NetPipe::new(up, seed),
            down: NetPipe::new(down, seed ^ 0x5eed),
            sent: VecDeque::new(),
            clicks: VecDeque::new(),
            clock: ClientClock::default(),
            track: Track::default(),
            me,
            world,
            moves: StdRng::seed_from_u64(seed ^ 0x6a17),
            aim: StdRng::seed_from_u64(seed ^ 0xa1),
            strafe_left: true,
            strafe_ticks: 0,
            frame: 0,
            last_click: 0,
            seen: 0,
            refused: 0,
            far: 0,
            ping_ms: None,
            late: 0,
        }
    }

    /// The target's input of the tick `tick`, sent straight to the server.
    fn target_input(&mut self, tick: u64) -> PlayerFrameInput {
        let target = player(&self.app, TARGET);
        let striker = player(&self.app, STRIKER).position;
        let eye = target.position + Vec3::Y * EYE_HEIGHT;
        let mut camera =
            Transform::from_translation(eye).looking_at(striker.with_y(eye.y), Vec3::Y);
        let mut inputs = Vec::new();
        if let Target::Retreat = self.target {
            // It runs off north, away from the striker, once the striker is near
            camera = Transform::from_translation(eye).looking_to(Vec3::NEG_Z, Vec3::Y);
            if (striker - target.position).with_y(0.0).length() < 2.5 {
                inputs.extend([NetworkAction::MoveForward, NetworkAction::Sprint]);
            }
        }
        if let Target::Strafe = self.target {
            if self.strafe_ticks == 0 {
                self.strafe_ticks = self.moves.gen_range(3..=8) * WORLD_TICK;
                self.strafe_left = self.moves.gen_bool(0.5);
            }
            self.strafe_ticks -= 1;
            inputs.push(if self.strafe_left {
                NetworkAction::MoveLeft
            } else {
                NetworkAction::MoveRight
            });
            let distance = (striker - target.position).with_y(0.0).length();
            if distance > 2.3 {
                inputs.push(NetworkAction::MoveForward);
            } else if distance < 1.7 {
                inputs.push(NetworkAction::MoveBackward);
            }
            if self.moves.gen_bool(0.1 / f64::from(WORLD_TICK)) {
                inputs.push(NetworkAction::JumpOrFlyUp);
            }
        }
        PlayerFrameInput {
            time_ms: (tick as f64 * TICK_MS) as u64,
            delta_ms: fixed_step_ms(tick),
            inputs: inputs.into_iter().collect(),
            camera,
            ..Default::default()
        }
    }

    /// One tick of the server, and the frame of the striker's client `phase` ms before it.
    fn step(&mut self, phase: f64) {
        let tick = tick_of(&self.app);
        // The client's frame, between the last tick and this one
        let t = (tick - 1) as f64 * TICK_MS + phase;
        self.frame += 1;
        for (_, (sent_tick, centre)) in self.down.recv(t) {
            self.clock.observe(t, sent_tick);
            self.track.push(sent_tick, centre);
        }
        let render_tick = self.clock.render_tick(t);
        let drawn = render_tick.and_then(|tick| self.track.sample(tick));
        let eye = self.me.position + Vec3::Y * EYE_HEIGHT;
        let half = player(&self.app, TARGET).half_size();
        let aimed_at = drawn.map(|centre| {
            centre
                + Vec3::new(
                    self.aim.gen_range(-0.75..0.75) * half.x,
                    self.aim.gen_range(-0.75..0.75) * half.y,
                    self.aim.gen_range(-0.75..0.75) * half.z,
                )
        });
        let look = aimed_at.map_or(Vec3::NEG_Z, |at| (at - eye).normalize());
        let within = drawn.is_some_and(|centre| {
            aabb_ray_hit(&Aabb3d::new(centre, half), &eye, &look, &(1.0 / look))
                .is_some_and(|(hit, _)| hit.distance(eye) <= REACH)
        });
        let clicks = within && self.frame - self.last_click >= CLICK_EVERY;
        if clicks {
            self.last_click = self.frame;
        }
        let mut inputs: Vec<NetworkAction> = clicks
            .then_some(NetworkAction::LeftClick)
            .into_iter()
            .collect();
        if let (Target::Thrown | Target::Retreat, Some(centre)) = (self.target, drawn) {
            if (centre - self.me.position).with_y(0.0).length() > 2.0 {
                inputs.extend([NetworkAction::MoveForward, NetworkAction::Sprint]);
            }
        }
        let camera = Transform::from_translation(eye).looking_to(look, Vec3::Y);
        // The client's clock runs `INPUT_BUFFER_TARGET` steps ahead of the server's take: its
        // first frame runs them, idle
        let lead = if self.sent.is_empty() {
            INPUT_BUFFER_TARGET
        } else {
            0
        };
        let idle = (0..lead).map(|_| PlayerFrameInput {
            camera,
            ..Default::default()
        });
        let frame = PlayerFrameInput {
            inputs: inputs.into_iter().collect(),
            camera,
            remote_tick: render_tick,
            interpolation_ms: self.clock.delay_ms(),
            ..Default::default()
        };
        for mut input in idle.chain([frame]) {
            let seq = self.sent.back().map_or(1, |last| last.seq + 1);
            input.seq = seq;
            input.delta_ms = fixed_step_ms(u64::from(seq));
            input.time_ms = ((seq - 1) as f64 * TICK_MS + phase) as u64 + 1;
            // The client predicts its own move
            simulate_player_movement(&mut self.me, &self.world, &input);
            self.sent.push_back(input);
        }
        while self.sent.len() > INPUT_REDUNDANCY + 1 {
            self.sent.pop_front();
        }
        if clicks {
            let seq = self.sent.back().map_or(0, |last| last.seq);
            self.clicks
                .push_back((seq, render_tick, self.clock.delay_ms()));
        }
        self.up.send(t, self.sent.iter().cloned().collect());

        // The tick: the target moves, then the striker's inputs that arrived strike
        let far = {
            let eye = player(&self.app, STRIKER).eye_position();
            let target = player(&self.app, TARGET);
            let (centre, half) = (target.position, target.half_size());
            let reach = shared::players::melee::reach(Some(ItemId::IronSword));
            eye.clamp(centre - half, centre + half).distance(eye) > reach + 1.0
        };
        let target_input = self.target_input(tick);
        send_input(&mut self.app, TARGET, target_input);
        for (_, packet) in self.up.recv(tick as f64 * TICK_MS) {
            push_inputs(&mut self.app, STRIKER, packet);
        }
        self.app.update();
        // The clicks the tick judged: those of the input it took, and of the inputs before it
        // (a late input's click rides the next one taken)
        let taken = std::mem::take(&mut self.app.world_mut().resource_mut::<TakenInputs>().0)
            .into_iter()
            .filter(|(id, _)| *id == STRIKER)
            .map(|(_, seq)| seq)
            .max();
        let mut struck = false;
        let mut late = false;
        while let Some(&(seq, seen, interpolation_ms)) = self.clicks.front() {
            if taken.is_none_or(|taken| taken < seq) {
                break;
            }
            self.clicks.pop_front();
            struck = true;
            let cap = cap_ticks(self.ping_ms, interpolation_ms);
            late |= seen.is_some_and(|seen| tick as f64 - seen > cap);
        }
        let target = player_mut(&mut self.app, TARGET);
        if struck {
            self.seen += 1;
            self.far += usize::from(far);
            self.late += usize::from(late);
            if target.health == MAX_HEALTH {
                self.refused += 1;
            }
        }
        target.health = MAX_HEALTH;
        let centre = target.position;
        self.down.send(tick as f64 * TICK_MS, (tick, centre));
    }

    /// Gives the striker's client a round trip of `ping_ms`, as renet would measure it: the cap of
    /// the rewind of its blows follows it.
    fn measure_ping(&mut self, ping_ms: f64) {
        server::testing::set_round_trip(&mut self.app, STRIKER, ping_ms / 1000.0);
        self.ping_ms = Some(ping_ms);
    }

    /// Gives the striker `sword` in hand, on the server and in its client's copy.
    fn arm(&mut self, sword: ItemStack) {
        player_mut(&mut self.app, STRIKER)
            .inventory
            .inner
            .insert(0, sword);
        self.me.inventory.inner.insert(0, sword);
    }

    /// Steps until `blows` blows were clicked, or `max_ticks` ticks. Returns the share refused.
    fn run(&mut self, blows: usize, max_ticks: u32, phase: f64) -> f64 {
        for _ in 0..max_ticks {
            if self.seen >= blows {
                break;
            }
            self.step(phase);
        }
        self.refused as f64 / self.seen.max(1) as f64
    }
}

/// A strafing target, both ways jittered and lossy: the blows seen on screen are refused under
/// 3 % at every ping (the mark of the design's test harness). The inputs go unreliable and redundant into the server's queue,
/// so a loss never stalls a click, and the rewind's cap counts the wait in the queue.
#[test]
fn strafing_hitreg_under_jitter_and_loss_is_measured() {
    let mut rates = Vec::new();
    for (ping, jitter, loss) in [
        (0.0, 0.0, 0.0),
        (60.0, 10.0, 0.0),
        (100.0, 20.0, 1.0),
        (150.0, 30.0, 2.0),
    ] {
        let owd = ping / 2.0;
        let (mut seen, mut refused) = (0, 0);
        for (i, phase) in [3.0, 8.0, 14.0].into_iter().enumerate() {
            let mut duel = Duel::new(
                Target::Strafe,
                PipeConfig::unreliable(owd, jitter, loss),
                PipeConfig::unreliable(owd, jitter, loss),
                31 + i as u64,
            );
            duel.run(40, 6000, phase);
            seen += duel.seen;
            refused += duel.refused;
        }
        let rate = refused as f64 / seen as f64;
        println!(
            "strafing, ping {ping} ms, jitter {jitter} ms, loss {loss} %: {:.1} % refused \
             ({refused}/{seen})",
            rate * 100.0
        );
        assert_eq!(seen, 120, "the striker found the target on its screen");
        rates.push(rate);
    }
    // 0 % at every row at 60 Hz with the queue (21.7 % at 150 ms on the 20 Hz reliable
    // transport before)
    assert!(rates.iter().all(|rate| *rate < 0.03), "refused: {rates:?}");
}

/// During a knockback combo (the target thrown at each blow, the striker sprinting after it),
/// the blows seen on screen are refused under 3 %: the client draws the thrown target from
/// 60 Hz states and the server rewinds 60 Hz boxes.
#[test]
fn knockback_combo_hitreg_is_measured() {
    let mut rates = Vec::new();
    for (ping, jitter) in [(0.0, 0.0), (60.0, 10.0), (150.0, 20.0)] {
        let owd = ping / 2.0;
        let mut duel = Duel::new(
            Target::Thrown,
            PipeConfig::unreliable(owd, jitter, 0.0),
            PipeConfig::unreliable(owd, jitter, 0.0),
            47,
        );
        let rate = duel.run(30, 9000, 8.0);
        let thrown = player(&duel.app, TARGET).position.z;
        println!(
            "knockback combo, ping {ping} ms, jitter {jitter} ms: {:.1} % refused ({}/{}), \
             target thrown {:.0} blocks",
            rate * 100.0,
            duel.refused,
            duel.seen,
            -thrown
        );
        assert_eq!(duel.seen, 30, "the striker kept up with the target");
        assert!(thrown < -10.0, "the blows threw the target");
        rates.push(rate);
    }
    assert!(rates.iter().all(|rate| *rate < 0.03), "refused: {rates:?}");
}

/// Phase 1: a blow is judged where its striker saw it (the geometry favours the striker), and
/// nothing at present refuses it but a wall: no `PRESENT_LEEWAY`. A sword of Knockback II throws
/// the target farther than the reach before the next blow, and a target sprinting away is a
/// block or more from where the striker sees it. No blow seen on screen is refused, at 100 or
/// 150 ms of ping. At 150 ms the clicks come a little later than the cap of the rewind its round
/// trip gives (246 ms, the wait in the queue counted), and are judged at it, a fraction of a
/// tick ahead of where they were seen.
#[test]
fn knockback_two_and_a_sprinting_retreat_are_struck_where_they_are_seen() {
    use shared::world::Enchantment;
    let sword = stack(ItemId::IronSword, 1);
    let knockback_two = sword
        .enchanted(Enchantment::Knockback)
        .and_then(|sword| sword.enchanted(Enchantment::Knockback))
        .expect("a sword takes Knockback II");
    assert_eq!(knockback_two.enchantment_level(Enchantment::Knockback), 2);
    for (target, held, ping) in [
        (Target::Thrown, knockback_two, 100.0),
        (Target::Thrown, knockback_two, 150.0),
        (Target::Retreat, sword, 100.0),
        (Target::Retreat, sword, 150.0),
    ] {
        let owd = ping / 2.0;
        let mut duel = Duel::new(
            target,
            PipeConfig::unreliable(owd, 10.0, 0.0),
            PipeConfig::unreliable(owd, 10.0, 0.0),
            53,
        );
        duel.arm(held);
        duel.measure_ping(ping);
        let rate = duel.run(30, 9000, 8.0);
        let ran = player(&duel.app, TARGET).position.z;
        println!(
            "{target:?}, ping {ping} ms: {:.1} % refused ({}/{}), {} out of reach at present, \
             {} judged at the cap, target {:.0} blocks north",
            rate * 100.0,
            duel.refused,
            duel.seen,
            duel.far,
            duel.late,
            -ran
        );
        assert_eq!(duel.seen, 30, "the striker kept up with the target");
        assert!(ran < -10.0, "the target went off");
        assert_eq!(duel.refused, 0, "{target:?} at {ping} ms");
    }
}

// ---------------------------------------------------------------------------------------------
// Movement reconciliation and block edits over the pipes
// ---------------------------------------------------------------------------------------------

const WALKER: u64 = 1;

/// A player whose client predicts its moves and sends them through `up`, numbered
/// (`PlayerFrameInput::seq`), the server sending back through `down` the state after the last
/// input it simulated, as `PlayerSnapshot` does (`OwnMotion::last_ack_seq`, `movement`). The
/// client reconciles as `reconcile_prediction` does: an acknowledged state within float noise of
/// its prediction (`MovementState::approx_eq`) keeps the prediction, any other one is taken and
/// the inputs not acknowledged yet are replayed on top of it.
struct Walker {
    app: App,
    up: NetPipe<PlayerFrameInput>,
    down: NetPipe<(u32, MovementState)>,
    me: Player,
    world: ChunkMap,
    /// The number of the last input sent.
    seq: u32,
    /// The inputs sent and not acknowledged yet, with the state predicted after each.
    unacknowledged: VecDeque<PlayerFrameInput>,
    acks: usize,
    /// The acknowledgements whose state differed from the prediction (`approx_eq`).
    mismatches: usize,
    /// The farthest a prediction was from the server's state, in blocks.
    worst_error: f32,
}

impl Walker {
    fn new(up: PipeConfig, down: PipeConfig, seed: u64) -> Self {
        let mut walker = Player::new(
            WALKER,
            "walker".into(),
            standing(0.5, 0.5),
            Transform::default(),
        );
        walker.inventory.inner.insert(0, stack(ItemId::Dirt, 64));
        let mut app = arena(IVec3::new(-64, 0, -64), IVec3::new(63, 0, 63), vec![walker]);
        let world = app.world().resource::<ServerWorldMap>().chunks.clone();
        for _ in 0..30 {
            app.update();
        }
        let me = player(&app, WALKER).clone();
        Self {
            app,
            up: NetPipe::new(up, seed),
            down: NetPipe::new(down, seed ^ 0x5eed),
            me,
            world,
            seq: 0,
            unacknowledged: VecDeque::new(),
            acks: 0,
            mismatches: 0,
            worst_error: 0.0,
        }
    }

    /// The client's frame at `t`: it takes what came down, then predicts and sends `input`.
    fn frame(&mut self, t: f64, mut input: PlayerFrameInput) {
        for (_, (acked, state)) in self.down.recv(t) {
            self.reconcile(acked, state);
        }
        self.seq += 1;
        input.seq = self.seq;
        simulate_player_movement(&mut self.me, &self.world, &input);
        input.predicted = self.me.movement_state();
        self.unacknowledged.push_back(input.clone());
        self.up.send(t, input);
    }

    fn reconcile(&mut self, acked: u32, state: MovementState) {
        let Some(index) = self
            .unacknowledged
            .iter()
            .position(|input| input.seq == acked)
        else {
            return;
        };
        self.acks += 1;
        let predicted = self.unacknowledged[index].predicted;
        self.unacknowledged.drain(..=index);
        self.worst_error = self
            .worst_error
            .max(predicted.position.distance(state.position));
        if predicted.approx_eq(&state) {
            return;
        }
        self.mismatches += 1;
        self.me.set_movement_state(state);
        for input in &mut self.unacknowledged {
            simulate_player_movement(&mut self.me, &self.world, input);
            input.predicted = self.me.movement_state();
        }
    }

    /// The server's tick at `tick`: the inputs that arrived, then the state sent back.
    fn tick(&mut self) {
        let tick = tick_of(&self.app);
        for (_, input) in self.up.recv(tick as f64 * TICK_MS) {
            send_input(&mut self.app, WALKER, input);
        }
        self.app.update();
        let walker = player(&self.app, WALKER);
        let update = (walker.last_input_seq, walker.movement_state());
        self.down.send(tick as f64 * TICK_MS, update);
    }

    /// Frames and ticks until every input sent was acknowledged.
    fn drain(&mut self, phase: f64) {
        for _ in 0..600 {
            if self.unacknowledged.is_empty() {
                return;
            }
            let tick = tick_of(&self.app);
            let t = (tick - 1) as f64 * TICK_MS + phase;
            for (_, (acked, state)) in self.down.recv(t) {
                self.reconcile(acked, state);
            }
            self.tick();
        }
    }
}

/// Walking, sprinting, strafing and jumping on a flat floor, every acknowledged state matches
/// the prediction, at every network condition: it holds on main, and Phases 2 and 3 (the fixed
/// 60 Hz step, `ClientInputQueue`) must keep it. Halfway, the client's clock is set back 10 s:
/// the inputs are acknowledged by their numbers (Phase 1), whatever their times say.
#[test]
fn movement_reconciliation_over_the_pipes_is_measured() {
    for (ping, jitter, loss) in [(0.0, 0.0, 0.0), (80.0, 15.0, 1.0), (200.0, 40.0, 3.0)] {
        let owd = ping / 2.0;
        let mut walker = Walker::new(
            PipeConfig::reliable(owd, jitter, loss),
            PipeConfig::reliable(owd, jitter, loss),
            61,
        );
        let mut rng = StdRng::seed_from_u64(62);
        let mut yaw = 0.0f32;
        let mut keys = Vec::new();
        let phase = 8.0;
        for frame in 0..900u32 {
            let tick = tick_of(&walker.app);
            let t = (tick - 1) as f64 * TICK_MS + phase;
            if frame % 30 == 0 {
                keys = [
                    NetworkAction::MoveForward,
                    NetworkAction::MoveLeft,
                    NetworkAction::MoveRight,
                    NetworkAction::MoveBackward,
                    NetworkAction::Sprint,
                ]
                .into_iter()
                .filter(|_| rng.gen_bool(0.4))
                .collect();
            }
            yaw += rng.gen_range(-0.2..0.2) / WORLD_TICK as f32;
            let mut inputs: Vec<NetworkAction> = keys.clone();
            if rng.gen_bool(0.08 / f64::from(WORLD_TICK)) {
                inputs.push(NetworkAction::JumpOrFlyUp);
            }
            let eye = walker.me.position + Vec3::Y * EYE_HEIGHT;
            let look = Vec3::new(yaw.sin(), -0.2, -yaw.cos()).normalize();
            let set_back = if frame >= 450 { 10_000 } else { 0 };
            let input = PlayerFrameInput {
                time_ms: 20_000 + t as u64 + 1 - set_back,
                delta_ms: fixed_step_ms(u64::from(frame)),
                inputs: inputs.into_iter().collect(),
                camera: Transform::from_translation(eye).looking_to(look, Vec3::Y),
                ..Default::default()
            };
            walker.frame(t, input);
            walker.tick();
        }
        walker.drain(phase);
        let at = walker.me.position;
        let server_at = player(&walker.app, WALKER).position;
        println!(
            "walking, ping {ping} ms, jitter {jitter} ms, loss {loss} %: {} acks, {} \
             mispredicted ({:.1} %), worst error {:.4} blocks, end drift {:.4} blocks",
            walker.acks,
            walker.mismatches,
            100.0 * walker.mismatches as f64 / walker.acks.max(1) as f64,
            walker.worst_error,
            at.distance(server_at)
        );
        assert!(walker.unacknowledged.is_empty(), "every input acknowledged");
        assert!(walker.acks > 0);
        assert_eq!(
            walker.mismatches, 0,
            "a prediction on a flat floor never misses"
        );
        // Whatever the mispredictions, the reconciliation brings the client to the server
        assert!(at.distance(server_at) < 1e-3, "{at} against {server_at}");
    }
}

/// Phase 5 tightens it: a block placed then broken is confirmed by the ledger keyed by
/// `InputSeq` in a round trip, with no ghost block. Today the client learns of the server's
/// edit from the state that comes back, a round trip and a tick after its click.
#[test]
fn block_edits_over_the_pipes_are_measured() {
    for (ping, jitter, loss) in [(0.0, 0.0, 0.0), (100.0, 20.0, 2.0)] {
        let owd = ping / 2.0;
        let mut walker = Walker::new(
            PipeConfig::reliable(owd, jitter, loss),
            PipeConfig::reliable(owd, jitter, loss),
            71,
        );
        let placed = IVec3::new(0, 1, -2);
        let phase = 8.0;
        let mut clicked_at = None;
        let mut confirmed_at = None;
        let mut broken_at = None;
        // The server's view of the cell, sent with each tick as the block updates are
        let mut cell = NetPipe::new(PipeConfig::reliable(owd, jitter, loss), 72);
        for frame in 0..1200u32 {
            let tick = tick_of(&walker.app);
            let t = (tick - 1) as f64 * TICK_MS + phase;
            let eye = walker.me.position + Vec3::Y * EYE_HEIGHT;
            let (aim, button) = if confirmed_at.is_none() {
                // the top face of the floor cell under the new block
                (Vec3::new(0.5, 1.0, -1.5), NetworkAction::RightClick)
            } else {
                // the face of the new block toward the player
                (Vec3::new(0.5, 1.5, -1.0), NetworkAction::LeftClick)
            };
            let press = frame >= 15 && (confirmed_at.is_some() || clicked_at.is_none());
            if press && clicked_at.is_none() {
                clicked_at = Some(t);
            }
            let input = PlayerFrameInput {
                time_ms: t as u64 + 1,
                delta_ms: fixed_step_ms(u64::from(frame)),
                inputs: press.then_some(button).into_iter().collect(),
                camera: Transform::from_translation(eye).looking_at(aim, Vec3::Y),
                ..Default::default()
            };
            walker.frame(t, input);
            for (at, id) in cell.recv(t) {
                match (confirmed_at, id) {
                    (None, Some(BlockId::Dirt)) => confirmed_at = Some(at),
                    (Some(_), None) if broken_at.is_none() => broken_at = Some(at),
                    _ => {}
                }
            }
            if broken_at.is_some() {
                break;
            }
            walker.tick();
            let id = walker
                .app
                .world()
                .resource::<ServerWorldMap>()
                .chunks
                .get_block(placed)
                .map(|block| block.id);
            cell.send(tick as f64 * TICK_MS, id);
        }
        let clicked = clicked_at.expect("the walker clicked");
        let confirmed = confirmed_at.expect("the server placed the block");
        let broken = broken_at.expect("the server broke the block");
        println!(
            "block edits, ping {ping} ms, jitter {jitter} ms, loss {loss} %: placement \
             confirmed {:.0} ms after the click, broken {:.0} ms after it was confirmed",
            confirmed - clicked,
            broken - confirmed
        );
        // Today's floor: the click waits for the next tick, and the confirmation a round trip
        assert!(confirmed - clicked >= ping);
    }
}

// ---------------------------------------------------------------------------------------------
// Phase 2 over renet: the inputs and the snapshots unreliable, the states when they change, the
// block edits against their chunks, and the pace of the chunks
// ---------------------------------------------------------------------------------------------

/// A client of the server of an `arena`, joined as the player `id`, linked to it in memory
/// (`connect_local`) through renet's very channels (`shared::channels`). Each way drops its
/// packets at its own seeded share, as a lossy path does; the others arrive at once.
struct Link {
    id: u64,
    client: RenetClient,
    rng: StdRng,
    /// The share of the packets of the client lost on their way up, in [0, 1].
    up_loss: f64,
    /// The share of the packets of the server lost on their way down, in [0, 1].
    down_loss: f64,
    /// The packets of the client sent, and lost.
    up: (usize, usize),
    /// The packets of the server sent, and lost.
    down: (usize, usize),
    /// What the client read, with the tick of the server it came at, in the order it read it
    /// (`STC_READ_ORDER`).
    received: Vec<(u64, ServerToClientMessage)>,
}

impl Link {
    fn new(app: &mut App, id: u64, (up_loss, down_loss): (f64, f64), seed: u64) -> Self {
        Self {
            id,
            client: connect_local(app, id),
            rng: StdRng::seed_from_u64(seed),
            up_loss,
            down_loss,
            up: (0, 0),
            down: (0, 0),
            received: Vec::new(),
        }
    }

    fn send(&mut self, message: ClientToServerMessage) {
        let channel = message.get_channel_id();
        self.client
            .send_message(channel, game_message_to_payload(message));
    }

    /// A frame of the client, `dt` long: its clock moves, and the packets it has to send go up.
    fn frame(&mut self, app: &mut App, dt: Duration) {
        self.client.update(dt);
        let mut server = app.world_mut().resource_mut::<RenetServer>();
        for packet in self.client.get_packets_to_send() {
            self.up.0 += 1;
            if self.rng.gen_bool(self.up_loss) {
                self.up.1 += 1;
            } else {
                server.process_packet_from(&packet, self.id).unwrap();
            }
        }
    }

    /// The packets the server has to send come down, and the client reads them.
    fn receive(&mut self, app: &mut App) {
        let tick = tick_of(app);
        let mut server = app.world_mut().resource_mut::<RenetServer>();
        for packet in server.get_packets_to_send(self.id).unwrap() {
            self.down.0 += 1;
            if self.rng.gen_bool(self.down_loss) {
                self.down.1 += 1;
            } else {
                self.client.process_packet(&packet);
            }
        }
        for channel in STC_READ_ORDER {
            while let Some(payload) = self.client.receive_message(channel) {
                let message = payload_to_game_message(&payload).unwrap();
                self.received.push((tick, message));
            }
        }
    }

    /// Takes what the client read since the last time.
    fn take(&mut self) -> Vec<(u64, ServerToClientMessage)> {
        std::mem::take(&mut self.received)
    }
}

/// One real-time tick of the server of `app`, its clients `links` each a frame long: renet's
/// clocks move a tick, what the clients have to send goes up, the server runs its tick, and what
/// it sent comes down.
fn tick_links(app: &mut App, links: &mut [&mut Link]) {
    app.world_mut()
        .resource_mut::<RenetServer>()
        .update(REALTIME_TICK);
    for link in links.iter_mut() {
        link.frame(app, REALTIME_TICK);
    }
    app.update();
    for link in links.iter_mut() {
        link.receive(app);
    }
}

/// A player standing at `(x, z)` on the floor of an `arena`.
fn standing_player(id: u64, x: f32, z: f32) -> Player {
    Player::new(
        id,
        format!("player {id}"),
        standing(x, z),
        Transform::default(),
    )
}

/// The arena of the scenarios over renet, 128 blocks wide.
fn link_arena(players: Vec<Player>) -> App {
    arena(IVec3::new(-64, 0, -64), IVec3::new(63, 0, 63), players)
}

const OBSERVER: u64 = 11;
const MOVER: u64 = 12;

/// The packet of inputs of a frame, as `upload_player_inputs_system` sends it: its new input
/// after the last `INPUT_REDUNDANCY` sent before it that the server did not acknowledge.
fn input_packet(
    unacknowledged: &VecDeque<PlayerFrameInput>,
    acknowledged: u32,
    new: &PlayerFrameInput,
) -> Vec<PlayerFrameInput> {
    let mut packet: Vec<PlayerFrameInput> = unacknowledged
        .iter()
        .rev()
        .filter(|input| input.seq > acknowledged)
        .take(INPUT_REDUNDANCY)
        .cloned()
        .collect();
    packet.reverse();
    packet.push(new.clone());
    packet
}

/// Phase 2: the inputs go unreliable, one packet a fixed step at 60 Hz, each carrying again the
/// last `INPUT_REDUNDANCY` inputs not acknowledged. At 5 % loss each way, the server simulates
/// the inputs in order, each once, one a real-time tick (Phase 3, `ClientInputQueue`): a client
/// running `INPUT_BUFFER_TARGET` steps ahead of the ticks has a lost packet made up by the next
/// ones before its tick, and the copies of the inputs the server already took are dropped. Only
/// an input whose every copy came too late for its tick (two packets lost in a row) is made up
/// from the held keys of the one before. Once the client stops, the server goes on with its held
/// keys for `MAX_COAST_TICKS` ticks.
#[test]
fn redundant_inputs_over_a_lossy_link_are_each_simulated_once_in_order() {
    const INPUTS: u32 = 1800;
    let mut app = link_arena(vec![standing_player(MOVER, 0.5, 0.5)]);
    record_inputs(&mut app);
    let mut link = Link::new(&mut app, MOVER, (0.05, 0.05), 81);
    let mut rng = StdRng::seed_from_u64(82);
    let mut unacknowledged = VecDeque::new();
    let (mut acknowledged, mut seq) = (0, 0);
    let mut yaw = 0.0f32;
    for tick in 0..INPUTS + 20 {
        // The last inputs are followed by no others to carry them again: the end is clean
        if tick == INPUTS - INPUT_BUFFER_TARGET as u32 {
            link.up_loss = 0.0;
            link.down_loss = 0.0;
        }
        for (_, message) in link.take() {
            if let ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
                own: Some(own), ..
            }) = message
            {
                acknowledged = acknowledged.max(own.last_ack_seq);
            }
        }
        unacknowledged.retain(|input: &PlayerFrameInput| input.seq > acknowledged);
        app.world_mut()
            .resource_mut::<RenetServer>()
            .update(REALTIME_TICK);
        // One step a tick, the first ticks' steps sent at once: the client runs ahead
        let steps = if tick == 0 { INPUT_BUFFER_TARGET } else { 1 };
        for _ in 0..steps {
            if seq < INPUTS {
                seq += 1;
                yaw += rng.gen_range(-0.1..0.1);
                let look = Vec3::new(yaw.sin(), -0.2, -yaw.cos());
                let jump = rng.gen_bool(0.02).then_some(NetworkAction::JumpOrFlyUp);
                let input = PlayerFrameInput {
                    seq,
                    time_ms: u64::from(seq) * 17,
                    delta_ms: fixed_step_ms(u64::from(seq)),
                    inputs: jump.into_iter().collect(),
                    camera: Transform::default().looking_to(look, Vec3::Y),
                    ..Default::default()
                };
                let packet = input_packet(&unacknowledged, acknowledged, &input);
                unacknowledged.push_back(input);
                link.send(ClientToServerMessage::PlayerInputs(packet));
            }
            link.frame(&mut app, REALTIME_TICK);
        }
        app.update();
        link.receive(&mut app);
    }
    let taken: Vec<u32> = app
        .world()
        .resource::<TakenInputs>()
        .0
        .iter()
        .filter(|(id, _)| *id == MOVER)
        .map(|(_, seq)| *seq)
        .collect();
    let made_up = seq as usize - taken.len();
    println!(
        "inputs at 5 % loss: {} packets up, {} lost; {} inputs sent, {} taken by the server, {} \
         made up for one late",
        link.up.0,
        link.up.1,
        seq,
        taken.len(),
        made_up
    );
    assert!(link.up.1 > 50, "the link lost packets of inputs");
    assert!(
        taken.windows(2).all(|pair| pair[0] < pair[1]),
        "each input simulated once, in order"
    );
    assert!(taken.iter().all(|taken| (1..=seq).contains(taken)));
    // two packets lost in a row: about one input in 400 at 5 % loss
    assert!(made_up <= seq as usize / 200, "{made_up} inputs made up");
    assert_eq!(player(&app, MOVER).last_input_seq, seq + MAX_COAST_TICKS);
}

/// Phase 2: the snapshots of the players go unreliable. One lost is gone, never sent again nor
/// waited for: each snapshot the observer gets is of the tick it came in, in order, and the
/// next tick's follows a lost one, where a reliable ordered channel held every later one
/// behind it until its resend.
#[test]
fn unreliable_snapshots_skip_the_lost_ones_and_never_wait_behind_them() {
    const TICKS: u64 = 400;
    let mut app = link_arena(vec![
        standing_player(OBSERVER, 0.5, 0.5),
        standing_player(MOVER, 8.5, 0.5),
    ]);
    let mut link = Link::new(&mut app, OBSERVER, (0.0, 0.1), 91);
    // (the tick it came at, the tick it is of)
    let mut motions: Vec<(u64, u64)> = Vec::new();
    for tick in 0..TICKS {
        // the mover strafes from side to side, a new motion at each tick
        let side = if (tick / 60) % 2 == 0 {
            NetworkAction::MoveLeft
        } else {
            NetworkAction::MoveRight
        };
        send_input(
            &mut app,
            MOVER,
            PlayerFrameInput {
                seq: tick as u32 + 1,
                time_ms: ((tick + 1) as f64 * TICK_MS) as u64,
                delta_ms: fixed_step_ms(tick + 1),
                inputs: [side].into(),
                ..Default::default()
            },
        );
        tick_links(&mut app, &mut [&mut link]);
        for (came_at, message) in link.take() {
            if let ServerToClientMessage::PlayerSnapshot(snapshot) = message {
                if snapshot.others.iter().any(|motion| motion.id == MOVER) {
                    motions.push((came_at, snapshot.tick));
                }
            }
        }
    }
    let lags: Vec<u64> = motions.iter().map(|(came, of)| came - of).collect();
    let missed = TICKS as usize - motions.len();
    println!(
        "snapshots at 10 % loss: {} of {TICKS} ticks came ({missed} lost), lag {:?} to {:?} ticks",
        motions.len(),
        lags.iter().min(),
        lags.iter().max()
    );
    assert!(
        motions.windows(2).all(|pair| pair[0].1 < pair[1].1),
        "each snapshot after the one before, none twice"
    );
    assert_eq!(
        lags.iter().min(),
        lags.iter().max(),
        "each snapshot came in the tick it was sent, none held back by a lost one"
    );
    assert!(
        (TICKS as usize / 30..TICKS as usize / 5).contains(&missed),
        "{missed} snapshots of {TICKS} lost at 10 % loss"
    );
}

/// Phase 2: the block edits go on the gameplay channel, the chunks on theirs. A chunk that
/// comes late, after an edit of it the server made since it sent it, must not undo the edit:
/// the edit names the copy of its chunk it applies to (`BlockUpdate::generation`), and the
/// client holds it until that copy is in (`BlockOrder`), as `network::world` does.
#[test]
fn a_block_edit_that_overtakes_its_chunk_is_applied_on_it_once_it_comes() {
    let mut app = link_arena(vec![standing_player(OBSERVER, 0.5, 0.5)]);
    let mut link = Link::new(&mut app, OBSERVER, (0.0, 0.0), 101);
    let edited = IVec3::new(3, 1, 3);
    let chunk = IVec3::ZERO;

    // The chunk of the edit comes, and is held back as a resend would
    let mut late = Vec::new();
    for _ in 0..120 {
        tick_links(&mut app, &mut [&mut link]);
        for (_, message) in link.take() {
            if let ServerToClientMessage::WorldUpdate(update) = message {
                late.push(update);
            }
        }
        if late
            .iter()
            .any(|update| update.new_map.contains_key(&chunk))
        {
            break;
        }
    }
    assert!(
        late.iter()
            .any(|update| update.new_map.contains_key(&chunk)),
        "the chunk of the edit was sent"
    );

    // The server edits the chunk the client has not got yet: the edit overtakes it
    let dirt = BlockData::new(BlockId::Dirt, BlockDirection::Front);
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .chunks
        .set_block(edited, dirt);
    let mut edits = Vec::new();
    for _ in 0..15 {
        tick_links(&mut app, &mut [&mut link]);
        for (_, message) in link.take() {
            if let ServerToClientMessage::BlockUpdates(updates) = message {
                edits.extend(updates.updates.into_iter().filter(|u| u.position == edited));
            }
        }
    }
    assert_eq!(edits.len(), 1, "the edit came, once");

    let mut world = ChunkMap::default();
    let mut order = BlockOrder::default();
    let apply = |world: &mut ChunkMap, update: BlockUpdate| match update.block {
        Some(block) => world.set_block(update.position, block),
        None => {
            world.remove_block(update.position);
        }
    };
    // A client that applied the edit as it came would lose it under the late chunk
    let mut naive = ChunkMap::default();
    apply(&mut naive, edits[0].clone());
    for edit in edits {
        assert!(order.arrive(edit).is_none(), "held until its chunk comes");
    }
    for update in late {
        for (position, data) in update.new_map {
            world.insert_chunk(position, data.clone());
            naive.insert_chunk(position, data);
            for held in order.install(position, update.generation) {
                apply(&mut world, held);
            }
        }
    }
    assert_eq!(
        naive.get_block(edited),
        None,
        "the late chunk undid the edit"
    );
    assert_eq!(
        world.get_block(edited),
        Some(&dirt),
        "the edit holds on its chunk"
    );
    assert_eq!(order.held_back(), 0);
}

/// Phase 2: the chunks are paced by what renet measures of the link of each client
/// (`ChunkPace`): at 10 % loss the budget of a broadcast falls to half or less, never under its
/// floor, while a clean link keeps it whole; clean again, it grows back.
#[test]
fn the_pace_of_the_chunks_falls_on_a_lossy_link_and_grows_back_on_a_clean_one() {
    let mut app = link_arena(vec![
        standing_player(OBSERVER, 0.5, 0.5),
        standing_player(MOVER, 4.5, 0.5),
    ]);
    let mut lossy = Link::new(&mut app, OBSERVER, (0.0, 0.1), 111);
    let mut clean = Link::new(&mut app, MOVER, (0.0, 0.0), 112);
    let pace = |app: &App, id| chunk_pace(app, id).expect("a pace").0;
    tick_links(&mut app, &mut [&mut lossy, &mut clean]);
    let whole = pace(&app, MOVER);
    for _ in 0..600 {
        tick_links(&mut app, &mut [&mut lossy, &mut clean]);
        lossy.take();
        clean.take();
    }
    let throttled = pace(&app, OBSERVER);
    println!(
        "chunk pace: {whole} chunks a broadcast on a clean link, {throttled} after 10 s at 10 % \
         loss ({} of {} packets lost)",
        lossy.down.1, lossy.down.0
    );
    assert_eq!(pace(&app, MOVER), whole, "a clean link keeps its pace");
    assert!(throttled <= whole / 2, "{throttled} of {whole}");
    assert!(throttled >= 4, "the floor holds: {throttled}");

    // Clean again: once the losses leave renet's window, the pace grows back
    lossy.down_loss = 0.0;
    for _ in 0..1200 {
        tick_links(&mut app, &mut [&mut lossy, &mut clean]);
        lossy.take();
        clean.take();
    }
    assert!(pace(&app, OBSERVER) > throttled);
}

/// Phase 2: the inventory, the vitals and the view of a player are sent when they change, not
/// at each tick: a player who does nothing for 5 s is sent each of them once, at its join, and
/// one item more is one inventory more.
#[test]
fn an_inventory_that_does_not_change_is_not_sent_again() {
    let mut app = link_arena(vec![standing_player(OBSERVER, 0.5, 0.5)]);
    let mut link = Link::new(&mut app, OBSERVER, (0.0, 0.0), 121);
    let count = |received: &[(u64, ServerToClientMessage)]| {
        let mut counts = [0; 4];
        for (_, message) in received {
            match message {
                ServerToClientMessage::OwnInventory(_) => counts[0] += 1,
                ServerToClientMessage::OwnVitals(_) => counts[1] += 1,
                ServerToClientMessage::PlayerState(view) if view.id == OBSERVER => counts[2] += 1,
                ServerToClientMessage::PlayerSnapshot(_) => counts[3] += 1,
                _ => {}
            }
        }
        counts
    };
    for _ in 0..300 {
        tick_links(&mut app, &mut [&mut link]);
    }
    let [inventories, vitals, views, snapshots] = count(&link.take());
    println!(
        "5 s idle: {inventories} inventories, {vitals} vitals, {views} views, {snapshots} \
         snapshots"
    );
    assert_eq!((inventories, vitals, views), (1, 1, 1));
    assert_eq!(snapshots, 300, "a snapshot at each real-time tick");

    player_mut(&mut app, OBSERVER)
        .inventory
        .inner
        .insert(1, stack(ItemId::Dirt, 3));
    for _ in 0..60 {
        tick_links(&mut app, &mut [&mut link]);
    }
    let received = link.take();
    assert_eq!(count(&received)[0], 1, "one inventory more");
    let last = received
        .iter()
        .rev()
        .find_map(|(_, message)| match message {
            ServerToClientMessage::OwnInventory(inventory) => Some(&inventory.inventory),
            _ => None,
        });
    assert_eq!(
        last.and_then(|inventory| inventory.inner.get(&1))
            .map(|stack| stack.nb),
        Some(3)
    );
}

// ---------------------------------------------------------------------------------------------
// End to end over an impaired link: the server's very channels through the pipes
// ---------------------------------------------------------------------------------------------

/// A renet client of the server of an `arena`, joined as the player `id`, linked to it through
/// two pipes that carry renet's very packets: each packet is late by its one-way delay and
/// jitter, may be lost (renet sends a reliable message again, an unreliable one is gone) and may
/// overtake another, as on a path of the Internet.
struct ImpairedLink {
    id: u64,
    client: RenetClient,
    up: NetPipe<Vec<u8>>,
    down: NetPipe<Vec<u8>>,
}

impl ImpairedLink {
    fn new(app: &mut App, id: u64, config: PipeConfig, seed: u64) -> Self {
        Self {
            id,
            client: connect_local(app, id),
            up: NetPipe::new(config, seed),
            down: NetPipe::new(config, seed ^ 0xd0e5),
        }
    }

    /// The client's frame at `t`: its clock moves a tick, it takes the packets come by `t` and
    /// reads their messages (`STC_READ_ORDER`).
    fn receive(&mut self, t: f64) -> Vec<ServerToClientMessage> {
        self.client.update(REALTIME_TICK);
        for (_, packet) in self.down.recv(t) {
            self.client.process_packet(&packet);
        }
        let mut messages = Vec::new();
        for channel in STC_READ_ORDER {
            while let Some(payload) = self.client.receive_message(channel) {
                messages.push(payload_to_game_message(&payload).unwrap());
            }
        }
        messages
    }

    /// The client sends `message` in the frame at `t`, with what renet has to send then.
    fn send(&mut self, t: f64, messages: Vec<ClientToServerMessage>) {
        for message in messages {
            let channel = message.get_channel_id();
            self.client
                .send_message(channel, game_message_to_payload(message));
        }
        for packet in self.client.get_packets_to_send() {
            self.up.send(t, packet);
        }
    }

    /// Before the server's tick at `t`: its clock moves a tick, and the packets come by `t` reach
    /// it.
    fn arrive(&mut self, app: &mut App, t: f64) {
        let mut server = app.world_mut().resource_mut::<RenetServer>();
        server.update(REALTIME_TICK);
        for (_, packet) in self.up.recv(t) {
            server.process_packet_from(&packet, self.id).unwrap();
        }
    }

    /// After the server's tick at `t`: what it sent leaves.
    fn depart(&mut self, app: &mut App, t: f64) {
        let mut server = app.world_mut().resource_mut::<RenetServer>();
        for packet in server.get_packets_to_send(self.id).unwrap() {
            self.down.send(t, packet);
        }
    }
}

const SHOOTER: u64 = 21;
const DODGER: u64 = 22;
const CHEATER: u64 = 23;

/// The hotbar of the shooter: dirt, a sword of Knockback II, a bow; arrows in the bag.
const DIRT_SLOT: u32 = 0;
const SWORD_SLOT: u32 = 1;
const BOW_SLOT: u32 = 2;

/// What the client of the shooter does at its next frame.
#[derive(Clone, Default)]
struct Intent {
    keys: Vec<NetworkAction>,
    /// Where it looks from its eye.
    look: Vec3,
    hotbar_slot: u32,
    /// A press of the left button in the last step of the frame.
    click: bool,
    /// The right button held.
    right: bool,
    /// A placement predicted in the last step of the frame, against the block aimed at.
    place: bool,
    /// Casts a fireball in the last step of the frame (the mod's use of the item, which the
    /// test does for it once the server takes the input).
    cast: bool,
}

/// The client of the shooter as the game runs it, mirrored from `client`: its clock of fixed
/// steps nudged by the margin of the server's queue of its inputs (`SimClock`), its inputs sent
/// unreliable with the last `INPUT_REDUNDANCY` not acknowledged again, its prediction of its
/// moves reconciled with the server's states, the dodger drawn on its estimate of the server's
/// clock (`RemoteClock`, `RemoteMotion`), its edits of the blocks predicted and settled by the
/// block updates that acknowledge them (`BlockPredictionLedger`).
struct ShooterClient {
    link: ImpairedLink,
    seq: u32,
    acknowledged: u32,
    unacknowledged: VecDeque<PlayerFrameInput>,
    /// The ms of fixed steps the clock holds and has not run, and its rate.
    held_ms: f64,
    rate: f64,
    clock: ClientClock,
    track: Track,
    me: Player,
    /// The blocks as the client has them.
    blocks: ChunkMap,
    /// The cells it predicted an edit in, with the input of the edit, not settled yet.
    ledger: std::collections::HashMap<IVec3, u32>,
    /// The cells whose predicted edit the server undid.
    undone: Vec<IVec3>,
    /// The inputs whose click was a cast, with where it looked.
    casts: VecDeque<(u32, Vec3)>,
    /// The blows clicked and not judged yet: the input of each.
    clicks: VecDeque<u32>,
    /// What the server said of the cells: each update, in the order it came.
    updates: Vec<BlockUpdate>,
    acks: usize,
    mismatches: usize,
    /// The left button held in the last input sent.
    held_left: bool,
}

impl ShooterClient {
    /// The client's frame at `t` (`phase` ms after the last tick), doing `intent`.
    fn frame(&mut self, t: f64, phase: f64, intent: &Intent) {
        for message in self.link.receive(t) {
            match message {
                ServerToClientMessage::PlayerSnapshot(snapshot) => {
                    self.clock.observe(t, snapshot.tick);
                    for motion in &snapshot.others {
                        if motion.id == DODGER {
                            self.track.push(snapshot.tick, motion.position);
                        }
                    }
                    if let Some(own) = snapshot.own {
                        self.rate = if own.input_buffer_margin < 0 {
                            1.015
                        } else if own.input_buffer_margin >= 2 {
                            0.985
                        } else {
                            1.0
                        };
                        self.reconcile(own.last_ack_seq, own.movement);
                    }
                }
                ServerToClientMessage::OwnInventory(inventory) => {
                    self.me.inventory = inventory.inventory;
                }
                ServerToClientMessage::BlockUpdates(updates) => {
                    for update in updates.updates {
                        self.updates.push(update.clone());
                        // held back while an edit of the cell predicted later waits
                        if self
                            .ledger
                            .get(&update.position)
                            .is_some_and(|&seq| seq > updates.ack_input_seq)
                        {
                            continue;
                        }
                        if let Some(seq) = self.ledger.remove(&update.position) {
                            let predicted = self.blocks.get_block(update.position).copied();
                            if predicted != update.block {
                                self.undone.push(update.position);
                            }
                            let _ = seq;
                        }
                        match update.block {
                            Some(block) => self.blocks.set_block(update.position, block),
                            None => {
                                self.blocks.remove_block(update.position);
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // The fixed steps of the frame: a lead of `INPUT_BUFFER_TARGET` at first
        let first = self.seq == 0;
        self.held_ms += TICK_MS * self.rate;
        let mut steps = (self.held_ms / TICK_MS).floor() as u32;
        self.held_ms -= f64::from(steps) * TICK_MS;
        if first {
            steps += INPUT_BUFFER_TARGET as u32;
        }
        let render_tick = self.clock.render_tick(t);
        let eye = self.me.eye_position();
        let camera = Transform::from_translation(eye).looking_to(intent.look, Vec3::Y);
        let mut new = 0;
        for step in 1..=steps {
            let last = step == steps;
            let mut inputs: Vec<NetworkAction> = intent.keys.clone();
            let clicks = last && intent.click && !self.held_left;
            if clicks {
                inputs.push(NetworkAction::LeftClick);
            }
            if intent.right || (last && intent.place) {
                inputs.push(NetworkAction::RightClick);
            }
            self.seq += 1;
            let mut input = PlayerFrameInput {
                seq: self.seq,
                time_ms: (f64::from(self.seq) * TICK_MS) as u64,
                delta_ms: fixed_step_ms(u64::from(self.seq)),
                inputs: inputs.into_iter().collect(),
                camera,
                hotbar_slot: intent.hotbar_slot,
                remote_tick: render_tick,
                interpolation_ms: self.clock.delay_ms(),
                subtick_frac: if last && (clicks || intent.place || intent.cast) {
                    (phase / TICK_MS * 256.0).clamp(0.0, 255.0) as u8
                } else {
                    0
                },
                ..Default::default()
            };
            if last && intent.place {
                // as `interactions` predicts it: against the block aimed at
                let target = shared::world::raycast(
                    &self.blocks,
                    &camera,
                    &self.me.position,
                    ViewMode::FirstPerson,
                );
                if let Some(target) = target {
                    let cell = target.position + target.face.to_ivec3();
                    self.blocks
                        .set_block(cell, BlockData::new(BlockId::Dirt, BlockDirection::Front));
                    self.ledger.insert(cell, self.seq);
                    input.predicted_block = Some(cell);
                }
            }
            simulate_player_movement(&mut self.me, &self.blocks, &input);
            input.predicted = self.me.movement_state();
            if clicks {
                self.clicks.push_back(self.seq);
            }
            if last && intent.cast {
                self.casts.push_back((self.seq, intent.look));
            }
            self.held_left = input.is_pressed(NetworkAction::LeftClick);
            self.unacknowledged.push_back(input);
            new += 1;
        }
        let acknowledged = self.acknowledged;
        let mut packet: Vec<PlayerFrameInput> = self
            .unacknowledged
            .iter()
            .rev()
            .filter(|input| input.seq > acknowledged)
            .take(INPUT_REDUNDANCY + new)
            .cloned()
            .collect();
        packet.reverse();
        let messages = if packet.is_empty() {
            Vec::new()
        } else {
            vec![ClientToServerMessage::PlayerInputs(packet)]
        };
        self.link.send(t, messages);
    }

    /// As `reconcile_prediction`: the state of an acknowledged input that differs from the one
    /// predicted is taken, and the later inputs replayed on it.
    fn reconcile(&mut self, acked: u32, state: MovementState) {
        if acked <= self.acknowledged {
            return;
        }
        self.acknowledged = acked;
        let predicted = self
            .unacknowledged
            .iter()
            .find(|input| input.seq == acked)
            .map(|input| input.predicted);
        self.unacknowledged.retain(|input| input.seq > acked);
        let Some(predicted) = predicted else {
            return;
        };
        self.acks += 1;
        if predicted.approx_eq(&state) {
            return;
        }
        self.mismatches += 1;
        self.me.set_movement_state(state);
        for input in &mut self.unacknowledged {
            simulate_player_movement(&mut self.me, &self.blocks, input);
            input.predicted = self.me.movement_state();
        }
    }

    /// The dodger where the client draws it at `t`.
    fn drawn_dodger(&self, t: f64) -> Option<Vec3> {
        self.track.sample(self.clock.render_tick(t)?)
    }
}

/// How the dodger moves.
#[derive(Clone, Copy, PartialEq)]
enum Dodge {
    /// Stands, thrown by each blow.
    Stand,
    /// Strafes crouched from side to side, switching every 30 ticks.
    Strafe,
}

/// One server, three players: the shooter, whose client plays over an `ImpairedLink`; the
/// dodger, moved by the test; and a cheater whose hacked client floods the server with inputs.
struct Impaired {
    app: App,
    client: ShooterClient,
    phase: f64,
    dodge: Dodge,
    /// The cheater's flood: inputs of its numbers sent at each tick, when on.
    flood: Option<u32>,
    cheater_seq: u32,
    /// The inputs of the shooter the server took, in the order it took them.
    taken: Vec<u32>,
    /// The inputs of the cheater the server took.
    cheater_taken: Vec<u32>,
    /// The blows clicked the server judged, and those it refused.
    blows: usize,
    refused: usize,
    /// The fireballs launched, and where each burst, with the dodger's box middle then.
    fireballs: Vec<server::fireball::FireballState>,
    bursts: Vec<(Vec3, Vec3)>,
    /// The ticks the dodger was hurt at.
    hurt: Vec<u64>,
}

impl Impaired {
    fn new(config: PipeConfig, seed: u64) -> Self {
        let mut shooter = standing_player(SHOOTER, 0.5, 0.5);
        let knockback_two = stack(ItemId::IronSword, 1)
            .enchanted(shared::world::Enchantment::Knockback)
            .and_then(|sword| sword.enchanted(shared::world::Enchantment::Knockback))
            .expect("a sword takes Knockback II");
        for (slot, item) in [
            (DIRT_SLOT, stack(ItemId::Dirt, 2)),
            (SWORD_SLOT, knockback_two),
            (BOW_SLOT, stack(ItemId::Bow, 1)),
            (12, stack(ItemId::Arrow, 32)),
        ] {
            shooter.inventory.inner.insert(slot, item);
        }
        let me = shooter.clone();
        let mut app = arena(
            IVec3::new(-64, 0, -192),
            IVec3::new(63, 0, 63),
            vec![
                shooter,
                standing_player(DODGER, 0.5, -1.5),
                standing_player(CHEATER, 24.5, 0.5),
            ],
        );
        record_inputs(&mut app);
        let blocks = app.world().resource::<ServerWorldMap>().chunks.clone();
        let link = ImpairedLink::new(&mut app, SHOOTER, config, seed);
        let mut session = Self {
            app,
            client: ShooterClient {
                link,
                seq: 0,
                acknowledged: 0,
                unacknowledged: VecDeque::new(),
                held_ms: 0.0,
                rate: 1.0,
                clock: ClientClock::default(),
                track: Track::default(),
                me,
                blocks,
                ledger: Default::default(),
                undone: Vec::new(),
                casts: VecDeque::new(),
                clicks: VecDeque::new(),
                updates: Vec::new(),
                acks: 0,
                mismatches: 0,
                held_left: false,
            },
            phase: 8.0,
            dodge: Dodge::Stand,
            flood: None,
            cheater_seq: 0,
            taken: Vec::new(),
            cheater_taken: Vec::new(),
            blows: 0,
            refused: 0,
            fireballs: Vec::new(),
            bursts: Vec::new(),
            hurt: Vec::new(),
        };
        // On their feet
        for _ in 0..30 {
            session.step(&Intent {
                look: Vec3::NEG_Z,
                ..Default::default()
            });
        }
        session
    }

    fn dodger_input(&mut self, tick: u64) -> PlayerFrameInput {
        let dodger = player(&self.app, DODGER);
        let shooter = player(&self.app, SHOOTER).position;
        let eye = dodger.eye_position();
        let camera = Transform::from_translation(eye).looking_at(shooter.with_y(eye.y), Vec3::Y);
        let inputs: Vec<NetworkAction> = match self.dodge {
            Dodge::Stand => Vec::new(),
            Dodge::Strafe => {
                let side = if (tick / 30).is_multiple_of(2) {
                    NetworkAction::MoveLeft
                } else {
                    NetworkAction::MoveRight
                };
                vec![side, NetworkAction::SneakOrFlyDown]
            }
        };
        PlayerFrameInput {
            time_ms: (tick as f64 * TICK_MS) as u64,
            delta_ms: fixed_step_ms(tick),
            inputs: inputs.into_iter().collect(),
            camera,
            ..Default::default()
        }
    }

    /// One tick of the server, and the frame of the shooter's client `phase` ms before it.
    fn step(&mut self, intent: &Intent) {
        let tick = tick_of(&self.app);
        let t = (tick as f64 - 1.0) * TICK_MS + self.phase;
        self.client.frame(t, self.phase, intent);

        let at = tick as f64 * TICK_MS;
        self.client.link.arrive(&mut self.app, at);
        let dodger = self.dodger_input(tick);
        send_input(&mut self.app, DODGER, dodger);
        if let Some(per_tick) = self.flood {
            // a hacked client: many inputs a tick, each claiming a long frame, all running
            let look = Vec3::NEG_Z;
            let burst: Vec<PlayerFrameInput> = (0..per_tick)
                .map(|_| {
                    self.cheater_seq += 1;
                    PlayerFrameInput {
                        seq: self.cheater_seq,
                        time_ms: u64::from(self.cheater_seq) * 100,
                        delta_ms: 100,
                        inputs: [NetworkAction::MoveForward, NetworkAction::Sprint].into(),
                        camera: Transform::default().looking_to(look, Vec3::Y),
                        ..Default::default()
                    }
                })
                .collect();
            push_inputs(&mut self.app, CHEATER, burst);
        }
        self.app.update();
        self.client.link.depart(&mut self.app, at);

        // What the tick took of the inputs
        let taken = std::mem::take(&mut self.app.world_mut().resource_mut::<TakenInputs>().0);
        let shooter_taken = taken
            .iter()
            .filter(|(id, _)| *id == SHOOTER)
            .map(|(_, seq)| *seq)
            .collect::<Vec<_>>();
        self.cheater_taken.extend(
            taken
                .iter()
                .filter(|(id, _)| *id == CHEATER)
                .map(|(_, seq)| *seq),
        );
        let latest = shooter_taken.iter().max().copied();
        self.taken.extend(shooter_taken);

        // The fireballs of the casts the tick took, as the mod launches them
        while let Some(&(seq, look)) = self.client.casts.front() {
            if latest.is_none_or(|latest| latest < seq) {
                break;
            }
            self.client.casts.pop_front();
            let eye = player(&self.app, SHOOTER).eye_position();
            let mut map = self.app.world_mut().resource_mut::<ServerWorldMap>();
            let id = server::fireball::launch(&mut map, SHOOTER, eye + look * 0.8, look * 18.0, 60);
            self.fireballs
                .push(server::fireball::FireballState::Flying(eye));
            self.track_fireball(id);
        }
        self.follow_fireballs();

        // The blows the tick judged, and whether they hurt
        let mut struck = false;
        while let Some(&seq) = self.client.clicks.front() {
            if latest.is_none_or(|latest| latest < seq) {
                break;
            }
            self.client.clicks.pop_front();
            struck = true;
        }
        let dodger = player_mut(&mut self.app, DODGER);
        let hurt = dodger.health < MAX_HEALTH;
        dodger.health = MAX_HEALTH;
        if hurt {
            self.hurt.push(tick);
        }
        if struck {
            self.blows += 1;
            self.refused += usize::from(!hurt);
        }
    }

    fn track_fireball(&mut self, id: shared::world::MobId) {
        FIREBALLS.with(|ids| ids.borrow_mut().push(id));
    }

    /// Notes where each fireball launched burst, with the dodger's box middle at that tick.
    fn follow_fireballs(&mut self) {
        let dodger = player(&self.app, DODGER).position;
        let map = self.app.world().resource::<ServerWorldMap>();
        FIREBALLS.with(|ids| {
            ids.borrow_mut()
                .retain(|&id| match server::fireball::state(map, id) {
                    Some(server::fireball::FireballState::Burst(at)) => {
                        self.bursts.push((at, dodger));
                        false
                    }
                    Some(server::fireball::FireballState::Flying(_)) => true,
                    None => false,
                });
        });
    }

    fn run(&mut self, ticks: u32, mut intent: impl FnMut(&Self) -> Intent) {
        for _ in 0..ticks {
            let intent = intent(self);
            self.step(&intent);
        }
    }

    /// The direction from the shooter's eye to where its client draws the dodger's box middle.
    fn aim_at_dodger(&self) -> Option<Vec3> {
        let t = (tick_of(&self.app) as f64 - 1.0) * TICK_MS + self.phase;
        let drawn = self.client.drawn_dodger(t)?;
        Some((drawn - self.client.me.eye_position()).normalize())
    }
}

thread_local! {
    /// The fireballs in flight of the scenario of this thread.
    static FIREBALLS: std::cell::RefCell<Vec<shared::world::MobId>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The whole netcode at once over a path of 100 ms round trip, ±20 ms of jitter and 2 % loss each
/// way, the server's very channels carried through the pipes, the shooter's client run as the
/// game runs it: unreliable redundant inputs into the server's queue, its clock nudged by the
/// queue's margin. Along the way, a cheater floods the server with inputs; the shooter walks,
/// places a block, mines it, and has a placement refused (`NoTarget`) on a block the server took
/// away meanwhile; then shoots arrows and fireballs at a dodger strafing ahead; then strikes it
/// with a sword of Knockback II, chasing it as it is thrown (last, since the chase leaves the
/// chunks the server keeps loaded, which then read as solid underground). Every input of the shooter is
/// taken once, in order; no prediction of its moves is corrected; the cheater gains no speed;
/// no predicted block outlives its acknowledgement, and the client's blocks end as the server's;
/// the blows and the shots seen on screen land.
#[test]
fn an_impaired_link_carries_inputs_blows_shots_and_block_edits_end_to_end() {
    let config = PipeConfig::unreliable(30.0, 40.0, 2.0);
    let mut s = Impaired::new(config, 131);
    s.run(240, |_| Intent {
        look: Vec3::NEG_Z,
        ..Default::default()
    });

    // The flood: 12 inputs of 100 ms a tick, while the shooter walks a square
    let cheater_from = player(&s.app, CHEATER).position;
    s.flood = Some(12);
    let walk = [
        NetworkAction::MoveForward,
        NetworkAction::MoveLeft,
        NetworkAction::MoveBackward,
        NetworkAction::MoveRight,
    ];
    let mut tick = 0;
    s.run(240, |_| {
        tick += 1;
        Intent {
            keys: vec![walk[(tick / 60) % 4].clone()],
            look: Vec3::NEG_Z,
            ..Default::default()
        }
    });
    s.flood = None;
    let cheater_ticks = s.cheater_taken.len();
    let cheated = (player(&s.app, CHEATER).position - cheater_from)
        .with_y(0.0)
        .length();
    // The most an honest sprinter goes in as many ticks
    let mut honest = standing_player(99, 24.5, 0.5);
    let world = s.app.world().resource::<ServerWorldMap>().chunks.clone();
    for _ in 0..60 {
        simulate_player_movement(&mut honest, &world, &PlayerFrameInput::default());
    }
    let honest_from = honest.position;
    for seq in 1..=cheater_ticks as u32 {
        let input = PlayerFrameInput {
            seq,
            delta_ms: fixed_step_ms(u64::from(seq)),
            inputs: [NetworkAction::MoveForward, NetworkAction::Sprint].into(),
            camera: Transform::default().looking_to(Vec3::NEG_Z, Vec3::Y),
            ..Default::default()
        };
        simulate_player_movement(&mut honest, &world, &input);
    }
    let honest_run = (honest.position - honest_from).with_y(0.0).length();
    println!(
        "flood: {} inputs sent, {cheater_ticks} taken in 240 ticks; cheater ran {cheated:.2} \
         blocks, an honest sprinter {honest_run:.2}",
        s.cheater_seq
    );
    assert!(
        cheater_ticks <= 241,
        "one input of the cheater a tick at most"
    );
    assert!(
        s.cheater_taken.windows(2).all(|pair| pair[0] < pair[1]),
        "the cheater's inputs taken in order, each once"
    );
    assert!(
        cheated <= honest_run + 0.05,
        "the cheater ran {cheated} blocks, an honest sprinter {honest_run}"
    );

    // A block of dirt placed two blocks north, confirmed
    s.run(30, |_| Intent {
        look: Vec3::NEG_Z,
        ..Default::default()
    });
    let feet = s.client.me.position.floor().as_ivec3();
    let ground = IVec3::new(feet.x, 0, feet.z - 2);
    let placed = ground + IVec3::Y;
    let eye = s.client.me.eye_position();
    let on_ground = (ground.as_vec3() + Vec3::new(0.5, 1.0, 0.5) - eye).normalize();
    s.step(&Intent {
        look: on_ground,
        hotbar_slot: DIRT_SLOT,
        place: true,
        ..Default::default()
    });
    assert!(
        s.client.ledger.contains_key(&placed),
        "the client predicted the dirt at {placed}"
    );
    s.run(60, |_| Intent {
        look: on_ground,
        hotbar_slot: DIRT_SLOT,
        ..Default::default()
    });
    let server_block = |s: &Impaired, at: IVec3| {
        s.app
            .world()
            .resource::<ServerWorldMap>()
            .chunks
            .get_block(at)
            .map(|block| block.id)
    };
    assert_eq!(server_block(&s, placed), Some(BlockId::Dirt));
    assert!(s.client.ledger.is_empty(), "the placement settled");
    assert_eq!(
        s.client.blocks.get_block(placed).map(|block| block.id),
        Some(BlockId::Dirt)
    );

    // Mined, the button held: it breaks, and never comes back
    let side = (placed.as_vec3() + Vec3::new(0.5, 0.5, 1.0) - eye).normalize();
    let mut ticks = 0;
    while server_block(&s, placed).is_some() {
        s.step(&Intent {
            keys: Vec::new(),
            look: side,
            hotbar_slot: DIRT_SLOT,
            click: true,
            ..Default::default()
        });
        // held: a press then the button down
        s.client.held_left = false;
        ticks += 1;
        assert!(ticks < 600, "the dirt never broke");
    }
    s.run(60, |_| Intent {
        look: Vec3::NEG_Z,
        ..Default::default()
    });
    assert_eq!(s.client.blocks.get_block(placed), None);
    let broken_at = s
        .client
        .updates
        .iter()
        .rposition(|update| update.position == placed && update.block.is_none())
        .expect("the client was told the dirt broke");
    assert!(
        s.client.updates[broken_at..]
            .iter()
            .all(|update| update.position != placed || update.block.is_none()),
        "the broken dirt came back"
    );

    // A placement against a floating block another hand takes away meanwhile: the server finds
    // nothing to place against (`NoTarget`), and the ghost goes
    let floating = ground + IVec3::new(0, 3, 0);
    let dirt = BlockData::new(BlockId::Dirt, BlockDirection::Front);
    s.app
        .world_mut()
        .resource_mut::<ServerWorldMap>()
        .chunks
        .set_block(floating, dirt);
    let mut waited = 0;
    while s.client.blocks.get_block(floating).is_none() {
        s.step(&Intent {
            look: Vec3::NEG_Z,
            ..Default::default()
        });
        waited += 1;
        assert!(waited < 600, "the floating block never came");
    }
    let dirt_before = player(&s.app, SHOOTER)
        .inventory
        .inner
        .get(&DIRT_SLOT)
        .map_or(0, |stack| stack.nb);
    let eye = s.client.me.eye_position();
    let under = (floating.as_vec3() + Vec3::new(0.5, 0.0, 0.5) - eye).normalize();
    let ghost = floating - IVec3::Y;
    s.app
        .world_mut()
        .resource_mut::<ServerWorldMap>()
        .chunks
        .remove_block(floating);
    s.step(&Intent {
        look: under,
        hotbar_slot: DIRT_SLOT,
        place: true,
        ..Default::default()
    });
    assert_eq!(
        s.client.blocks.get_block(ghost).map(|block| block.id),
        Some(BlockId::Dirt),
        "the client predicted a block under the floating one"
    );
    s.run(90, |_| Intent {
        look: Vec3::NEG_Z,
        hotbar_slot: DIRT_SLOT,
        ..Default::default()
    });
    assert_eq!(server_block(&s, ghost), None, "the server refused it");
    assert!(s.client.undone.contains(&ghost), "the ghost was undone");
    assert!(s.client.ledger.is_empty(), "no ghost left waiting");
    for cell in [placed, floating, ghost] {
        assert_eq!(
            s.client.blocks.get_block(cell),
            s.app
                .world()
                .resource::<ServerWorldMap>()
                .chunks
                .get_block(cell),
            "the client's {cell} is the server's"
        );
    }
    let dirt_after = player(&s.app, SHOOTER)
        .inventory
        .inner
        .get(&DIRT_SLOT)
        .map_or(0, |stack| stack.nb);
    assert_eq!(dirt_after, dirt_before, "the refused block cost nothing");
    assert_eq!(
        s.client
            .me
            .inventory
            .inner
            .get(&DIRT_SLOT)
            .map_or(0, |stack| stack.nb),
        dirt_after,
        "the client's dirt is the server's"
    );

    // Arrows at the dodger strafing crouched 5 blocks ahead
    {
        let at = s.client.me.position + Vec3::new(0.0, 0.0, -5.0);
        player_mut(&mut s.app, DODGER).teleport(at, shared::gravity::Gravity::Down);
    }
    s.dodge = Dodge::Strafe;
    s.run(90, |s| Intent {
        look: s.aim_at_dodger().unwrap_or(Vec3::NEG_Z),
        hotbar_slot: BOW_SLOT,
        ..Default::default()
    });
    let mut arrow_hits = 0;
    for _ in 0..5 {
        let hurt_before = s.hurt.len();
        // drawn fully, aimed at the dodger as drawn, then let go
        s.run(70, |s| Intent {
            look: s.aim_at_dodger().unwrap_or(Vec3::NEG_Z),
            hotbar_slot: BOW_SLOT,
            right: true,
            ..Default::default()
        });
        s.run(40, |s| Intent {
            look: s.aim_at_dodger().unwrap_or(Vec3::NEG_Z),
            hotbar_slot: BOW_SLOT,
            ..Default::default()
        });
        arrow_hits += usize::from(s.hurt.len() > hurt_before);
    }

    // Fireballs, cast at the dodger as drawn
    for _ in 0..4 {
        s.run(1, |s| Intent {
            look: s.aim_at_dodger().unwrap_or(Vec3::NEG_Z),
            hotbar_slot: BOW_SLOT,
            cast: true,
            ..Default::default()
        });
        s.run(90, |s| Intent {
            look: s.aim_at_dodger().unwrap_or(Vec3::NEG_Z),
            hotbar_slot: BOW_SLOT,
            ..Default::default()
        });
    }
    let fireball_hits = s
        .bursts
        .iter()
        .filter(|(at, dodger)| {
            let half = Vec3::new(0.3, PLAYER_HEIGHT / 2.0, 0.3) + 0.25;
            at.clamp(*dodger - half, *dodger + half).distance(*at) < 0.3
        })
        .count();
    println!(
        "projectiles at a strafing dodger: {arrow_hits}/5 arrows and {fireball_hits}/{} \
         fireballs hit",
        s.fireballs.len()
    );
    assert!(arrow_hits >= 4, "{arrow_hits} of 5 arrows hit");
    assert_eq!(s.fireballs.len(), 4, "every cast launched a fireball");
    assert!(
        fireball_hits >= 3,
        "{fireball_hits} of 4 fireballs burst on the dodger"
    );

    // The blows of a sword of Knockback II, the dodger thrown north at each, the shooter after it
    s.dodge = Dodge::Stand;
    {
        let at = s.client.me.position + Vec3::new(0.0, 0.0, -1.5);
        player_mut(&mut s.app, DODGER).teleport(at, shared::gravity::Gravity::Down);
    }
    s.run(60, |_| Intent {
        look: Vec3::NEG_Z,
        hotbar_slot: SWORD_SLOT,
        ..Default::default()
    });
    // only the blows count from now on, not the hits of the mining
    s.client.clicks.clear();
    (s.blows, s.refused) = (0, 0);
    let mut last_click = 0u32;
    let mut frame = 0u32;
    let thrown_from = player(&s.app, DODGER).position.z;
    while s.blows < 20 {
        frame += 1;
        assert!(frame < 9000, "the shooter lost the dodger");
        let intent = match s.aim_at_dodger() {
            Some(look) => {
                let t = (tick_of(&s.app) as f64 - 1.0) * TICK_MS + s.phase;
                let drawn = s.client.drawn_dodger(t).unwrap();
                let eye = s.client.me.eye_position();
                let within = drawn.distance(eye) < REACH;
                let click = within && frame - last_click >= CLICK_EVERY as u32;
                if click {
                    last_click = frame;
                }
                let far = (drawn - s.client.me.position).with_y(0.0).length() > 2.0;
                Intent {
                    keys: if far {
                        vec![NetworkAction::MoveForward, NetworkAction::Sprint]
                    } else {
                        Vec::new()
                    },
                    look,
                    hotbar_slot: SWORD_SLOT,
                    click,
                    ..Default::default()
                }
            }
            None => Intent {
                look: Vec3::NEG_Z,
                hotbar_slot: SWORD_SLOT,
                ..Default::default()
            },
        };
        s.step(&intent);
    }
    let thrown = thrown_from - player(&s.app, DODGER).position.z;
    let (blows, blows_refused) = (s.blows, s.refused);
    println!(
        "knockback II combo: {blows_refused}/{blows} blows refused, the dodger thrown {thrown:.0} \
         blocks"
    );
    assert!(thrown > 10.0, "the blows threw the dodger");
    assert!(
        blows_refused <= 1,
        "{blows_refused} of {blows} blows seen on screen refused"
    );

    // The inputs and the prediction over it all
    let sent = s.client.seq;
    let made_up = sent as usize - s.taken.len();
    println!(
        "impaired link: {sent} inputs sent, {} taken, {made_up} made up; {} acknowledged states, \
         {} mispredicted; up {:?}, down {:?}",
        s.taken.len(),
        s.client.acks,
        s.client.mismatches,
        s.client.link.up.stats,
        s.client.link.down.stats
    );
    assert!(s.client.link.up.stats.lost > 0 && s.client.link.down.stats.lost > 0);
    assert!(
        s.taken.windows(2).all(|pair| pair[0] < pair[1]),
        "each input of the shooter taken once, in order"
    );
    assert!(made_up <= sent as usize / 100, "{made_up} inputs made up");
}
