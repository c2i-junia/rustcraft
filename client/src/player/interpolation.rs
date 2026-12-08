//! The other players drawn a little in the past, between the states the server sent of the
//! ticks around that moment, so that they slide and turn smoothly at any frame rate rather than
//! jumping from one update to the next.
//!
//! The server sends the state of the players in view in its snapshots (`PlayerSnapshot::tick`),
//! of the nearest at each tick, of the farther ones less often, of one that does not move now
//! and then. Each remote player keeps the last of them (`RemoteMotion`); every frame, the time
//! drawn (`RemoteClock::render_tick`) is `INTERPOLATION_DELAY` behind the latest tick the server
//! is estimated to have reached, and the player is placed between the two states around it. A move
//! too fast to be walked, flown or fallen is a teleport: the player is put there at once. When
//! no state came for a while, the player goes on with its last velocity for at most
//! `MAX_EXTRAPOLATION_TICKS`, then waits where it is.
//!
//! Only the transform drawn follows: `Player::position` and its orientation stay the server's
//! latest, for what the game checks against them. The local player is not concerned.

use std::collections::VecDeque;

use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::REALTIME_TICKS_PER_SECOND;

use super::CurrentPlayerMarker;

/// The seconds of a real-time tick of the server, which its snapshots are of
/// (`PlayerSnapshot::tick`).
pub const TICK_SECS: f64 = 1.0 / REALTIME_TICKS_PER_SECOND as f64;
/// How far in the past the other players are drawn: two ticks, 33 ms, so that one late or lost
/// update still finds a state after the time drawn.
pub const INTERPOLATION_DELAY: f64 = 2.0 * TICK_SECS;
/// How fast a player may go before its move is a teleport (a respawn, a portal, `/tp`), in
/// blocks per second: above the fastest fall (`TERMINAL_VELOCITY`) and launch.
pub const TELEPORT_SPEED: f32 = 100.0;
/// The ticks between two states that the teleport speed counts at most, 200 ms: after a long
/// gap, a jump this far is a teleport whatever the time it took.
const TELEPORT_GAP_TICKS: u64 = 12;
/// How many ticks a player goes on with its last velocity when no newer state came: 50 ms.
pub const MAX_EXTRAPOLATION_TICKS: f64 = 3.0;
/// The states kept of a player at most: about a second.
const MAX_SNAPSHOTS: usize = 64;
/// How much of the way the estimate of the server's clock moves toward an update that came
/// later than expected (network delay grown), per tick seen: 2 % per 50 ms.
const CLOCK_DRIFT: f64 = 0.02 / 3.0;
/// An update later than this behind the estimate resets it: the server stalled or restarted.
const CLOCK_RESET_SECS: f64 = 1.0;

/// The state of a remote player the server sent for its tick `tick`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub position: Vec3,
    pub orientation: Quat,
    /// The gravity of the player (`Player::gravity`), which its body lies along.
    pub gravity: Gravity,
}

/// Where a remote player is drawn and how it looks, at the time drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub position: Vec3,
    pub orientation: Quat,
    /// The gravity of the state at or before the time drawn.
    pub gravity: Gravity,
}

/// The last states of a remote player, oldest first, and where it is drawn.
#[derive(Component, Default, Debug)]
pub struct RemoteMotion {
    snapshots: VecDeque<Snapshot>,
    shown: Option<Shown>,
}

/// Whether going from `from` to `to` is too fast to be a move: a teleport.
pub fn is_teleport(from: &Snapshot, to: &Snapshot) -> bool {
    let ticks = to
        .tick
        .saturating_sub(from.tick)
        .clamp(1, TELEPORT_GAP_TICKS);
    let reach = TELEPORT_SPEED * (ticks as f64 * TICK_SECS) as f32;
    from.position.distance(to.position) > reach
}

impl RemoteMotion {
    /// Takes the state `snapshot`, unless it is not newer than the last one taken: an update
    /// that came late, or twice, is dropped. A teleport forgets the states before it, so that
    /// the player is drawn there at once instead of sliding across. Gives whether it was taken.
    pub fn push(&mut self, snapshot: Snapshot) -> bool {
        if let Some(last) = self.snapshots.back() {
            if snapshot.tick <= last.tick {
                return false;
            }
            if is_teleport(last, &snapshot) {
                self.snapshots.clear();
            }
        }
        self.snapshots.push_back(snapshot);
        while self.snapshots.len() > MAX_SNAPSHOTS {
            self.snapshots.pop_front();
        }
        true
    }

