//! The clock of a server, which a test may hold. A server ticks on the time of the machine, and a
//! test that looks at what a client draws runs on the frames of that client: on a loaded machine
//! the server may get far ahead of the client, and end what the test meant to look at. Held, the
//! server runs no tick but those the test lets through one at a time (`ServerClock::step`); its
//! network goes on all the while.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use bevy::app::{FixedMain, RunFixedMainLoop, RunFixedMainLoopSystems};
use bevy::prelude::*;

/// A handle on the clock of a server (`ServerOptions::clock`): free by default, the server
/// ticking `TICKS_PER_SECOND` times a second.
#[derive(Resource, Clone, Debug, Default)]
pub struct ServerClock(Arc<Clock>);

#[derive(Debug, Default)]
struct Clock {
    held: AtomicBool,
    /// The ticks a held clock was let through (`step`).
    given: AtomicU64,
    /// Those of them that ran.
    taken: AtomicU64,
    /// Those of them whose loop is over, its messages sent.
    done: AtomicU64,
}

impl PartialEq for ServerClock {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ServerClock {}

impl ServerClock {
    /// Stops the ticks of the server, after the one under way.
    pub fn hold(&self) {
        self.0.held.store(true, Ordering::SeqCst);
    }

    /// Lets the server tick on the time of the machine again.
    pub fn release(&self) {
        self.0.held.store(false, Ordering::SeqCst);
    }

    /// Lets one more tick through a held clock.
    pub fn step(&self) {
        self.0.given.fetch_add(1, Ordering::SeqCst);
    }

    /// Whether every tick let through ran, and what it sent is on its way.
    pub fn stepped(&self) -> bool {
        self.0.done.load(Ordering::SeqCst) == self.0.given.load(Ordering::SeqCst)
    }

    fn is_free(clock: Res<ServerClock>) -> bool {
        !clock.0.held.load(Ordering::SeqCst)
    }
}

/// Runs the server on `clock`. Held, Bevy's loop of the ticks is skipped and those let through
/// run in `run_the_steps`; the time of the loop runs on, so that the network does: a server
/// whose time stood would send nothing, and its clients would give up on it.
pub(crate) fn add_clock(app: &mut App, clock: ServerClock) {
    app.insert_resource(clock)
        .configure_sets(
            RunFixedMainLoop,
            RunFixedMainLoopSystems::FixedMainLoop.run_if(ServerClock::is_free),
        )
        .add_systems(
            RunFixedMainLoop,
            run_the_steps.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
        )
        .add_systems(Last, end_the_steps);
}

/// On a held clock, runs the ticks let through, each of a tick's time, as Bevy's loop of the
/// ticks does (`bevy::time::run_fixed_main_schedule`).
fn run_the_steps(world: &mut World) {
    let clock = world.resource::<ServerClock>().0.clone();
    if !clock.held.load(Ordering::SeqCst) {
        return;
    }
    let _ = world.try_schedule_scope(FixedMain, |world, schedule| {
        while clock.taken.load(Ordering::SeqCst) < clock.given.load(Ordering::SeqCst) {
            clock.taken.fetch_add(1, Ordering::SeqCst);
            let mut fixed = world.resource_mut::<Time<Fixed>>();
            let timestep = fixed.timestep();
            fixed.advance_by(timestep);
            *world.resource_mut::<Time>() = world.resource::<Time<Fixed>>().as_generic();
            schedule.run(world);
        }
    });
    *world.resource_mut::<Time>() = world.resource::<Time<Virtual>>().as_generic();
}

/// The end of a loop: the ticks it ran, and what they sent, are done.
fn end_the_steps(clock: Res<ServerClock>) {
    let clock = &clock.0;
    clock
        .done
        .store(clock.taken.load(Ordering::SeqCst), Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::TICKS_PER_SECOND;

    /// The time of each tick.
    #[derive(Resource, Default)]
    struct Ticks(Vec<std::time::Duration>);

    fn app(clock: &ServerClock) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Time::<Fixed>::from_hz(TICKS_PER_SECOND as f64))
            .init_resource::<Ticks>()
            .add_systems(FixedUpdate, |time: Res<Time>, mut ticks: ResMut<Ticks>| {
                ticks.0.push(time.delta())
            });
        add_clock(&mut app, clock.clone());
        app
    }

    #[test]
    fn a_held_clock_runs_the_ticks_let_through_and_no_other() {
        let clock = ServerClock::default();
        clock.hold();
        let mut app = app(&clock);
        // well past a tick of the machine's time
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(60));
            app.update();
        }
        assert!(app.world().resource::<Ticks>().0.is_empty());
        assert!(clock.stepped());

        clock.step();
        clock.step();
        assert!(!clock.stepped());
        for _ in 0..5 {
            app.update();
        }
        let tick = app.world().resource::<Time<Fixed>>().timestep();
        assert_eq!(app.world().resource::<Ticks>().0, [tick, tick]);
        assert!(clock.stepped());

        clock.release();
        std::thread::sleep(std::time::Duration::from_millis(60));
        app.update();
        assert!(
            app.world().resource::<Ticks>().0.len() > 2,
            "free, it ticks again"
        );
    }
}
