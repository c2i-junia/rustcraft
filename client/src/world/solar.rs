//! Where the camera is in the solar system (`shared::world::solar`, `docs/rfcs/solar-system.md`):
//! the clock the planets go by, smooth between the world's ticks, and the view of the camera,
//! from which all that stands in space is drawn and told.

use std::sync::Arc;

use bevy::prelude::*;
use shared::players::Player;
use shared::world::solar::{Frame, Planet, Solar, View};
use shared::TICKS_PER_SECOND;

use crate::network::buffered_client::PlayerTickInputsBuffer;
use crate::player::interpolation::RemoteClock;
use crate::player::CurrentPlayerMarker;
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::time::{ClientTime, DayStill};
use crate::world::ClientWorldMap;

/// How far the clock may be from the world's, in ticks, before it jumps to it (`/time set`, a
/// night slept through) rather than catching up.
const JUMP: f64 = 10.0;
/// The share of its lag the clock catches up in a second.
const CATCH_UP: f64 = 2.0;

/// The time the planets are at, in ticks of the world and parts of one, and whether it goes.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct SolarClock {
    pub time: f64,
    pub running: bool,
}

impl SolarClock {
    /// Goes on by `seconds`, toward the time `world`.
    fn advance(&mut self, world: f64, running: bool, seconds: f64) {
        self.running = running;
        if running {
            self.time += seconds * TICKS_PER_SECOND as f64;
        }
        let lag = world - self.time;
        if !running || lag.abs() > JUMP {
            self.time = world;
        } else {
            self.time += lag * (seconds * CATCH_UP).min(1.0);
        }
    }
}

/// The camera of the world in the solar system: none in a world without one.
#[derive(Resource, Clone, Debug, Default)]
pub struct SolarSight(pub Option<Sight>);

/// Where the camera is in space, at a frame.
#[derive(Clone, Debug)]
pub struct Sight {
    pub solar: Arc<Solar>,
    /// The camera, in the map.
    pub eye: Vec3,
    pub frame: Frame,
    pub view: View,
    pub time: f64,
    pub running: bool,
    pub anchor: IVec2,
}

impl Sight {
    /// Where the middle of `planet` is, in the map as the camera sees it: at its home from its
    /// own frame.
    pub fn planet(&self, planet: &Planet) -> Vec3 {
        self.view
            .seen(self.eye, self.solar.place(planet, self.time))
    }

    /// Where the middle of the Earth is, in the map as the camera sees it.
    pub fn earth(&self) -> Vec3 {
        self.view.seen(self.eye, self.solar.centre)
    }
}

/// The planets are where they are for the player as it is drawn: aboard, at the time its vehicle
/// is drawn at, and on its own, at the tick its inputs are simulated at.
fn run_the_clock(
    mut clock: ResMut<SolarClock>,
    map: Res<ClientWorldMap>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    (remote, inputs): (
        Option<Res<RemoteClock>>,
        Option<Res<PlayerTickInputsBuffer>>,
    ),
    (world, still): (Res<ClientTime>, Option<Res<DayStill>>),
    (time, real): (Res<Time>, Res<Time<Real>>),
) {
    let drawn = || remote?.render_tick(real.elapsed_secs_f64());
    let simulated = || {
        let inputs = inputs?;
        Some(inputs.sim_tick(inputs.last_seq)? as f64)
    };
    let aboard = player.single().is_ok_and(|player| player.deck.is_some());
    let tick = if aboard { drawn() } else { simulated() };
    let planets = map.blocks.planet_clock();
    let (now, running) = match tick {
        Some(tick) => (planets.at(tick), planets.is_running()),
        // not in the game yet: the world's clock shows a tick once it is done
        None => (world.0 as f64 + 0.5, !still.is_some_and(|still| still.0)),
    };
    clock.advance(now, running, time.delta_secs_f64());
}

/// Where the camera is in space: from where it was drawn last, then again once it is placed for
/// the frame (`GameSet::Camera`), which may be in another frame of the system.
pub fn sight_system(
    mut sight: ResMut<SolarSight>,
    clock: Res<SolarClock>,
    map: Res<ClientWorldMap>,
    camera: Query<&Transform, (With<Camera3d>, Without<PortalCamera>)>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
) {
    let here = map.blocks.solar().zip(camera.iter().next());
    let here = here.map(|(solar, camera)| {
        let eye = camera.translation;
        let frame = solar.frame_of(eye);
        let before = sight.0.as_ref().filter(|sight| sight.frame == frame);
        let anchor = match before {
            // who climbs sees the sky of the land left, which the crossing then keeps
            _ if frame == Frame::Earth && eye.y < solar.sky as f32 => {
                Solar::anchor_of(eye.x, eye.z)
            }
            Some(before) if frame == Frame::Earth => before.anchor,
            _ => player.single().map_or(IVec2::ZERO, |p| p.sky_anchor),
        };
        Sight {
            solar: solar.clone(),
            eye,
            frame,
            view: solar.view(eye, clock.time, anchor),
            time: clock.time,
            running: clock.running,
            anchor,
        }
    });
    if here.is_some() || sight.0.is_some() {
        sight.0 = here;
    }
}

pub fn solar_plugin(app: &mut App) {
    app.init_resource::<SolarClock>()
        .init_resource::<SolarSight>()
        .add_systems(
            PreUpdate,
            (run_the_clock, sight_system)
                .chain()
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
        )
        .add_systems(OnExit(GameState::Game), |mut sight: ResMut<SolarSight>| {
            sight.0 = None
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_of_the_planets_goes_smoothly_and_follows_the_worlds() {
        let mut clock = SolarClock::default();
        clock.advance(24_000.0, true, 0.0);
        assert_eq!(clock.time, 24_000.0, "it jumps to a world just joined");
        // 144 frames a second, the world a tick every twentieth of one
        let mut before = clock.time;
        for frame in 1..=1440u64 {
            let world = (24_000 + frame * 20 / 144) as f64;
            clock.advance(world, true, 1.0 / 144.0);
            let step = clock.time - before;
            assert!(step > 0.0 && step < 0.5, "a step of {step} ticks");
            assert!((clock.time - world).abs() < 2.0);
            before = clock.time;
        }
        clock.advance(24_100.0, false, 1.0);
        assert_eq!(clock.time, 24_100.0, "still with the day");
    }
}
