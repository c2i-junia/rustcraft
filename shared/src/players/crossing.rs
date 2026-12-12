//! The frames of the solar system for a player on its own (`world::solar`,
//! `docs/rfcs/solar-system.md`): afoot, adrift, gliding or flying, it goes from one to another in
//! the shared simulation, at the tick its input is simulated at, so that the client predicts
//! the crossing the server makes. Aboard, the vehicle crosses, on the server, and takes it along.

use bevy::math::Vec3;

use super::{movement::let_go_of_places, Player};
use crate::{
    gravity::Gravity,
    messages::PlayerFrameInput,
    world::{
        solar::{Crossing, EDGE_PUSH},
        ChunkMap,
    },
};

/// How fast a flyer past the edge of the open space is brought back, in blocks per second, per
/// block past it, and at most.
const FLYER_BACK: f32 = 0.5;
const FLYER_MOST: f32 = 60.0;

/// The one of the six ways nearest to `down`.
fn nearest_gravity(down: Vec3) -> Gravity {
    Gravity::ALL
        .into_iter()
        .max_by(|a, b| {
            let along = |g: &Gravity| g.pull().as_vec3().dot(down);
            along(a).total_cmp(&along(b))
        })
        .unwrap_or_default()
}

/// Takes `player`, moved by `action`, to the frame it went into, if it left its own, and pushes
/// it back from the edge of the open space. Returns the crossing.
pub(super) fn cross_frames(
    player: &mut Player,
    world: &ChunkMap,
    action: &PlayerFrameInput,
    delta: f32,
) -> Option<Crossing> {
    let solar = world.solar()?;
    // held to the blocks, or to its vehicle
    let held = player.sitting.is_some() || player.sleeping.is_some() || player.deck.is_some();
    if held || player.is_dead() {
        return None;
    }
    if player.riding.is_some() {
        // a mount does not leave the world
        player.position.y = player.position.y.min(solar.ceiling as f32);
        return None;
    }
    if player.is_flying {
        let push = solar.push_back(player.position, Vec3::ZERO);
        player.position += (push * FLYER_BACK / EDGE_PUSH).clamp_length_max(FLYER_MOST) * delta;
    } else {
        player.velocity += solar.push_back(player.position, player.velocity) * delta;
    }
    let clock = world.planet_clock();
    let time = clock.at(action.sim_tick? as f64);
    let running = clock.is_running();
    let crossing = solar.crossing(player.position, time, running, &mut player.sky_anchor)?;
    let_go_of_places(player);
    player.portal_rest = None;
    player.position = crossing.point(player.position);
    // a flyer has no momentum
    player.velocity = if player.is_flying {
        Vec3::ZERO
    } else {
        crossing.velocity(player.velocity)
    };
    player.on_ground = false;
    player.gravity = nearest_gravity(crossing.turn * player.gravity.pull().as_vec3());
    let camera = &mut player.camera_transform;
    camera.translation = crossing.point(camera.translation);
    camera.rotation = crossing.turn * camera.rotation;
    Some(crossing)
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec2;

    use super::*;
    use crate::messages::NetworkAction;
    use crate::players::{game_mode::GameMode, movement::simulate_player_movement};
    use crate::world::solar::{test_system, Frame, PlanetClock};
    use crate::world::{Bodies, Solar, Vault};

    fn space() -> (Solar, ChunkMap) {
        let solar = test_system();
        let mut world = ChunkMap::default();
        world.set_bodies(Bodies::default().with_solar(Some(solar.clone())));
        world.set_vault(Vault::new(400, 1500));
        world.set_planet_clock(PlanetClock::running(9000, 50));
        (solar, world)
    }

    fn step(player: &mut Player, world: &ChunkMap, tick: u64, keys: &[NetworkAction]) -> bool {
        let input = PlayerFrameInput {
            delta_ms: 16,
            inputs: keys.iter().cloned().collect(),
            camera: player.camera_transform,
            sim_tick: Some(tick),
            ..Default::default()
        };
        let outcome = simulate_player_movement(player, world, &input);
        outcome.crossed.is_some()
    }

    /// The bug caught: a player leaving the world, or meeting a planet, held there by chunks that
    /// are only missing, stopped, or turned about.
    #[test]
    fn a_drifter_goes_out_of_the_world_keeping_its_speed_and_its_sky() {
        let (solar, world) = space();
        let mut player = Player {
            position: Vec3::new(900.0, 1605.0, 400.0),
            velocity: Vec3::new(4.0, 25.0, 0.0),
            sky_anchor: IVec2::ZERO,
            ..Default::default()
        };
        let star = Vec3::new(0.2, 0.4, -0.8).normalize();
        let seen = |player: &Player, tick: u64| {
            let time = world.planet_clock().at(tick as f64);
            let view = solar.view(player.position, time, player.sky_anchor);
            player.camera_transform.rotation.inverse() * view.direction(star)
        };
        let mut crossed = 0;
        for tick in 100..200 {
            let (before, epoch) = (seen(&player, tick), player.teleport_epoch);
            if step(&mut player, &world, tick, &[]) {
                crossed += 1;
                assert!(
                    before.distance(seen(&player, tick)) < 0.02,
                    "the sky turned"
                );
                assert_eq!(player.teleport_epoch, epoch);
            }
        }
        assert_eq!(crossed, 1);
        assert_eq!(solar.frame_of(player.position), Frame::Space);
        let speed = Vec3::new(4.0, 25.0, 0.0).length();
        assert!(
            (player.velocity.length() - speed).abs() < 0.5,
            "{}",
            player.velocity
        );
        let away = (player.position - solar.centre).normalize();
        assert!(player.velocity.dot(away) > 20.0, "still going up");
    }

    #[test]
    fn a_drifter_the_moon_comes_upon_goes_into_its_frame_and_falls_behind() {
        let (solar, world) = space();
        let moon = &solar.planets[0];
        let time = world.planet_clock().at(100.0);
        let ahead = moon.orbit.velocity(time).normalize();
        let mut player = Player {
            position: solar.place(moon, time) + ahead * (moon.domain() + 2.0),
            ..Default::default()
        };
        let crossed = (100..160).any(|tick| step(&mut player, &world, tick, &[]));
        assert!(crossed);
        assert_eq!(solar.frame_of(player.position), Frame::Planet(0));
        // the moon comes at it: it goes toward the moon's ground
        assert!(player.velocity.dot(ahead) < -15.0, "{}", player.velocity);
    }

    #[test]
    fn a_rider_does_not_leave_the_world_and_a_flyer_comes_back_from_its_edge() {
        let (solar, world) = space();
        let mut flyer = Player {
            position: solar.centre + Vec3::X * (solar.edge + 400.0),
            game_mode: GameMode::Creative,
            is_flying: true,
            ..Default::default()
        };
        for tick in 0..600 {
            step(&mut flyer, &world, tick, &[]);
        }
        let out = flyer.position.distance(solar.centre);
        assert!(out < solar.edge + 100.0, "still {out} away");
        let mut rider = Player {
            position: Vec3::new(0.0, 1700.0, 0.0),
            riding: Some(crate::players::riding::Riding::flyer(
                1,
                crate::world::MobKind::Horse,
                0,
                0.0,
            )),
            ..Default::default()
        };
        assert!(!step(&mut rider, &world, 0, &[]));
        assert!(rider.position.y <= solar.ceiling as f32);
    }
}
