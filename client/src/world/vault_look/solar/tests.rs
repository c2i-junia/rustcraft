use std::sync::Arc;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use shared::world::solar::{moon_orbit, Orbit, Planet, Solar, Terrain};
use shared::world::{
    global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, Body, Chunk, ChunkMap,
};
use shared::{CHUNK_SIZE, DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY, NOON_IN_DAY};

use super::ball::{earth_params, planet_params, unit_ball, Lighting};
use super::sky::{sky_of, Sky, SolarSky};
use super::survey::surface;
use crate::world::celestial::{
    celestial_light_system, sky_rotation, update_celestial_bodies, CelestialRoot, SkyLight,
};
use crate::world::solar::Sight;
use crate::world::time::ClientTime;

fn planet(centre: IVec3, orbit: Orbit, air: f32) -> Planet {
    Planet {
        id: "moon".into(),
        body: Body {
            centre,
            half: 200.,
            strength: 0.5,
            round: true,
        },
        orbit,
        air,
        ground: BlockId::Stone,
        patches: BlockId::Sand,
        poles: BlockId::Ice,
        terrain: Terrain::Craters,
    }
}

/// The Earth, its moon and a planet with some air.
fn system() -> Arc<Solar> {
    let orbit = Orbit {
        radius: 8000.,
        axis: Vec3::new(0.2, 0.95, 0.24).normalize(),
        period: 2 * DAY_DURATION_IN_TICKS as i64,
        phase: 0.3,
    };
    let solar = Solar {
        earth: 1600.,
        ceiling: 1600,
        sky: 400,
        centre: Vec3::new(0., 10_450., 0.),
        edge: 12_800.,
        floor: 4800,
        planets: vec![
            planet(IVec3::new(0, 4100, 0), moon_orbit(5200., 8), 0.),
            planet(IVec3::new(4000, 4100, 0), orbit, 0.4),
        ],
        belt: None,
    };
    solar.check().unwrap();
    Arc::new(solar)
}

fn sight(solar: &Arc<Solar>, eye: Vec3, time: f64, anchor: IVec2) -> Sight {
    Sight {
        solar: solar.clone(),
        eye,
        frame: solar.frame_of(eye),
        view: solar.view(eye, time, anchor),
        time,
        running: true,
        anchor,
    }
}

fn toward_the_sun(tick: u64) -> Vec3 {
    sky_rotation(tick) * Vec3::Z
}

fn sky_at(sight: &Sight) -> Sky {
    sky_of(sight, toward_the_sun(sight.time as u64))
}

const LIGHT: Lighting = Lighting {
    physical: true,
    overcast: 0.,
    behind: Vec3::ZERO,
    chunks: Vec2::splat(256.),
};

/// The camera on either side of each crossing of the system, at `tick`: what it crosses, and the
/// turn of its axes.
fn crossings(solar: &Arc<Solar>, tick: u64) -> Vec<(&'static str, Sight, Sight, Quat)> {
    let time = tick as f64;
    let over = |rank: usize| {
        let planet = &solar.planets[rank];
        let way = Vec3::new(0.6, 0.7, -0.3).normalize();
        planet.body.middle() + way * (planet.domain() + 17.)
    };
    [
        ("out of the Earth", Vec3::new(700., 1617., -300.)),
        ("off the moon", over(0)),
        ("off the planet", over(1)),
    ]
    .into_iter()
    .map(|(name, eye)| {
        let mut anchor = Solar::anchor_of(eye.x, eye.z);
        let before = sight(solar, eye, time, anchor);
        let crossing = solar.crossing(eye, time, true, &mut anchor).expect(name);
        let after = sight(solar, crossing.to, time, anchor);
        assert_ne!(before.frame, after.frame, "{name}");
        (name, before, after, crossing.turn)
    })
    .collect()
}

