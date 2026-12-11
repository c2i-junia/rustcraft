//! A blow, an arrow or a fireball is judged where its striker saw its target, not where the
//! target is when it reaches the server (`docs/rfcs/combat.md`, A1; `docs/rfcs/netcode-v2.md`,
//! §4).
//!
//! A client draws the other players and the mobs a little in the past, between the states the
//! server sent of the ticks around the time it draws (`RemoteClock::render_tick`), and each of
//! its inputs tells that time (`PlayerFrameInput::remote_tick`, placed back at the moment of its
//! click within the step by `subtick_frac`: `simulation::action_remote_tick`), in real-time ticks
//! (`RealtimeTick`). The server keeps the box of each player at the end of each of the last
//! `HISTORY_TICKS` real-time ticks, and of each mob awake at each tick of the world, when mobs
//! move (`WorldHistory`): the very states it sent. It tests a blow against the target's box
//! between the two around that time, as the client drew it. A claim older than the cap of its
//! client (`rewind_cap_ticks`, from its round trip) is taken at that limit, and none goes back
//! across a teleport of the target (`teleport_epoch`, a mob's `passes` through a portal). A shot
//! of a lagged client is flown ahead at once by its one-way delay against the boxes of the ticks
//! it crosses (`fast_forward_secs`, `arrow::fast_forward`, `fireball::launch`). Only the hit test
//! goes back (the geometry favours the striker): the target's defences (its guard, its shield, a
//! dodge, a spawn shield), its invulnerability and its death are judged at present
//! (`combat::land`, the defences favour the defender), and the only present test of a blow is a
//! wall between the striker and where the target is now (`combat::strike`).

use std::collections::VecDeque;

use bevy::math::bounding::Aabb3d;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::Player;
use shared::world::{MobId, ServerMob};

use bevy_renet::RenetServer;

use crate::init::RealtimeTick;
use crate::world::data::ServerWorldMap;

/// The real-time ticks of boxes kept: 500 ms, past the longest cap.
pub const HISTORY_TICKS: usize = 30;
/// How long an input waits in the server's queue for its tick, in seconds: the depth the queue
/// aims at (`input_queue::INPUT_BUFFER_TARGET`), in real-time ticks.
const INPUT_BUFFER_SECS: f64 = crate::network::input_queue::INPUT_BUFFER_TARGET as f64
    / shared::REALTIME_TICKS_PER_SECOND as f64;
/// What a cap allows beyond the round trip, the interpolation delay and the wait in the queue,
/// in seconds: the jitter.
const REWIND_MARGIN_SECS: f64 = 0.03;
/// The least and the most a blow is judged behind the present, in seconds.
const MIN_REWIND_SECS: f64 = 0.10;
const MAX_REWIND_SECS: f64 = 0.25;
/// The most a shot is flown ahead at its start, in seconds (`fast_forward_secs`).
pub const MAX_FAST_FORWARD_SECS: f64 = 0.12;

/// The interpolation delay a client told in an input (`PlayerFrameInput::interpolation_ms`), in
/// seconds, within the bounds of the clients' clock (`MIN_INTERPOLATION_DELAY_SECS` and
/// `MAX_INTERPOLATION_DELAY_SECS`): 0, an input of no client, is the least.
pub fn interpolation_secs(told_ms: u8) -> f64 {
    (f64::from(told_ms) / 1000.0).clamp(
        shared::MIN_INTERPOLATION_DELAY_SECS,
        shared::MAX_INTERPOLATION_DELAY_SECS,
    )
}

