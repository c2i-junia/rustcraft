//! The off hand, the left one (`inventory::OFFHAND_SLOT`): what it holds is drawn in the left
//! hand of the model of every player, and in first person in the lower left of the screen with
//! the left arm, the mirror of the right hand's view model (`hand`). The left arm is seen while
//! the off hand holds an item, and pushes forward when that item is used, as a torch placed
//! (`PlayerAnimation::used`). The local player's follows its inventory, the others' the server
//! (`PlayerStateView::off_hand`).

use bevy::{camera::visibility::RenderLayers, prelude::*};
use shared::players::hands::Hand;
use shared::players::{Held, Inventory, Player, ViewMode};
use shared::world::ItemId;

use super::hand::{
    arm_transform, hand_offset, lowering, mirrored, view_model_arm, view_model_transform, Grip,
    HandMotion, HandOffset, ItemHolder, SkinMaterial, ViewModelFrame, ViewModelMaterials,
};
use super::model::{BodyPart, PlayerAnimation};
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

/// The left arm of the off hand's view model.
#[derive(Component, Debug)]
pub struct OffHandArm;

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

/// The place of the off hand's view model, moved by `offset`: the mirror of the right hand's
/// across the middle of the screen, which moves the same, the other way across.
pub fn off_hand_transform(offset: HandOffset) -> Transform {
    mirrored(view_model_transform(offset))
}

/// Gives the player's camera the view model of the off hand, beside the right hand's: the left
/// arm, cut from the left arm of the skin, and the item.
pub fn spawn_off_hand_view_model(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut unlit: ResMut<ViewModelMaterials>,
    existing: Query<(), With<OffHandViewModel>>,
    camera: Query<Entity, With<CameraController>>,
    player: Query<&SkinMaterial, With<CurrentPlayerMarker>>,
) {
    if !existing.is_empty() {
        return;
    }
    let (Ok(camera), Ok(skin)) = (camera.single(), player.single()) else {
        return;
    };
    let skin = unlit.unlit(&skin.0, &mut materials);
    let layers = RenderLayers::layer(VIEW_MODEL_LAYER);
    let arm = view_model_arm(
        BodyPart::LeftArm,
        mirrored(arm_transform()),
        &mut meshes,
        &skin,
        &layers,
    );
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
                off_hand_transform(lowering(1.0)),
                Visibility::Hidden,
                layers.clone(),
            ))
            .with_children(|root| {
                root.spawn((OffHandArm, arm));
                root.spawn((
                    ItemHolder::new(Grip::FirstPerson),
                    OffHandHolder,
                    Transform::default(),
                    Visibility::default(),
                    layers.clone(),
                ));
            });
    });
}

