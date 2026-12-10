//! The accessories on the models of the players (`docs/rfcs/accessories.md`): small boxes for
//! the ones worn in the open passive slots, after the move each grants: pads on the knees,
//! gloves on the hands, plates on the shins, soles under the feet, the ice axes hung at the back
//! of the belt, a band round the ankles with a feather hanging from it, iron boots on copper
//! nozzles, soles on springs and iron heels, boots of meteoric iron on thick magnet soles. The local player's are read
//! from its inventory, the others' are sent by the server (`PlayerStateView::passives`).

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use shared::players::accessories::{AccessoryMove, WornPassives};
use shared::players::{Inventory, Player};

use super::model::{BodyPart, MODEL_PIXELS};
use super::CurrentPlayerMarker;

/// The passive accessories a player wears, which its model shows.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct WornAccessories(pub WornPassives);

/// A box of an accessory on a part of a model.
#[derive(Component, Debug)]
pub struct AccessoryMesh;

/// A box of an accessory: the part it is on, its centre from the part's joint and its size, in
/// pixels of the skin, and its colour.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    part: BodyPart,
    centre: Vec3,
    size: Vec3,
    colour: Srgba,
}

const LEATHER: Srgba = Srgba::rgb(0.54, 0.35, 0.2);
const DARK_LEATHER: Srgba = Srgba::rgb(0.37, 0.23, 0.12);
const IRON: Srgba = Srgba::rgb(0.6, 0.63, 0.67);
const HAFT: Srgba = Srgba::rgb(0.42, 0.29, 0.17);
const COPPER: Srgba = Srgba::rgb(0.72, 0.4, 0.23);
/// The pale blue of a gust feather.
const GUST: Srgba = Srgba::rgb(0.78, 0.9, 0.95);
/// The dark blue-grey of meteoric iron, and the red of a magnet's pole.
const METEORIC: Srgba = Srgba::rgb(0.33, 0.36, 0.43);
const POLE: Srgba = Srgba::rgb(0.7, 0.18, 0.16);

/// The boxes of an accessory granting `granted`, on both sides, from the skin out past the
/// armour (`armour::boxes`: the boots stand 0.8 pixel out of the legs, the chestplate 0.8 out
/// of the arms), so that they neither float off a bare body nor sink into a dressed one. A leg
/// hangs 12 pixels from the hips, its front at -2 in Z; an arm 12 from 2 above its joint; the
/// torso stands 12 over the hips, its back at 2 in Z. Nothing for the moves whose accessories
/// show otherwise (the wings) or are worn in the active slot, which the model does not show.
fn pieces(granted: AccessoryMove) -> Vec<Piece> {
    let on_legs = |centre: Vec3, size: Vec3, colour: Srgba| {
        [BodyPart::RightLeg, BodyPart::LeftLeg].map(|part| Piece {
            part,
            centre,
            size,
            colour,
        })
    };
    match granted {
        // On the front of the knees
        AccessoryMove::Roll => on_legs(
            Vec3::new(0.0, -6.0, -2.7),
            Vec3::new(4.4, 2.6, 1.4),
            LEATHER,
        )
        .into(),
        // On the front of the shins, under the knees
        AccessoryMove::Slide => {
            on_legs(Vec3::new(0.0, -9.6, -2.7), Vec3::new(4.2, 3.6, 1.4), IRON).into()
        }
        // Under the feet
        AccessoryMove::WallKick => on_legs(
            Vec3::new(0.0, -12.3, -0.3),
            Vec3::new(5.8, 1.4, 6.2),
            DARK_LEATHER,
        )
        .into(),
        // Around the hands
        AccessoryMove::Mantle => [BodyPart::RightArm, BodyPart::LeftArm]
            .map(|part| Piece {
                part,
                centre: Vec3::new(0.0, -8.5, 0.0),
                size: Vec3::new(5.8, 3.0, 5.8),
                colour: LEATHER,
            })
            .into(),
        // Two axes hung head up at the back of the belt, one on each side, out past a chestplate
        AccessoryMove::Climb => [-2.5, 2.5]
            .into_iter()
            .flat_map(|x| {
                [
                    Piece {
                        part: BodyPart::Torso,
                        centre: Vec3::new(x, 0.5, 3.4),
                        size: Vec3::new(1.0, 7.0, 1.0),
                        colour: HAFT,
                    },
                    Piece {
                        part: BodyPart::Torso,
                        centre: Vec3::new(x, 3.8, 3.4),
                        size: Vec3::new(4.0, 1.2, 1.2),
                        colour: IRON,
                    },
                ]
            })
            .collect(),
        // A band round each ankle, out past the boots, a gust feather hanging at its front
        AccessoryMove::AirJump => [
            on_legs(
                Vec3::new(0.0, -10.2, 0.0),
                Vec3::new(6.0, 1.2, 6.0),
                LEATHER,
            ),
            on_legs(Vec3::new(0.0, -11.2, -3.2), Vec3::new(1.0, 2.2, 0.5), GUST),
        ]
        .concat(),
        // Iron boots over the feet, out past the armour's, a copper nozzle at the back of each heel
        AccessoryMove::Rocket => [
            on_legs(Vec3::new(0.0, -10.5, 0.0), Vec3::new(5.8, 3.2, 5.8), IRON),
            on_legs(Vec3::new(0.0, -11.2, 3.3), Vec3::new(2.4, 1.6, 1.0), COPPER),
        ]
        .concat(),
        // Leather soles under the feet, an iron spring under the heel of each
        AccessoryMove::ChargedJump => [
            on_legs(
                Vec3::new(0.0, -12.1, -0.3),
                Vec3::new(5.8, 1.0, 6.2),
                LEATHER,
            ),
            on_legs(Vec3::new(0.0, -12.9, 1.4), Vec3::new(3.0, 1.2, 2.6), IRON),
        ]
        .concat(),
        // A heavy iron heel at the back of each foot, strapped round the ankle
        AccessoryMove::Slam => [
            on_legs(Vec3::new(0.0, -11.4, 2.9), Vec3::new(4.8, 2.6, 1.8), IRON),
            on_legs(
                Vec3::new(0.0, -9.9, 0.0),
                Vec3::new(5.9, 0.9, 5.9),
                DARK_LEATHER,
            ),
        ]
        .concat(),
        // Boots of meteoric iron over the feet, on thick soles with a red pole at the toe
        AccessoryMove::Magnetise => [
            on_legs(
                Vec3::new(0.0, -10.5, 0.0),
                Vec3::new(5.8, 3.2, 5.8),
                METEORIC,
            ),
            on_legs(Vec3::new(0.0, -12.4, -0.2), Vec3::new(5.9, 1.2, 6.3), IRON),
            on_legs(Vec3::new(0.0, -12.4, -3.2), Vec3::new(4.0, 1.0, 0.6), POLE),
        ]
        .concat(),
        AccessoryMove::Glide
        | AccessoryMove::Jetpack
        | AccessoryMove::SlowFall
        | AccessoryMove::Grapple
        | AccessoryMove::Blink
        | AccessoryMove::RisingColumn
        | AccessoryMove::EtherBridge
        | AccessoryMove::Gust
        | AccessoryMove::Dash => Vec::new(),
    }
}

