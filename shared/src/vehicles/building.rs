//! Building on vehicles and using their blocks (`docs/rfcs/vehicles.md`, Building on a
//! vehicle): the clicks of an input go to the grid of the vehicle it names
//! (`PlayerFrameInput::deck_frame`) when the player aims at that grid nearer than at the world.
//! The world's code does it all: the player and its look are moved into the grid's frame, and
//! the grid's `ChunkMap` stands for the world. Breaking, placing, mining's cracks, the chairs and
//! the helm work aboard as they do on the ground. The Core takes the anchor, the engines,
//! thrusters and generators the fuel (`fuel`), and the ergol tanks the ergol (`ergol`); a wire
//! spool strings no line there.

use bevy::math::{
    bounding::{Aabb3d, RayCast3d},
    Dir3, IVec3, Vec3,
};

use super::aboard::{Deck, DeckFrame};
use crate::{
    gravity::Gravity,
    messages::{NetworkAction, PlayerFrameInput},
    players::{
        blocks::{held_item, holds_what_places, BlockInteractions},
        movement::MAX_FRAME_DELTA_MS,
        Player,
    },
    world::{furnace::fuel_ticks, raycast, raycast::FaceDirectionExt, BlockId, ChunkMap},
};

/// How far a ray is followed to compare the grid's hit with the world's, in blocks.
const COMPARED_REACH: f32 = 20.0;

/// The vehicle of `action.deck_frame` when the player aims at its grid, nearer than at the
/// world's blocks.
pub fn aims_at_grid(
    player: &Player,
    world: &ChunkMap,
    action: &PlayerFrameInput,
) -> Option<DeckFrame> {
    let frame = action.deck_frame?;
    let vehicle = world.vehicles().get(frame.vehicle)?;
    let (camera, position) = (
        frame.camera_to_local(&action.camera),
        frame.pose.to_local(player.position),
    );
    let grid_hit = raycast::raycast(&vehicle.grid, &camera, &position, action.view_mode)?;
    let (origin, direction) = raycast::aim_ray(&camera, &position, action.view_mode);
    let grid_distance = distance_to(origin, direction, &grid_hit.bbox)?;
    let world_distance =
        raycast::raycast(world, &action.camera, &player.position, action.view_mode).and_then(
            |hit| {
                let (origin, direction) =
                    raycast::aim_ray(&action.camera, &player.position, action.view_mode);
                distance_to(origin, direction, &hit.bbox)
            },
        );
    world_distance
        .is_none_or(|world| grid_distance < world)
        .then_some(frame)
}

/// How far along the ray from `origin` toward `direction` it meets `bbox`.
fn distance_to(origin: Vec3, direction: Vec3, bbox: &Aabb3d) -> Option<f32> {
    let direction = Dir3::new(direction).ok()?;
    RayCast3d::new(origin, direction, COMPARED_REACH).aabb_intersection_at(bbox)
}