/// Moves the off hand's view model: down and up to change the item, with the walk, and pushed
/// forward by a use of the off hand. Seen in first person only, while the player lives and its
/// off hand holds an item: an empty left hand stays out of sight.
pub fn move_the_off_hand(
    time: Res<Time>,
    player: Query<(&Player, &PlayerAnimation, &OffHandItem), With<CurrentPlayerMarker>>,
    view_mode: Res<ViewMode>,
    away: Res<crate::camera::staging::CameraAway>,
    mut roots: Query<
        (&mut HandMotion, &mut Transform, &mut Visibility, &Children),
        With<OffHandViewModel>,
    >,
    mut holders: Query<(&mut ItemHolder, &mut Transform), Without<OffHandViewModel>>,
    viewfinder: Option<Res<crate::photo::Viewfinder>>,
    main_hand: Query<&super::hand::HeldItem, With<CurrentPlayerMarker>>,
) {
    let Ok((player, animation, held)) = player.single() else {
        return;
    };
    let alive = !player.is_dead();
    // behind a photo camera raised, the eye sees no hand
    let away = away.0 || viewfinder.is_some_and(|viewfinder| viewfinder.raised());
    for (mut motion, mut transform, mut visibility, children) in &mut roots {
        let used = alive && animation.used(Hand::Off);
        motion.advance(held.item(), used, time.delta_secs());
        visibility.set_if_neq(if off_hand_shown(alive, *view_mode, away, motion.shown) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if let Some(held) = held.0.filter(|held| Some(held.item) == motion.shown) {
            motion.enchanted = held.enchanted;
        }
        // A shield in the off hand comes up before the eye while it is raised
        let main = main_hand.single().ok().and_then(|held| held.item());
        let shielding = super::hand::shield_hand(player, main, held.item()) == Some(Hand::Off)
            && motion.shown == Some(ItemId::Shield);
        motion.raise_shield(shielding, time.delta_secs());
        // It strikes only with the main hand
        let offset = hand_offset(&motion, None, animation.walk_phase, animation.walk_amount)
            .then(super::hand::raise_the_shield(motion.shield));
        let moved = off_hand_transform(offset);
        if *transform != moved {
            *transform = moved;
        }
        // The right hand's holder, mirrored as the rest of the left hand
        let right_root = mirrored(moved);
        let shield = mirrored(super::hand::raised_shield_holder(right_root, motion.shield));
        let mut holders = holders.iter_many_mut(children);
        while let Some((mut holder, mut placed)) = holders.fetch_next() {
            let wanted = (motion.shown, motion.enchanted);
            if (holder.wanted, holder.enchanted) != wanted {
                (holder.wanted, holder.enchanted) = wanted;
            }
            placed.set_if_neq(shield);
        }
    }
}

/// Whether the off hand's view model is seen: in first person, while the player lives, the
/// camera at its eyes, and the hand holds an item (`shown`, which it keeps while it goes down
/// to change it).
fn off_hand_shown(alive: bool, view_mode: ViewMode, away: bool, shown: Option<ItemId>) -> bool {
    alive && view_mode == ViewMode::FirstPerson && !away && shown.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::hand::HAND_REST;

    #[test]
    fn the_off_hand_rests_in_the_lower_left_as_the_right_hand_in_the_lower_right() {
        let right = view_model_transform(HandOffset::NONE);
        let left = off_hand_transform(HandOffset::NONE);
        assert!(right.translation.x > 0.0);
        assert_eq!(left.translation.x, -right.translation.x);
        assert_eq!(left.translation.y, right.translation.y);
        assert_eq!(left.translation.y, HAND_REST.y * right.scale.y);
        // a turn about the vertical goes the other way
        let turned = HandOffset {
            translation: Vec3::X,
            rotation: Quat::from_rotation_y(0.3),
        };
        let (axis, angle) = off_hand_transform(turned).rotation.to_axis_angle();
        assert!((axis.y * angle + 0.3).abs() < 1e-5, "{axis} {angle}");
        assert!(off_hand_transform(turned).translation.x < left.translation.x);
    }

    #[test]
    fn the_left_arm_is_seen_in_first_person_while_the_off_hand_holds_an_item() {
        let torch = Some(ItemId::Torch);
        assert!(off_hand_shown(true, ViewMode::FirstPerson, false, torch));
        assert!(!off_hand_shown(true, ViewMode::FirstPerson, false, None));
        assert!(!off_hand_shown(false, ViewMode::FirstPerson, false, torch));
        assert!(!off_hand_shown(true, ViewMode::FirstPerson, true, torch));
        for third in [ViewMode::ThirdPerson, ViewMode::ThirdPersonFront] {
            assert!(!off_hand_shown(true, third, false, torch));
        }
    }

    #[test]
    fn a_use_of_the_off_hand_pushes_the_left_hand_and_not_the_right_one() {
        use crate::player::model::{Motion, PlayerAnimation};
        use shared::players::hands::HandUses;
        let mut animation = PlayerAnimation::default();
        let mut uses = HandUses::default();
        assert_eq!(animation.see_uses(uses), [false, false], "nothing seen yet");
        uses.count(Hand::Off);
        let used = animation.see_uses(uses);
        assert_eq!(used, [false, true]);
        let pose = animation.advance(
            Motion {
                used,
                holds: [false, true],
                ..default()
            },
            1.0 / 60.0,
            0.0,
        );
        assert!(animation.used(Hand::Off) && !animation.used(Hand::Main));
        assert!(animation.swing.is_none(), "the right arm does not strike");
        assert!(animation.use_swings[Hand::Off.index()].is_some());
        assert!(animation.use_swings[Hand::Main.index()].is_none());
        // In first person, the left hand pushes and the right one does not
        let mut left = HandMotion::default();
        let mut right = HandMotion::default();
        left.advance(None, animation.used(Hand::Off), 1.0 / 60.0);
        right.advance(None, animation.used(Hand::Main), 1.0 / 60.0);
        assert!(left.using.is_some() && right.using.is_none());
        // Halfway, the left arm is up ahead and the right one at rest
        let motion = Motion {
            holds: [false, true],
            ..default()
        };
        let mut pose = pose;
        for frame in 0..9 {
            pose = animation.advance(motion, 1.0 / 60.0, frame as f32 / 60.0);
        }
        assert!(pose.left_arm.x > 1.0, "{pose:?}");
        assert!(pose.right_arm.x.abs() < 0.2, "{pose:?}");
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
