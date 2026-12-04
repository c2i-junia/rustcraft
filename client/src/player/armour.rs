//! The armour on the models of the players: boxes around the parts of the body, larger than the
//! layers of the skin and cut from the texture of their material, laid out as a skin
//! (`scripts/generate_armour.py`). The armour of the local player is read from its inventory,
//! the others' is sent by the server (`PlayerUpdateEvent::worn`). An elytra in the chest slot is
//! a pair of wings on the back, folded, spread while the player glides (`spread_wings`).

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use shared::players::armour::{Armour, ArmourMaterial, ArmourPiece, WornArmour};
use shared::players::{Inventory, Player};
use shared::world::ItemId;

use super::model::{box_mesh, skin_material, BodyPart, MODEL_PIXELS};
use super::CurrentPlayerMarker;

/// The armour a player wears, which its model shows.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Worn(pub WornArmour);

/// A box of armour on a part of a model.
#[derive(Component, Debug)]
pub struct WornMesh;

/// A wing of an elytra, on the back of the torso: its joint, at the top of the back, which turns
/// it from folded, 0, to spread, 1. `side` is 1 for the right one, toward +X, -1 for the left.
#[derive(Component, Debug)]
pub struct Wing {
    side: f32,
    spread: f32,
}

/// The texture of the elytra worn (`scripts/generate_elytra.py`): a wing's box laid out at
/// `WING_ORIGIN`, `WING_SIZE` pixels, as Minecraft's.
const ELYTRA_TEXTURE: &str = "./graphics/armour/Elytra.png";
const WING_ORIGIN: UVec2 = UVec2::new(22, 0);
const WING_SIZE: Vec3 = Vec3::new(10.0, 20.0, 2.0);
/// Where the joint of the right wing is on the torso, in pixels from the hips: at the top of the
/// back, beside the spine. The left one's is its mirror.
const WING_JOINT: Vec3 = Vec3::new(1.0, 12.0, 3.0);
/// How fast a wing spreads or folds, as an exponential rate.
const WING_EASING: f32 = 8.0;

/// The rotation of the joint of a wing of `side` spread by `spread`: folded, it hangs down the
/// back a little apart from the other; spread, it stands out sideways, swept back.
fn wing_rotation(side: f32, spread: f32) -> Quat {
    let out = 0.2 + 1.1 * spread;
    let back = -0.15 - 0.25 * spread;
    Quat::from_euler(EulerRot::YXZ, 0.0, back, side * out)
}

/// Where the texture of a piece worn is: that of its material, or the ember layer of the
/// emberforged gear (`ItemId::is_emberforged`), diamond to the rest of the game.
fn layer_path(item: ItemId, material: ArmourMaterial) -> String {
    if item.is_emberforged() {
        return "./graphics/armour/Emberforged.png".to_string();
    }
    format!("./graphics/armour/{material:?}.png")
}

/// The boxes of `piece`: the part each covers, the origin of its faces in the texture and by
/// how many pixels it stands out of the body: above the skin's second layer, the chestplate and
/// the boots above the leggings. Each of them its own distance, as they cross at the shoulders.
fn boxes(piece: ArmourPiece) -> Vec<(BodyPart, UVec2, f32)> {
    use BodyPart::*;
    let parts: &[(BodyPart, f32)] = match piece {
        ArmourPiece::Helmet => &[(Head, 1.0)],
        ArmourPiece::Chestplate => &[(Torso, 0.9), (RightArm, 0.8), (LeftArm, 0.8)],
        ArmourPiece::Leggings => &[(Torso, 0.55), (RightLeg, 0.5), (LeftLeg, 0.45)],
        ArmourPiece::Boots => &[(RightLeg, 0.8), (LeftLeg, 0.75)],
    };
    parts
        .iter()
        .map(|&(part, inflate)| {
            let (first, second) = part.skin_origins();
            let origin = match piece {
                ArmourPiece::Leggings => second,
                _ => first,
            };
            (part, origin, inflate)
        })
        .collect()
}

/// Reads the armour of the local player from its inventory: it is predicted, as the rest of it.
pub fn track_the_local_armour(
    inventory: Res<Inventory>,
    mut player: Query<&mut Worn, With<CurrentPlayerMarker>>,
) {
    for mut worn in &mut player {
        worn.set_if_neq(Worn(inventory.worn()));
    }
}

