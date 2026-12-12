//! Pictures of the solar system (`docs/rfcs/solar-system.md`), for a human to look at: the Earth
//! from under its ceiling to the orbit of the moon, the moon and the planets from the ground by
//! day and by night, from 600 blocks and from their own grounds, the belt, and both sides of
//! each crossing, to compare. Seed 42 with the pack `space`, on the GPU of the machine:
//! `UI_SNAPSHOTS=1 BENCH_GPU=1 BENCH_GPU_TIMES=1 cargo test --profile play -p client --lib e2e::solar_look --
//! --ignored --test-threads=1`. `SOLAR_SHOTS=a,b` takes only the shots whose names hold one of
//! these.

use std::sync::Arc;
use std::time::Duration;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::window::WindowRef;
use shared::world::solar::{PlanetClock, Solar, View};
use shared::world::BiomeSet;
use shared::{DAY_DURATION_IN_TICKS, NOON_IN_DAY};

use super::harness::Harness;
use super::places::{enter_at, settle_frames, shoot};
use crate::player::{CurrentPlayerMarker, PlayerBody};
use crate::world::celestial::sky_rotation;
use crate::world::rendering::bench::GPU_FRAMES_MS;
use crate::world::time::{ClientTime, DayStill};
use crate::world::vault_look::solar::ball::{BallBakes, Halo, SolarBall};
use crate::world::vault_look::solar::belt::FarBelt;
use crate::world::weather::ClientWeather;
use crate::world::{ChunkMaterial, ClientWorldMap, GraphicsSettings, MeshBacklog, ShaderQuality};

/// The world of the pictures, its player at `stand`.
struct Stage {
    h: Harness,
    solar: Arc<Solar>,
}

/// A day's tick: `day` since the full moon of tick 0, `hour` of the clock (12 noon).
fn tick(day: u64, hour: f32) -> u64 {
    let from_noon = (hour - 12.) / 24. * DAY_DURATION_IN_TICKS as f32;
    (day * DAY_DURATION_IN_TICKS + NOON_IN_DAY).wrapping_add_signed(from_noon as i64)
}

impl Stage {
    fn enter(name: &str, stand: Vec3) -> Self {
        let mut h = enter_at(
            name,
            42,
            &["space".to_string()],
            BiomeSet::Classic,
            16,
            stand,
            None,
        );
        let solar = h.world().resource::<ClientWorldMap>().blocks.solar();
        let solar = solar.expect("the pack tells its system").clone();
        h.wait_until("the chunks meshed", Duration::from_secs(600), |w| {
            w.resource::<MeshBacklog>().0 == 0
        });
        settle_frames(&mut h, 4.);
        // the sky alone, without the player
        h.hide_the_view_model();
        let world = h.world_mut();
        let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
        for mut node in nodes.iter_mut(world) {
            node.display = Display::None;
        }
        let mut bodies = world.query_filtered::<&mut Visibility, With<PlayerBody>>();
        for mut body in bodies.iter_mut(world) {
            *body = Visibility::Hidden;
        }
        // the planets hold still from one picture to the next
        world.insert_resource(DayStill(true));
        Self { h, solar }
    }

