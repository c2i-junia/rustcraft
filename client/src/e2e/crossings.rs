//! A flight through the solar system (`shared::world::solar`, `docs/rfcs/solar-system.md`), at
//! the controls of a ship: out of the world, to the moon over it, and back.

use std::time::Duration;

use bevy::prelude::*;
use shared::players::game_mode::GameMode;
use shared::vehicles::VehicleId;
use shared::world::solar::{moon_orbit, Frame};
use shared::DAY_DURATION_IN_TICKS;

use super::game::enter_world;
use super::harness::{Harness, SERVER};
use super::mobs::look_at;
use super::places::{copy_mods, settle};
use super::seed::GameFolder;
use super::space_living::{cockpit, drawn, local_player, take_the_cockpit, until_within};
use crate::camera::CameraController;
use crate::constants::VIDEO_SETTINGS_PATH;
use crate::input::data::GameAction;
use crate::network::TEST_PACKS_FOLDER;
use crate::state::KeyMap;
use crate::world::arrival::Arriving;
use crate::world::solar::{Sight, SolarSight};
use crate::world::ClientWorldMap;

/// A ship that goes up and down, ahead and astern without turning: its nozzles look the four
/// ways, and its gyroscopes hold it.
const SHUTTLE: &str = r#"(
    palette: {
        'G': "landing_gear@down",
        'N': "rocket_nozzle@down",
        'U': "rocket_nozzle@up",
        'A': "rocket_nozzle@south",
        'B': "rocket_nozzle@north",
        'I': "oak_planks",
        'T': "ergol_tank",
        'C': "vehicle_core",
        'Y': "vehicle_gyroscope",
        'K': "vehicle_cockpit@north",
    },
    layers: [
        ["G...G", "..N..", ".NYN.", "..N..", "G...G"],
        ["T.B.T", ".YTY.", ".TCT.", ".YTY.", "T.A.T"],
        ["IIIII", "I.U.I", "IUKUI", "I.U.I", "IIIII"],
    ],
    origin: (2, 1, 2),
)"#;

/// A game in Creative, flying, in a world with the pack of Space entered at `start`, the
/// blueprint of the shuttle in its folder.
fn space_world(name: &str, start: u64) -> Harness {
    let folder = GameFolder::new();
    let packs = folder.path().join(TEST_PACKS_FOLDER);
    copy_mods(&["space".to_string()], &packs);
    let folder = folder
        .with_file(VIDEO_SETTINGS_PATH, "(render_distance: 6, clouds: Off)")
        .with_file("blueprints/shuttle.ron", SHUTTLE)
        .with_seeded_world(name, 42, start, Duration::ZERO)
        .with_player(name, "Tester", |player| {
            player.game_mode = GameMode::Creative;
            player.is_flying = true;
        });
    let mut h = enter_world(folder, name);
    settle(&mut h);
    h
}

fn sight(w: &World) -> &Sight {
    w.resource::<SolarSight>().0.as_ref().expect("in space")
}

fn eye(w: &World) -> Transform {
    *w.try_query_filtered::<&Transform, With<CameraController>>()
        .unwrap()
        .single(w)
        .unwrap()
}

/// What the pilot sees in a frame: where the Earth and the moon are from its eyes, turned as
/// its view is, in blocks.
struct Seen {
    frame: Frame,
    places: [Vec3; 2],
    at: web_time::Instant,
}

fn seen(w: &World) -> Seen {
    let (sight, eye) = (sight(w), eye(w));
    let turn = eye.rotation.inverse();
    let of = |place: Vec3| turn * (place - eye.translation);
    Seen {
        frame: sight.frame,
        places: [of(sight.earth()), of(sight.planet(&sight.solar.planets[0]))],
        at: web_time::Instant::now(),
    }
}

