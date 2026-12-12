//! `/vehicle` (`docs/rfcs/vehicles.md`, Commands and blueprints): an operator's command that
//! launches a vehicle from a blueprint in front of its author, saves the nearest one as a
//! blueprint, anchors or frees it, removes it, or lists them.
//!
//! The blueprints are those players saved, `<game folder>/blueprints/<name>.ron`, then the
//! prefabs shipped in `assets/vehicles/`, built into the server.

use std::path::Path;

use bevy::math::{IVec3, Quat, Vec3};
use rand::Rng;
use shared::players::PLAYER_HEIGHT;
use shared::vehicles::blueprint::Blueprint;
use shared::vehicles::{Vehicle, VehicleId, VehiclePose, MAX_VEHICLES};
use shared::world::ChunkMap;

use crate::world::data::ServerWorldMap;

/// The folder of the game folder the players' blueprints are saved in.
pub const BLUEPRINTS_DIR: &str = "blueprints";

/// The prefabs, by name.
pub const PREFABS: &[(&str, &str)] = &[
    ("raft", include_str!("../../../assets/vehicles/raft.ron")),
    (
        "motorboat",
        include_str!("../../../assets/vehicles/motorboat.ron"),
    ),
    ("buggy", include_str!("../../../assets/vehicles/buggy.ron")),
    (
        "biplane",
        include_str!("../../../assets/vehicles/biplane.ron"),
    ),
    (
        "airship",
        include_str!("../../../assets/vehicles/airship.ron"),
    ),
    (
        "sparrow",
        include_str!("../../../assets/vehicles/sparrow.ron"),
    ),
];

/// How far a vehicle may be from the author of a command that acts on the nearest one.
const NEAREST_REACH: f32 = 24.0;

/// What `/vehicle` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VehicleCommand {
    /// `/vehicle spawn <name>`
    Spawn(String),
    /// `/vehicle save <name>`
    Save(String),
    /// `/vehicle anchor`: anchors the nearest vehicle, or frees it.
    Anchor,
    /// `/vehicle remove`
    Remove,
    /// `/vehicle list`
    List,
}

/// Whether `name` may name a blueprint: 1 to 32 of a-z, 0-9, `_` and `-`.
pub fn is_blueprint_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Reads the words after `/vehicle`.
pub fn parse(words: &[&str]) -> Option<Result<VehicleCommand, String>> {
    let named = |name: &str, command: fn(String) -> VehicleCommand| {
        if is_blueprint_name(name) {
            Ok(command(name.to_string()))
        } else {
            Err(format!(
                "Invalid name: {name} (1 to 32 of a-z, 0-9, _ and -)"
            ))
        }
    };
    Some(match words {
        ["spawn", name] => named(name, VehicleCommand::Spawn),
        ["save", name] => named(name, VehicleCommand::Save),
        ["anchor"] => Ok(VehicleCommand::Anchor),
        ["remove"] => Ok(VehicleCommand::Remove),
        ["list"] => Ok(VehicleCommand::List),
        _ => return None,
    })
}