#[test]
fn every_ball_keeps_its_place_its_size_and_its_light_over_a_crossing() {
    let solar = system();
    for tick in (0..8 * DAY_DURATION_IN_TICKS).step_by(5000) {
        for (name, before, after, turn) in crossings(&solar, tick) {
            let (sky, then) = (sky_at(&before), sky_at(&after));
            let ranks = (0..solar.planets.len()).map(Some);
            for ball in ranks.chain([None]) {
                let params = |sight: &Sight, sky: &Sky| match ball {
                    Some(rank) => planet_params(sight, sky, LIGHT, rank, 0.01),
                    None => earth_params(sight, sky, LIGHT, 0.01),
                };
                let (was, is) = (params(&before, &sky), params(&after, &then));
                let told = format!("{name}, tick {tick}, ball {ball:?}: {was:?} then {is:?}");
                let from = was.centre.truncate() - before.eye;
                let to = is.centre.truncate() - after.eye;
                assert!((turn * from).distance(to) < 1.5, "{told}");
                assert_eq!(was.centre.w, is.centre.w, "{told}");
                let way = turn * was.sun.truncate();
                assert!(way.distance(is.sun.truncate()) < 1e-3, "{told}");
                assert!((was.sun.w - is.sun.w).abs() < 0.05, "{told}");
                assert!((was.farther - is.farther).abs() < 1e-3, "{told}");
                // the same point of its ground faces the camera
                let facing = |turn: Vec4, way: Vec3| Quat::from_vec4(turn) * -way.normalize();
                let apart = facing(was.turn, from).distance(facing(is.turn, to));
                assert!(apart < 2e-3, "{told}");
            }
        }
    }
}

#[test]
fn the_sun_and_the_light_of_the_sky_stay_the_same_over_a_crossing() {
    let solar = system();
    for tick in (0..8 * DAY_DURATION_IN_TICKS).step_by(1700) {
        for (name, before, after, turn) in crossings(&solar, tick) {
            let (was, is) = (sky_at(&before), sky_at(&after));
            let told = format!("{name}, tick {tick}: {was:?} then {is:?}");
            assert!((turn * was.sun).distance(is.sun) < 1e-3, "{told}");
            assert!((was.height - is.height).abs() < 0.03, "{told}");
            assert!((was.ambient() - is.ambient()).abs() < 0.05, "{told}");
            assert!((was.night_light - is.night_light).abs() < 0.06, "{told}");
            assert!((was.dust - is.dust).abs() < 1e-3, "{told}");
        }
    }
}

#[test]
fn a_planet_has_its_day_toward_the_sun_and_its_night_away_from_it() {
    let solar = system();
    // (on the third day: full, the moon goes through the shadow of the Earth)
    let tick = 2 * DAY_DURATION_IN_TICKS + NOON_IN_DAY;
    let sun = toward_the_sun(tick);
    for planet in &solar.planets {
        let at = |way: Vec3| {
            let eye = planet.body.middle() + way * (planet.body.half + 2.);
            sky_at(&sight(&solar, eye, tick as f64, IVec2::ZERO))
        };
        let (day, night) = (at(sun), at(-sun));
        assert!(day.height > 0.9 && day.day() == 1., "{day:?}");
        assert!(night.height < -0.9 && night.day() == 0., "{night:?}");
        assert!(night.ambient() < day.ambient() * 0.5, "{night:?}");
        assert_eq!(day.dust > 0., planet.air > 0., "{day:?}");
        assert_eq!(night.dusty(), 0., "its dust is black at night");
        // and dusk between, once
        let mut last = f32::MAX;
        for step in 0..=20 {
            let turn = Quat::from_axis_angle(sun.any_orthonormal_vector(), step as f32 * 0.157);
            let height = at(turn * sun).height;
            assert!(height <= last + 1e-4, "{step}");
            last = height;
        }
    }
}

#[test]
fn in_space_the_sun_never_sets_but_behind_a_ball() {
    let solar = system();
    for tick in (0..DAY_DURATION_IN_TICKS).step_by(1000) {
        let sun = toward_the_sun(tick);
        let aside = sun.any_orthonormal_vector();
        let at = |from: Vec3| {
            sky_at(&sight(
                &solar,
                solar.centre + from,
                tick as f64,
                IVec2::ZERO,
            ))
        };
        assert_eq!(at(sun * 3000. + aside * 2000.).day(), 1., "{tick}");
        assert_eq!(at(aside * 3000.).day(), 1., "{tick}: beside the Earth");
        assert_eq!(at(-sun * 3000.).day(), 0., "{tick}: behind the Earth");
    }
}