/// How far behind the present a blow of a client of round trip `rtt_secs` is judged at most, in
/// seconds: a client draws the others its interpolation delay (`interpolation_ms`, which grows
/// with the jitter of its link, `interpolation_secs`) and half its round trip behind the server,
/// and its click takes the other half to come, then waits in the queue of its inputs for its
/// tick (`INPUT_BUFFER_SECS`); with the jitter's margin, between `MIN_REWIND_SECS` and
/// `MAX_REWIND_SECS` (`docs/rfcs/netcode-v2.md`, §4). A client whose round trip is not known
/// (a bot, a server without a network) gets the most.
pub fn rewind_cap_secs(rtt_secs: Option<f64>, interpolation_ms: u8) -> f64 {
    rtt_secs
        .filter(|rtt| rtt.is_finite() && *rtt >= 0.0)
        .map_or(MAX_REWIND_SECS, |rtt| {
            (rtt + interpolation_secs(interpolation_ms) + INPUT_BUFFER_SECS + REWIND_MARGIN_SECS)
                .clamp(MIN_REWIND_SECS, MAX_REWIND_SECS)
        })
}

/// `rewind_cap_secs`, in real-time ticks.
pub fn rewind_cap_ticks(rtt_secs: Option<f64>, interpolation_ms: u8) -> f64 {
    rewind_cap_secs(rtt_secs, interpolation_ms) * shared::REALTIME_TICKS_PER_SECOND as f64
}

/// How far a shot of a client of round trip `rtt_secs` is flown ahead at its start, in seconds:
/// its one-way delay, the time its shot took to reach the server, at most
/// `MAX_FAST_FORWARD_SECS`, so that it is where its shooter saw it leave; none for a client whose
/// round trip is not known (a bot, which has no delay).
pub fn fast_forward_secs(rtt_secs: Option<f64>) -> f64 {
    rtt_secs
        .filter(|rtt| rtt.is_finite() && *rtt >= 0.0)
        .map_or(0.0, |rtt| (rtt / 2.0).min(MAX_FAST_FORWARD_SECS))
}

/// How fast a body may go before a move between two ticks is a teleport, which the clients
/// draw at once (`player::interpolation::TELEPORT_SPEED`), in blocks per real-time tick: 100
/// blocks/s.
const TELEPORT_PER_TICK: f32 = 100.0 / shared::REALTIME_TICKS_PER_SECOND as f32;
/// The real-time ticks between two states that the teleport speed counts at most, as the
/// clients do: 200 ms.
const TELEPORT_GAP_TICKS: u64 = 12;

/// What the history keeps the boxes of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Body {
    /// A player, a bot's included, at every real-time tick.
    Player(PlayerId),
    /// A mob awake but a projectile, at every tick of the world, when mobs move.
    Mob(MobId),
}

/// The box of a body at the end of a tick: its middle and its half size, and the count of its
/// teleports (`Player::teleport_epoch`, a mob's `passes` through a portal).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    tick: u64,
    centre: Vec3,
    half: Vec3,
    epoch: u32,
}

impl Sample {
    fn of_player(tick: u64, player: &Player) -> Self {
        Self {
            tick,
            centre: player.position,
            half: player.half_size(),
            epoch: u32::from(player.teleport_epoch),
        }
    }

    fn of_mob(tick: u64, mob: &ServerMob) -> Self {
        Self {
            tick,
            centre: mob.position,
            half: mob_half(mob),
            epoch: mob.passes,
        }
    }

    /// Whether going from `self` to `to` is a teleport: the body counted one, or went too fast
    /// for a move, as a client tells it.
    fn teleports_to(&self, to: &Sample) -> bool {
        let ticks = to
            .tick
            .saturating_sub(self.tick)
            .clamp(1, TELEPORT_GAP_TICKS);
        self.epoch != to.epoch || self.centre.distance(to.centre) > TELEPORT_PER_TICK * ticks as f32
    }
}

/// The half size of the box of `mob`, as its blows and the arrows meet it.
pub fn mob_half(mob: &ServerMob) -> Vec3 {
    Vec3::new(mob.width, mob.height, mob.depth) / 2.0
}

/// How a shooter saw the world when it shot (`WorldHistory::view_of`): the time it drew the
/// others at (`action_remote_tick` of its last input), the cap of the rewind of its client, and
/// how far its shots are flown ahead (`fast_forward_secs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShooterView {
    pub seen: Option<f64>,
    pub cap_ticks: f64,
    pub lead_secs: f64,
}

