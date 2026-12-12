//! The other players, the mobs, the projectiles and the dropped items drawn a little in the
//! past, on one timeline, between the states the server sent of the ticks around that moment,
//! so that they slide and turn smoothly at any frame rate rather than jumping from one update to
//! the next.
//!
//! The server stamps its snapshots with its real-time tick (`RealtimeTick`): those of the players
//! in view (`PlayerSnapshot::tick`), of the nearest at each tick, of the farther ones less often,
//! of one that does not move now and then; the motions of the mobs and of the dropped items at
//! the world rate, of the projectiles at each tick. A clock locked onto their arrivals
//! (`RemoteClock`, a second-order loop that follows both their phase and the rate of the server)
//! estimates the latest tick sent; the time drawn (`RemoteClock::render_tick`) is the
//! interpolation delay behind it: two ticks on a clean network, more as the jitter of the
//! arrivals grows (`RemoteClock::interpolation_delay_secs`), so that a late update still finds a
//! state after the time drawn. Each entity keeps its last states (`Track`) and is placed between
//! the two around the time drawn. One that went through a teleport or a portal (a new
//! `teleport_epoch`, more `passes`) is drawn there at once. Past the last state, a player goes on
//! with its last velocity for at most `MAX_EXTRAPOLATION_TICKS`, then waits where it is; the
//! others wait at their last state.
//!
//! Only what is drawn follows: `Player::position` and its orientation stay the server's latest,
//! for what the game checks against them; the pose of a player (what it does, its gravity, its
//! footwork, what its hands do: `RemotePose`) is set to that of the time drawn, so that its
//! model, its stance, its blows and its steps are those of the body drawn. The local player is
//! not concerned.

use std::collections::VecDeque;

use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::messages::RemotePose;
use shared::players::Player;
use shared::{
    MAX_INTERPOLATION_DELAY_SECS, MIN_INTERPOLATION_DELAY_SECS, REALTIME_TICKS_PER_SECOND,
};

use super::CurrentPlayerMarker;
use crate::mob::{Mob, MobEntities};

/// The seconds of a real-time tick of the server, which its snapshots are of
/// (`PlayerSnapshot::tick`).
#[cfg(test)]
pub const TICK_SECS: f64 = 1.0 / REALTIME_TICKS_PER_SECOND as f64;
/// How far an entity may move between two of its states without having gone there at once: a jump
/// its teleport epoch or its passes did not tell of, as into another frame of the solar system
/// (`shared::world::solar`).
pub const SNAP_DISTANCE: f32 = 64.0;
/// How many ticks a player goes on with its last velocity when no newer state came: 50 ms.
pub const MAX_EXTRAPOLATION_TICKS: f64 = 3.0;
/// The states kept of an entity at most: about a second of a player.
const MAX_STATES: usize = 64;

/// How fast the phase of the clock follows the arrivals, per second (the proportional gain of
/// its loop): it settles within a third of a second.
const PHASE_GAIN: f64 = 3.0;
/// How fast its rate follows them, per second squared (the integral gain): critically damped
/// with `PHASE_GAIN`. A server that runs at 58 ticks a second is followed at 58.
const RATE_GAIN: f64 = PHASE_GAIN * PHASE_GAIN / 4.0;
/// The most the phase moves at one update, in ticks: the time drawn never steps back by more,
/// which is less than one frame moves it on up to 600 frames a second. A larger error is slewed
/// over several updates: the time drawn slows by a tenth at most.
const MAX_PHASE_STEP: f64 = 0.1;
/// The most of an error the rate learns from at one update, in ticks: a sudden change of the
/// network's delay is a phase to slew, not a rate.
const MAX_RATE_ERROR: f64 = 2.0;
/// The rates the clock runs at, against the nominal one: a server that lags, or catches up.
const MIN_RATE: f64 = 0.8 * REALTIME_TICKS_PER_SECOND as f64;
const MAX_RATE: f64 = 1.2 * REALTIME_TICKS_PER_SECOND as f64;
/// The gain of the mean deviation of the spacing of the arrivals, the jitter (RFC 3550).
const JITTER_GAIN: f64 = 1.0 / 16.0;
/// How many times the jitter the delay adds to its least.
const JITTER_MARGIN: f64 = 2.5;
/// The jitter that reading the packets once a frame makes by itself, in seconds, which the delay
/// need not cover: the time drawn is read at the same frames, so that a packet seen late by a
/// part of a frame is not late for it. A third of a frame at 60 frames a second.
const JITTER_FLOOR: f64 = 0.0055;
/// How fast the delay grows toward what the jitter asks, and shrinks back, in seconds per
/// second, as the time passes, not by steps at the updates: it widens within a second when the
/// network shakes, and relaxes over several.
const DELAY_RISE: f64 = 0.05;
const DELAY_FALL: f64 = 0.01;
/// The longest gap between two updates the loop integrates over: past it, the error is a phase.
const MAX_UPDATE_GAP: f64 = 0.25;
/// An update this far from the estimate resets it: the server stalled, or restarted.
const CLOCK_RESET_SECS: f64 = 1.0;