/// Runs `/vehicle` for the player `author`: its answer.
pub fn run(
    world_map: &mut ServerWorldMap,
    author: u64,
    game_folder: &Path,
    command: VehicleCommand,
) -> String {
    let Some(player) = world_map.players.get(&author) else {
        return String::new();
    };
    let feet = player.position - Vec3::Y * PLAYER_HEIGHT / 2.0;
    let look = player.camera_transform.forward().as_vec3();
    let sky_anchor = player.sky_anchor;
    match command {
        VehicleCommand::Spawn(name) => {
            if world_map.chunks.vehicles().len() >= MAX_VEHICLES {
                return format!("The world holds {MAX_VEHICLES} vehicles already");
            }
            let blueprint = match blueprint(game_folder, &name) {
                Ok(blueprint) => blueprint,
                Err(err) => return err,
            };
            let blocks = match blueprint.blocks() {
                Ok(blocks) if !blocks.is_empty() => blocks,
                Ok(_) => return format!("The blueprint {name} is empty"),
                Err(err) => return format!("The blueprint {name} cannot be read: {err}"),
            };
            let id = new_id(&world_map.chunks);
            let mut vehicle = place(&world_map.chunks, blocks, feet, look);
            // two bodies born in each other are thrown apart, and torn
            if overlaps_vehicles(&world_map.chunks, &vehicle) {
                return format!("Another vehicle is in the way of the {name}: turn away from it");
            }
            vehicle.sky_anchor = sky_anchor;
            // a prefab is launched ready to go, its fuel and its ergol full
            vehicle.fuel = shared::vehicles::fuel::MAX_FUEL;
            vehicle.set_ergol(shared::vehicles::ergol::capacity(&vehicle));
            let count = vehicle.len();
            world_map.chunks.vehicles_mut().insert(id, vehicle);
            format!("Launched the {name} ({count} blocks)")
        }
        VehicleCommand::Save(name) => {
            let Some((_, vehicle)) = nearest(&world_map.chunks, feet) else {
                return "No vehicle near you".to_string();
            };
            let blocks: Vec<_> = vehicle.blocks().collect();
            let text = Blueprint::of_blocks(&blocks).to_ron();
            let dir = game_folder.join(BLUEPRINTS_DIR);
            let file = dir.join(format!("{name}.ron"));
            match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, text)) {
                Ok(()) => format!(
                    "Saved the blueprint {name} ({} blocks) to {}",
                    blocks.len(),
                    file.display()
                ),
                Err(err) => format!("Could not save the blueprint {name}: {err}"),
            }
        }
        VehicleCommand::Anchor => {
            let Some((id, _)) = nearest(&world_map.chunks, feet) else {
                return "No vehicle near you".to_string();
            };
            let Some(vehicle) = world_map.chunks.vehicles_mut().get_mut(id) else {
                return String::new();
            };
            vehicle.anchored = !vehicle.anchored;
            if vehicle.anchored {
                "Anchored the vehicle".to_string()
            } else {
                "Freed the vehicle".to_string()
            }
        }
        VehicleCommand::Remove => {
            let Some((id, _)) = nearest(&world_map.chunks, feet) else {
                return "No vehicle near you".to_string();
            };
            world_map.chunks.vehicles_mut().remove(id);
            "Removed the vehicle".to_string()
        }
        VehicleCommand::List => {
            let vehicles = world_map.chunks.vehicles();
            if vehicles.is_empty() {
                return "No vehicle in this world".to_string();
            }
            let mut lines = vec![format!("{} vehicles:", vehicles.len())];
            for (id, vehicle) in vehicles.iter() {
                let at = vehicle.centre_of_mass();
                lines.push(format!(
                    "#{} {} blocks at {:.0} {:.0} {:.0}, {:.0} blocks away{}",
                    id.0 % 10_000,
                    vehicle.len(),
                    at.x,
                    at.y,
                    at.z,
                    at.distance(feet),
                    if vehicle.anchored { ", anchored" } else { "" }
                ));
            }
            lines.join("\n")
        }
    }
}

/// The blueprint `name`: a player's, else a prefab.
fn blueprint(game_folder: &Path, name: &str) -> Result<Blueprint, String> {
    let file = game_folder.join(BLUEPRINTS_DIR).join(format!("{name}.ron"));
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(_) => match PREFABS.iter().find(|(prefab, _)| *prefab == name) {
            Some((_, text)) => text.to_string(),
            None => {
                let names: Vec<&str> = PREFABS.iter().map(|(name, _)| *name).collect();
                return Err(format!(
                    "No blueprint is named {name}: the prefabs are {}",
                    names.join(", ")
                ));
            }
        },
    };
    Blueprint::parse(&text).map_err(|err| format!("The blueprint {name} cannot be read: {err}"))
}

/// A number no vehicle of the world has.
pub(crate) fn new_id(chunks: &ChunkMap) -> VehicleId {
    let mut rng = rand::thread_rng();
    loop {
        let id = VehicleId(rng.gen());
        if !chunks.vehicles().contains(id) {
            return id;
        }
    }
}

/// The vehicle nearest to `at` within `NEAREST_REACH`, from the nearest point of its box.
fn nearest(chunks: &ChunkMap, at: Vec3) -> Option<(VehicleId, &Vehicle)> {
    chunks
        .vehicles()
        .iter()
        .filter_map(|(id, vehicle)| {
            let (lo, hi) = vehicle.world_box()?;
            Some((at.clamp(lo, hi).distance(at), id, vehicle))
        })
        .filter(|(distance, ..)| *distance <= NEAREST_REACH)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id, vehicle)| (id, vehicle))
}

