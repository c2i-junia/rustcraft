//! The armour on the models of the players: boxes around the parts of the body, larger than the
//! layers of the skin and cut from the texture of their material, laid out as a skin
//! (`tools/assetgen/generate_armour.py`). The armour of the local player is read from its inventory,
//! the others' is sent by the server (`PlayerStateView::worn`, `wings`). The wings worn in the
//! back slot are a pair of feathered wings on the back, folded along it, spread wide while the player
//! glides and beating on each flap (`spread_wings`): the Ember Wings glowing at their tips, the
//! Storm Wings dark and veined with lightning, the Veil Wings pale and translucent
//! (`wing_look`). The Down Cape worn there instead hangs down the back from the shoulders, and
//! billows out behind and up while it holds a fall (`spread_capes`).

use bevy::camera::visibility::RenderLayers;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::messages::PlayerId;
use shared::players::armour::{Armour, ArmourMaterial, ArmourPiece, WornArmour};
use shared::players::wings::WingKind;
use shared::players::{Inventory, Player};
use shared::world::ItemId;

use super::model::{box_mesh, skin_material, BodyPart, MODEL_PIXELS};
use super::CurrentPlayerMarker;

/// The armour and the wings a player wears, which its model shows.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq)]
pub struct Worn {
    pub armour: WornArmour,
    /// The species of the wings on its back.
    pub wings: Option<WingKind>,
    /// Whether a cape is on its back instead (`Inventory::cape`).
    pub cape: bool,
}

/// A box of armour on a part of a model.
#[derive(Component, Debug)]
pub struct WornMesh;

/// A wing of the Ember Wings, on the back of the torso: its joint, at the top of the back, which
/// turns it from folded, 0, to spread, 1, and beats it on a flap (`stroke`, from 1 as it starts
/// to 0). `side` is 1 for the right one, toward +X, -1 for the left. In the joint's space, the
/// wing hangs down (-Y) and its feathers lie side by side toward the spine (-X for the right
/// one): spread, they trail behind its leading edge.
#[derive(Component, Debug)]
pub struct Wing {
    side: f32,
    spread: f32,
    stroke: f32,
}

/// The Down Cape on the back of the torso: its joint, at the top of the back, which turns it from
/// hanging down the back, 0, to billowing out behind, 1, while it holds a fall.
#[derive(Component, Debug)]
pub struct Cape {
    spread: f32,
}

/// Where the joint of the cape is on the torso, in pixels from the hips: at the top of the back,
/// out past the chestplate. Its size, across, down and through; and its collar's.
const CAPE_JOINT: Vec3 = Vec3::new(0.0, 12.0, 3.0);
const CAPE_SIZE: Vec3 = Vec3::new(9.0, 17.0, 0.6);
const COLLAR_SIZE: Vec3 = Vec3::new(9.5, 1.2, 1.4);
/// The cream wool of the cape, its feathered hem, and its leather collar.
const CAPE_WOOL: Color = Color::srgb(0.92, 0.89, 0.8);
const CAPE_HEM: Color = Color::srgb(0.78, 0.74, 0.66);
const CAPE_COLLAR: Color = Color::srgb(0.54, 0.35, 0.2);
/// How far the cape turns out behind spread, in radians: past the horizontal, billowing up as
/// the player sinks; and how much wider it opens.
const CAPE_BILLOW: f32 = 1.9;
const CAPE_WIDEN: f32 = 0.4;

/// The rotation and the scale of the joint of a cape spread by `spread`: hanging, it lies a little
/// out from the back; spread, its hem turns out behind (+Z) and up.
fn cape_pose(spread: f32) -> (Quat, Vec3) {
    let out = 0.08 + CAPE_BILLOW * spread;
    (
        Quat::from_rotation_x(-out),
        Vec3::new(1.0 + CAPE_WIDEN * spread, 1.0, 1.0),
    )
}

/// How a species of wings looks: its texture (`tools/assetgen/generate_ember_wings.py`), where feather
/// `k` is a box of `FEATHER_WIDTH` x `FEATHER_LENGTHS[k]` x 1 pixels laid out from (8 k, 0) as a
/// skin's, from the leading edge to the trailing one; what glows of it, and how bright; and
/// whether it lets the light through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WingLook {
    pub texture: &'static str,
    pub glow: &'static str,
    pub glow_strength: f32,
    pub translucent: bool,
}

