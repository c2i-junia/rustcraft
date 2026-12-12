use bevy::prelude::*;
use shared::players::inventory::plan_pick;
use shared::players::{Inventory, Player, ViewMode};
use shared::world::{ChunkMap, ItemId};

use super::CurrentPlayerMarker;
use crate::camera::CameraController;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::UIMode;
use crate::world::power::meter::meter_target;
use crate::world::ClientWorldMap;

/// A middle click on a block in Creative, as Minecraft's pick block, selects the hotbar slot of
/// its item, bringing it there from the backpack or the catalog when the hotbar lacks it
/// (`plan_pick`). During gameplay only.
pub fn pick_block_system(
    mouse_input: Res<ButtonInput<MouseButton>>,
    ui_mode: Res<UIMode>,
    view_mode: Res<ViewMode>,
    world_map: Res<ClientWorldMap>,
    inventory: Res<Inventory>,
    player: Query<(&Player, &Transform), With<CurrentPlayerMarker>>,
    camera: Query<&Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    mut hotbar: Query<&mut Hotbar>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
) {
    if *ui_mode != UIMode::Closed || !mouse_input.just_pressed(MouseButton::Middle) {
        return;
    }
    let (Ok((player, at)), Ok(camera), Ok(mut hotbar)) =
        (player.single(), camera.single(), hotbar.single_mut())
    else {
        return;
    };
    if !player.game_mode.is_creative() {
        return;
    }
    // The player aims the way it looks, which the camera in front of it does not
    let look = view_mode.look(camera);
    let Some(item) = picked_item(player, at.translation, &look, &world_map.blocks, *view_mode)
    else {
        return;
    };
    let (slot, action) = plan_pick(&inventory, item, hotbar.selected);
    hotbar.selected = slot;
    frame_inputs.0.inventory_actions.extend(action);
}

/// The item of the block `player`, its body at `position`, aims at with `look`: on the grid of a
/// vehicle when it aims at it nearer than at the world, as a click does (`meter_target`), else in
/// the world.
fn picked_item(
    player: &Player,
    position: Vec3,
    look: &Transform,
    world: &ChunkMap,
    view_mode: ViewMode,
) -> Option<ItemId> {
    let (_, _, block) = meter_target(player, position, look, world, view_mode)?;
    block.picked_item()
}

#[cfg(test)]
mod tests {
    use shared::vehicles::parts::PartKind;
    use shared::vehicles::{Vehicle, VehicleId, VehiclePose};
    use shared::world::{BlockData, BlockDirection, BlockId, ItemType};

    use super::*;

    /// The bug caught: a middle click on a block of a vehicle picked nothing, as the aim looked
    /// in the world's blocks only.
    #[test]
    fn a_middle_click_picks_every_part_of_a_vehicle() {
        let parts: Vec<(BlockId, ItemId)> = BlockId::ENGINE
            .into_iter()
            .filter(|block| PartKind::of(*block).is_some())
            .filter_map(|block| {
                let item = ItemId::ENGINE
                    .into_iter()
                    .find(|item| item.get_default_type() == ItemType::Block(block))?;
                Some((block, item))
            })
            .collect();
        assert!(!parts.is_empty());
        for (block, item) in parts {
            let mut world = ChunkMap::default();
            let vehicle = Vehicle::from_blocks(
                [(IVec3::ZERO, BlockData::new(block, BlockDirection::Front))],
                VehiclePose::at(Vec3::new(0.0, 64.0, 0.0)),
            );
            world.vehicles_mut().insert(VehicleId(1), vehicle);
            // in front of its south face, looking at it
            let target = Vec3::new(0.5, 64.5, 0.5);
            let position = target + Vec3::Z * 2.5;
            let look = Transform::from_translation(position).looking_at(target, Vec3::Y);
            let mut player = Player::new(1, "tester".to_string(), position, look);
            player.game_mode = shared::players::game_mode::GameMode::Creative;
            assert_eq!(
                picked_item(&player, position, &look, &world, ViewMode::FirstPerson),
                Some(item),
                "{block:?}"
            );
        }
    }
}