/// Dresses the model of each player whose armour changed in what it wears, and the body of a
/// replay (`ghost`), a player's height.
pub fn dress_models(
    mut commands: Commands,
    players: Query<(Option<&Player>, &Worn, &Children), Changed<Worn>>,
    children: Query<&Children>,
    parts: Query<(&BodyPart, Option<&RenderLayers>)>,
    dressed: Query<(), With<WornMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
) {
    for (player, worn, player_children) in &players {
        let height = player.map_or(shared::players::PLAYER_HEIGHT, |player| player.height);
        let scale = height / MODEL_PIXELS;
        let wings = worn.0 .0.contains(&Some(ItemId::Elytra)).then(|| {
            let texture = assets.load(ELYTRA_TEXTURE);
            let mut material = skin_material(texture);
            material.cull_mode = None;
            (
                meshes.add(box_mesh(WING_ORIGIN, WING_SIZE, 0.0, scale)),
                materials.add(material),
            )
        });
        let worn: Vec<(ItemId, Armour)> = worn
            .0
             .0
            .iter()
            .filter_map(|item| Some(((*item)?, item.as_ref()?.armour()?)))
            .collect();
        let clothes: Vec<_> = worn
            .into_iter()
            .map(|(item, armour)| {
                let texture = assets.load(layer_path(item, armour.material));
                (armour, materials.add(skin_material(texture)))
            })
            .collect();
        for body in player_children {
            for entity in children.iter_descendants(*body) {
                if dressed.contains(entity) {
                    commands.entity(entity).despawn();
                }
                let Ok((part, layers)) = parts.get(entity) else {
                    continue;
                };
                let layers = layers.cloned().unwrap_or_default();
                if let (BodyPart::Torso, Some((mesh, material))) = (part, &wings) {
                    for side in [1.0, -1.0] {
                        let joint = WING_JOINT * Vec3::new(side, 1.0, 1.0) * scale;
                        let hangs = Vec3::new(side * WING_SIZE.x / 2.0, -WING_SIZE.y / 2.0, 0.0);
                        commands
                            .spawn((
                                WornMesh,
                                Wing { side, spread: 0.0 },
                                Transform::from_translation(joint)
                                    .with_rotation(wing_rotation(side, 0.0)),
                                Visibility::default(),
                                layers.clone(),
                                ChildOf(entity),
                            ))
                            .with_child((
                                Mesh3d(mesh.clone()),
                                MeshMaterial3d(material.clone()),
                                Transform::from_translation(hangs * scale),
                                layers.clone(),
                            ));
                    }
                }
                for (armour, material) in &clothes {
                    let on_part = boxes(armour.piece).into_iter().filter(|(p, ..)| p == part);
                    for (part, origin, inflate) in on_part {
                        commands.spawn((
                            WornMesh,
                            Mesh3d(meshes.add(box_mesh(origin, part.size(), inflate, scale))),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(part.offset() * scale),
                            layers.clone(),
                            ChildOf(entity),
                        ));
                    }
                }
            }
        }
    }
}

/// Spreads the wings of the players who glide, and folds the others'.
pub fn spread_wings(
    time: Res<Time>,
    players: Query<(Entity, &Player), With<Worn>>,
    children: Query<&Children>,
    mut wings: Query<(&mut Wing, &mut Transform)>,
) {
    let ease = 1.0 - (-time.delta_secs() * WING_EASING).exp();
    for (entity, player) in &players {
        let target = f32::from(u8::from(player.is_gliding));
        for descendant in children.iter_descendants(entity) {
            let Ok((mut wing, mut transform)) = wings.get_mut(descendant) else {
                continue;
            };
            if wing.spread == target {
                continue;
            }
            wing.spread += (target - wing.spread) * ease;
            if (wing.spread - target).abs() < 1e-3 {
                wing.spread = target;
            }
            transform.rotation = wing_rotation(wing.side, wing.spread);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_wings_stand_out_sideways_and_mirror_each_other() {
        let tip = |side: f32, spread: f32| wing_rotation(side, spread) * Vec3::NEG_Y;
        // folded, they hang down; spread, the right one stands out to the right
        assert!(tip(1.0, 0.0).y < -0.9);
        assert!(tip(1.0, 1.0).x > 0.8);
        let (right, left) = (tip(1.0, 1.0), tip(-1.0, 1.0));
        assert!((right.x + left.x).abs() < 1e-5 && (right.y - left.y).abs() < 1e-5);
    }
}