/// A state of an entity on the timeline: what the server sent of it for its tick `tick`.
pub trait Timed: Copy {
    fn tick(&self) -> u64;
    fn position(&self) -> Vec3;
    fn rotation(&self) -> Quat;
    /// Whether the entity jumped from `before` to this state (a teleport, a portal): it is
    /// drawn here at once rather than slid across.
    fn jumped_from(&self, before: &Self) -> bool;
}

/// Where an entity is and how it is turned at the time drawn, and the state at or before it
/// (the first one when the time drawn is before them all): what it does then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampled<P> {
    pub position: Vec3,
    pub rotation: Quat,
    pub state: P,
}

/// The last states of an entity, oldest first: those of the ticks around the time drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Track<P> {
    states: VecDeque<P>,
}

impl<P> Default for Track<P> {
    fn default() -> Self {
        Self {
            states: VecDeque::new(),
        }
    }
}

impl<P: Timed> Track<P> {
    /// Takes `state`, unless it is not newer than the last one taken: an update that came late,
    /// or twice, is dropped. A jump (`Timed::jumped_from`) forgets the states before it, so that
    /// the entity is drawn there at once instead of sliding across. Gives whether it was taken.
    pub fn push(&mut self, state: P) -> bool {
        if let Some(last) = self.states.back() {
            if state.tick() <= last.tick() {
                return false;
            }
            if state.jumped_from(last) {
                self.states.clear();
            }
        }
        self.states.push_back(state);
        while self.states.len() > MAX_STATES {
            self.states.pop_front();
        }
        true
    }

    /// The newest state taken.
    pub fn newest(&self) -> Option<&P> {
        self.states.back()
    }

    /// Whether `forget_before` would forget a state.
    pub fn has_past(&self, render_tick: f64) -> bool {
        self.states.len() > 2 && self.states[1].tick() as f64 <= render_tick
    }

    /// Forgets the states no longer needed to draw the time `render_tick` or a later one: those
    /// before the last two at or before it.
    pub fn forget_before(&mut self, render_tick: f64) {
        while self.has_past(render_tick) {
            self.states.pop_front();
        }
    }

    /// Where the entity is at the time `render_tick` (in ticks of the server): between the two
    /// states around it, at the first state when it is before them all, and past the last, on
    /// with the last velocity for `extrapolation` ticks at most. Before a state farther than
    /// `SNAP_DISTANCE` it goes on so too, and is there on its tick. None without a state.
    pub fn sample(&self, render_tick: f64, extrapolation: f64) -> Option<Sampled<P>> {
        let first = *self.states.front()?;
        let at = |state: P| Sampled {
            position: state.position(),
            rotation: state.rotation(),
            state,
        };
        if render_tick <= first.tick() as f64 {
            return Some(at(first));
        }
        let far = |a: &P, b: &P| a.position().distance(b.position()) > SNAP_DISTANCE;
        let after = self
            .states
            .iter()
            .position(|state| state.tick() as f64 > render_tick);
        let last = after.unwrap_or(self.states.len()) - 1;
        let from = self.states[last];
        let Some(to) = after.map(|i| self.states[i]).filter(|to| !far(&from, to)) else {
            let before = last.checked_sub(1).map(|i| self.states[i]);
            let before = before.filter(|before| extrapolation > 0.0 && !far(before, &from));
            let Some(before) = before else {
                return Some(at(from));
            };
            let velocity =
                (from.position() - before.position()) / (from.tick() - before.tick()).max(1) as f32;
            let ahead = (render_tick - from.tick() as f64).min(extrapolation);
            return Some(Sampled {
                position: from.position() + velocity * ahead as f32,
                ..at(from)
            });
        };
        let t = ((render_tick - from.tick() as f64) / (to.tick() - from.tick()) as f64) as f32;
        Some(Sampled {
            position: from.position().lerp(to.position(), t),
            rotation: from.rotation().slerp(to.rotation(), t),
            state: from,
        })
    }
}

/// Where the server said a mob, a projectile or a dropped item is, how it is turned, and how
/// many portals it went through (`ServerMob::passes`, `DroppedItemState::passes`), on its tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub tick: u64,
    pub position: Vec3,
    pub rotation: Quat,
    pub passes: u32,
}

impl Timed for Placement {
    fn tick(&self) -> u64 {
        self.tick
    }
    fn position(&self) -> Vec3 {
        self.position
    }
    fn rotation(&self) -> Quat {
        self.rotation
    }
    fn jumped_from(&self, before: &Self) -> bool {
        self.passes != before.passes
    }
}