#[test]
fn from_the_ground_the_sun_the_stars_and_the_nights_are_those_of_a_world_without_a_system() {
    let solar = system();
    let lit = |tick: u64, solar: SolarSky| {
        let mut world = World::new();
        world.insert_resource(ClientTime(tick));
        world.insert_resource(solar);
        let light = world
            .spawn((SkyLight, DirectionalLight::default(), Transform::IDENTITY))
            .id();
        let root = world
            .spawn((CelestialRoot, Transform::default()))
            .add_child(light)
            .id();
        world.run_system_once(update_celestial_bodies).unwrap();
        world.run_system_once(celestial_light_system).unwrap();
        let turn = world.get::<Transform>(root).unwrap().rotation;
        let way = turn * world.get::<Transform>(light).unwrap().rotation * Vec3::NEG_Z;
        let light = world.get::<DirectionalLight>(light).unwrap();
        (turn, way, light.illuminance)
    };
    for eye in [Vec3::new(0., 70., 0.), Vec3::new(5000., 390., -2000.)] {
        for tick in (0..8 * DAY_DURATION_IN_TICKS).step_by(700) {
            let anchor = Solar::anchor_of(eye.x, eye.z);
            let sky = sky_at(&sight(&solar, eye, tick as f64, anchor));
            assert_eq!(sky.ambient(), 1.);
            assert_eq!(sky.dust, 0.);
            let (turn, way, light) = lit(tick, SolarSky(Some(sky)));
            let (as_before, way_before, light_before) = lit(tick, SolarSky(None));
            for way in [Vec3::Z, Vec3::X] {
                assert!((turn * way).distance(as_before * way) < 1e-3, "{tick}");
            }
            assert!((light - light_before).abs() < 1., "{tick}: {light}");
            // by night from the moon, where it is now; never from under the ground
            assert!(way.y < 0. || light < 1., "{tick}: {way} {light}");
            if light_before > 0. && toward_the_sun(tick).y >= 0. {
                assert!(way.distance(way_before) < 1e-3, "{tick}: {way}");
            }
        }
    }
}

#[test]
fn the_light_of_a_night_with_the_moon_up_comes_from_it() {
    let solar = system();
    let tick = MIDNIGHT_IN_DAY;
    let sight = sight(&solar, Vec3::new(0., 70., 0.), tick as f64, IVec2::ZERO);
    let moon = (sight.planet(&solar.planets[0]) - sight.eye).normalize();
    assert!(moon.y > 0.3, "full, it is up at midnight");
    let night = sky_at(&sight).night;
    assert!(night.angle_between(moon) < 0.1, "{night} from {moon}");
}

#[test]
fn the_faces_of_a_ball_are_turned_out() {
    use bevy::mesh::Indices;
    let mesh = unit_ball(8);
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
    let positions = positions.as_float3().unwrap();
    let Some(Indices::U32(indices)) = mesh.indices() else {
        panic!("no indices");
    };
    for face in indices.as_chunks::<3>().0 {
        let [a, b, c] = face.map(|index| Vec3::from(positions[index as usize]));
        assert!((a.length() - 1.).abs() < 1e-4, "{a}");
        assert!((b - a).cross(c - a).dot(a + b + c) > 0., "{a} {b} {c}");
    }
}

#[test]
fn the_ground_of_a_planet_is_read_from_its_chunks_wherever_it_was_painted() {
    let solar = system();
    let planet = &solar.planets[0];
    let top = planet.body.middle() + Vec3::Y * planet.body.half;
    let top = top.floor().as_ivec3();
    let mut map = ChunkMap::default();
    assert_eq!(surface(&map, planet, Vec3::Y, 0.), None, "not loaded");
    for y in -3..=3 {
        map.insert_chunk(
            global_block_to_chunk_pos(&(top + IVec3::Y * y * CHUNK_SIZE)),
            Chunk::default(),
        );
    }
    for y in -20..5 {
        let block = if y < 4 { BlockId::Stone } else { BlockId::Ice };
        map.set_block(
            top + IVec3::Y * y,
            BlockData::new(block, BlockDirection::Front),
        );
    }
    for painted in [-10., 0., 4., 20.] {
        let (block, height) = surface(&map, planet, Vec3::Y, painted).expect("a ground");
        assert_eq!(block, BlockId::Ice, "from {painted}");
        assert!((height - 4.5).abs() <= 1., "from {painted}: {height}");
    }
}
