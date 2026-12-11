//! Where the camera is in the solar system (`shared::world::solar`, `docs/rfcs/solar-system.md`):
//! the clock the planets go by, smooth between the world's ticks, and the view of the camera,
//! from which all that stands in space is drawn and told.

use std::sync::Arc;

use bevy::prelude::*;
use shared::players::Player;
use shared::world::solar::{Frame, Planet, Solar, View};
use shared::TICKS_PER_SECOND;

use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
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
    /// Goes on by `seconds`, toward the tick `world` of the world's clock.
    fn advance(&mut self, world: u64, running: bool, seconds: f64) {
        self.running = running;
        if running {
            self.time += seconds * TICKS_PER_SECOND as f64;
        }
        // the world's clock shows a tick once it is done
        let lag = world as f64 + 0.5 - self.time;
        if !running || lag.abs() > JUMP {
            self.time = world as f64;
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

    /// How fast `planet` goes, in the frame of the camera: still from its own frame.
    pub fn velocity_of(&self, planet: &Planet) -> Vec3 {
        let speed = |planet: &Planet| {
            if self.running {
                planet.orbit.velocity(self.time)
            } else {
                Vec3::ZERO
            }
        };
        let own = self.solar.planet(self.frame).map_or(Vec3::ZERO, speed);
        self.view.direction(speed(planet) - own)
    }

    /// How fast the Earth goes, in the frame of the camera: still but from a planet's.
    pub fn velocity_of_earth(&self) -> Vec3 {
        match self.solar.planet(self.frame) {
            Some(planet) if self.running => self.view.direction(-planet.orbit.velocity(self.time)),
            _ => Vec3::ZERO,
        }
    }
}

fn run_the_clock(
    mut clock: ResMut<SolarClock>,
    world: Res<ClientTime>,
    still: Option<Res<DayStill>>,
    time: Res<Time>,
) {
    let running = !still.is_some_and(|still| still.0);
    clock.advance(world.0, running, time.delta_secs_f64());
}

/// Where the camera is in space, from where it was drawn last.
pub fn sight_system(
    mut sight: ResMut<SolarSight>,
    clock: Res<SolarClock>,
    map: Res<ClientWorldMap>,
    camera: Query<&Transform, With<CameraController>>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
) {
    let here = map.blocks.solar().zip(camera.single().ok());
    let here = here.map(|(solar, camera)| {
        let eye = camera.translation;
        let anchor = player.single().map_or(IVec2::ZERO, |p| p.sky_anchor);
        Sight {
            solar: solar.clone(),
            eye,
            frame: solar.frame_of(eye),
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
        clock.advance(24_000, true, 0.0);
        assert_eq!(clock.time, 24_000.0, "it jumps to a world just joined");
        // 144 frames a second, the world a tick every twentieth of one
        let mut before = clock.time;
        for frame in 1..=1440u64 {
            let world = 24_000 + frame * 20 / 144;
            clock.advance(world, true, 1.0 / 144.0);
            let step = clock.time - before;
            assert!(step > 0.0 && step < 0.5, "a step of {step} ticks");
            assert!((clock.time - world as f64).abs() < 2.0);
            before = clock.time;
        }
        clock.advance(24_100, false, 1.0);
        assert_eq!(clock.time, 24_100.0, "still with the day");
    }
}