    /// Forgets the states no longer needed to draw the time `render_tick` or a later one: those
    /// before the last two at or before it.
    pub fn forget_before(&mut self, render_tick: f64) {
        while self.snapshots.len() > 2 && self.snapshots[1].tick as f64 <= render_tick {
            self.snapshots.pop_front();
        }
    }

    /// Where the player is at the time `render_tick` (in ticks of the server): between the two
    /// states around it, the first state when it is before them all, and past the last, on with
    /// the last velocity for `MAX_EXTRAPOLATION_TICKS` at most. None without a state.
    pub fn sample(&self, render_tick: f64) -> Option<Shown> {
        let first = self.snapshots.front()?;
        let last = self.snapshots.back()?;
        if render_tick <= first.tick as f64 {
            return Some(shown(first));
        }
        if render_tick >= last.tick as f64 {
            let before = self
                .snapshots
                .len()
                .checked_sub(2)
                .map(|i| self.snapshots[i]);
            let Some(before) = before else {
                return Some(shown(last));
            };
            let velocity =
                (last.position - before.position) / (last.tick - before.tick).max(1) as f32;
            let ahead = (render_tick - last.tick as f64).min(MAX_EXTRAPOLATION_TICKS);
            return Some(Shown {
                position: last.position + velocity * ahead as f32,
                orientation: last.orientation,
                gravity: last.gravity,
            });
        }
        let after = self
            .snapshots
            .iter()
            .position(|snapshot| snapshot.tick as f64 > render_tick)?;
        let (from, to) = (&self.snapshots[after - 1], &self.snapshots[after]);
        let t = ((render_tick - from.tick as f64) / (to.tick - from.tick) as f64) as f32;
        Some(Shown {
            position: from.position.lerp(to.position, t),
            orientation: from.orientation.slerp(to.orientation, t),
            gravity: from.gravity,
        })
    }

    /// Where the player is drawn this frame, once `interpolate_remote_players` has placed it.
    pub fn shown(&self) -> Option<Shown> {
        self.shown
    }
}

fn shown(snapshot: &Snapshot) -> Shown {
    Shown {
        position: snapshot.position,
        orientation: snapshot.orientation,
        gravity: snapshot.gravity,
    }
}

/// The estimate of the server's clock: the local time, in seconds, its tick 0 would have
/// arrived at with the shortest delay seen. An update arriving earlier than it expects moves it
/// at once; later ones only drag it slowly, so that the jitter of the network does not shake
/// the time drawn.
#[derive(Resource, Default, Debug)]
pub struct RemoteClock {
    offset: Option<f64>,
    last_tick: u64,
}

impl RemoteClock {
    /// Takes the arrival of an update of the tick `tick` at the local time `now`, in seconds.
    pub fn observe(&mut self, now: f64, tick: u64) {
        let sample = now - tick as f64 * TICK_SECS;
        self.offset = match self.offset {
            None => Some(sample),
            Some(offset) if sample < offset || sample - offset > CLOCK_RESET_SECS => Some(sample),
            // One drag per tick, however many players it updates
            Some(offset) if tick > self.last_tick => Some(offset + (sample - offset) * CLOCK_DRIFT),
            Some(offset) => Some(offset),
        };
        self.last_tick = self.last_tick.max(tick);
    }

    /// The time drawn at the local time `now`, in ticks of the server: `INTERPOLATION_DELAY`
    /// behind the latest tick it is estimated to have sent. None before the first update.
    pub fn render_tick(&self, now: f64) -> Option<f64> {
        let offset = self.offset?;
        Some((now - offset - INTERPOLATION_DELAY) / TICK_SECS)
    }
}

/// Forgets the clock of the server of a session that ended.
pub fn forget_remote_clock(mut clock: ResMut<RemoteClock>) {
    *clock = RemoteClock::default();
}