/// Where an entity of `track` is drawn at the time `render_tick`, waiting at its last state past
/// it; at its newest state before the first update of the clock. None without a state.
pub fn placed(track: &Track<Placement>, render_tick: Option<f64>) -> Option<(Vec3, Quat)> {
    let sampled = match render_tick {
        Some(render_tick) => track.sample(render_tick, 0.0)?,
        None => {
            let newest = *track.newest()?;
            Sampled {
                position: newest.position,
                rotation: newest.rotation,
                state: newest,
            }
        }
    };
    Some((sampled.position, sampled.rotation))
}

/// The state of a remote player the server sent for its tick `tick`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub position: Vec3,
    pub orientation: Quat,
    /// How many times it was teleported (`PlayerMotion::teleport_epoch`): a new one is drawn
    /// there at once.
    pub epoch: u16,
    /// Its pose: what it does, its gravity, its footwork, what its hands do.
    pub pose: RemotePose,
}

impl Snapshot {
    /// A player at `position`, turned by `orientation`, in `gravity`, doing nothing, at `tick`.
    #[cfg(test)]
    pub fn at(tick: u64, position: Vec3, orientation: Quat, gravity: Gravity) -> Self {
        Self {
            tick,
            position,
            orientation,
            epoch: 0,
            pose: RemotePose {
                gravity,
                ..Default::default()
            },
        }
    }
}

impl Timed for Snapshot {
    fn tick(&self) -> u64 {
        self.tick
    }
    fn position(&self) -> Vec3 {
        self.position
    }
    fn rotation(&self) -> Quat {
        self.orientation
    }
    fn jumped_from(&self, before: &Self) -> bool {
        self.epoch != before.epoch
    }
}

/// Where a remote player is drawn and how it looks, at the time drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub position: Vec3,
    pub orientation: Quat,
    /// The gravity of the state at or before the time drawn.
    pub gravity: Gravity,
    /// The pose of the state at or before the time drawn.
    pub pose: RemotePose,
}

/// The last states of a remote player, oldest first, and where it is drawn.
#[derive(Component, Default, Debug)]
pub struct RemoteMotion {
    track: Track<Snapshot>,
    shown: Option<Shown>,
}

impl RemoteMotion {
    /// Takes the state `snapshot` (`Track::push`): a new teleport epoch is drawn at once. Gives
    /// whether it was taken.
    pub fn push(&mut self, snapshot: Snapshot) -> bool {
        self.track.push(snapshot)
    }

    /// The last state taken.
    #[cfg(test)]
    pub fn newest(&self) -> Option<&Snapshot> {
        self.track.newest()
    }

    /// Forgets the states no longer needed to draw the time `render_tick` or a later one.
    pub fn forget_before(&mut self, render_tick: f64) {
        self.track.forget_before(render_tick);
    }

    /// Where the player is at the time `render_tick`, and its pose then: past its last state, it
    /// goes on with its last velocity for `MAX_EXTRAPOLATION_TICKS` at most. None without a
    /// state.
    pub fn sample(&self, render_tick: f64) -> Option<Shown> {
        let sampled = self.track.sample(render_tick, MAX_EXTRAPOLATION_TICKS)?;
        Some(Shown {
            position: sampled.position,
            orientation: sampled.rotation,
            gravity: sampled.state.pose.gravity,
            pose: sampled.state.pose,
        })
    }

    /// Where the player is drawn this frame, once `interpolate_remote_players` has placed it.
    pub fn shown(&self) -> Option<Shown> {
        self.shown
    }
}

/// The lock of the clock onto the arrivals: the tick of the server estimated at the local time
/// `at`, the ticks it runs per second, the jitter of the arrivals, the interpolation delay at
/// `at` and the one it moves toward, and the last update taken.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lock {
    at: f64,
    tick: f64,
    rate: f64,
    jitter: f64,
    delay: f64,
    wanted: f64,
    last_tick: u64,
    last_arrival: f64,
}

impl Lock {
    fn start(now: f64, tick: u64) -> Self {
        Self {
            at: now,
            tick: tick as f64,
            rate: REALTIME_TICKS_PER_SECOND as f64,
            jitter: 0.0,
            delay: MIN_INTERPOLATION_DELAY_SECS,
            wanted: MIN_INTERPOLATION_DELAY_SECS,
            last_tick: tick,
            last_arrival: now,
        }
    }

    /// The tick the server is estimated to have sent last, at the local time `now`.
    fn estimate(&self, now: f64) -> f64 {
        self.tick + self.rate * (now - self.at)
    }