/// How the wings of `kind` look.
pub fn wing_look(kind: WingKind) -> WingLook {
    match kind {
        WingKind::Ember => WingLook {
            texture: "./graphics/armour/EmberWings.png",
            glow: "./graphics/armour/EmberWings_glow.png",
            glow_strength: WINGS_GLOW_STRENGTH,
            translucent: false,
        },
        // Their veins of lightning bloom brighter than the embers
        WingKind::Storm => WingLook {
            texture: "./graphics/armour/StormWings.png",
            glow: "./graphics/armour/StormWings_glow.png",
            glow_strength: 3.5,
            translucent: false,
        },
        WingKind::Veil => WingLook {
            texture: "./graphics/armour/VeilWings.png",
            glow: "./graphics/armour/VeilWings_glow.png",
            glow_strength: 1.5,
            translucent: true,
        },
    }
}

const FEATHER_LENGTHS: [f32; 5] = [24.0, 22.0, 19.0, 16.0, 12.0];
const FEATHER_WIDTH: f32 = 3.0;
/// How much each feather turns from the one before it, fanning toward the trailing edge, in
/// radians, and how far under it it lies, in pixels.
const FEATHER_FAN: f32 = 0.06;
const FEATHER_STEP: f32 = 0.2;
/// How bright the tips of the feathers glow (`WINGS_GLOW`): enough to bloom.
const WINGS_GLOW_STRENGTH: f32 = 2.5;
/// Where the joint of the right wing is on the torso, in pixels from the hips: at the top of the
/// back, on its edge. The left one's is its mirror.
const WING_JOINT: Vec3 = Vec3::new(3.5, 12.0, 3.0);
/// The size of a folded wing against a spread one, across its feathers and along them: they
/// close over the back and fold down to the knees.
const FOLDED_SCALE: Vec2 = Vec2::new(0.3, 0.6);
/// How fast a wing spreads or folds, as an exponential rate.
const WING_EASING: f32 = 8.0;
/// How long the beat of a flap lasts, in seconds, and how far down it sweeps the wings, in
/// radians.
const STROKE_SECONDS: f32 = 0.4;
const STROKE_SWEEP: f32 = 0.7;

/// The rotation of the joint of a wing of `side` spread by `spread`, `stroke` through a beat:
/// folded, it lies down the back; spread, it stands out sideways, swept back and a little up.
/// A beat sweeps it down hard, then back up a little past.
fn wing_rotation(side: f32, spread: f32, stroke: f32) -> Quat {
    let out = 0.1 + 1.25 * spread;
    let back = -0.15 - 0.25 * spread;
    let beat = (std::f32::consts::TAU * (1.0 - stroke)).sin() * stroke * STROKE_SWEEP;
    Quat::from_euler(EulerRot::YXZ, side * beat * spread, back, side * out)
}