    /// Shows the chunks around the player, or not, where the camera is too far for them.
    fn show_the_chunks(&mut self, eye: Vec3) {
        let world = self.h.world_mut();
        let mut players = world.query_filtered::<&Transform, With<CurrentPlayerMarker>>();
        let near = players
            .iter(world)
            .any(|player| player.translation.distance(eye) < 400.);
        let mut chunks =
            world.query_filtered::<&mut Visibility, With<MeshMaterial3d<ChunkMaterial>>>();
        for mut chunk in chunks.iter_mut(world) {
            *chunk = if near {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }

    /// Sets the time of the sky, and the one of the planets, which the server tells apart.
    fn set_the_time(world: &mut World, tick: u64) {
        world.insert_resource(ClientTime(tick));
        let mut map = world.resource_mut::<ClientWorldMap>();
        map.blocks.set_planet_clock(PlanetClock::Still(tick));
    }

    /// The picture `name` at `tick`, from `eye` toward `way`, once the ground of the Earth is
    /// painted for there.
    fn shoot(&mut self, name: &str, tick: u64, eye: Vec3, way: Vec3, up: Vec3) {
        if let Ok(wanted) = std::env::var("SOLAR_SHOTS") {
            if !wanted.split(',').any(|part| name.contains(part)) {
                return;
            }
        }
        self.show_the_chunks(eye);
        let h = &mut self.h;
        let world = h.world_mut();
        Self::set_the_time(world, tick);
        let camera = world
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(world)
            .next()
            .unwrap();
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(eye).looking_to(way, up);
        h.frames(5);
        h.wait_until("the balls baked", Duration::from_secs(300), |w| {
            !w.resource::<BallBakes>().busy() && w.resource::<MeshBacklog>().0 == 0
        });
        // the cameras draw into an image only: the light of the sky follows the clock, and the
        // antialiasing the camera, over some frames drawn
        Self::set_the_time(h.world_mut(), tick);
        let image = RenderTarget::Image(h.target.clone().into());
        h.set_camera_targets(image);
        h.frames(40);
        h.set_camera_targets(RenderTarget::Window(WindowRef::Primary));
        h.frames(5);
        shoot(h, name, eye, eye + way * 100., up);
    }

    /// The pictures of both sides of the crossing that one at `eye`, in the map, makes at `tick`.
    fn cross(&mut self, name: &str, tick: u64, eye: Vec3, way: Vec3, up: Vec3) {
        let mut anchor = Solar::anchor_of(eye.x, eye.z);
        let crossing = self.solar.crossing(eye, tick as f64, true, &mut anchor);
        let crossing = crossing.unwrap_or_else(|| panic!("{name}: no crossing at {eye}"));
        self.shoot(&format!("{name}_a"), tick, eye, way, up);
        let (way, up) = (crossing.turn * way, crossing.turn * up);
        self.shoot(&format!("{name}_b"), tick, crossing.point(eye), way, up);
    }

    /// The way toward the sun from the ground at `tick`.
    fn sun(tick: u64) -> Vec3 {
        sky_rotation(tick) * Vec3::Z
    }

    /// The middle of the planet of rank `rank` in the open space.
    fn place(&self, rank: usize, tick: u64) -> Vec3 {
        self.solar.place(&self.solar.planets[rank], tick as f64)
    }

    /// The view from the ground, at the top of the ball.
    fn ground_view(&self, eye: Vec3, tick: u64) -> View {
        self.solar
            .view(eye, tick as f64, Solar::anchor_of(eye.x, eye.z))
    }

    /// The tick from `day` on, of those a quarter of an hour apart over six days at which `fits`
    /// the height of the sun, when the planet `rank` is the nearest to 35° high from the ground:
    /// none if it never is over the haze of the horizon.
    fn when_up(&self, rank: usize, day: u64, fits: impl Fn(f32) -> bool) -> Option<u64> {
        let eye = Vec3::new(0., 90., 0.);
        let off = |tick: u64| {
            let view = self.ground_view(eye, tick);
            let way = (view.seen(eye, self.place(rank, tick)) - eye).normalize();
            // by day, not a thin crescent beside the sun
            let sun = Self::sun(tick);
            let dark = if sun.y > 0. { way.dot(sun).max(0.) } else { 0. };
            (way.y - 0.57).abs() + dark + if way.y < 0.15 { 9. } else { 0. }
        };
        (0..96 * 6)
            .map(|quarter| tick(day, 0.) + quarter * DAY_DURATION_IN_TICKS / 96)
            .filter(|tick| fits(Self::sun(*tick).y))
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            .filter(|tick| off(*tick) < 9.)
    }
}

const GROUND: Vec3 = Vec3::new(0., 95., 0.);

#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 BENCH_GPU=1 BENCH_GPU_TIMES=1 cargo test --profile play -p client --lib e2e::solar_look -- --ignored"]
fn the_system_from_the_earth_and_from_space() {
    let mut s = Stage::enter("SolarEarth", GROUND);
    // the planets in the sky of the ground
    for (name, rank, day) in [("moon", 0, 0), ("rouille", 1, 1), ("givre", 2, 1)] {
        for (hour, fits) in [
            ("night", (|sun| sun < -0.3) as fn(f32) -> bool),
            ("day", |sun| sun > 0.35),
        ] {
            let Some(tick) = s.when_up(rank, day, fits) else {
                continue;
            };
            let view = s.ground_view(GROUND, tick);
            let way = (view.seen(GROUND, s.place(rank, tick)) - GROUND).normalize();
            s.shoot(&format!("{name}_by_{hour}"), tick, GROUND, way, Vec3::Y);
        }
    }
    // the climb
    let morning = tick(1, 9.5);
    let down = |slope: f32| Vec3::new(0.8, -slope, 0.6).normalize();
    for y in [500., 600., 750., 900., 1200., 1440., 1495., 1505.] {
        let eye = Vec3::new(300., y, 200.);
        let slope = 0.4 + 0.6 * (y - 600.) / 900.;
        s.shoot(&format!("climb_{y}"), morning, eye, down(slope), Vec3::Y);
    }
    let top = Vec3::new(300., 1616.5, 200.);
    s.cross("cross_earth", morning, top, down(1.), Vec3::Y);
    s.cross("cross_earth_down", morning, top, down(6.), Vec3::X);
    s.cross("cross_earth_dusk", tick(1, 18.3), top, down(1.), Vec3::Y);
    s.cross("cross_earth_night", tick(0, 0.5), top, down(1.), Vec3::Y);
    // from space
    let centre = s.solar.centre;
    let sun = Stage::sun(morning);
    let aside = sun.any_orthonormal_vector();
    let lit = (sun + 0.5 * aside).normalize();
    for (name, from) in [
        ("earth_day", lit * 4200.),
        ("earth_moon_orbit", (sun + 1.2 * aside).normalize() * 5200.),
        ("earth_terminator", aside * 3600.),
        ("earth_night", (aside * 0.5 - sun).normalize() * 4200.),
        ("earth_eclipse", -sun * 5000.),
        ("earth_far", lit * 10_000.),
    ] {
        s.shoot(name, morning, centre + from, -from.normalize(), Vec3::Y);
    }
    // the planets going around it, from over the orbit of the moon
    let over = s.solar.planets[0].orbit.axis;
    for hour in [0, 5, 10, 15, 20] {
        let name = format!("orbits_{hour}h");
        let up = over.any_orthonormal_vector();
        s.shoot(
            &name,
            tick(3, hour as f32),
            centre + over * 11_000.,
            -over,
            up,
        );
    }
    let low = lit * 2100.;
    s.shoot(
        "earth_low",
        morning,
        centre + low,
        (aside - 0.9 * lit).normalize(),
        lit,
    );
    // each planet from 600 blocks
    for (rank, name) in ["pale", "rouille", "givre"].iter().enumerate() {
        let at = s.place(rank, morning);
        for (side, from) in [
            ("lit", (sun + 0.6 * aside).normalize()),
            ("half", (aside - 0.15 * sun).normalize()),
        ] {
            let name = format!("{name}_600_{side}");
            s.shoot(&name, morning, at + from * 600., -from, Vec3::Y);
        }
    }
    // the belt, in it and from out of it
    let belt = s.solar.belt.expect("the pack has a belt");
    let out = belt.axis.any_orthonormal_vector();
    let along = belt.axis.cross(out);
    s.shoot("belt_in", morning, centre + out * 4100., along, belt.axis);
    let from = (out + 0.5 * belt.axis).normalize() * 8000.;
    s.shoot(
        "belt_out",
        morning,
        centre + from,
        -from.normalize(),
        Vec3::Y,
    );
    s.shoot(
        "belt_night",
        tick(0, 1.),
        GROUND,
        Vec3::new(0.5, 0.9, 0.),
        Vec3::Z,
    );
}

#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 BENCH_GPU=1 BENCH_GPU_TIMES=1 cargo test --profile play -p client --lib e2e::solar_look -- --ignored"]
fn each_planet_from_its_ground_and_over_its_crossing() {
    for (rank, name) in ["pale", "rouille", "givre"].into_iter().enumerate() {
        let solar = {
            // the home of the planet is the pack's: told by a world of it
            let wanted = std::env::var("SOLAR_SHOTS").unwrap_or_default();
            let any = wanted.is_empty() || wanted.split(',').any(|part| part.contains(name));
            if !any {
                continue;
            }
            [
                (Vec3::new(258.5, 4200., -756.5), 192.),
                (Vec3::new(-4095.5, 4100., 2048.5), 240.),
                (Vec3::new(3072.5, 4150., 4096.5), 208.),
            ][rank]
        };
        let (home, radius) = solar;
        let mut s = Stage::enter(&format!("Solar{name}"), home + Vec3::Y * (radius + 34.));
        let planet = s.solar.planets[rank].clone();
        let axis = planet.orbit.axis;
        // an hour with the sun well up over its top, one with the sun low, one at night
        let when = |height: std::ops::Range<f32>| {
            (0..96)
                .map(|quarter| tick(3, 0.) + quarter * DAY_DURATION_IN_TICKS / 96)
                .find(|tick| height.contains(&Stage::sun(*tick).y))
                .expect("the sun goes up and down")
        };
        let (day, low, night) = (when(0.6..0.9), when(0.05..0.2), when(-0.9..-0.5));
        let eye = home + Vec3::new(8., radius + 30., 8.);
        let over = |s: &Stage, tick: u64| {
            let earth = s.solar.centre - s.place(rank, tick);
            let flat = earth.with_y(0.).normalize_or(Vec3::X);
            (flat * 0.95 - Vec3::Y * 0.12).normalize()
        };
        for (hour, tick) in [("day", day), ("low", low), ("night", night)] {
            let way = over(&s, tick);
            s.shoot(&format!("{name}_ground_{hour}"), tick, eye, way, Vec3::Y);
        }
        // the Earth from there
        let at = s.place(rank, day);
        let to_earth = (s.solar.centre - at).normalize();
        let side = to_earth.any_orthonormal_vector();
        let out = home + (to_earth + side * 0.5).normalize() * (radius + 45.);
        s.shoot(&format!("{name}_earth_seen"), day, out, to_earth, side);
        // its chunks and its ball past them
        let high = home + Vec3::new(0.35, 1., 0.2).normalize() * (radius + 130.);
        let down = (home - high).normalize();
        s.shoot(&format!("{name}_high"), day, high, down, axis);
        s.shoot(
            &format!("{name}_rim"),
            day,
            high,
            (down + 0.75 * down.any_orthonormal_vector()).normalize(),
            -down,
        );
        // and the crossing out of its frame, its ground read by then (`solar::survey`)
        s.h.frames(1600);
        let edge = home + Vec3::new(0.5, 1., 0.3).normalize() * (planet.domain() + 17.);
        let way = (home - edge).normalize();
        s.cross(&format!("{name}_cross"), day, edge, way, axis);
    }
}

/// The system without the physical sky, its moon behind the rain, and the interface in space.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 BENCH_GPU=1 BENCH_GPU_TIMES=1 cargo test --profile play -p client --lib e2e::solar_look -- --ignored"]
fn the_system_without_the_physical_sky_and_behind_the_rain() {
    let mut s = Stage::enter("SolarPlain", GROUND);
    let night = s.when_up(0, 0, |sun| sun < -0.3).expect("the moon rises");
    let day = s.when_up(0, 0, |sun| sun > 0.35).expect("the moon rises");
    let toward_the_moon = |s: &Stage, tick: u64| {
        let view = s.ground_view(GROUND, tick);
        (view.seen(GROUND, s.place(0, tick)) - GROUND).normalize()
    };
    let weather = s.h.world().resource::<ClientWeather>().clone();
    s.h.world_mut()
        .insert_resource(ClientWeather::settled(shared::world::WeatherKind::Rain));
    let way = toward_the_moon(&s, night);
    s.shoot("rain_moon_by_night", night, GROUND, way, Vec3::Y);
    s.h.world_mut().insert_resource(weather);
    s.h.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Off;
    for (name, tick) in [("plain_moon_by_night", night), ("plain_moon_by_day", day)] {
        let way = toward_the_moon(&s, tick);
        s.shoot(name, tick, GROUND, way, Vec3::Y);
    }
    let morning = tick(1, 9.5);
    for y in [600., 900., 1300., 1505.] {
        let eye = Vec3::new(300., y, 200.);
        let way = Vec3::new(0.8, -0.4 - 0.6 * (y - 600.) / 900., 0.6).normalize();
        s.shoot(&format!("plain_climb_{y}"), morning, eye, way, Vec3::Y);
    }
    let top = Vec3::new(300., 1616.5, 200.);
    let way = Vec3::new(0.8, -1., 0.6).normalize();
    s.cross("plain_cross_earth", morning, top, way, Vec3::Y);
    for (rank, name) in ["pale", "rouille", "givre"].iter().enumerate() {
        let at = s.place(rank, morning);
        let from = (Stage::sun(morning) + Stage::sun(morning).any_orthonormal_vector()).normalize();
        s.shoot(
            &format!("plain_{name}"),
            morning,
            at + from * 700.,
            -from,
            Vec3::Y,
        );
    }
}

/// The map and the F3 screen of a player in the open space, and by the moon.
#[test]
#[ignore = "review pictures: UI_SNAPSHOTS=1 BENCH_GPU=1 BENCH_GPU_TIMES=1 cargo test --profile play -p client --lib e2e::solar_look -- --ignored"]
fn the_interface_in_the_open_space() {
    for (name, stand) in [
        ("space", Vec3::new(300., 13_000., 200.)),
        ("moon", Vec3::new(258.5, 4460., -756.5)),
    ] {
        let mut h = enter_at(
            name,
            42,
            &["space".to_string()],
            BiomeSet::Classic,
            8,
            stand,
            None,
        );
        settle_frames(&mut h, 4.);
        h.press(KeyCode::F3);
        h.frames(30);
        h.snapshot(&format!("interface_{name}"));
    }
}

/// What the balls and the ring cost the GPU, shown against not: needs it idle.
#[test]
#[ignore = "measure: BENCH_GPU=1 BENCH_GPU_TIMES=1 cargo test --profile play -p client --lib e2e::solar_look -- --ignored --nocapture"]
fn what_the_balls_cost_the_gpu() {
    let mut s = Stage::enter("SolarCost", GROUND);
    s.h.resize(1920, 1080);
    let morning = tick(1, 9.5);
    let centre = s.solar.centre;
    let lit = Stage::sun(morning);
    let aside = lit.any_orthonormal_vector();
    let pale = s.place(0, morning);
    for (name, tick, eye, way) in [
        (
            "the ground by night",
            tick(0, 0.5),
            GROUND,
            Vec3::new(0.8, 0.5, 0.6),
        ),
        (
            "the ground by day",
            morning,
            GROUND,
            Vec3::new(0.8, 0.5, 0.6),
        ),
        ("the whole Earth", morning, centre + lit * 3000., -lit),
        (
            "close over the Earth",
            morning,
            centre + lit * 1750.,
            aside - 0.9 * lit,
        ),
        ("close over the moon", morning, pale + lit * 440., -lit),
        ("in the belt", morning, centre + Vec3::X * 4100., Vec3::Y),
    ] {
        s.shoot("cost", tick, eye, way.normalize(), Vec3::Z);
        let image = RenderTarget::Image(s.h.target.clone().into());
        s.h.set_camera_targets(image);
        // nothing of them, the balls, the air around them, the ring, all
        let mut times: [Vec<f64>; 5] = default();
        for turn in 0..30 {
            let case = turn % times.len();
            let world = s.h.world_mut();
            let mut drawn = world.query::<(Entity, Has<SolarBall>, Has<Halo>, Has<FarBelt>)>();
            let drawn: Vec<_> = drawn
                .iter(world)
                .filter(|(_, ball, halo, belt)| *ball || *halo || *belt)
                .map(|(entity, ball, halo, belt)| (entity, [false, ball, halo, belt, true][case]))
                .collect();
            for (entity, shown) in drawn {
                let layers = if shown {
                    RenderLayers::layer(0)
                } else {
                    RenderLayers::none()
                };
                world.entity_mut(entity).insert(layers);
            }
            s.h.frames(20);
            GPU_FRAMES_MS.lock().unwrap().clear();
            s.h.frames(80);
            times[case].extend(GPU_FRAMES_MS.lock().unwrap().drain(..));
        }
        s.h.set_camera_targets(RenderTarget::Window(WindowRef::Primary));
        let [none, balls, halos, belt, all] = times.map(|mut times| {
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        });
        println!(
            "COST {name}: {none:.3} ms without, all {:+.3}, balls {:+.3}, halos {:+.3}, \
             belt {:+.3}",
            all - none,
            balls - none,
            halos - none,
            belt - none,
        );
    }
}