/// Places every remote player where it was at the time drawn, between the states of the server
/// around it. What hangs on the player (its model, label, held items, armour, lights) follows
/// its transform; its animation reads `RemoteMotion::shown`.
pub fn interpolate_remote_players(
    time: Res<Time<Real>>,
    clock: Res<RemoteClock>,
    mut players: Query<(&mut RemoteMotion, &mut Transform), Without<CurrentPlayerMarker>>,
) {
    let Some(render_tick) = clock.render_tick(time.elapsed_secs_f64()) else {
        return;
    };
    for (mut motion, mut transform) in &mut players {
        motion.forget_before(render_tick);
        let Some(shown) = motion.sample(render_tick) else {
            continue;
        };
        motion.shown = Some(shown);
        if transform.translation != shown.position {
            transform.translation = shown.position;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tick: u64, x: f32) -> Snapshot {
        Snapshot {
            tick,
            position: Vec3::new(x, 0.0, 0.0),
            orientation: Quat::IDENTITY,
            gravity: Gravity::Down,
        }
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
        motion.snapshots[1].orientation = Quat::from_rotation_y(1.0);
        let half = motion.sample(1.5).unwrap().orientation;
        assert!(half.angle_between(Quat::from_rotation_y(0.5)) < 1e-4);
    }

    #[test]
    fn its_gravity_is_that_of_the_state_at_or_before_the_time_drawn() {
        let mut motion = motion(&[at(1, 0.0), at(2, 0.0)]);
        motion.snapshots[1].gravity = Gravity::East;
        assert_eq!(motion.sample(1.0).unwrap().gravity, Gravity::Down);
        assert_eq!(motion.sample(1.9).unwrap().gravity, Gravity::Down);
        assert_eq!(motion.sample(2.0).unwrap().gravity, Gravity::East);
        assert_eq!(motion.sample(2.5).unwrap().gravity, Gravity::East);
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
        assert_eq!(motion.snapshots.len(), 2);
        assert!((x_at(&motion, 11.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn a_teleport_is_drawn_at_once_without_sliding() {
        let mut motion = motion(&[at(10, 0.0), at(11, 0.2)]);
        assert!(motion.push(at(12, 300.0)));
        // Even at a time before the teleport, the player is already there
        assert_eq!(x_at(&motion, 10.5), 300.0);
        assert_eq!(x_at(&motion, 12.0), 300.0);
    }

    #[test]
    fn the_fastest_fall_is_not_a_teleport() {
        let fall = shared::players::constants::TERMINAL_VELOCITY * TICK_SECS as f32;
        assert!(!is_teleport(&at(1, 0.0), &at(2, fall)));
        assert!(is_teleport(&at(1, 0.0), &at(2, 6.0)));
        // A gap counts its ticks, up to a few
        assert!(!is_teleport(&at(1, 0.0), &at(5, 6.0)));
        assert!(is_teleport(&at(1, 0.0), &at(100, 30.0)));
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
        let ticks: Vec<u64> = motion.snapshots.iter().map(|s| s.tick).collect();
        assert_eq!(ticks, [3, 4]);
        motion.forget_before(9.0);
        assert_eq!(motion.snapshots.len(), 2);
    }

    #[test]
    fn the_time_drawn_is_two_ticks_behind_the_server() {
        let mut clock = RemoteClock::default();
        assert!(clock.render_tick(0.0).is_none());
        clock.observe(10.0, 100);
        let drawn = clock.render_tick(10.0).unwrap();
        assert!((drawn - 98.0).abs() < 1e-6, "{drawn}");
        // A tick later, a tick further
        let drawn = clock.render_tick(10.0 + TICK_SECS).unwrap();
        assert!((drawn - 99.0).abs() < 1e-6, "{drawn}");
    }

    #[test]
    fn the_jitter_of_the_network_barely_moves_the_time_drawn() {
        let mut clock = RemoteClock::default();
        clock.observe(10.0, 100);
        // Two updates in one frame, 40 ms late, then one on time
        clock.observe(10.0 + 2.0 * TICK_SECS + 0.04, 101);
        clock.observe(10.0 + 2.0 * TICK_SECS + 0.04, 102);
        let drawn = clock.render_tick(10.0).unwrap();
        assert!((drawn - 98.0).abs() < 0.1, "{drawn}");
        // An update earlier than expected moves it at once
        clock.observe(10.0 + 3.0 * TICK_SECS - 0.01, 103);
        let drawn = clock.render_tick(10.0).unwrap();
        assert!((drawn - (98.0 + 0.01 / TICK_SECS)).abs() < 1e-6, "{drawn}");
    }

    #[test]
    fn a_server_that_stalled_resets_the_clock() {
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
        let player = app
            .world_mut()
            .spawn((
                motion(&[at(98, 0.0), at(99, 1.0), at(100, 2.0)]),
                Transform::default(),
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
        // The local player is left to its prediction
        assert_eq!(
            app.world().get::<Transform>(local).unwrap().translation.x,
            7.0
        );
    }
}
