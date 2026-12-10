//! The meshes of the vehicles: each vehicle is an entity that carries its pose, and the meshes
//! of the groups of 32³ of its grid are its children, made by the terrain's mesher from the
//! grid's `ChunkMap` (`meshing::chunk_faces_at`, `group_mesh`) and drawn with the chunk
//! materials, a bucket at a time. A group is meshed again, at once, when a block of it or next
//! to it changes; a vehicle holds few blocks.
//!
//! The faces are lit as under the open sky, shaded at their corners by the blocks around them
//! (`Lighting::smooth`): a grid has no light of its own.

use std::collections::{HashMap, HashSet};

use bevy::camera::visibility::NoAutoAabb;
use bevy::prelude::*;
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::global_block_to_chunk_pos;

use super::moving::{moving_cells, spawn_moving_parts, MovingLooks};
use crate::state::GameState;
use crate::world::lighting::LightVolume;
use crate::world::meshing::{
    bucket_material, chunk_faces_at, group_mesh, Lighting, Unshown, BUCKETS,
};
use crate::world::{group_of, group_origin, ClientWorldMap, MaterialResource, GROUP_WIDTH};

/// A vehicle as drawn: its entity, and those of the meshes of its groups, by bucket.
#[derive(Default, Debug)]
struct Drawn {
    root: Option<Entity>,
    groups: HashMap<IVec3, [Option<Entity>; BUCKETS]>,
    /// The groups to mesh again.
    dirty: HashSet<IVec3>,
    /// The entities of its propellers and wheels (`moving`).
    moving: Vec<Entity>,
}

/// The vehicles drawn.
#[derive(Resource, Default, Debug)]
pub struct VehicleMeshes {
    drawn: HashMap<VehicleId, Drawn>,
}

/// Marks the entity of a vehicle, whose children are the meshes of its groups.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleRoot;

impl VehicleMeshes {
    /// The entity of the vehicle `id`, once its first group is meshed.
    pub fn root(&self, id: VehicleId) -> Option<Entity> {
        self.drawn.get(&id)?.root
    }

    /// Takes the vehicle `id` off the screen.
    pub fn forget(&mut self, id: VehicleId, commands: &mut Commands) {
        if let Some(root) = self.drawn.remove(&id).and_then(|drawn| drawn.root) {
            commands.entity(root).despawn();
        }
    }

    /// Meshes every group of the vehicle.
    pub fn all_dirty(&mut self, id: VehicleId, vehicle: &Vehicle) {
        let drawn = self.drawn.entry(id).or_default();
        drawn.dirty.extend(
            vehicle
                .chunks()
                .keys()
                .map(|chunk_pos| group_of(*chunk_pos)),
        );
    }

    /// Meshes again the groups of the vehicle whose faces the cells `cells` changed: theirs, and
    /// those of the cells beside them.
    pub fn cells_dirty(&mut self, id: VehicleId, cells: &[IVec3]) {
        let drawn = self.drawn.entry(id).or_default();
        for cell in cells {
            for offset in [
                IVec3::ZERO,
                IVec3::X,
                IVec3::NEG_X,
                IVec3::Y,
                IVec3::NEG_Y,
                IVec3::Z,
                IVec3::NEG_Z,
            ] {
                drawn
                    .dirty
                    .insert(group_of(global_block_to_chunk_pos(&(*cell + offset))));
            }
        }
    }
}

/// Meshes the groups of the vehicles that changed, all but their moving parts, and draws those
/// again (`moving`).
#[allow(clippy::too_many_arguments)]
pub(super) fn mesh_vehicles(
    world: Res<ClientWorldMap>,
    mut vehicle_meshes: ResMut<VehicleMeshes>,
    material_resource: Res<MaterialResource>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    asset_server: Res<AssetServer>,
    mut moving_looks: Local<Option<MovingLooks>>,
) {
    let Some(textures) = material_resource.blocks.as_ref() else {
        return;
    };
    let moving_looks = moving_looks
        .get_or_insert_with(|| MovingLooks::new(&mut meshes, &mut materials, &asset_server));
    let looks = &textures.looks;
    let volume = LightVolume::open_sky();
    let lighting = Lighting {
        volume: &volume,
        smooth: true,
        merge_dark: false,
    };
    let unshown = Unshown::default();
    for (id, drawn) in vehicle_meshes.drawn.iter_mut() {
        if drawn.dirty.is_empty() {
            continue;
        }
        let Some(vehicle) = world.blocks.vehicles().get(*id) else {
            continue;
        };
        shared::perf_scope!("client.vehicles.mesh");
        let root = *drawn.root.get_or_insert_with(|| {
            commands
                .spawn((
                    Name::new("Vehicle"),
                    VehicleRoot,
                    Transform {
                        translation: vehicle.pose.translation,
                        rotation: vehicle.pose.rotation,
                        scale: Vec3::ONE,
                    },
                    Visibility::Visible,
                    DespawnOnExit(GameState::Game),
                ))
                .id()
        });
        // The grid as meshed: without its moving parts, drawn apart
        let moving = moving_cells(vehicle);
        let shown = if moving.is_empty() {
            std::borrow::Cow::Borrowed(&vehicle.grid)
        } else {
            let mut grid = vehicle.grid.clone();
            for cell in &moving {
                grid.remove_block(*cell);
            }
            std::borrow::Cow::Owned(grid)
        };
        for entity in std::mem::take(&mut drawn.moving) {
            commands.entity(entity).despawn();
        }
        drawn.moving = spawn_moving_parts(*id, vehicle, root, moving_looks, &mut commands);
        for group in std::mem::take(&mut drawn.dirty) {
            let first = group * GROUP_WIDTH;
            let mut faces = Vec::new();
            for x in 0..GROUP_WIDTH {
                for y in 0..GROUP_WIDTH {
                    for z in 0..GROUP_WIDTH {
                        let chunk_pos = first + IVec3::new(x, y, z);
                        if let Some(chunk_faces) =
                            chunk_faces_at(&shown, chunk_pos, looks, lighting, &unshown)
                        {
                            faces.push((chunk_pos, chunk_faces));
                        }
                    }
                }
            }
            let origin = group_origin(group);
            let group_meshes = group_mesh(faces, origin, looks);
            let entities = drawn.groups.entry(group).or_default();
            for (bucket, mesh) in group_meshes.solid.into_iter().enumerate() {
                match (mesh, entities[bucket]) {
                    (Some((mesh, aabb)), Some(entity)) => {
                        commands
                            .entity(entity)
                            .insert((Mesh3d(meshes.add(mesh)), aabb));
                    }
                    (Some((mesh, aabb)), None) => {
                        let Some(material) = material_resource
                            .chunk_materials
                            .get(&bucket_material(bucket))
                        else {
                            continue;
                        };
                        let entity = commands
                            .spawn((
                                Transform::from_translation(origin.as_vec3()),
                                Visibility::Inherited,
                                Mesh3d(meshes.add(mesh)),
                                MeshMaterial3d(material.clone()),
                                aabb,
                                NoAutoAabb,
                                ChildOf(root),
                            ))
                            .id();
                        entities[bucket] = Some(entity);
                    }
                    (None, Some(entity)) => {
                        commands.entity(entity).despawn();
                        entities[bucket] = None;
                    }
                    (None, None) => {}
                }
            }
        }
    }
}