/// The vehicle of `blocks` in front of a player standing at `feet` and looking along `look`:
/// turned so that its forward (its grid's `-Z`) is the player's nearest quarter, its bottom at
/// the player's feet, its near end a few blocks away, and raised out of the ground.
fn place(
    chunks: &ChunkMap,
    blocks: Vec<(IVec3, shared::world::BlockData)>,
    feet: Vec3,
    look: Vec3,
) -> Vehicle {
    let flat = Vec3::new(look.x, 0.0, look.z).normalize_or(Vec3::NEG_Z);
    let quarters = (f32::atan2(-flat.x, -flat.z) / std::f32::consts::FRAC_PI_2).round();
    let rotation = Quat::from_rotation_y(quarters * std::f32::consts::FRAC_PI_2);
    let mut vehicle = Vehicle::from_blocks(
        blocks,
        VehiclePose {
            translation: Vec3::ZERO,
            rotation,
        },
    );
    let Some((lo, hi)) = vehicle.world_box() else {
        return vehicle;
    };
    let half = (hi - lo) / 2.0;
    let reach = half.x.max(half.z) + 3.0;
    let centre = feet + flat * reach;
    let mut translation = Vec3::new(
        centre.x - (lo.x + half.x),
        feet.y.floor() - lo.y,
        centre.z - (lo.z + half.z),
    );
    translation = translation.floor();
    for _ in 0..48 {
        vehicle.pose.translation = translation;
        if !overlaps_terrain(chunks, &vehicle) {
            break;
        }
        translation.y += 1.0;
    }
    vehicle
}

/// Whether a block of the vehicle, at its pose, is in a solid block of the world.
fn overlaps_terrain(chunks: &ChunkMap, vehicle: &Vehicle) -> bool {
    vehicle.blocks().any(|(cell, _)| {
        let at = vehicle.pose.to_world(cell.as_vec3() + Vec3::splat(0.5));
        chunks
            .get_block(at.floor().as_ivec3())
            .is_some_and(|block| block.get_hitbox() != shared::world::BlockHitbox::None)
    })
}

/// The room, in blocks, kept between a vehicle launched and the others.
const SPAWN_ROOM: f32 = 1.0;