/// The scale of the joint of a wing spread by `spread` (`FOLDED_SCALE`).
fn wing_scale(spread: f32) -> Vec3 {
    FOLDED_SCALE.lerp(Vec2::ONE, spread).extend(1.0)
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

/// Reads the armour and the wings of the local player from its inventory: they are predicted,
/// as the rest of it.
pub fn track_the_local_armour(
    inventory: Res<Inventory>,
    mut player: Query<&mut Worn, With<CurrentPlayerMarker>>,
) {
    for mut worn in &mut player {
        worn.set_if_neq(Worn {
            armour: inventory.worn(),
            wings: inventory.wings(),
            cape: inventory.cape(),
        });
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
        let wings = worn.wings.map(|kind| {
            let look = wing_look(kind);
            let mut material = skin_material(assets.load(look.texture));
            material.cull_mode = None;
            material.emissive = LinearRgba::gray(look.glow_strength);
            material.emissive_texture = Some(assets.load(look.glow));
            if look.translucent {
                material.alpha_mode = AlphaMode::Blend;
            }
            let feathers: Vec<_> = FEATHER_LENGTHS
                .iter()
                .enumerate()
                .map(|(k, &length)| {
                    let origin = UVec2::new(8 * k as u32, 0);
                    let size = Vec3::new(FEATHER_WIDTH, length, 1.0);
                    meshes.add(box_mesh(origin, size, 0.0, scale))
                })
                .collect();
            (feathers, materials.add(material))
        });
        let cape = worn.cape.then(|| {
            let plain = |color: Color| StandardMaterial {
                base_color: color,
                perceptual_roughness: 1.0,
                cull_mode: None,
                ..default()
            };
            (
                meshes.add(Cuboid::from_size(CAPE_SIZE * scale)),
                meshes.add(Cuboid::from_size(
                    Vec3::new(CAPE_SIZE.x, 1.5, CAPE_SIZE.z + 0.2) * scale,
                )),
                meshes.add(Cuboid::from_size(COLLAR_SIZE * scale)),
                materials.add(plain(CAPE_WOOL)),
                materials.add(plain(CAPE_HEM)),
                materials.add(plain(CAPE_COLLAR)),
            )
        });
        let worn: Vec<(ItemId, Armour)> = worn
            .armour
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
                if let (BodyPart::Torso, Some((feathers, material))) = (part, &wings) {
                    for side in [1.0, -1.0] {
                        let joint = WING_JOINT * Vec3::new(side, 1.0, 1.0) * scale;
                        let wing = commands
                            .spawn((
                                WornMesh,
                                Wing {
                                    side,
                                    spread: 0.0,
                                    stroke: 0.0,
                                },
                                Transform::from_translation(joint)
                                    .with_rotation(wing_rotation(side, 0.0, 0.0))
                                    .with_scale(wing_scale(0.0)),
                                Visibility::default(),
                                layers.clone(),
                                ChildOf(entity),
                            ))
                            .id();
                        for (k, (mesh, length)) in feathers.iter().zip(FEATHER_LENGTHS).enumerate()
                        {
                            let k = k as f32;
                            // Each feather hangs from the joint, the next one toward the spine,
                            // a little under it and fanned toward the trailing edge
                            let fan = Quat::from_rotation_z(-side * FEATHER_FAN * k);
                            let root = Vec3::new(
                                -side * FEATHER_WIDTH * (k + 0.5),
                                0.0,
                                -FEATHER_STEP * k,
                            );
                            let middle = root + fan * Vec3::new(0.0, -length / 2.0, 0.0);
                            commands.spawn((
                                Mesh3d(mesh.clone()),
                                MeshMaterial3d(material.clone()),
                                Transform::from_translation(middle * scale).with_rotation(fan),
                                layers.clone(),
                                ChildOf(wing),
                            ));
                        }
                    }
                }
                if let (BodyPart::Torso, Some((cloth, hem, collar, wool, hem_wool, leather))) =
                    (part, &cape)
                {
                    let (rotation, stretch) = cape_pose(0.0);
                    let joint = commands
                        .spawn((
                            WornMesh,
                            Cape { spread: 0.0 },
                            Transform::from_translation(CAPE_JOINT * scale)
                                .with_rotation(rotation)
                                .with_scale(stretch),
                            Visibility::default(),
                            layers.clone(),
                            ChildOf(entity),
                        ))
                        .id();
                    // The cloth hangs from the joint, its hem at the bottom, the collar over it
                    let pieces = [
                        (cloth, wool, Vec3::new(0.0, -CAPE_SIZE.y / 2.0, 0.0)),
                        (hem, hem_wool, Vec3::new(0.0, -CAPE_SIZE.y + 0.75, 0.0)),
                        (collar, leather, Vec3::ZERO),
                    ];
                    for (mesh, material, at) in pieces {
                        commands.spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(material.clone()),
                            Transform::from_translation(at * scale),
                            layers.clone(),
                            ChildOf(joint),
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

/// Spreads the wings of the players who glide, folds the others', and beats them on each flap
/// (`Footwork::flaps`).
pub fn spread_wings(
    time: Res<Time>,
    players: Query<(Entity, &Player), With<Worn>>,
    children: Query<&Children>,
    mut wings: Query<(&mut Wing, &mut Transform)>,
    mut flaps: Local<HashMap<PlayerId, u8>>,
) {
    let delta = time.delta_secs();
    let ease = 1.0 - (-delta * WING_EASING).exp();
    flaps.retain(|id, _| players.iter().any(|(_, player)| player.id == *id));
    for (entity, player) in &players {
        let target = f32::from(u8::from(player.is_gliding));
        let spent = player.footwork.flaps;
        let flapped = flaps
            .insert(player.id, spent)
            .is_some_and(|seen| spent > seen);
        for descendant in children.iter_descendants(entity) {
            let Ok((mut wing, mut transform)) = wings.get_mut(descendant) else {
                continue;
            };
            if flapped {
                wing.stroke = 1.0;
            }
            if wing.spread == target && wing.stroke == 0.0 {
                continue;
            }
            wing.spread += (target - wing.spread) * ease;
            if (wing.spread - target).abs() < 1e-3 {
                wing.spread = target;
            }
            wing.stroke = (wing.stroke - delta / STROKE_SECONDS).max(0.0);
            transform.rotation = wing_rotation(wing.side, wing.spread, wing.stroke);
            transform.scale = wing_scale(wing.spread);
        }
    }
}

/// Spreads the capes of the players whose cape holds a fall (`Footwork::caped`), and lets the
/// others' hang.
pub fn spread_capes(
    time: Res<Time>,
    players: Query<(Entity, &Player), With<Worn>>,
    children: Query<&Children>,
    mut capes: Query<(&mut Cape, &mut Transform)>,
) {
    let ease = 1.0 - (-time.delta_secs() * WING_EASING).exp();
    for (entity, player) in &players {
        let target = f32::from(u8::from(player.footwork.caped && !player.is_dead()));
        for descendant in children.iter_descendants(entity) {
            let Ok((mut cape, mut transform)) = capes.get_mut(descendant) else {
                continue;
            };
            if cape.spread == target {
                continue;
            }
            cape.spread += (target - cape.spread) * ease;
            if (cape.spread - target).abs() < 1e-3 {
                cape.spread = target;
            }
            let (rotation, stretch) = cape_pose(cape.spread);
            transform.rotation = rotation;
            transform.scale = stretch;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_wings_stand_out_sideways_and_mirror_each_other() {
        let tip = |side: f32, spread: f32| wing_rotation(side, spread, 0.0) * Vec3::NEG_Y;
        // folded, they hang down; spread, the right one stands out to the right
        assert!(tip(1.0, 0.0).y < -0.9);
        assert!(tip(1.0, 1.0).x > 0.8);
        let (right, left) = (tip(1.0, 1.0), tip(-1.0, 1.0));
        assert!((right.x + left.x).abs() < 1e-5 && (right.y - left.y).abs() < 1e-5);
        // Spread, the feathers trail toward the feet, behind the leading edge; folded, they
        // close over the back
        let across = |side: f32, spread: f32| wing_rotation(side, spread, 0.0) * (-side * Vec3::X);
        assert!(across(1.0, 1.0).y < -0.8 && across(-1.0, 1.0).y < -0.8);
        assert!(across(1.0, 0.0).x < -0.9 && across(-1.0, 0.0).x > 0.9);
        assert!(wing_scale(0.0).x < 0.5 && wing_scale(1.0) == Vec3::ONE);
    }

    #[test]
    fn a_flap_beats_both_wings_down_then_back() {
        let tip = |side: f32, stroke: f32| wing_rotation(side, 1.0, stroke) * Vec3::NEG_Y;
        // A quarter through the beat, both tips are down toward the belly (-Z, the ground while
        // gliding), three quarters through a little up
        for side in [1.0, -1.0] {
            let rest = tip(side, 0.0).z;
            assert!(tip(side, 0.75).z < rest - 0.3, "{side}");
            assert!(tip(side, 0.25).z > rest, "{side}");
        }
    }

    #[test]
    fn the_cape_hangs_down_the_back_and_billows_out_behind_and_up() {
        let hem = |spread: f32| cape_pose(spread).0 * Vec3::NEG_Y;
        assert!(hem(0.0).y < -0.95 && hem(0.0).z > 0.0);
        assert!(hem(1.0).z > 0.9 && hem(1.0).y > 0.0, "{}", hem(1.0));
        assert!(cape_pose(1.0).1.x > cape_pose(0.0).1.x);
    }

    #[test]
    fn each_species_dresses_the_back_with_its_own_wings() {
        for kind in [WingKind::Ember, WingKind::Storm, WingKind::Veil] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default()))
                .init_asset::<Mesh>()
                .init_asset::<StandardMaterial>()
                .init_asset::<Image>()
                .add_systems(Update, dress_models);
            let worn = Worn {
                wings: Some(kind),
                ..default()
            };
            let torso = app.world_mut().spawn(BodyPart::Torso).id();
            let body = app.world_mut().spawn_empty().add_child(torso).id();
            app.world_mut().spawn(worn).add_child(body);
            app.update();
            let wings: Vec<Entity> = app
                .world_mut()
                .query_filtered::<Entity, With<Wing>>()
                .iter(app.world())
                .collect();
            assert_eq!(wings.len(), 2, "{kind:?}");
            let feather = app.world().entity(wings[0]).get::<Children>().unwrap()[0];
            let material = app
                .world()
                .entity(feather)
                .get::<MeshMaterial3d<StandardMaterial>>()
                .unwrap()
                .0
                .clone();
            let materials = app.world().resource::<Assets<StandardMaterial>>();
            let material = materials.get(&material).unwrap();
            let look = wing_look(kind);
            let texture = material.base_color_texture.as_ref().unwrap();
            let file = texture
                .path()
                .unwrap()
                .path()
                .file_name()
                .unwrap()
                .to_owned();
            assert!(look.texture.ends_with(file.to_str().unwrap()), "{kind:?}");
            assert_eq!(
                matches!(material.alpha_mode, AlphaMode::Blend),
                kind == WingKind::Veil,
                "{kind:?}"
            );
        }
        // Every look's textures are drawn
        for kind in [WingKind::Ember, WingKind::Storm, WingKind::Veil] {
            let look = wing_look(kind);
            for path in [look.texture, look.glow] {
                let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../data")
                    .join(path.trim_start_matches("./"));
                assert!(file.exists(), "{}", file.display());
            }
        }
    }
}