/// The boxes of the players at the end of the last `HISTORY_TICKS` real-time ticks, and of the
/// mobs awake at the ticks of the world among them, oldest first; and how each player last saw
/// the world. Not saved.
#[derive(Default, Debug)]
pub struct WorldHistory {
    /// The tick last recorded: the inputs read now are of the tick after it.
    last: Option<u64>,
    boxes: HashMap<Body, VecDeque<Sample>>,
    views: HashMap<PlayerId, ShooterView>,
    /// The players of the last record (`record`), kept to be filled again on the next.
    here: HashSet<PlayerId>,
    /// How many players have boxes kept: more than were recorded last, and one is gone.
    players_kept: usize,
    /// The largest half size of a mob's box ever kept, its length (`widest_mob`).
    widest_mob: f32,
}

impl WorldHistory {
    /// The present: the real-time tick after the last recorded, whose inputs are being read.
    /// None before the first record.
    pub fn now(&self) -> Option<u64> {
        self.last.map(|last| last + 1)
    }

    /// Keeps the box of each of `players` at the end of the tick `tick`, and forgets those gone.
    pub fn record<'a>(&mut self, tick: u64, players: impl IntoIterator<Item = &'a Player>) {
        self.last = Some(tick);
        self.here.clear();
        for player in players {
            self.here.insert(player.id);
            let body = Body::Player(player.id);
            if !self.boxes.contains_key(&body) {
                self.players_kept += 1;
            }
            push(
                self.boxes.entry(body).or_default(),
                Sample::of_player(tick, player),
            );
        }
        // The boxes of the thousands of mobs are walked, 60 times a second, only when a player
        // is gone
        let here = &self.here;
        if self.players_kept > here.len() {
            self.boxes.retain(|body, _| match body {
                Body::Player(id) => here.contains(id),
                Body::Mob(_) => true,
            });
            self.players_kept = here.len();
        }
        self.views.retain(|id, _| here.contains(id));
    }

    /// Keeps the box of each of `awake` (mobs that move, the projectiles left out) at the end
    /// of the tick `tick`, and forgets those no longer in `mobs`. A mob asleep keeps the boxes it
    /// had: it stays where it last was.
    pub fn record_mobs<'a>(
        &mut self,
        tick: u64,
        awake: impl IntoIterator<Item = (MobId, &'a ServerMob)>,
        mobs: &HashMap<MobId, ServerMob>,
    ) {
        for (id, mob) in awake {
            if mob.kind.is_projectile() {
                continue;
            }
            let sample = Sample::of_mob(tick, mob);
            self.widest_mob = self.widest_mob.max(sample.half.length());
            push(self.boxes.entry(Body::Mob(id)).or_default(), sample);
        }
        self.boxes.retain(|body, _| match body {
            Body::Player(_) => true,
            Body::Mob(id) => mobs.contains_key(id),
        });
    }

    /// Remembers how `player` saw the world in its input of this tick, which its shots are
    /// flown from (`view_of`).
    pub fn note_view(&mut self, player: PlayerId, view: ShooterView) {
        self.views.insert(player, view);
    }

    /// How `player` saw the world in its last input (`note_view`); at present, flown ahead by
    /// nothing, for one whose view is not known.
    pub fn view_of(&self, player: PlayerId) -> ShooterView {
        self.views.get(&player).copied().unwrap_or(ShooterView {
            seen: None,
            cap_ticks: 0.0,
            lead_secs: 0.0,
        })
    }

    /// The box of `player` as a client that drew the others at the tick `seen` saw it: between
    /// the boxes of the ticks around `seen`, taken no further back than `cap_ticks`
    /// (`rewind_cap_ticks`), nor after the present. A teleport is seen at once, as the clients
    /// draw it: nothing before it is judged. The present box without `seen`, or without a box
    /// kept.
    pub fn seen_box(&self, player: &Player, seen: Option<f64>, cap_ticks: f64) -> Aabb3d {
        let present = Sample::of_player(0, player);
        self.seen(Body::Player(player.id), present, seen, cap_ticks)
    }

    /// The box of the mob `id`, `mob`, as a client that drew it at the tick `seen` saw it, as
    /// `seen_box`: across a portal it went through (`ServerMob::passes`), at once.
    pub fn seen_mob_box(
        &self,
        id: MobId,
        mob: &ServerMob,
        seen: Option<f64>,
        cap_ticks: f64,
    ) -> Aabb3d {
        self.seen(Body::Mob(id), Sample::of_mob(0, mob), seen, cap_ticks)
    }

    /// The length of the largest half size a box of a mob kept ever had: a box judged in the
    /// past (`seen_mob_box`) is no larger than this, or than the present box of its mob.
    pub fn widest_mob(&self) -> f32 {
        self.widest_mob
    }

    fn seen(&self, body: Body, present: Sample, seen: Option<f64>, cap_ticks: f64) -> Aabb3d {
        let present_box = Aabb3d::new(present.centre, present.half);
        let (Some(last), Some(seen), Some(kept)) = (
            self.last,
            seen.filter(|seen| seen.is_finite()),
            self.boxes.get(&body),
        ) else {
            return present_box;
        };
        let now = last + 1;
        let at = seen.clamp(now as f64 - cap_ticks.max(0.0), now as f64);
        let present = Sample {
            tick: now,
            ..present
        };
        // The first box after `at`, with the one before it, among those since the last teleport:
        // what came before it is not drawn. Walked in place, 60 times a second for each mob a
        // blow may meet
        let mut after: Option<(Option<Sample>, Sample)> = None;
        let mut previous: Option<Sample> = None;
        let samples = kept.iter().copied().filter(|s| s.tick < now);
        for sample in samples.chain(std::iter::once(present)) {
            let before = previous.filter(|previous| !previous.teleports_to(&sample));
            if previous.is_some() && before.is_none() {
                after = None;
            }
            if after.is_none() && sample.tick as f64 > at {
                after = Some((before, sample));
            }
            previous = Some(sample);
        }
        let sample = match after {
            None => present,
            Some((None, first)) => first,
            Some((Some(from), to)) => {
                let t = ((at - from.tick as f64) / (to.tick - from.tick) as f64) as f32;
                Sample {
                    tick: from.tick,
                    centre: from.centre.lerp(to.centre, t),
                    half: from.half.lerp(to.half, t),
                    epoch: to.epoch,
                }
            }
        };
        Aabb3d::new(sample.centre, sample.half)
    }
}

