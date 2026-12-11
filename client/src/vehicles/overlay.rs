//! The builder's overlay (`docs/rfcs/vehicles.md`, Client): while the local player holds a
//! part of a vehicle, the vehicle nearest to it shows how it will move: its centre of mass, its
//! forward from the helm, the way each propeller, thruster, ion thruster and rocket nozzle
//! pushes, each wing's lift and each wheel. Drawn with gizmos of their own over the blocks, in
//! the vehicle's frame as it is drawn.

use bevy::color::palettes::css::{AQUA, DEEP_SKY_BLUE, GOLD, LIME, ORANGE, WHITE};
use bevy::prelude::*;
use shared::players::{blocks::held_item, Player};
use shared::vehicles::parts::{parts_of, PartKind};
use shared::world::ItemType;

use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::world::ClientWorldMap;

/// How near the player a vehicle shows its overlay, in blocks from its box.
const SHOWN_WITHIN: f32 = 12.0;

/// The lines of the overlay, drawn over the blocks: the centre of mass is inside the hull.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct OverlayGizmos;

pub fn overlay_plugin(app: &mut App) {
    app.init_gizmo_group::<OverlayGizmos>()
        .add_systems(Startup, configure_gizmos);
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (overlay, _) = store.config_mut::<OverlayGizmos>();
    overlay.line.width = 3.0;
    overlay.depth_bias = -1.0;
}

/// Whether `item` places a part of a vehicle.
fn is_part(item: shared::world::ItemId) -> bool {
    matches!(item.get_default_type(), ItemType::Block(id) if PartKind::of(id).is_some())
}

pub fn draw_overlay(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world: Res<ClientWorldMap>,
    frame_inputs: Res<CurrentFrameInputs>,
    mut gizmos: Gizmos<OverlayGizmos>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    if !held_item(player, &frame_inputs.0).is_some_and(is_part) {
        return;
    }
    let nearest = world
        .blocks
        .vehicles()
        .near(player.position, SHOWN_WITHIN)
        .filter_map(|(_, vehicle)| {
            let (lo, hi) = vehicle.world_box()?;
            let distance = player.position.clamp(lo, hi).distance(player.position);
            Some((distance, vehicle))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, vehicle)) = nearest else {
        return;
    };
    let pose = vehicle.pose;
    let centre = vehicle.centre_of_mass();
    gizmos.sphere(Isometry3d::from_translation(centre), 0.3, GOLD);
    for part in parts_of(vehicle.blocks()) {
        let at = pose.to_world(part.centre());
        let along = |grid: IVec3| pose.dir_to_world(grid.as_vec3());
        match part.kind {
            PartKind::Helm => {
                let forward = if part.side.y == 0 && part.side != IVec3::ZERO {
                    part.side
                } else {
                    IVec3::NEG_Z
                };
                gizmos.arrow(at, at + along(forward) * 2.0, WHITE);
            }
            // a propeller pushes along its axis, a thruster away from its nozzle
            PartKind::Propeller => {
                let axis = along(part.facing);
                gizmos.arrow(at - axis * 0.75, at + axis * 0.75, LIME);
            }
            PartKind::Thruster => {
                gizmos.arrow(at, at - along(part.facing) * 1.5, ORANGE);
            }
            // an ion thruster pushes a third as hard, on power
            PartKind::IonThruster => {
                gizmos.arrow(at, at - along(part.facing) * 0.5, AQUA);
            }
            // a ship plug reaches the cell before it, where a shore socket plugs it
            PartKind::Plug => {
                gizmos.arrow(at, at + along(part.facing) * 0.6, AQUA);
            }
            // a rocket nozzle pushes twice as hard
            PartKind::Nozzle => {
                gizmos.arrow(at, at - along(part.facing) * 3.0, ORANGE);
            }
            PartKind::Wing | PartKind::Flap => {
                gizmos.arrow(at, at + along(part.plate_normal()) * 0.8, DEEP_SKY_BLUE);
            }
            PartKind::Wheel => {
                let axle = along(part.facing);
                gizmos.circle(
                    Isometry3d::new(at, Quat::from_rotation_arc(Vec3::Z, axle)),
                    0.5,
                    WHITE,
                );
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use shared::world::BlockId;

    use super::*;

    /// A part shows in the hotbar, held for this overlay: by an icon of its own, or by the
    /// texture of its block of the same name (`materials::setup_materials`).
    #[test]
    fn every_part_of_a_vehicle_has_an_icon() {
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        let parts: Vec<BlockId> = BlockId::all()
            .filter(|id| PartKind::of(*id).is_some())
            .collect();
        assert!(!parts.is_empty());
        for part in parts {
            let has_icon = ["items", "blocks"]
                .iter()
                .any(|folder| textures.join(format!("{folder}/{part:?}.png")).is_file());
            assert!(has_icon, "{part:?}");
        }
    }
}