/// Whether the box of the vehicle, at its pose, comes within `SPAWN_ROOM` of the box of a
/// vehicle of the world: launched into the room between its blocks, or against them.
fn overlaps_vehicles(chunks: &ChunkMap, vehicle: &Vehicle) -> bool {
    let Some((lo, hi)) = vehicle.world_box() else {
        return false;
    };
    let (lo, hi) = (lo - SPAWN_ROOM, hi + SPAWN_ROOM);
    chunks.vehicles().iter().any(|(_, other)| {
        other.world_box().is_some_and(|(other_lo, other_hi)| {
            lo.cmplt(other_hi).all() && hi.cmpgt(other_lo).all()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bug caught: a vehicle launched into another, both thrown apart and torn, their
    /// pieces flung far.
    #[test]
    fn a_vehicle_launched_into_another_is_refused_and_one_launched_beside_it_is_not() {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-64, -16, -64), IVec3::new(63, 31, 63)),
            ..Default::default()
        };
        let player = shared::players::Player::new(
            1,
            "Ann".into(),
            Vec3::new(0.5, 1.0, 0.5),
            Default::default(),
        );
        world_map.players.insert(1, player);
        let folder = tempfile::tempdir().unwrap();
        let spawn = |world_map: &mut ServerWorldMap| {
            run(
                world_map,
                1,
                folder.path(),
                VehicleCommand::Spawn("buggy".into()),
            )
        };
        spawn(&mut world_map);
        assert_eq!(world_map.chunks.vehicles().len(), 1);
        let answer = spawn(&mut world_map);
        assert_eq!(world_map.chunks.vehicles().len(), 1, "{answer}");

        // turned the other way, it is launched
        world_map.players.get_mut(&1).unwrap().camera_transform =
            bevy::prelude::Transform::default().looking_to(Vec3::Z, Vec3::Y);
        let answer = spawn(&mut world_map);
        assert_eq!(world_map.chunks.vehicles().len(), 2, "{answer}");
    }

    /// The bug caught: a vehicle launched across another, in the room its blocks leave (a frame
    /// round an empty middle, wheels apart), or against it, the two bodies thrown apart.
    #[test]
    fn a_vehicle_launched_across_or_against_another_is_refused_and_one_apart_is_not() {
        use shared::world::{BlockData, BlockDirection, BlockId};
        let vehicle_of = |cells: &[IVec3], at: Vec3| {
            let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
            Vehicle::from_blocks(
                cells.iter().map(|cell| (*cell, planks)),
                VehiclePose::at(at),
            )
        };
        let frame: Vec<IVec3> = (0..5)
            .flat_map(|x| (0..5).map(move |z| IVec3::new(x, 0, z)))
            .filter(|cell| cell.x % 4 == 0 || cell.z % 4 == 0)
            .collect();
        let mut chunks = ChunkMap::default();
        chunks
            .vehicles_mut()
            .insert(VehicleId(1), vehicle_of(&frame, Vec3::ZERO));
        let block = |x: f32| vehicle_of(&[IVec3::ZERO], Vec3::new(x, 0.0, 2.0));
        assert!(overlaps_vehicles(&chunks, &block(2.0)), "in its middle");
        assert!(overlaps_vehicles(&chunks, &block(5.5)), "against its side");
        assert!(!overlaps_vehicles(&chunks, &block(8.0)), "apart");
    }

    /// A prefab launches as one vehicle, its parts held by faces (a block touching it by an edge
    /// alone splits off and falls), with a core and a helm apart: a click at the helm that
    /// strays onto a core beside it would drop the anchor.
    #[test]
    fn every_prefab_reads_into_one_vehicle_with_a_core_apart_from_its_helm() {
        use shared::vehicles::parts::PartKind;
        for (name, text) in PREFABS {
            let blocks = Blueprint::parse(text)
                .and_then(|blueprint| blueprint.blocks())
                .unwrap_or_else(|err| panic!("{name}: {err}"));
            let cells = |part: PartKind| -> Vec<IVec3> {
                blocks
                    .iter()
                    .filter(|(_, block)| PartKind::of(block.id) == Some(part))
                    .map(|(cell, _)| *cell)
                    .collect()
            };
            // a cockpit is a helm
            let (cores, helms) = (cells(PartKind::Core), cells(PartKind::Helm));
            assert!(!cores.is_empty() && !helms.is_empty(), "{name}");
            for (core, helm) in cores.iter().flat_map(|c| helms.iter().map(move |h| (c, h))) {
                assert!(
                    (*core - *helm).abs().max_element() > 1,
                    "{name}: the core at {core} touches the helm at {helm}"
                );
            }
            let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::default());
            let pieces = vehicle.split_off();
            assert!(
                pieces.is_empty(),
                "{name}: {} blocks split off",
                pieces.iter().map(Vehicle::len).sum::<usize>()
            );
        }
    }

    #[test]
    fn a_vehicle_launched_against_a_hill_is_raised_out_of_it() {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 31, 31));
        chunks.fill_box(
            IVec3::new(-32, -4, -32),
            IVec3::new(31, 5, 31),
            shared::world::BlockId::Stone,
        );
        let blocks = Blueprint::parse(PREFABS[0].1).unwrap().blocks().unwrap();
        let vehicle = place(&chunks, blocks, Vec3::new(0.5, 0.0, 0.5), Vec3::NEG_Z);
        assert!(!overlaps_terrain(&chunks, &vehicle));
        let (lo, _) = vehicle.world_box().unwrap();
        assert!(lo.y >= 6.0, "above the hill: {lo}");
    }

    /// The bug looked for: a vehicle launched by a player looking at the sky (or at its feet)
    /// thrown far, at the end of where it looks. It is launched where looking ahead does.
    #[test]
    fn a_vehicle_launched_looking_up_or_down_lands_where_looking_ahead_does() {
        let chunks = ChunkMap::default();
        let blocks = Blueprint::parse(PREFABS[0].1).unwrap().blocks().unwrap();
        let feet = Vec3::new(3.5, 70.0, -8.5);
        for (look, ahead) in [
            (Vec3::Y, Vec3::NEG_Z),
            (Vec3::NEG_Y, Vec3::NEG_Z),
            (Vec3::new(0.01, 1.0, 0.0), Vec3::X),
            (Vec3::new(0.0, -1.0, 0.02), Vec3::Z),
        ] {
            let up = place(&chunks, blocks.clone(), feet, look.normalize());
            let level = place(&chunks, blocks.clone(), feet, ahead);
            assert!(
                up.centre_of_mass().distance(level.centre_of_mass()) < 1e-3,
                "{look}: {} instead of {}",
                up.centre_of_mass(),
                level.centre_of_mass()
            );
        }
    }

    #[test]
    fn a_vehicle_launched_faces_where_its_author_looks() {
        let chunks = ChunkMap::default();
        let blocks = Blueprint::parse(PREFABS[0].1).unwrap().blocks().unwrap();
        for look in [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Z,
            Vec3::NEG_Z,
            Vec3::new(0.9, -0.3, 0.2),
        ] {
            let vehicle = place(&chunks, blocks.clone(), Vec3::ZERO, look);
            let forward = vehicle.pose.dir_to_world(Vec3::NEG_Z);
            let flat = Vec3::new(look.x, 0.0, look.z).normalize();
            assert!(forward.dot(flat) > 0.7, "{look}: forward {forward}");
            let centre = vehicle.centre_of_mass();
            assert!(
                (centre - Vec3::ZERO).dot(flat) > 2.0,
                "in front of the author"
            );
        }
    }
}