impl Seen {
    /// Checks that nothing in the sky moved from `last` more than one going at `speed` sees it
    /// move, the moon going on its way too: how far it all is does not tell of the eyes' turn.
    /// It went on for `seconds`, and for a second more at most where the server of a busy machine
    /// was late: `vehicles::track` checks to the tick that a crossing is smooth.
    fn follows(&self, last: &Seen, speed: f32, seconds: f32) {
        let flew = 4.0 + (2.0 * seconds + 1.0) * (speed + 30.0);
        let far = |[earth, moon]: [Vec3; 2]| [earth.length(), moon.length(), earth.distance(moon)];
        let (was, is) = (far(last.places), far(self.places));
        println!(
            "{:?} -> {:?} in {seconds:.3} s at {speed:.0}: the Earth, the moon and from one to the \
             other {was:.1?} -> {is:.1?}, the view turned by {:.2} degrees",
            last.frame,
            self.frame,
            self.turned(last)
        );
        for (was, is) in was.into_iter().zip(is) {
            assert!((was - is).abs() < flew, "{was} -> {is}");
        }
    }

    /// How much the Earth turned about the eyes since `last`, in degrees.
    fn turned(&self, last: &Seen) -> f32 {
        last.places[0].angle_between(self.places[0]).to_degrees()
    }
}

/// The ship flown: how it goes, and what its pilot saw last.
struct Flight {
    ship: VehicleId,
    last: Seen,
    /// How long its last frame was.
    took: Duration,
    crossed: Vec<(Frame, Frame)>,
}

impl Flight {
    /// Where the ship is and how fast it goes, on the client.
    fn motion(&self, w: &World) -> (Vec3, Vec3) {
        let world = w.resource::<ClientWorldMap>();
        let ship = world.blocks.vehicles().get(self.ship).expect("the ship");
        (ship.centre_of_mass(), ship.velocity)
    }

    /// The ways its nozzles push it: up, and ahead.
    fn ways(&self, w: &World) -> [Vec3; 2] {
        let world = w.resource::<ClientWorldMap>();
        let ship = world.blocks.vehicles().get(self.ship).expect("the ship");
        [Vec3::Y, Vec3::NEG_Z].map(|way| ship.pose.rotation * way)
    }

    /// Runs a frame, its pilot in its seat and the Earth and the moon going on smoothly before
    /// its eyes, whatever the frames of the system it goes through.
    fn frame(&mut self, h: &mut Harness) {
        h.frames(1);
        let w = h.world();
        let player = local_player(w);
        assert!(
            player.deck.is_some_and(|deck| deck.vehicle == self.ship) && player.sitting.is_some(),
            "in its seat: {player:?}"
        );
        assert!(
            !w.contains_resource::<Arriving>(),
            "the world is not covered"
        );
        let (at, velocity) = self.motion(w);
        assert!(
            eye(w).translation.distance(at) < 12.0,
            "with the ship at {at}: {}",
            eye(w).translation
        );
        let now = seen(w);
        // the eyes are set upright slowly after a crossing, which turns the map by far more
        let (turned, took) = (now.turned(&self.last), now.at - self.last.at);
        // what is drawn in a frame is what went on in the one before
        let seconds = took.max(std::mem::replace(&mut self.took, took));
        assert!(
            turned < 4.0 + 40.0 * seconds.as_secs_f32(),
            "the view turned by {turned} degrees in {seconds:?}, in {:?}",
            now.frame
        );
        if now.frame != self.last.frame {
            now.follows(&self.last, velocity.length(), seconds.as_secs_f32());
            self.crossed.push((self.last.frame, now.frame));
        }
        self.last = now;
    }

    /// Flies until `there`, the keys of its nozzles held toward the velocity `wanted`, each told
    /// where the ship is and how it goes.
    fn fly(
        &mut self,
        h: &mut Harness,
        seconds: u64,
        wanted: impl Fn(&World, Vec3, Vec3) -> Vec3,
        there: impl Fn(&World, Vec3, Vec3) -> bool,
    ) {
        let keys = &h.world().resource::<KeyMap>().map;
        let key = |action: GameAction| keys[&action][0];
        let axes = [
            [key(GameAction::Jump), key(GameAction::Sprint)],
            [key(GameAction::MoveForward), key(GameAction::MoveBackward)],
        ];
        let mut held: [Option<KeyCode>; 2] = [None; 2];
        let start = web_time::Instant::now();
        loop {
            self.frame(h);
            let w = h.world();
            let (at, velocity) = self.motion(w);
            if there(w, at, velocity) {
                break;
            }
            let (ways, more) = (self.ways(w), wanted(w, at, velocity) - velocity);
            if start.elapsed().as_secs() >= seconds {
                h.snapshot("stuck");
                panic!(
                    "not there: at {at}, its ways {ways:?}, going at {velocity}, crossed {:?}",
                    self.crossed
                );
            }
            for ((way, [plus, minus]), held) in ways.into_iter().zip(axes).zip(&mut held) {
                let key = match more.dot(way) {
                    more if more > 1.5 => Some(plus),
                    more if more < -1.5 => Some(minus),
                    _ => None,
                };
                if key != *held {
                    held.inspect(|key| h.key_up(*key));
                    key.inspect(|key| h.key_down(*key));
                    *held = key;
                }
            }
        }
        for key in held.into_iter().flatten() {
            h.key_up(key);
        }
    }
}

