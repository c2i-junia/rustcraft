//! The off hand, the left one (`inventory::OFFHAND_SLOT`): what it holds is drawn in the left
//! hand of the model of every player, and in first person in the lower left of the screen, the
//! mirror of the right hand's view model (`hand`), without the arm. The local player's follows
//! its inventory, the others' the server (`PlayerUpdateEvent::off_hand`).

use bevy::{camera::visibility::RenderLayers, prelude::*};
use shared::players::{Held, Inventory, Player, ViewMode};
use shared::world::ItemId;

use super::hand::{
    bob, lowering, view_model_transform, Grip, HandMotion, HandOffset, ItemHolder, ViewModelFrame,
};
use super::model::PlayerAnimation;
use super::CurrentPlayerMarker;
use crate::camera::{CameraController, FOV_DEGREES};
use crate::portal::VIEW_MODEL_LAYER;

/// The item a player holds in its off hand.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OffHandItem(pub Option<Held>);

impl OffHandItem {
    /// The item held, if any.
    pub fn item(self) -> Option<ItemId> {
        self.0.map(|held| held.item)
    }
}

/// An `ItemHolder` of the off hand: in the left hand of a model, or in the off hand's view model.
/// The right hand's systems leave it alone.
#[derive(Component, Debug)]
pub struct OffHandHolder;

/// The root of the off hand's view model, moved by its `HandMotion` as the right hand's.
#[derive(Component, Debug)]
pub struct OffHandViewModel;

/// The local player holds in its off hand what its inventory predicts there.
pub fn track_the_local_off_hand(
    inventory: Res<Inventory>,
    mut players: Query<&mut OffHandItem, With<CurrentPlayerMarker>>,
) {
    let held = OffHandItem(inventory.off_hand());
    for mut item in &mut players {
        item.set_if_neq(held);
    }
}

/// Puts the item of each player's off hand in the left hand of its model.
pub fn hold_items_in_off_hands(
    players: Query<(&OffHandItem, &Children), With<Player>>,
    children: Query<&Children>,
    mut holders: Query<&mut ItemHolder, With<OffHandHolder>>,
) {
    for (held, player_children) in &players {
        let wanted = (held.item(), held.0.is_some_and(|held| held.enchanted));
        for child in player_children {
            for descendant in children.iter_descendants(*child) {
                if let Ok(mut holder) = holders.get_mut(descendant) {
                    if (holder.wanted, holder.enchanted) != wanted {
                        (holder.wanted, holder.enchanted) = wanted;
                    }
                }
            }
        }
    }
}

/// The mirror of `offset` across the middle of the screen: the left hand moves as the right
/// one, the other way across.
pub fn mirrored(offset: HandOffset) -> Transform {
    let mut transform = view_model_transform(offset);
    transform.translation.x = -transform.translation.x;
    let rotation = transform.rotation;
    transform.rotation = Quat::from_xyzw(rotation.x, -rotation.y, -rotation.z, rotation.w);
    transform
}

/// Gives the player's camera the view model of the off hand, beside the right hand's.
pub fn spawn_off_hand_view_model(
    mut commands: Commands,
    existing: Query<(), With<OffHandViewModel>>,
    camera: Query<Entity, With<CameraController>>,
    player: Query<(), With<CurrentPlayerMarker>>,
) {
    if !existing.is_empty() || player.is_empty() {
        return;
    }
    let Ok(camera) = camera.single() else {
        return;
    };
    let layers = RenderLayers::layer(VIEW_MODEL_LAYER);
    let frame = commands
        .spawn((
            ViewModelFrame,
            Transform::from_scale(super::hand::frame_scale(FOV_DEGREES.to_radians())),
            Visibility::default(),
            layers.clone(),
        ))
        .id();
    commands.entity(camera).add_child(frame);
    commands.entity(frame).with_children(|frame| {
        frame
            .spawn((
                OffHandViewModel,
                HandMotion::default(),
                mirrored(lowering(1.0)),
                Visibility::Hidden,
                layers.clone(),
            ))
            .with_child((
                ItemHolder::new(Grip::FirstPerson),
                OffHandHolder,
                Transform::default(),
                Visibility::default(),
                layers.clone(),
            ));
    });
}

/// Moves the off hand's view model: down and up to change the item, and with the walk. Seen in
/// first person only, while the player lives.
pub fn move_the_off_hand(
    time: Res<Time>,
    player: Query<(&Player, &PlayerAnimation, &OffHandItem), With<CurrentPlayerMarker>>,
    view_mode: Res<ViewMode>,
    mut roots: Query<
        (&mut HandMotion, &mut Transform, &mut Visibility, &Children),
        With<OffHandViewModel>,
    >,
    mut holders: Query<&mut ItemHolder>,
) {
    let Ok((player, animation, held)) = player.single() else {
        return;
    };
    let alive = !player.is_dead();
    for (mut motion, mut transform, mut visibility, children) in &mut roots {
        visibility.set_if_neq(if alive && *view_mode == ViewMode::FirstPerson {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        motion.advance(held.item(), false, time.delta_secs());
        if let Some(held) = held.0.filter(|held| Some(held.item) == motion.shown) {
            motion.enchanted = held.enchanted;
        }
        let offset = HandOffset::NONE
            .then(lowering(motion.lowered))
            .then(bob(animation.walk_phase, animation.walk_amount));
        let moved = mirrored(offset);
        if *transform != moved {
            *transform = moved;
        }
        let mut holders = holders.iter_many_mut(children);
        while let Some(mut holder) = holders.fetch_next() {
            let wanted = (motion.shown, motion.enchanted);
            if (holder.wanted, holder.enchanted) != wanted {
                (holder.wanted, holder.enchanted) = wanted;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::hand::HAND_REST;

    #[test]
    fn the_off_hand_rests_in_the_lower_left_as_the_right_hand_in_the_lower_right() {
        let right = view_model_transform(HandOffset::NONE);
        let left = mirrored(HandOffset::NONE);
        assert!(right.translation.x > 0.0);
        assert_eq!(left.translation.x, -right.translation.x);
        assert_eq!(left.translation.y, right.translation.y);
        assert_eq!(left.translation.y, HAND_REST.y * right.scale.y);
        // a turn about the vertical goes the other way
        let turned = HandOffset {
            translation: Vec3::X,
            rotation: Quat::from_rotation_y(0.3),
        };
        let (axis, angle) = mirrored(turned).rotation.to_axis_angle();
        assert!((axis.y * angle + 0.3).abs() < 1e-5, "{axis} {angle}");
        assert!(mirrored(turned).translation.x < left.translation.x);
    }

    #[test]
    fn each_player_holds_its_off_hand_item_in_its_left_hand_only() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let torch = Held {
            item: ItemId::Torch,
            enchanted: false,
        };
        let player = world
            .spawn((
                Player::new(1, "left".into(), Vec3::ZERO, Transform::default()),
                OffHandItem(Some(torch)),
            ))
            .id();
        let right = world.spawn(ItemHolder::new(Grip::ThirdPerson)).id();
        let left = world
            .spawn((ItemHolder::new(Grip::ThirdPerson), OffHandHolder))
            .id();
        let arm = world.spawn_empty().add_children(&[right, left]).id();
        world.entity_mut(player).add_child(arm);
        world.run_system_once(hold_items_in_off_hands).unwrap();
        assert_eq!(
            world.get::<ItemHolder>(left).unwrap().wanted,
            Some(ItemId::Torch)
        );
        assert_eq!(world.get::<ItemHolder>(right).unwrap().wanted, None);
    }
}
