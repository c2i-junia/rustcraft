use bevy::prelude::*;
use shared::players::blocks::aim;
use shared::players::inventory::plan_pick;
use shared::players::{Inventory, Player, ViewMode};

use super::CurrentPlayerMarker;
use crate::camera::CameraController;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::UIMode;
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
    let Some(item) = aim(&world_map.blocks, &look, &at.translation, *view_mode, None)
        .and_then(|target| world_map.blocks.get_block(target.position))
        .and_then(|block| block.id.picked_item())
    else {
        return;
    };
    let (slot, action) = plan_pick(&inventory, item, hotbar.selected);
    hotbar.selected = slot;
    frame_inputs.0.inventory_actions.extend(action);
}