/// The bugs caught: the sky, the ship or the pilot jumping in the view as the ship goes from a
/// frame of the solar system to another, the pilot thrown out of its seat or the world covered
/// by the loading card there.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_ship_flies_to_the_moon_and_back_with_its_pilot_in_its_seat() {
    // entered soon after the moon is the highest over the spawn, when it is straight over the
    // belt: the way there is clear once it is a little past it
    let orbit = moon_orbit(1.0, 8);
    let high = |tick: &u64| orbit.at(*tick as f64).y;
    let start = (0..8 * DAY_DURATION_IN_TICKS)
        .step_by(100)
        .max_by(|a, b| high(a).total_cmp(&high(b)))
        .unwrap()
        + orbit.period as u64 / 36;
    let mut h = space_world("Crossings", start);
    // it stands still there
    h.command("/gamerule daylight_cycle false");
    h.wait_until("the planets still", SERVER, |w| !sight(w).running);
    h.frames(30);
    let place = {
        let sight = sight(h.world());
        let way = sight.solar.place(&sight.solar.planets[0], sight.time) - sight.solar.centre;
        let column = sight.solar.column_under(way.normalize(), IVec2::ZERO);
        assert!(
            shared::world::Solar::anchor_of(column.x, column.y) == IVec2::ZERO,
            "the moon is over the spawn: {column}"
        );
        Vec3::new(column.x, 1000.0, column.y)
    };
    h.command(&format!("/tp {:.1} {} {:.1}", place.x, place.y, place.z));
    h.wait_until("up there", SERVER, |w| {
        local_player(w).position.distance(place) < 50.0
    });
    // on a pad, where its gear holds it until it leaves
    let pad = place.floor().as_ivec3() - IVec3::Y * 2;
    let (lo, hi) = (pad - IVec3::new(12, 0, 12), pad + IVec3::new(12, 0, 12));
    h.command(&format!(
        "/fill {} {} {} {} {} {} stone",
        lo.x, lo.y, lo.z, hi.x, hi.y, hi.z
    ));
    h.wait_until("the pad", SERVER, |w| {
        let blocks = &w.resource::<ClientWorldMap>().blocks;
        blocks.get_block(lo).is_some() && blocks.get_block(hi).is_some()
    });
    // ahead of it, the moon's side of the sky: so launched, it flies in a plane with both
    let toward = eye(h.world()).translation + Vec3::X * place.x.signum();
    look_at(&mut h, toward);
    h.frames(10);
    h.command("/vehicle spawn shuttle");
    h.wait_until("the ship drawn", SERVER, |w| !drawn(w).is_empty());
    let ship = drawn(h.world())[0];
    h.wait_until("on its gear", SERVER, |w| {
        let vehicles = w.resource::<ClientWorldMap>().blocks.vehicles();
        vehicles.get(ship).is_some_and(|ship| ship.gear_held)
    });
    // flown onto it, and let down there: let go beside it, the player would fall far in the time
    // of a slow frame
    let (top, _) = cockpit(h.world(), ship);
    let seat = top + Vec3::new(0.013, 0.2, 0.013);
    let aboard = (0..5).any(|_| {
        h.command(&format!("/tp {:.3} {:.3} {:.3}", seat.x, seat.y, seat.z));
        h.wait_until("over the cockpit", SERVER, |w| {
            local_player(w).position.distance(seat) < 2.0
        });
        if local_player(h.world()).is_flying {
            h.double_jump();
        }
        until_within(&mut h, 10, |w| local_player(w).deck.is_some())
    });
    assert!(aboard, "aboard");
    take_the_cockpit(&mut h, ship);
    h.frames(10);
    // ahead, where the view comes back to once the ship flies as in space
    let ahead = eye(h.world()).translation + Vec3::X * place.x.signum() * 10.0;
    look_at(&mut h, ahead);
    h.frames(2);
    h.snapshot("in-the-cockpit");

    let last = seen(h.world());
    let mut flight = Flight {
        ship,
        last,
        took: Duration::ZERO,
        crossed: Vec::new(),
    };
    let moon = Frame::Planet(0);
    let frame_is = |frame: Frame| move |w: &World, _: Vec3, _: Vec3| sight(w).frame == frame;
    // up out of the world, then on to the moon, and back from its domain to the Earth
    let outward = |w: &World, at: Vec3, _: Vec3| match sight(w).frame {
        Frame::Earth => Vec3::Y * if at.y < 1400.0 { 55.0 } else { 30.0 },
        _ => (sight(w).planet(&sight(w).solar.planets[0]) - at).normalize() * 50.0,
    };
    flight.fly(&mut h, 180, outward, frame_is(Frame::Space));
    h.snapshot("over-the-ceiling");
    flight.last = seen(h.world());
    flight.fly(&mut h, 180, outward, frame_is(moon));
    h.snapshot("near-the-moon");
    flight.last = seen(h.world());
    let home = |w: &World, at: Vec3, _: Vec3| match sight(w).frame {
        Frame::Earth => Vec3::NEG_Y * 30.0,
        _ => (sight(w).earth() - at).normalize() * 80.0,
    };
    flight.fly(&mut h, 120, home, frame_is(Frame::Space));
    h.snapshot("leaving-the-moon");
    flight.last = seen(h.world());
    flight.fly(&mut h, 240, home, frame_is(Frame::Earth));
    h.snapshot("back-over-the-earth");
    flight.last = seen(h.world());
    flight.fly(&mut h, 120, home, |_, at, _| at.y < 1300.0);
    h.snapshot("coming-down");

    use Frame::{Earth, Space};
    assert_eq!(
        flight.crossed,
        [(Earth, Space), (Space, moon), (moon, Space), (Space, Earth)],
        "once each"
    );
}