    /// The interpolation delay at the local time `now`, on its way to the one wanted.
    fn delay_at(&self, now: f64) -> f64 {
        let since = (now - self.at).max(0.0);
        if self.wanted > self.delay {
            (self.delay + DELAY_RISE * since).min(self.wanted)
        } else {
            (self.delay - DELAY_FALL * since).max(self.wanted)
        }
    }

    /// The lock once the update of the tick `tick` arrived at the local time `now`: its phase
    /// and its rate pulled toward the arrival, both ways, the jitter of the spacing of the
    /// arrivals measured, and the delay moved toward what it asks.
    fn observed(self, now: f64, tick: u64) -> Self {
        let predicted = self.estimate(now);
        let error = tick as f64 - predicted;
        let delay = self.delay_at(now);
        if (error / self.rate).abs() > CLOCK_RESET_SECS {
            return Self {
                jitter: self.jitter,
                delay,
                wanted: self.wanted,
                ..Self::start(now, tick)
            };
        }
        let gap = (now - self.at).clamp(0.0, MAX_UPDATE_GAP);
        // How much the spacing of the arrivals differs from that of the ticks
        let spacing = (now - self.last_arrival) - (tick - self.last_tick) as f64 / self.rate;
        let jitter =
            self.jitter + (spacing.abs().min(CLOCK_RESET_SECS) - self.jitter) * JITTER_GAIN;
        let step = (PHASE_GAIN * gap * error).clamp(-MAX_PHASE_STEP, MAX_PHASE_STEP);
        let learnt = RATE_GAIN * gap * error.clamp(-MAX_RATE_ERROR, MAX_RATE_ERROR);
        let rate = (self.rate + learnt).clamp(MIN_RATE, MAX_RATE);
        let wanted = (MIN_INTERPOLATION_DELAY_SECS
            + JITTER_MARGIN * (jitter - JITTER_FLOOR).max(0.0))
        .clamp(MIN_INTERPOLATION_DELAY_SECS, MAX_INTERPOLATION_DELAY_SECS);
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

/// The clock of the server as the client sees it, the one timeline the others are drawn on: a
/// loop locked onto the arrivals of the snapshots, which follows them both ways, earlier or
/// later than it expects, and the rate the server runs at, so that a server at 58 ticks a second
/// or a stall does not starve the states drawn; and the interpolation delay, which grows with
/// the jitter of the arrivals (up to 120 ms) and relaxes slowly back to two ticks.
#[derive(Resource, Default, Debug)]
pub struct RemoteClock {
    lock: Option<Lock>,
    /// The lock before the updates of the frame at the local time `frame`: of several updates
    /// read in one frame, only the newest counts, so that a burst after a stall is one arrival.
    before: Option<Lock>,
    frame: f64,
}

impl RemoteClock {
    /// Takes the arrival of an update of the tick `tick` at the local time `now`, in seconds. One
    /// of a tick not newer than the last taken tells nothing more: it is dropped.
    pub fn observe(&mut self, now: f64, tick: u64) {
        let Some(lock) = self.lock else {
            self.lock = Some(Lock::start(now, tick));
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
            None => Lock::start(now, tick),
        });
    }

    /// The time drawn at the local time `now`, in ticks of the server: the interpolation delay
    /// behind the latest tick it is estimated to have sent. None before the first update.
    pub fn render_tick(&self, now: f64) -> Option<f64> {
        let lock = self.lock?;
        Some(lock.estimate(now) - lock.delay_at(now) * lock.rate)
    }

    /// How far behind the server the others are drawn, in seconds: two ticks on a clean network,
    /// up to 120 ms under jitter.
    pub fn interpolation_delay_secs(&self) -> f64 {
        self.lock
            .map_or(MIN_INTERPOLATION_DELAY_SECS, |lock| lock.delay)
    }

    /// The ticks the server is estimated to run per second.
    #[cfg(test)]
    pub fn rate(&self) -> f64 {
        self.lock
            .map_or(REALTIME_TICKS_PER_SECOND as f64, |lock| lock.rate)
    }
}

/// Forgets the clock of the server of a session that ended.
pub fn forget_remote_clock(mut clock: ResMut<RemoteClock>) {
    *clock = RemoteClock::default();
}

/// Places every remote player where it was at the time drawn, between the states of the server
/// around it, and gives it its pose then. What hangs on the player (its model, label, held items,
/// armour, lights) follows its transform; its animation reads `RemoteMotion::shown`. A player
/// carried on a mount (a boat's passenger, a minecart's rider) sits on the mount drawn; one
/// driving its mount has the mount drawn under it: both move as one, on the same timeline.
#[allow(clippy::type_complexity)]
pub fn interpolate_remote_players(
    time: Res<Time<Real>>,
    clock: Res<RemoteClock>,
    mut players: Query<
        (&mut RemoteMotion, &mut Transform, Option<&mut Player>),
        (Without<CurrentPlayerMarker>, Without<Mob>),
    >,
    (entities, mut mounts): (Option<Res<MobEntities>>, Query<&mut Transform, With<Mob>>),
) {
    let Some(render_tick) = clock.render_tick(time.elapsed_secs_f64()) else {
        return;
    };
    for (mut motion, mut transform, player) in &mut players {
        motion.forget_before(render_tick);
        let Some(mut shown) = motion.sample(render_tick) else {
            continue;
        };
        if let Some(mut player) = player {
            if RemotePose::of(&player) != shown.pose {
                shown.pose.apply(&mut player);
            }
        }
        let mount = shown.pose.riding.and_then(|riding| {
            let entity = entities.as_deref()?.get(riding.mob)?;
            Some((riding, entity))
        });
        if let Some((riding, entity)) = mount {
            if let Ok(mut mount) = mounts.get_mut(entity) {
                if riding.is_carried() {
                    shown.position = mount.translation + riding.seat_offset();
                } else {
                    let under = shown.position - riding.seat_offset();
                    if mount.translation != under {
                        mount.translation = under;
                        mount.rotation = Quat::from_rotation_y(riding.heading);
                    }
                }
            }
        }
        motion.shown = Some(shown);
        if transform.translation != shown.position {
            transform.translation = shown.position;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::messages::PoseFlags;

    fn at(tick: u64, x: f32) -> Snapshot {
        Snapshot::at(tick, Vec3::new(x, 0.0, 0.0), Quat::IDENTITY, Gravity::Down)
    }

    fn motion(snapshots: &[Snapshot]) -> RemoteMotion {
        let mut motion = RemoteMotion::default();
        for snapshot in snapshots {
            motion.push(*snapshot);
        }
        motion
    }

    fn x_at(motion: &RemoteMotion, render_tick: f64) -> f32 {
        motion.sample(render_tick).unwrap().position.x
    }

    fn ticks(motion: &RemoteMotion) -> Vec<u64> {
        motion.track.states.iter().map(|s| s.tick).collect()
    }

    #[test]
    fn a_player_is_drawn_between_the_two_states_around_the_time_drawn() {
        let motion = motion(&[at(10, 0.0), at(11, 0.25), at(12, 0.5)]);
        assert!((x_at(&motion, 10.5) - 0.125).abs() < 1e-5);
        assert!((x_at(&motion, 11.0) - 0.25).abs() < 1e-5);
        assert!((x_at(&motion, 11.8) - 0.45).abs() < 1e-5);
    }

    #[test]
    fn its_orientation_turns_smoothly_between_two_states() {
        let mut motion = motion(&[at(1, 0.0), at(2, 0.0)]);
        motion.track.states[1].orientation = Quat::from_rotation_y(1.0);
        let half = motion.sample(1.5).unwrap().orientation;
        assert!(half.angle_between(Quat::from_rotation_y(0.5)) < 1e-4);
    }

    #[test]
    fn its_gravity_is_that_of_the_state_at_or_before_the_time_drawn() {
        let mut motion = motion(&[at(1, 0.0), at(2, 0.0)]);
        motion.track.states[1].pose.gravity = Gravity::East;
        assert_eq!(motion.sample(1.0).unwrap().gravity, Gravity::Down);
        assert_eq!(motion.sample(1.9).unwrap().gravity, Gravity::Down);
        assert_eq!(motion.sample(2.0).unwrap().gravity, Gravity::East);
        assert_eq!(motion.sample(2.5).unwrap().gravity, Gravity::East);
    }

    #[test]
    fn its_pose_is_that_of_the_time_drawn_not_of_the_newest_state() {
        let crouched = |tick, x| Snapshot {
            pose: RemotePose {
                flags: PoseFlags(PoseFlags::SNEAKING | PoseFlags::ON_GROUND),
                ..Default::default()
            },
            ..at(tick, x)
        };
        // It crouched at tick 12 and swung at 13; the time drawn is still at 11.5
        let mut swing = crouched(13, 0.3);
        swing.pose.flags = PoseFlags(swing.pose.flags.0 | PoseFlags::SWINGING);
        let motion = motion(&[at(10, 0.0), at(11, 0.1), crouched(12, 0.2), swing]);
        let shown = motion.sample(11.5).unwrap();
        assert!(
            !shown.pose.flags.has(PoseFlags::SNEAKING),
            "not crouched yet"
        );
        assert!(motion
            .sample(12.2)
            .unwrap()
            .pose
            .flags
            .has(PoseFlags::SNEAKING));
        assert!(!motion
            .sample(12.9)
            .unwrap()
            .pose
            .flags
            .has(PoseFlags::SWINGING));
        assert!(motion
            .sample(13.0)
            .unwrap()
            .pose
            .flags
            .has(PoseFlags::SWINGING));

        // The pose drawn is the one the player is given, for its model and its stance
        let mut player = Player::new(2, "other".into(), Vec3::ZERO, Transform::default());
        shown.pose.apply(&mut player);
        assert!(!player.is_sneaking);
        motion.sample(12.5).unwrap().pose.apply(&mut player);
        assert!(player.is_sneaking && player.on_ground);
    }

    #[test]
    fn a_state_lost_between_two_is_bridged() {
        let motion = motion(&[at(10, 0.0), at(12, 1.0)]);
        assert!((x_at(&motion, 11.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn a_late_or_repeated_update_is_dropped() {
        let mut motion = motion(&[at(10, 0.0), at(12, 1.0)]);
        assert!(!motion.push(at(11, 9.0)));
        assert!(!motion.push(at(12, 9.0)));
        assert_eq!(ticks(&motion), [10, 12]);
        assert!((x_at(&motion, 11.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn a_new_teleport_epoch_is_drawn_at_once_even_through_a_portal_two_blocks_away() {
        let mut motion = motion(&[at(10, 0.0), at(11, 0.2)]);
        // Out of a portal two blocks on: no faster than a sprint, a teleport by its epoch
        let out = Snapshot {
            epoch: 1,
            ..at(12, 2.2)
        };
        assert!(motion.push(out));
        // Even at a time before the teleport, the player is already there, not sliding across
        assert_eq!(x_at(&motion, 10.5), 2.2);
        assert_eq!(x_at(&motion, 11.9), 2.2);
        assert_eq!(x_at(&motion, 12.0), 2.2);
        // The same move with the same epoch is a walk, eased across
        let walk = motion_of_a_walk();
        assert!((x_at(&walk, 11.5) - 1.2).abs() < 1e-5);
    }

    fn motion_of_a_walk() -> RemoteMotion {
        motion(&[at(10, 0.0), at(11, 0.2), at(12, 2.2)])
    }

    #[test]
    fn a_huge_jump_of_the_same_epoch_is_never_slid_across() {
        let mut motion = motion(&[at(10, 0.0), at(11, 0.2)]);
        assert!(motion.push(at(12, 300.0)));
        // it goes on where it was until the tick it is there
        assert!((x_at(&motion, 10.5) - 0.1).abs() < 1e-5);
        assert!((x_at(&motion, 11.5) - 0.3).abs() < 1e-5);
        assert_eq!(x_at(&motion, 12.0), 300.0);
        assert_eq!(x_at(&motion, 12.5), 300.0);
    }

    #[test]
    fn without_newer_states_a_player_goes_on_briefly_then_waits() {
        let motion = motion(&[at(10, 0.0), at(11, 0.25)]);
        assert!((x_at(&motion, 11.5) - 0.375).abs() < 1e-5);
        let capped = 0.25 + 0.25 * MAX_EXTRAPOLATION_TICKS as f32;
        assert!((x_at(&motion, 15.0) - capped).abs() < 1e-5);
        assert!((x_at(&motion, 50.0) - capped).abs() < 1e-5);
    }

    #[test]
    fn a_mob_waits_at_its_last_state_rather_than_overshoot_it() {
        let mut track = Track::default();
        for (tick, x) in [(3, 0.0), (6, 1.0)] {
            track.push(Placement {
                tick,
                position: Vec3::X * x,
                rotation: Quat::IDENTITY,
                passes: 0,
            });
        }
        assert_eq!(placed(&track, Some(4.5)).unwrap().0.x, 0.5);
        assert_eq!(placed(&track, Some(9.0)).unwrap().0.x, 1.0);
        assert_eq!(placed(&track, None).unwrap().0.x, 1.0);
        // Through a portal: drawn on the other side at once
        track.push(Placement {
            tick: 9,
            position: Vec3::new(3.0, 0.0, 2.0),
            rotation: Quat::IDENTITY,
            passes: 1,
        });
        assert_eq!(
            placed(&track, Some(7.0)).unwrap().0,
            Vec3::new(3.0, 0.0, 2.0)
        );
    }

    #[test]
    fn a_single_state_holds_the_player_there() {
        let motion = motion(&[at(10, 3.0)]);
        assert_eq!(x_at(&motion, 5.0), 3.0);
        assert_eq!(x_at(&motion, 20.0), 3.0);
        assert!(RemoteMotion::default().sample(1.0).is_none());
    }

    #[test]
    fn the_states_drawn_are_kept_and_the_older_ones_forgotten() {
        let mut motion = motion(&[at(1, 0.0), at(2, 1.0), at(3, 2.0), at(4, 3.0)]);
        motion.forget_before(3.5);
        assert_eq!(ticks(&motion), [3, 4]);
        motion.forget_before(9.0);
        assert_eq!(ticks(&motion).len(), 2);
    }

    #[test]
    fn the_time_drawn_is_two_ticks_behind_the_server() {
        let mut clock = RemoteClock::default();
        assert!(clock.render_tick(0.0).is_none());
        assert_eq!(clock.interpolation_delay_secs(), 2.0 * TICK_SECS);
        clock.observe(10.0, 100);
        let drawn = clock.render_tick(10.0).unwrap();
        assert!((drawn - 98.0).abs() < 1e-6, "{drawn}");
        // A tick later, a tick further
        let drawn = clock.render_tick(10.0 + TICK_SECS).unwrap();
        assert!((drawn - 99.0).abs() < 1e-6, "{drawn}");
    }

    /// A deterministic jitter in `[0, 1)` for the `i`th packet.
    fn noise(i: u64) -> f64 {
        let x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29) ^ 0xD1B5_4A32_D192_ED03;
        (x.wrapping_mul(0x94D0_49BB_1331_11EB) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A client that reads its packets at each frame of a `fps` screen and draws the time then.
    struct Run {
        clock: RemoteClock,
        /// The packets in flight: when each arrives, and its tick.
        flight: Vec<(f64, u64)>,
        newest: Option<u64>,
        frame: f64,
        fps: f64,
        drawn: Vec<f64>,
        /// The frames whose time drawn was past the newest tick arrived: an empty buffer. And
        /// those that would have been with the least delay, two ticks, whatever the jitter.
        starved: usize,
        starved_at_least: usize,
    }

    impl Run {
        fn new(fps: f64) -> Self {
            Self {
                clock: RemoteClock::default(),
                flight: Vec::new(),
                newest: None,
                frame: 0.0,
                fps,
                drawn: Vec::new(),
                starved: 0,
                starved_at_least: 0,
            }
        }

        /// The server sends `tick` at `sent`, which arrives `delay` seconds later.
        fn send(&mut self, tick: u64, sent: f64, delay: f64) {
            self.flight.push((sent + delay, tick));
        }

        /// The frames until `until`, counting the starved ones from `counted` on.
        fn frames(&mut self, until: f64, counted: f64) {
            while self.frame < until {
                self.frame += 1.0 / self.fps;
                let now = self.frame;
                let mut arrived: Vec<_> = self
                    .flight
                    .iter()
                    .filter(|(at, _)| *at <= now)
                    .copied()
                    .collect();
                arrived.sort_by_key(|(_, tick)| *tick);
                self.flight.retain(|(at, _)| *at > now);
                for (_, tick) in arrived {
                    self.clock.observe(now, tick);
                    self.newest = self.newest.max(Some(tick));
                }
                let Some(drawn) = self.clock.render_tick(now) else {
                    continue;
                };
                let lock = self.clock.lock.unwrap();
                let at_least =
                    drawn + (lock.delay_at(now) - MIN_INTERPOLATION_DELAY_SECS) * lock.rate;
                if let Some(newest) = self.newest.filter(|_| now >= counted) {
                    self.starved += usize::from(drawn > newest as f64);
                    self.starved_at_least += usize::from(at_least > newest as f64);
                }
                self.drawn.push(drawn);
            }
        }
    }

    #[test]
    fn a_server_at_58_ticks_a_second_never_starves_the_states_drawn() {
        let mut run = Run::new(144.0);
        // 50 ms away, at 58 ticks a second for 20 s
        let tps = 58.0;
        for tick in 0..(20.0 * tps) as u64 {
            run.send(1000 + tick, tick as f64 / tps, 0.05);
        }
        run.frames(20.0, 1.0);
        assert_eq!(run.starved, 0);
        assert!((run.clock.rate() - tps).abs() < 0.2, "{}", run.clock.rate());
        // It stays two ticks behind the arrivals: the delay of a clean network
        assert!((run.clock.interpolation_delay_secs() - 2.0 * TICK_SECS).abs() < 1e-3);
        let behind = run.newest.unwrap() as f64 - run.drawn.last().unwrap();
        assert!((1.0..3.5).contains(&behind), "{behind}");
        // The time drawn never steps back
        assert!(run.drawn.windows(2).all(|pair| pair[1] >= pair[0]));
    }

    #[test]
    fn a_stall_of_the_server_steps_the_time_drawn_neither_back_nor_into_a_jump() {
        let mut run = Run::new(144.0);
        // 60 ticks a second, then a stall of 250 ms whose ticks go out at once after it
        for tick in 0..600u64 {
            let sent = tick as f64 * TICK_SECS;
            let sent = if (300..315).contains(&tick) {
                315.0 * TICK_SECS
            } else {
                sent
            };
            run.send(tick, sent, 0.04);
        }
        run.frames(10.0, 0.5);
        assert!(run.drawn.windows(2).all(|pair| pair[1] >= pair[0] - 1e-9));
        // Starved only through the stall itself
        assert!(run.starved < (0.25 * 144.0) as usize, "{}", run.starved);
        let behind = run.newest.unwrap() as f64 - run.drawn.last().unwrap();
        assert!((1.0..3.5).contains(&behind), "{behind}");
    }

    #[test]
    fn the_delay_widens_under_jitter_and_relaxes_back_to_two_ticks() {
        let mut run = Run::new(144.0);
        // 10 s on a network that delays each packet by 20 to 110 ms (30 ms of jitter between two
        // packets, which arrive out of order), then 20 s of a clean one, 20 ms away
        for tick in 0..1800u64 {
            let sent = tick as f64 * TICK_SECS;
            let jitter = if sent < 10.0 { 0.09 * noise(tick) } else { 0.0 };
            run.send(tick, sent, 0.02 + jitter);
        }
        run.frames(10.0, 2.0);
        let widened = run.clock.interpolation_delay_secs();
        assert!(
            widened > 0.06 && widened <= MAX_INTERPOLATION_DELAY_SECS,
            "{widened}"
        );
        // Once it widened, the buffer ran dry at a frame in a hundred at most, against more than
        // one in ten at the least delay
        let frames = 8 * 144;
        assert!(run.starved * 100 < frames, "{}", run.starved);
        assert!(
            run.starved_at_least * 10 > frames,
            "{}",
            run.starved_at_least
        );
        let starved = run.starved;
        run.frames(12.0, 10.0);
        // Two seconds later it is still wide: it relaxes slowly
        assert!(run.clock.interpolation_delay_secs() > widened - 0.025);
        run.frames(30.0, 10.0);
        let relaxed = run.clock.interpolation_delay_secs();
        assert!((relaxed - 2.0 * TICK_SECS).abs() < 2e-3, "{relaxed}");
        assert_eq!(run.starved, starved, "never dry on the clean network");
        assert!(run.drawn.windows(2).all(|pair| pair[1] >= pair[0]));
    }

    #[test]
    fn of_several_updates_in_one_frame_only_the_newest_counts() {
        let mut one = RemoteClock::default();
        let mut burst = RemoteClock::default();
        one.observe(1.0, 60);
        burst.observe(1.0, 60);
        one.observe(1.1, 66);
        for tick in 61..=66 {
            burst.observe(1.1, tick);
        }
        assert_eq!(one.render_tick(1.2), burst.render_tick(1.2));
        // An older or repeated tick tells nothing
        burst.observe(1.2, 64);
        assert_eq!(one.render_tick(1.2), burst.render_tick(1.2));
    }

    #[test]
    fn a_server_that_restarted_resets_the_clock() {
        let mut clock = RemoteClock::default();
        clock.observe(10.0, 100);
        clock.observe(15.0, 101);
        let drawn = clock.render_tick(15.0).unwrap();
        assert!((drawn - 99.0).abs() < 1e-6, "{drawn}");
    }

    #[test]
    fn a_remote_player_is_moved_smoothly_frame_after_frame() {
        let mut app = App::new();
        app.insert_resource(Time::<Real>::default())
            .init_resource::<RemoteClock>()
            .add_systems(Update, interpolate_remote_players);
        let crouched = Snapshot {
            pose: RemotePose {
                flags: PoseFlags(PoseFlags::SNEAKING),
                ..Default::default()
            },
            ..at(100, 2.0)
        };
        let player = app
            .world_mut()
            .spawn((
                motion(&[at(98, 0.0), at(99, 1.0), crouched]),
                Transform::default(),
                Player::new(2, "other".into(), Vec3::ZERO, Transform::default()),
            ))
            .id();
        let local = app
            .world_mut()
            .spawn((
                motion(&[at(98, 0.0), at(99, 1.0)]),
                Transform::from_xyz(7.0, 0.0, 0.0),
                CurrentPlayerMarker {},
            ))
            .id();
        let now = app.world().resource::<Time<Real>>().elapsed_secs_f64();
        // Tick 100 arrived 1.4 ticks ago: the server is at tick 101.4, the time drawn at 99.4
        app.world_mut()
            .resource_mut::<RemoteClock>()
            .observe(now - 1.4 * TICK_SECS, 100);
        // `Time<Real>` is not advanced without the time plugin: the frame is drawn at `now`
        app.update();
        let x = app.world().get::<Transform>(player).unwrap().translation.x;
        assert!((x - 1.4).abs() < 1e-3, "{x}");
        let shown = app.world().get::<RemoteMotion>(player).unwrap().shown();
        assert_eq!(shown.map(|shown| shown.position.x), Some(x));
        // Not crouched yet at the time drawn, whatever the newest state says
        assert!(!app.world().get::<Player>(player).unwrap().is_sneaking);
        // The local player is left to its prediction
        assert_eq!(
            app.world().get::<Transform>(local).unwrap().translation.x,
            7.0
        );
    }
}
