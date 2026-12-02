//! The light of what the players hold: a player holding a block that gives light, such as a
//! torch, in either hand, lights the blocks around it as the block would, a level less a block,
//! while it moves. Every player's items in hand are known (the local player's from its inventory,
//! the others' from the server, `PlayerUpdateEvent::held` and `off_hand`), so each sees the torch
//! of the others light their way.
//!
//! The light of the placed blocks is worked out as the chunks are meshed (`lighting.rs`): doing
//! it again at every step of a player would mesh the chunks around it again and again. The held
//! lights are rather a buffer the chunk shader reads (`HeldLights` in `chunk.wgsl`), written in
//! place as the players move: it lights each face it is turned toward by its distance, through
//! the blocks between them, which a light carried by a player crosses for a moment only.

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;
use bevy::render::storage::ShaderBuffer;
use shared::players::Player;
use shared::world::{ItemId, ItemType};

use crate::player::hand::HeldItem;
use crate::player::off_hand::OffHandItem;
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::lighting::MAX_LIGHT;
use crate::world::MaterialResource;

/// How many held lights the shader reads: those nearest the camera. Keep it in sync with
/// `HeldLights` in `chunk.wgsl`.
pub const MAX_HELD_LIGHTS: usize = 8;

/// How high above the centre of a player's box its light is: about its hand.
const HAND_HEIGHT: f32 = 0.3;

/// The held lights, `HeldLights` in `chunk.wgsl`, bound at 109 in the chunk materials: in `xyz`
/// where each is, in `w` its light level; the first `count` only are lit.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct HeldLightsShading {
    pub sources: [Vec4; MAX_HELD_LIGHTS],
    pub count: u32,
}

/// The buffer of `HeldLightsShading`, with no light.
pub fn new_held_lights_buffer() -> ShaderBuffer {
    ShaderBuffer::from(HeldLightsShading::default())
}

/// The light level of `item` held: that of the block it places, if it gives any.
pub fn held_light_level(item: ItemId) -> u8 {
    match item.get_default_type() {
        ItemType::Block(block) => block.light_emission().min(MAX_LIGHT),
        _ => 0,
    }
}

/// The light level a player holding `hands` gives: that of the brighter of the two.
fn hands_light_level(hands: [Option<ItemId>; 2]) -> u8 {
    hands
        .into_iter()
        .flatten()
        .map(held_light_level)
        .max()
        .unwrap_or(0)
}

/// The held lights of `players`, by where each is and what it holds in its two hands, the
/// nearest `eye` first.
fn shading_of(
    players: impl IntoIterator<Item = (Vec3, [Option<ItemId>; 2])>,
    eye: Vec3,
) -> HeldLightsShading {
    let mut lights: Vec<Vec4> = players
        .into_iter()
        .filter_map(|(at, hands)| {
            let level = hands_light_level(hands);
            (level > 0).then(|| (at + Vec3::Y * HAND_HEIGHT).extend(level as f32))
        })
        .collect();
    lights.sort_by(|a, b| {
        a.truncate()
            .distance_squared(eye)
            .total_cmp(&b.truncate().distance_squared(eye))
    });
    let mut shading = HeldLightsShading::default();
    for (slot, light) in shading.sources.iter_mut().zip(&lights) {
        *slot = *light;
    }
    shading.count = lights.len().min(MAX_HELD_LIGHTS) as u32;
    shading
}

/// Writes the held lights in the buffer of the chunk materials.
pub fn held_lights_plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        held_lights_system
            .after(TransformSystems::Propagate)
            .run_if(in_state(GameState::Game)),
    );
}

/// Tells the chunk shader where the players holding a light are, when that changes.
pub fn held_lights_system(
    players: Query<(&GlobalTransform, &HeldItem, Option<&OffHandItem>), With<Player>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    materials: Res<MaterialResource>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut written: Local<Option<HeldLightsShading>>,
) {
    let eye = cameras
        .iter()
        .next()
        .map_or(Vec3::ZERO, GlobalTransform::translation);
    let shading = shading_of(
        players.iter().map(|(transform, held, off_hand)| {
            let off_hand = off_hand.and_then(|off_hand| off_hand.item());
            (transform.translation(), [held.item(), off_hand])
        }),
        eye,
    );
    if *written == Some(shading) {
        return;
    }
    if let Some(mut buffer) = buffers.get_mut(&materials.held_lights) {
        // The same size: the buffer on the GPU is written in place, and stays bound
        buffer.set_data(shading);
        *written = Some(shading);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::BlockId;

    #[test]
    fn a_torch_gives_the_light_of_its_block_and_a_stick_none() {
        assert_eq!(
            held_light_level(ItemId::Torch),
            BlockId::Torch.light_emission()
        );
        assert!(held_light_level(ItemId::Torch) > 0);
        assert_eq!(held_light_level(ItemId::Stick), 0);
        assert_eq!(held_light_level(ItemId::Dirt), 0);
    }

    #[test]
    fn only_the_players_holding_a_light_are_lit_the_nearest_first() {
        let far = Vec3::new(40., 0., 0.);
        let near = Vec3::new(2., 0., 0.);
        let shading = shading_of(
            [
                (far, [Some(ItemId::Torch), None]),
                (Vec3::ZERO, [None, None]),
                (Vec3::ONE, [Some(ItemId::Stick), None]),
                (near, [Some(ItemId::IronPickaxe), Some(ItemId::Torch)]),
            ],
            Vec3::ZERO,
        );
        assert_eq!(shading.count, 2);
        let level = held_light_level(ItemId::Torch) as f32;
        assert_eq!(
            shading.sources[0],
            (near + Vec3::Y * HAND_HEIGHT).extend(level)
        );
        assert_eq!(
            shading.sources[1],
            (far + Vec3::Y * HAND_HEIGHT).extend(level)
        );
    }

    #[test]
    fn past_the_most_the_shader_reads_the_farthest_are_left_out() {
        let players =
            (0..MAX_HELD_LIGHTS + 3).map(|i| (Vec3::X * i as f32, [Some(ItemId::Torch), None]));
        let shading = shading_of(players, Vec3::ZERO);
        assert_eq!(shading.count as usize, MAX_HELD_LIGHTS);
        assert_eq!(
            shading.sources[MAX_HELD_LIGHTS - 1].x,
            (MAX_HELD_LIGHTS - 1) as f32
        );
    }

    #[test]
    fn the_brighter_hand_lights_a_torch_in_the_off_hand_as_in_the_main_one() {
        let torch = held_light_level(ItemId::Torch);
        assert_eq!(hands_light_level([None, Some(ItemId::Torch)]), torch);
        assert_eq!(hands_light_level([Some(ItemId::Torch), None]), torch);
        assert_eq!(
            hands_light_level([Some(ItemId::Torch), Some(ItemId::Lantern)]),
            torch.max(held_light_level(ItemId::Lantern))
        );
        assert_eq!(hands_light_level([Some(ItemId::Stick), None]), 0);
        assert_eq!(hands_light_level([None, None]), 0);
    }
}