/// The bug caught: a flyer on its own kept in the world, or its view turned as it leaves it.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_player_flying_out_of_the_world_alone_sees_the_sky_go_on() {
    let mut h = space_world("CrossingAlone", 6000);
    h.command("/tp 600 1600 -400");
    h.wait_until("up there", SERVER, |w| {
        local_player(w).position.y > 1550.0 && sight(w).frame == Frame::Earth
    });
    h.frames(30);
    let mut last = seen(h.world());
    h.key_down(KeyCode::Space);
    let epoch = local_player(h.world()).teleport_epoch;
    let start = web_time::Instant::now();
    loop {
        h.frames(1);
        let now = seen(h.world());
        assert!(!h.world().contains_resource::<Arriving>(), "uncovered");
        let crossed = now.frame != last.frame;
        let seconds = now.at.duration_since(last.at).as_secs_f32();
        for (was, is) in last.places.iter().zip(&now.places) {
            let gone = was.distance(*is);
            assert!(
                gone < 4.0 + 100.0 * seconds + is.length() * 0.01,
                "{was} -> {is} in {seconds} s"
            );
        }
        last = now;
        if crossed {
            break;
        }
        assert!(start.elapsed().as_secs() < 60, "over the ceiling");
    }
    assert_eq!(last.frame, Frame::Space);
    // and the server agrees: no correction brings it back
    h.frames(60);
    h.key_up(KeyCode::Space);
    let player = local_player(h.world());
    assert_eq!(player.teleport_epoch, epoch);
    assert_eq!(sight(h.world()).frame, Frame::Space);
    let settled = until_within(&mut h, 10, |w| {
        w.resource::<crate::network::UnacknowledgedInputs>().0.len() < 60
    });
    assert!(settled, "its inputs are acknowledged");
    h.snapshot("alone-in-space");
}