/// Runs `interact`, the world's code of the blocks, on the grid of the vehicle `frame` names,
/// the player and its look moved into the grid's frame; then the vehicle takes in what changed
/// (`Vehicle::take_in_edits`), and what the interactions tell of places is put back into the
/// world. A player seated on a chair or the helm of the grid by it is aboard. None when the
/// vehicle is gone.
pub fn interact_on_grid(
    player: &mut Player,
    world: &mut ChunkMap,
    action: &PlayerFrameInput,
    frame: DeckFrame,
    interact: impl FnOnce(&mut Player, &mut ChunkMap, &PlayerFrameInput) -> BlockInteractions,
) -> Option<BlockInteractions> {
    let vehicle = world.vehicles_mut().get_mut(frame.vehicle)?;
    let mut local = action.clone();
    local.camera = frame.camera_to_local(&action.camera);
    local.deck_frame = None;
    // The cell a client predicted an edit in is one of the world's
    local.predicted_block = None;
    let (world_position, world_velocity) = (player.position, player.velocity);
    let seated = player.sitting.is_some();
    let gravity = player.gravity;
    player.position = frame.pose.to_local(world_position);
    let aimed = raycast::raycast(
        &vehicle.grid,
        &local.camera,
        &player.position,
        local.view_mode,
    );
    // A right click on the Core lifts or drops the anchor, once a press; with a block in the
    // hand, the block is placed against it as against any
    let on_core = aimed.is_some_and(|hit| hit.block.id == BlockId::VehicleCore);
    if on_core
        && action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::SneakOrFlyDown)
        && !holds_what_places(player, action)
        && player.game_mode.may_build()
    {
        let ready = player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS);
        if ready {
            vehicle.anchored = !vehicle.anchored;
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A right click on an engine or a thruster with a fuel in the hand pours one into the tank,
    // once a press; sneaking, the block is placed against it as against any
    let on_burner = aimed.is_some_and(|hit| super::fuel::is_burner(hit.block.id));
    let holds_fuel = held_item(player, action).is_some_and(|item| fuel_ticks(item).is_some());
    if on_burner
        && holds_fuel
        && action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::SneakOrFlyDown)
    {
        if player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS) {
            super::fuel::pour(vehicle, player, action.hotbar_slot);
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A right click on an ergol tank with an ergol in the hand pours it into the tanks, as fuel
    let on_tank = aimed.is_some_and(|hit| super::ergol::is_tank(hit.block.id));
    let holds_ergol = held_item(player, action) == Some(crate::world::ItemId::Ergol);
    if on_tank
        && holds_ergol
        && action.is_pressed(NetworkAction::RightClick)
        && !action.is_pressed(NetworkAction::SneakOrFlyDown)
    {
        if player.place_wait_ms <= action.delta_ms.min(MAX_FRAME_DELTA_MS) {
            super::ergol::pour(vehicle, player, action.hotbar_slot);
        }
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // A wire spool strings no line aboard (`docs/rfcs/electricity-aboard.md`): a press on a pole
    // is spent, as on a pole it may not string; on any other block it does what an empty hand
    // does
    let holds_spool = held_item(player, action) == Some(crate::world::ItemId::WireSpool);
    let on_pole =
        aimed.is_some_and(|hit| hit.block.id.power() == Some(crate::world::power::PowerKind::Pole));
    if holds_spool && on_pole && action.is_pressed(NetworkAction::RightClick) {
        player.place_wait_ms = u64::MAX;
        player.position = world_position;
        return Some(BlockInteractions::default());
    }
    // The grid's down is its own, whatever pulls in the world
    player.gravity = Gravity::Down;
    let mut interactions = interact(player, &mut vehicle.grid, &local);
    player.gravity = gravity;
    if player.sitting.is_some() && !seated {
        // Seated on the grid: aboard, still on the seat
        let deck = Deck {
            vehicle: frame.vehicle,
            position: player.position,
            velocity: Vec3::ZERO,
        };
        player.deck = Some(deck);
        player.position = frame.pose.to_world(deck.position);
        player.velocity = frame.velocity_at(player.position);
    } else {
        player.position = world_position;
        player.velocity = world_velocity;
    }
    // The cell aimed at and the one before it are told again, whatever was done there: a
    // client's prediction refused by the server is undone
    if let Some(hit) = aimed {
        vehicle.touch(hit.position);
        vehicle.touch(hit.position + hit.face.to_ivec3());
    }
    vehicle.take_in_edits();
    let to_world_cell = |cell: IVec3| {
        frame
            .pose
            .to_world(cell.as_vec3() + Vec3::splat(0.5))
            .floor()
            .as_ivec3()
    };
    for broken in &mut interactions.broken {
        broken.position = to_world_cell(broken.position);
    }
    for spawned in &mut interactions.spawned {
        spawned.position = frame.pose.to_world(spawned.position);
    }
    // What names cells of the world for the server to act on does not hold for a grid's
    interactions.signs.clear();
    interactions.bedrolls.clear();
    interactions.frames.clear();
    interactions.displays.clear();
    interactions.banners.clear();
    interactions.fertilized.clear();
    interactions.placed_at.clear();
    interactions.used.clear();
    interactions.shots.clear();
    Some(interactions)
}

#[cfg(test)]
mod tests {
    use bevy::prelude::Transform;

    use super::*;
    use crate::players::blocks::{simulate_player_block_interactions, CallerType};
    use crate::players::game_mode::GameMode;
    use crate::vehicles::{Vehicle, VehicleId, VehiclePose};
    use crate::world::{BlockData, BlockDirection, ItemId, ItemStack};

    /// The bug caught: a right click on the Core with a block in the hand dropped or lifted the
    /// anchor instead of placing the block, which only sneaking placed.
    #[test]
    fn a_right_click_on_the_core_places_a_block_held_and_turns_the_anchor_empty_handed() {
        for held in [None, Some(ItemId::OakPlanks)] {
            let mut world = ChunkMap::default();
            let core = BlockData::new(BlockId::VehicleCore, BlockDirection::Front);
            let mut vehicle = Vehicle::from_blocks(
                [(IVec3::ZERO, core)],
                VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
            );
            vehicle.anchored = true;
            let id = VehicleId(1);
            world.vehicles_mut().insert(id, vehicle);
            // in front of its south face, looking at it
            let position = Vec3::new(0.5, 64.5, 3.0);
            let camera = Transform::from_translation(position)
                .looking_at(Vec3::new(0.5, 64.5, 0.5), Vec3::Y);
            let mut player = Player::new(1, "tester".to_string(), position, camera);
            player.game_mode = GameMode::Creative;
            if let Some(item) = held {
                player.inventory.inner.insert(
                    0,
                    ItemStack {
                        item_id: item,
                        item_type: item.get_default_type(),
                        nb: 1,
                    },
                );
            }
            let frame = DeckFrame::of(id, world.vehicles().get(id).unwrap());
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                deck_frame: Some(frame),
                ..Default::default()
            };
            assert_eq!(aims_at_grid(&player, &world, &input), Some(frame));
            interact_on_grid(
                &mut player,
                &mut world,
                &input,
                frame,
                |player, grid, action| {
                    simulate_player_block_interactions(player, grid, action, CallerType::Server)
                },
            );
            let vehicle = world.vehicles().get(id).unwrap();
            if held.is_some() {
                assert!(vehicle.anchored, "the anchor stays down");
                assert_eq!(vehicle.len(), 2, "the block placed against the core");
            } else {
                assert!(!vehicle.anchored, "the anchor lifted");
                assert_eq!(vehicle.len(), 1);
            }
        }
    }

    /// The bug caught: a wire spool used on two poles aboard strung a line between cells of a
    /// grid, which its networks would have crossed, and took a spool for it.
    #[test]
    fn a_wire_spool_used_aboard_strings_no_line() {
        let mut world = ChunkMap::default();
        let pole = BlockData::new(BlockId::PowerPole, BlockDirection::Front);
        let poles = [IVec3::ZERO, IVec3::new(4, 0, 0)];
        let vehicle = Vehicle::from_blocks(
            poles.map(|cell| (cell, pole)),
            VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
        );
        let id = VehicleId(1);
        world.vehicles_mut().insert(id, vehicle);
        let mut player = Player::new(1, "tester".to_string(), Vec3::ZERO, Transform::default());
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::WireSpool,
                item_type: ItemId::WireSpool.get_default_type(),
                nb: 4,
            },
        );
        for at in poles {
            // in front of the pole's south face, looking at it
            let target = Vec3::new(at.x as f32 + 0.5, 64.5, 0.5);
            let position = target + Vec3::Z * 2.5;
            let camera = Transform::from_translation(position).looking_at(target, Vec3::Y);
            player.position = position;
            player.place_wait_ms = 0;
            let frame = DeckFrame::of(id, world.vehicles().get(id).unwrap());
            let input = PlayerFrameInput {
                inputs: [NetworkAction::RightClick].into(),
                camera,
                deck_frame: Some(frame),
                ..Default::default()
            };
            assert_eq!(aims_at_grid(&player, &world, &input), Some(frame));
            interact_on_grid(
                &mut player,
                &mut world,
                &input,
                frame,
                |player, grid, action| {
                    simulate_player_block_interactions(player, grid, action, CallerType::Server)
                },
            );
        }
        let grid = &world.vehicles().get(id).unwrap().grid;
        assert_eq!(grid.power_lines().iter().count(), 0);
        assert_eq!(player.inventory.inner[&0].nb, 4, "no spool taken");
    }

    /// The bug caught: a wire spool in the hand aboard spent every right click, whatever it
    /// aimed at: a breaker aboard could not be turned with it.
    #[test]
    fn a_wire_spool_held_aboard_still_turns_a_breaker() {
        use crate::world::power::is_open;
        let mut world = ChunkMap::default();
        let breaker = BlockData::new(BlockId::Breaker, BlockDirection::Front);
        let vehicle = Vehicle::from_blocks(
            [(IVec3::ZERO, breaker)],
            VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
        );
        let id = VehicleId(1);
        world.vehicles_mut().insert(id, vehicle);
        // in front of its south face, looking at it
        let target = Vec3::new(0.5, 64.5, 0.5);
        let position = target + Vec3::Z * 2.5;
        let camera = Transform::from_translation(position).looking_at(target, Vec3::Y);
        let mut player = Player::new(1, "tester".to_string(), position, camera);
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: ItemId::WireSpool,
                item_type: ItemId::WireSpool.get_default_type(),
                nb: 1,
            },
        );
        let frame = DeckFrame::of(id, world.vehicles().get(id).unwrap());
        let input = PlayerFrameInput {
            inputs: [NetworkAction::RightClick].into(),
            camera,
            deck_frame: Some(frame),
            ..Default::default()
        };
        interact_on_grid(
            &mut player,
            &mut world,
            &input,
            frame,
            |player, grid, action| {
                simulate_player_block_interactions(player, grid, action, CallerType::Server)
            },
        );
        let turned = world
            .vehicles()
            .get(id)
            .unwrap()
            .block(IVec3::ZERO)
            .copied();
        assert!(
            turned.is_some_and(|block| is_open(block.level)),
            "{turned:?}"
        );
    }
}