/// How far, at most, the middle of the box of a body judged up to `cap_ticks` back
/// (`WorldHistory::seen_box`, `seen_mob_box`) lies from its middle now, in blocks: between two
/// boxes kept, a body goes no farther than a teleport would (`Sample::teleports_to`), which is
/// not judged across. One tick of that for each tick after the time seen, and
/// `TELEPORT_GAP_TICKS` for the move between the two boxes around it.
pub fn max_drift(cap_ticks: f64) -> f32 {
    TELEPORT_PER_TICK * (cap_ticks.max(0.0) as f32 + TELEPORT_GAP_TICKS as f32)
}

/// Adds `sample` to the boxes of a body, and forgets those older than `HISTORY_TICKS`.
fn push(samples: &mut VecDeque<Sample>, sample: Sample) {
    let oldest = sample.tick.saturating_sub(HISTORY_TICKS as u64);
    samples.push_back(sample);
    while samples
        .front()
        .is_some_and(|first| first.tick <= oldest && samples.len() > 1)
    {
        samples.pop_front();
    }
}

/// The round trip of each client, in seconds, as renet measures it (`record_round_trips_system`),
/// which the cap of the rewind of its blows follows (`rewind_cap_ticks`). None for a bot, nor
/// for a client renet has not measured yet.
#[derive(Resource, Default, Debug)]
pub struct RoundTrips(pub HashMap<PlayerId, f64>);

