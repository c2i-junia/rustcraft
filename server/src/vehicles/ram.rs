//! Vehicles hitting the players in their way (`docs/rfcs/vehicles.md`, Damage): a player in
//! the world whose box a moving vehicle's blocks overlap is pushed aside, and hurt when the
//! vehicle hits it faster than `HURT_SPEED`.

use bevy::math::{bounding::Aabb3d, Vec3};
use shared::players::{game_mode::DamageSource, Player};
use shared::vehicles::Vehicle;
use shared::world::ChunkMap;

/// A vehicle hitting a player faster than this, in blocks/s, hurts it.
pub const HURT_SPEED: f32 = 6.0;
/// Slower than this, in blocks/s, a vehicle touching a player does nothing: one at rest, one
/// carrying it along.
const PUSH_SPEED: f32 = 1.0;
/// The health a hit takes per block/s beyond `HURT_SPEED`.
const HURT_PER_SPEED: f32 = 0.5;
/// How much faster than the hit a player is thrown, in blocks/s: it leaves the vehicle's way.
const THROW_MARGIN: f32 = 3.0;

/// The health a vehicle hitting a player at `speed` blocks/s takes from it.
pub fn hurt_of(speed: f32) -> u32 {
    if speed <= HURT_SPEED {
        return 0;
    }
    ((speed - HURT_SPEED) * HURT_PER_SPEED).ceil() as u32
}

/// Pushes aside, and hurts when fast, each player in the world (not aboard, not riding) whose
/// box the blocks of a moving vehicle of `chunks` overlap.
pub fn run_over<'a>(chunks: &ChunkMap, players: impl Iterator<Item = &'a mut Player>) {
    if chunks.vehicles().is_empty() {
        return;
    }
    for player in players {
        if player.deck.is_some() || player.riding.is_some() || player.is_dead() {
            continue;
        }
        let Some(hit) = chunks
            .vehicles()
            .near(player.position, 2.0)
            .filter(|(_, vehicle)| !vehicle.anchored)
            .find_map(|(_, vehicle)| hit_on(vehicle, player))
        else {
            continue;
        };
        let speed = hit.length();
        if speed < PUSH_SPEED {
            continue;
        }
        player.hurt(hurt_of(speed), DamageSource::Vehicle);
        player.knock_back(hit, speed + THROW_MARGIN);
    }
}

/// The velocity `vehicle` hits `player` at, bent away from the vehicle's middle so that it is
/// thrown aside: none when its blocks do not overlap the player's box.
fn hit_on(vehicle: &Vehicle, player: &Player) -> Option<Vec3> {
    let local = vehicle.pose.to_local(player.position);
    if !vehicle
        .grid
        .check_collision_box(&Aabb3d::new(local, player.half_size()))
    {
        return None;
    }
    let hit = vehicle.velocity_at(player.position) - player.velocity;
    let aside = (player.position - vehicle.centre_of_mass())
        .with_y(0.0)
        .normalize_or_zero();
    Some((hit.normalize_or_zero() + aside * 0.5).normalize_or_zero() * hit.length())
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec3;
    use shared::vehicles::{VehicleId, VehiclePose};
    use shared::world::{BlockData, BlockDirection, BlockId};

    use super::*;

    /// A world with a wall of planks 3 wide and 2 high at `x = 0..1`, moving at `velocity`, and
    /// a player standing on the ground in it.
    fn wall_into_player(velocity: Vec3) -> (ChunkMap, Player) {
        let blocks = (0..3).flat_map(|z| {
            (0..2).map(move |y| {
                (
                    IVec3::new(0, y, z),
                    BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
                )
            })
        });
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::new(0.0, 0.0, -1.0)));
        vehicle.velocity = velocity;
        let mut chunks = ChunkMap::default();
        chunks.vehicles_mut().insert(VehicleId(1), vehicle);
        let player = Player {
            position: Vec3::new(0.8, 0.9, 0.5),
            ..Default::default()
        };
        (chunks, player)
    }

    #[test]
    fn a_fast_vehicle_hurts_the_player_it_hits_and_throws_it_out_of_its_way() {
        let (chunks, mut player) = wall_into_player(Vec3::new(15.0, 0.0, 0.0));
        let health = player.health;
        run_over(&chunks, std::iter::once(&mut player));
        assert!(player.health < health, "hurt");
        assert!(
            player.velocity.x > 15.0,
            "thrown ahead of it: {}",
            player.velocity
        );
    }

    #[test]
    fn a_slow_vehicle_pushes_a_player_aside_unhurt_and_one_at_rest_nothing() {
        let (chunks, mut player) = wall_into_player(Vec3::new(3.0, 0.0, 0.0));
        let health = player.health;
        run_over(&chunks, std::iter::once(&mut player));
        assert_eq!(player.health, health, "unhurt");
        assert!(player.velocity.x > 0.0, "pushed: {}", player.velocity);

        let (chunks, mut player) = wall_into_player(Vec3::ZERO);
        run_over(&chunks, std::iter::once(&mut player));
        assert_eq!(player.velocity, Vec3::ZERO);
    }

    #[test]
    fn the_harder_the_hit_the_more_it_hurts() {
        assert_eq!(hurt_of(HURT_SPEED), 0);
        assert!(hurt_of(HURT_SPEED + 1.0) > 0);
        assert!(hurt_of(15.0) < hurt_of(30.0));
    }
}
