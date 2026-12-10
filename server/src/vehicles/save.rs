//! The vehicles of a world on disk: `<world>/vehicles.bin`, every vehicle with its blocks (in
//! the numbers of the world, `SavedBlocks`), its pose, how it moves and its fuel. Written whole at each
//! save of the world, before its metadata, which lists the numbers of the blocks.

use std::collections::HashMap;
use std::path::Path;

use bevy::log::error;
use bevy::math::{IVec3, Vec3};
use serde::{Deserialize, Serialize};
use shared::vehicles::{Vehicle, VehicleId, VehiclePose};
use shared::world::{Chunk, ChunkMap};

use crate::world::block_numbers::SavedBlocks;

/// The file of the vehicles in the folder of a world.
pub const VEHICLES_FILE: &str = "vehicles.bin";

#[derive(Serialize, Deserialize)]
struct SavedVehicles {
    vehicles: Vec<SavedVehicle>,
}

#[derive(Serialize, Deserialize)]
struct SavedVehicle {
    id: VehicleId,
    #[serde(with = "shared::codec::wire_chunks")]
    chunks: HashMap<IVec3, Chunk>,
    pose: VehiclePose,
    velocity: Vec3,
    spin: Vec3,
    anchored: bool,
    fuel: f32,
}

/// Writes every vehicle of `chunks` into the folder of the world `dir`, their blocks in the
/// numbers of the world `blocks`, which the metadata written next lists. A world that never
/// had a vehicle writes nothing.
pub fn save_vehicles(dir: Option<&Path>, chunks: &ChunkMap, blocks: &SavedBlocks) {
    let Some(dir) = dir else {
        return;
    };
    let path = dir.join(VEHICLES_FILE);
    if chunks.vehicles().is_empty() && !path.exists() {
        return;
    }
    let saved = SavedVehicles {
        vehicles: chunks
            .vehicles()
            .iter()
            .map(|(id, vehicle)| SavedVehicle {
                id,
                chunks: vehicle
                    .chunks()
                    .into_iter()
                    .map(|(pos, chunk)| (pos, blocks.write(&chunk)))
                    .collect(),
                pose: vehicle.pose,
                velocity: vehicle.velocity,
                spin: vehicle.spin,
                anchored: vehicle.anchored,
                fuel: vehicle.fuel,
            })
            .collect(),
    };
    let part = dir.join(format!("{VEHICLES_FILE}.part"));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&part, shared::encode_stored(&saved)))
        .and_then(|()| std::fs::rename(&part, &path));
    if let Err(err) = written {
        error!("Could not save the vehicles in {}: {err}", path.display());
    }
}

/// Reads the vehicles of the world in `dir` into `chunks`, their blocks saved in the numbers of
/// the world `blocks`.
pub fn load_vehicles(dir: &Path, chunks: &mut ChunkMap, blocks: &SavedBlocks) {
    let path = dir.join(VEHICLES_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let saved = match shared::decode_stored::<SavedVehicles>(&bytes) {
        Ok(saved) => saved,
        Err(err) => {
            error!("Could not read the vehicles of {}: {err}", path.display());
            return;
        }
    };
    for saved in saved.vehicles {
        let mut vehicle = Vehicle::from_chunks(
            saved
                .chunks
                .into_iter()
                .map(|(pos, chunk)| (pos, blocks.read(chunk))),
            saved.pose,
        );
        vehicle.velocity = saved.velocity;
        vehicle.spin = saved.spin;
        vehicle.anchored = saved.anchored;
        vehicle.fuel = saved.fuel;
        if !vehicle.is_empty() {
            chunks.vehicles_mut().insert(saved.id, vehicle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_numbers::SavedNumbers;
    use shared::vehicles::parts::facing_block;
    use shared::world::{BlockData, BlockDirection, BlockId};

    #[test]
    fn a_vehicle_saved_is_loaded_back_with_its_blocks_pose_anchor_and_fuel() {
        let tmp = tempfile::tempdir().unwrap();
        let blocks = vec![
            (
                IVec3::ZERO,
                BlockData::new(BlockId::VehicleCore, BlockDirection::Front),
            ),
            (
                IVec3::new(0, 0, 1),
                BlockData::new(BlockId::OakPlanks, BlockDirection::Left),
            ),
            (
                IVec3::new(0, 0, 2),
                facing_block(BlockId::VehiclePropeller, IVec3::Y),
            ),
        ];
        let pose = VehiclePose {
            translation: Vec3::new(3.5, 70.25, -8.0),
            rotation: bevy::math::Quat::from_rotation_y(0.4),
        };
        let mut world = ChunkMap::default();
        let mut vehicle = Vehicle::from_blocks(blocks.clone(), pose);
        vehicle.anchored = true;
        vehicle.fuel = 1600.0;
        world.vehicles_mut().insert(VehicleId(42), vehicle);
        let numbers = SavedNumbers::open(None, None);
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);

        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let vehicle = loaded.vehicles().get(VehicleId(42)).expect("loaded");
        assert_eq!(vehicle.pose, pose);
        assert!(vehicle.anchored);
        assert_eq!(vehicle.fuel, 1600.0);
        assert_eq!(vehicle.blocks().collect::<Vec<_>>().len(), blocks.len());
        for (cell, block) in blocks {
            assert_eq!(vehicle.block(cell), Some(&block));
        }
    }

    #[test]
    fn a_world_whose_last_vehicle_is_gone_saves_none() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let mut world = ChunkMap::default();
        world.vehicles_mut().insert(
            VehicleId(1),
            Vehicle::from_blocks(
                [(
                    IVec3::ZERO,
                    BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
                )],
                VehiclePose::default(),
            ),
        );
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);
        world.vehicles_mut().remove(VehicleId(1));
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        assert!(loaded.vehicles().is_empty());
    }
}