impl RoundTrips {
    pub fn of(&self, id: PlayerId) -> Option<f64> {
        self.0.get(&id).copied().filter(|&rtt| rtt > 0.0)
    }
}

/// Keeps the round trip of each player's client renet measured, before its inputs are read.
/// One without a connection (a bot) keeps none, or the one it was given.
pub fn record_round_trips_system(
    server: Res<RenetServer>,
    world_map: Res<ServerWorldMap>,
    mut trips: ResMut<RoundTrips>,
) {
    trips.0.retain(|id, _| world_map.players.contains_key(id));
    for &id in world_map.players.keys() {
        if let Ok(info) = server.network_info(id) {
            trips.0.insert(id, info.rtt);
        }
    }
}

/// Keeps the box of every player at the end of the real-time tick, as it is sent to the clients,
/// and of every mob awake at a tick of the world, when they move.
pub fn record_boxes_system(mut world_map: ResMut<ServerWorldMap>, tick: Option<Res<RealtimeTick>>) {
    let map = &mut *world_map;
    let world_tick = tick.as_deref().is_none_or(|tick| tick.is_world_tick());
    let tick = tick.map_or(0, |tick| tick.0);
    map.history.record(tick, map.players.values());
    if world_tick {
        map.history
            .record_mobs(tick, map.awake_mobs.iter(&map.mobs), &map.mobs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::bounding::BoundingVolume;

    const HALF: Vec3 = Vec3::new(0.4, 0.9, 0.4);

    /// A player whose middle is at `x` along the x axis.
    fn at(x: f32) -> Player {
        Player::new(
            1,
            "target".into(),
            Vec3::new(x, 0.0, 0.0),
            Transform::default(),
        )
    }

    /// The boxes of a player at the end of the ticks 10, 11, 12... at each of `xs`.
    fn history(xs: &[f32]) -> WorldHistory {
        let mut history = WorldHistory::default();
        for (i, &x) in xs.iter().enumerate() {
            history.record(10 + i as u64, [&at(x)]);
        }
        history
    }

    /// The cap of a client whose round trip is not known: 15 real-time ticks.
    fn cap() -> f64 {
        rewind_cap_ticks(None, 0)
    }

    fn seen_x(history: &WorldHistory, present: f32, seen: Option<f64>) -> f32 {
        let seen = history.seen_box(&at(present), seen, cap());
        assert!(Vec3::from(seen.half_size()).abs_diff_eq(HALF, 1e-5));
        seen.center().x
    }

    #[test]
    fn the_cap_is_the_round_trip_and_the_interpolation_delay_within_its_bounds() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // 33 ms of interpolation and 33 ms in the queue of the inputs (two real-time ticks each),
        // and 30 ms of jitter over the round trip
        let delay = 2.0 / 60.0 + 2.0 / 60.0;
        assert!(close(rewind_cap_secs(Some(0.1), 0), 0.1 + delay + 0.03));
        assert!(close(rewind_cap_secs(Some(0.15), 0), 0.15 + delay + 0.03));
        // At most 250 ms, which a round trip not known gets
        assert!(close(rewind_cap_secs(Some(0.2), 0), 0.25));
        assert!(close(rewind_cap_secs(Some(2.0), 0), 0.25));
        assert!(close(rewind_cap_secs(None, 0), 0.25));
        assert!(close(rewind_cap_secs(Some(f64::NAN), 0), 0.25));
        assert!(close(rewind_cap_ticks(None, 0), 15.0));
        // A blow of a close client is judged at least 100 ms back
        assert!(close(rewind_cap_secs(Some(0.0), 0), MIN_REWIND_SECS));
        assert!(close(rewind_cap_secs(Some(0.05), 0), 0.05 + delay + 0.03));
    }

    #[test]
    fn the_cap_counts_the_interpolation_delay_the_client_told_within_its_bounds() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let queue = 2.0 / 60.0;
        // A client whose jitter drew the others 80 ms behind
        assert!(close(
            rewind_cap_secs(Some(0.05), 80),
            0.05 + 0.08 + queue + 0.03
        ));
        // Under the least delay, two ticks; over the most, 120 ms
        assert!(close(interpolation_secs(5), 2.0 / 60.0));
        assert!(close(interpolation_secs(250), 0.12));
        assert!(close(
            rewind_cap_secs(Some(0.02), 250),
            0.02 + 0.12 + queue + 0.03
        ));
        // Still at most 250 ms
        assert!(close(rewind_cap_secs(Some(0.15), 120), 0.25));
    }

    #[test]
    fn a_blow_is_judged_on_the_box_between_the_two_ticks_around_the_time_seen() {
        // Ticks 10 to 13 recorded; the present is tick 14
        let history = history(&[0.0, 1.0, 2.0, 3.0]);
        assert!((seen_x(&history, 4.0, Some(11.0)) - 1.0).abs() < 1e-5);
        assert!((seen_x(&history, 4.0, Some(11.25)) - 1.25).abs() < 1e-5);
        assert!((seen_x(&history, 4.0, Some(13.5)) - 3.5).abs() < 1e-5);
        // Between the last tick kept and the present box
        assert!((seen_x(&history, 4.5, Some(13.5)) - 3.75).abs() < 1e-5);
    }

    #[test]
    fn a_claim_too_old_is_taken_at_the_limit_and_one_ahead_at_the_present() {
        let xs: Vec<f32> = (0..20).map(|i| i as f32).collect();
        // Ticks 10 to 29 recorded; the present, tick 30, at x = 20
        let history = history(&xs);
        let limit = 20.0 - cap() as f32;
        assert!((seen_x(&history, 20.0, Some(2.0)) - limit).abs() < 1e-5);
        // A claim within the limit is taken as it is
        let within = 30.0 - cap() + 0.5;
        assert!((seen_x(&history, 20.0, Some(within)) - (limit + 0.5)).abs() < 1e-5);
        assert_eq!(seen_x(&history, 20.0, Some(35.0)), 20.0);
        // No time seen, or none that is a number: the present
        assert_eq!(seen_x(&history, 20.0, None), 20.0);
        assert_eq!(seen_x(&history, 20.0, Some(f64::NAN)), 20.0);
    }

    #[test]
    fn only_the_last_ticks_are_kept_and_the_players_gone_forgotten() {
        let xs: Vec<f32> = (0..50).map(|i| i as f32 * 0.03).collect();
        let mut history = history(&xs);
        assert_eq!(history.boxes[&Body::Player(1)].len(), HISTORY_TICKS);
        assert_eq!(
            history.boxes[&Body::Player(1)][0].tick,
            10 + 50 - HISTORY_TICKS as u64
        );
        history.record(60, []);
        assert!(history.boxes.is_empty());
        // A player with no box kept is judged at present
        assert_eq!(seen_x(&history, 7.0, Some(59.0)), 7.0);
    }

    #[test]
    fn a_teleport_is_seen_at_once_as_the_clients_draw_it() {
        // At x = 0, then sent 300 blocks away at tick 12
        let teleported = history(&[0.0, 0.0, 300.0, 300.0]);
        assert_eq!(seen_x(&teleported, 300.0, Some(11.0)), 300.0);
        assert_eq!(seen_x(&teleported, 300.0, Some(12.5)), 300.0);
        // The fastest fall is no teleport
        let fall = shared::players::constants::TERMINAL_VELOCITY / 60.0;
        let falling = history(&[0.0, fall]);
        assert!((seen_x(&falling, 2.0 * fall, Some(10.5)) - fall * 0.5).abs() < 1e-4);
    }

    #[test]
    fn no_blow_goes_back_across_a_teleport_the_player_counted_however_short() {
        // A pearl two blocks away at tick 12: slower than a fall, but counted
        let mut history = WorldHistory::default();
        let mut player = at(0.0);
        for tick in 10..12 {
            history.record(tick, [&player]);
        }
        player.teleport(Vec3::new(2.0, 0.0, 0.0), Default::default());
        for tick in 12..14 {
            history.record(tick, [&player]);
        }
        let seen = |seen: f64| history.seen_box(&player, Some(seen), cap()).center().x;
        assert_eq!(seen(11.0), 2.0);
        assert_eq!(seen(11.5), 2.0);
        assert_eq!(seen(13.0), 2.0);
    }

    /// A cow whose middle is at `x` along the x axis.
    fn cow_at(x: f32) -> ServerMob {
        ServerMob::new(shared::world::MobKind::Cow, Vec3::new(x, 0.0, 0.0))
    }

    #[test]
    fn a_mob_is_judged_between_the_ticks_of_the_world_around_the_time_seen() {
        // A cow at x = 0, 3, 6 at the world ticks 9, 12, 15, as a client drew it; the present is
        // tick 17, the cow at 6 since tick 15
        let mut history = WorldHistory::default();
        let mut mobs = HashMap::new();
        for (tick, x) in [(9, 0.0), (12, 3.0), (15, 6.0)] {
            mobs.insert(7, cow_at(x));
            history.record_mobs(tick, mobs.iter().map(|(&id, mob)| (id, mob)), &mobs);
        }
        history.record(16, []);
        let seen = |at: f64| {
            history
                .seen_mob_box(7, &mobs[&7], Some(at), cap())
                .center()
                .x
        };
        assert!((seen(12.0) - 3.0).abs() < 1e-5);
        // between two ticks of the world, a sub-tick of a click in
        assert!((seen(10.5) - 1.5).abs() < 1e-5);
        assert!((seen(13.0 + 128.0 / 256.0) - 4.5).abs() < 1e-5);
        assert!((seen(16.0) - 6.0).abs() < 1e-5);
        // no time seen: the present
        let present = history.seen_mob_box(7, &mobs[&7], None, cap());
        assert_eq!(present.center().x, 6.0);
        assert!(Vec3::from(present.half_size()).abs_diff_eq(mob_half(&mobs[&7]), 1e-6));
    }

    #[test]
    fn a_mob_through_a_portal_is_seen_there_at_once_and_one_gone_forgotten() {
        let mut history = WorldHistory::default();
        let mut mobs = HashMap::new();
        mobs.insert(7, cow_at(0.0));
        history.record_mobs(9, mobs.iter().map(|(&id, mob)| (id, mob)), &mobs);
        let mut through = cow_at(1.0);
        through.passes = 1;
        mobs.insert(7, through);
        history.record_mobs(12, mobs.iter().map(|(&id, mob)| (id, mob)), &mobs);
        history.record(13, []);
        let seen = history.seen_mob_box(7, &mobs[&7], Some(10.0), cap());
        assert_eq!(seen.center().x, 1.0);
        mobs.clear();
        history.record_mobs(15, std::iter::empty(), &mobs);
        assert!(history.boxes.is_empty());
    }

    #[test]
    fn a_shot_is_flown_ahead_by_the_one_way_delay_of_its_client_at_most_120_ms() {
        assert_eq!(fast_forward_secs(None), 0.0);
        assert!((fast_forward_secs(Some(0.1)) - 0.05).abs() < 1e-12);
        assert!((fast_forward_secs(Some(0.15)) - 0.075).abs() < 1e-12);
        assert_eq!(fast_forward_secs(Some(1.0)), MAX_FAST_FORWARD_SECS);
        assert_eq!(fast_forward_secs(Some(f64::NAN)), 0.0);
        // A view noted is kept while its player is, and none is flown ahead
        let mut history = WorldHistory::default();
        let view = ShooterView {
            seen: Some(20.5),
            cap_ticks: 9.0,
            lead_secs: 0.05,
        };
        history.note_view(1, view);
        history.record(20, [&at(0.0)]);
        assert_eq!(history.view_of(1), view);
        assert_eq!(history.view_of(2).lead_secs, 0.0);
        history.record(21, []);
        assert_eq!(history.view_of(1).seen, None);
    }
}