/// The boxes of the accessories `worn`.
fn worn_pieces(worn: WornPassives) -> Vec<Piece> {
    worn.0
        .into_iter()
        .flatten()
        .filter_map(|item| item.accessory())
        .flat_map(|accessory| accessory.grants.iter().copied().flat_map(pieces))
        .collect()
}

/// Reads the passive accessories of the local player from its inventory: it is predicted, as
/// the rest of it.
pub fn track_the_local_accessories(
    inventory: Res<Inventory>,
    mut player: Query<(&Player, &mut WornAccessories), With<CurrentPlayerMarker>>,
) {
    for (player, mut worn) in &mut player {
        let passives = inventory.worn_passives(player.game_mode.is_creative());
        worn.set_if_neq(WornAccessories(passives));
    }
}

/// Puts on the model of each player whose accessories changed the boxes of what it wears.
pub fn dress_accessories(
    mut commands: Commands,
    players: Query<(&Player, &WornAccessories, &Children), Changed<WornAccessories>>,
    children: Query<&Children>,
    parts: Query<(&BodyPart, Option<&RenderLayers>)>,
    dressed: Query<(), With<AccessoryMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (player, worn, player_children) in &players {
        let scale = player.height / MODEL_PIXELS;
        let pieces = worn_pieces(worn.0);
        for body in player_children {
            for entity in children.iter_descendants(*body) {
                if dressed.contains(entity) {
                    commands.entity(entity).despawn();
                }
                let Ok((part, layers)) = parts.get(entity) else {
                    continue;
                };
                let layers = layers.cloned().unwrap_or_default();
                for piece in pieces.iter().filter(|piece| piece.part == *part) {
                    let size = piece.size * scale;
                    commands.spawn((
                        AccessoryMesh,
                        Mesh3d(meshes.add(Cuboid::new(size.x, size.y, size.z))),
                        MeshMaterial3d(materials.add(StandardMaterial {
                            base_color: piece.colour.into(),
                            perceptual_roughness: 1.0,
                            reflectance: 0.1,
                            ..default()
                        })),
                        Transform::from_translation(piece.centre * scale),
                        layers.clone(),
                        ChildOf(entity),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::ItemId;

    #[test]
    fn each_body_accessory_dresses_both_sides_of_its_parts() {
        let parts = |item: ItemId| {
            let mut worn = WornPassives::default();
            worn.0[0] = Some(item);
            worn_pieces(worn)
                .into_iter()
                .map(|piece| piece.part)
                .collect::<Vec<_>>()
        };
        use BodyPart::*;
        assert_eq!(parts(ItemId::KneePads), [RightLeg, LeftLeg]);
        assert_eq!(parts(ItemId::SlideGreaves), [RightLeg, LeftLeg]);
        assert_eq!(parts(ItemId::CramponSoles), [RightLeg, LeftLeg]);
        assert_eq!(parts(ItemId::GripGloves), [RightArm, LeftArm]);
        // The ice axes at the back of the belt, a haft and a head on each side
        assert_eq!(parts(ItemId::IceAxe), [Torso; 4]);
        // The anklet, the rocket boots, the spring soles and the anvil heels, two boxes on each leg
        for item in ["gust_anklet", "rocket_boots", "spring_soles", "anvil_heels"] {
            let item = ItemId::from_name(item).unwrap();
            assert_eq!(parts(item), [RightLeg, LeftLeg, RightLeg, LeftLeg]);
        }
        assert!(worn_pieces(WornPassives::default()).is_empty());
    }
}
