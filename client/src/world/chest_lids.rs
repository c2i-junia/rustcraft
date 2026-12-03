//! The lids of the chests open near the player, as the server tells of them
//! (`ServerToClientMessage::ChestLids`): the lid of each swings open about the hinge at its
//! back, up to a right angle in a quarter of a second, eased as in Minecraft, stays open while
//! some player has the chest open, and swings shut once the last one closed it. Both halves of
//! a large chest open as one lid.
//!
//! A chest closed is a block of the chunk meshes. While its lid moves or stands open it is a
//! model of its own instead, its body and its lid (`BlockLooks::chest_meshes`), drawn with the
//! chunk material in the light of its cell: its cells go into `ChunkMap::open_lids`, which the
//! meshes leave empty, and its chunks are meshed again, once as it opens and once after it
//! closed, never while it moves. The model is a hair smaller than its cells, so that it hides
//! behind the block while the chunk mesh still draws it.

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

use bevy::{
    prelude::*,
    tasks::{block_on, futures_lite::future, Task},
};
use shared::world::{global_block_to_chunk_pos, large_chest, BlockData, BlockId, ChunkMap};

use crate::dropped_items::light::{light_at, light_chunk};
use crate::state::GameState;
use crate::world::lighting::{LightVolume, WorldSurfaces};
use crate::world::meshing::{item_light, CHEST_LID_BOTTOM};
use crate::world::render::chunks_touched_by_block;
use crate::world::{
    ClientWorldMap, GlobalMaterial, MaterialResource, WorldRenderRequestUpdateEvent,
};

/// How far a lid opens: a right angle.
pub const LID_OPEN_ANGLE: f32 = FRAC_PI_2;
/// How long a lid takes to open or to close, in seconds.
pub const LID_SWING_SECONDS: f32 = 0.25;
/// How long the model of a chest closed stays after its cells went back to the chunk meshes, in
/// seconds: until they are drawn again, as a mesh takes a few frames.
const LINGER_SECONDS: f32 = 0.5;
/// How big the model of a chest is drawn, of its cells: a hair smaller, behind their faces.
const MODEL_SCALE: f32 = 0.998;

/// The chests the server said are open near the player, by the chest of their lid
/// (`shared::world::chest_lid`).
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct OpenLids(pub Vec<IVec3>);

/// How far a lid that is `progress` open (0 shut, 1 open) is after `dt` more seconds, opening
/// if `open`, else closing: it goes from one to the other in `LID_SWING_SECONDS`.
pub fn lid_progress(progress: f32, open: bool, dt: f32) -> f32 {
    let step = dt / LID_SWING_SECONDS;
    if open {
        (progress + step).min(1.0)
    } else {
        (progress - step).max(0.0)
    }
}

/// The angle a lid `progress` open stands at, in radians: fast at first, slowing as it nears
/// the end, as Minecraft eases it (`1 - (1 - t)³`), opening as closing.
pub fn lid_angle(progress: f32) -> f32 {
    let rest = 1.0 - progress.clamp(0.0, 1.0);
    LID_OPEN_ANGLE * (1.0 - rest * rest * rest)
}

/// The cells of the chest whose lid is the chest at `lid`: the two halves of a large chest, or
/// the chest alone. None where there is no chest.
pub fn lid_cells(world: &ChunkMap, lid: IVec3) -> Vec<IVec3> {
    if world.get_block(lid).map(|block| block.id) != Some(BlockId::Chest) {
        return Vec::new();
    }
    match large_chest(world, lid) {
        Some((first, second)) => vec![first, second],
        None => vec![lid],
    }
}

/// The turn of a chest of `block`'s direction about the vertical axis through its cell, as the
/// chunk meshes turn it (`meshing::rotate_vertices`).
fn turn_of(block: &BlockData) -> Quat {
    let [x, z] = block.direction.turn([0.0, 1.0]);
    Quat::from_rotation_y(x.atan2(z))
}

/// A lid drawn: how far it is open, and its model once it has one.
#[derive(Default)]
struct Lid {
    progress: f32,
    /// The cells it is drawn in, given to the model (`ChunkMap::open_lids`).
    cells: Vec<IVec3>,
    model: Option<Entity>,
    /// The entities of the lids of its halves, turned about their hinges.
    hinges: Vec<Entity>,
    /// The light of its chunk, being worked out before its model is made.
    light: Option<Task<LightVolume>>,
    /// Since when its cells went back to the chunk meshes, closed, in seconds.
    closed_for: Option<f32>,
}

/// The lids drawn, by the chest of each lid.
#[derive(Resource, Default)]
struct Lids(HashMap<IVec3, Lid>);

/// The root of the model of a chest drawn open.
#[derive(Component)]
struct LidModel;

/// Meshes again the chunks the blocks at `cells` are drawn in.
fn remesh(cells: &[IVec3], render: &mut MessageWriter<WorldRenderRequestUpdateEvent>) {
    let mut chunks: Vec<IVec3> = cells
        .iter()
        .flat_map(|cell| chunks_touched_by_block(*cell))
        .collect();
    chunks.sort_by_key(|c| (c.x, c.y, c.z));
    chunks.dedup();
    for chunk in chunks {
        render.write(WorldRenderRequestUpdateEvent::ChunkToReload(chunk));
    }
}

/// Opens and closes the lids of the chests as the server says, and turns them.
#[allow(clippy::too_many_arguments)]
fn swing_lids(
    mut commands: Commands,
    time: Res<Time>,
    open: Res<OpenLids>,
    mut lids: ResMut<Lids>,
    mut world: ResMut<ClientWorldMap>,
    materials: Res<MaterialResource>,
    surfaces: Option<Res<WorldSurfaces>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut hinges: Query<&mut Transform>,
    mut render: MessageWriter<WorldRenderRequestUpdateEvent>,
) {
    if open.0.is_empty() && lids.0.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    for lid in &open.0 {
        lids.0.entry(*lid).or_default();
    }
    let world = &mut *world;
    lids.0.retain(|at, lid| {
        let cells = lid_cells(&world.blocks, *at);
        let wanted = open.0.contains(at) && !cells.is_empty();
        // a chest broken, joined to another or gone with its chunk: drawn by the chunks again
        if lid.model.is_some() && cells != lid.cells {
            for cell in &lid.cells {
                world.blocks.open_lids.remove(cell);
            }
            remesh(&lid.cells, &mut render);
            if let Some(model) = lid.model.take() {
                commands.entity(model).despawn();
            }
            return false;
        }
        if lid.model.is_none() {
            if !wanted {
                return false;
            }
            // made once the light of its chunk is known
            let task = lid.light.get_or_insert_with(|| {
                let surfaces = surfaces.as_ref().and_then(|surfaces| surfaces.0.clone());
                light_chunk(&world.blocks, global_block_to_chunk_pos(at), surfaces)
            });
            let Some(volume) = block_on(future::poll_once(task)) else {
                return true;
            };
            lid.light = None;
            let (Some(blocks), Some(material)) = (
                materials.blocks.as_ref(),
                materials.chunk_materials.get(&GlobalMaterial::Blocks),
            ) else {
                return true;
            };
            let light = item_light(light_at(&volume, at.as_vec3() + Vec3::splat(0.5)));
            let mut root = commands.spawn((
                LidModel,
                Transform::default(),
                Visibility::default(),
                DespawnOnExit(GameState::Game),
            ));
            let mut hinge_ids = Vec::new();
            for cell in &cells {
                let Some(block) = world.blocks.get_block(*cell).copied() else {
                    continue;
                };
                let (body, top) = blocks.looks.chest_meshes(&block, light);
                root.with_children(|root| {
                    let half =
                        Transform::from_translation(cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
                            .with_rotation(turn_of(&block))
                            .with_scale(Vec3::splat(MODEL_SCALE));
                    root.spawn((half, Visibility::default()))
                        .with_children(|half| {
                            if let Some(body) = body {
                                half.spawn((
                                    Mesh3d(meshes.add(body)),
                                    MeshMaterial3d(material.clone()),
                                ));
                            }
                            // the hinge, along the back of the bottom of the lid
                            let mut hinge = half.spawn((
                                Transform::from_xyz(0.0, CHEST_LID_BOTTOM, 0.5),
                                Visibility::default(),
                            ));
                            if let Some(top) = top {
                                hinge.with_child((
                                    Mesh3d(meshes.add(top)),
                                    MeshMaterial3d(material.clone()),
                                ));
                            }
                            hinge_ids.push(hinge.id());
                        });
                });
            }
            lid.model = Some(root.id());
            lid.hinges = hinge_ids;
            lid.cells = cells;
            lid.closed_for = None;
            world.blocks.open_lids.extend(lid.cells.iter().copied());
            remesh(&lid.cells, &mut render);
        }
        lid.progress = lid_progress(lid.progress, wanted, dt);
        let turn = Quat::from_rotation_x(lid_angle(lid.progress));
        for hinge in &lid.hinges {
            if let Ok(mut transform) = hinges.get_mut(*hinge) {
                transform.rotation = turn;
            }
        }
        // shut: its cells go back to the chunk meshes, and the model a moment later
        if lid.progress > 0.0 || wanted {
            if lid.closed_for.take().is_some() {
                world.blocks.open_lids.extend(lid.cells.iter().copied());
                remesh(&lid.cells, &mut render);
            }
            return true;
        }
        match &mut lid.closed_for {
            None => {
                for cell in &lid.cells {
                    world.blocks.open_lids.remove(cell);
                }
                remesh(&lid.cells, &mut render);
                lid.closed_for = Some(0.0);
                true
            }
            Some(closed_for) => {
                *closed_for += dt;
                if *closed_for < LINGER_SECONDS {
                    return true;
                }
                if let Some(model) = lid.model.take() {
                    commands.entity(model).despawn();
                }
                false
            }
        }
    });
}

/// Forgets the lids of the world left.
fn forget_lids(mut commands: Commands, mut world: ResMut<ClientWorldMap>) {
    commands.insert_resource(OpenLids::default());
    commands.insert_resource(Lids::default());
    world.blocks.open_lids.clear();
}

pub fn chest_lids_plugin(app: &mut App) {
    app.init_resource::<OpenLids>()
        .init_resource::<Lids>()
        .add_systems(OnExit(GameState::Game), forget_lids)
        .add_systems(Update, swing_lids.run_if(in_state(GameState::Game)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::meshing::rotate_vertices;
    use shared::world::{join_placed_chest, BlockDirection};

    #[test]
    fn a_lid_swings_open_in_a_quarter_of_a_second_eased_and_shut_as_fast() {
        let frame = 1.0 / 60.0;
        let mut progress = 0.0;
        let mut angles = vec![lid_angle(progress)];
        let mut frames = 0;
        while progress < 1.0 {
            progress = lid_progress(progress, true, frame);
            angles.push(lid_angle(progress));
            frames += 1;
        }
        assert_eq!(frames, 15, "a quarter of a second at 60 frames a second");
        assert_eq!(angles[0], 0.0);
        assert!((angles[frames] - FRAC_PI_2).abs() < 1e-6);
        // ever wider, by ever smaller steps
        let steps: Vec<f32> = angles.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(steps.iter().all(|step| *step > 0.0), "{steps:?}");
        assert!(steps.windows(2).all(|w| w[1] < w[0]), "{steps:?}");
        // halfway in time, more than halfway open
        assert!(lid_angle(0.5) > FRAC_PI_2 * 0.8);
        // it stays open, then shuts in as long
        assert_eq!(lid_progress(1.0, true, 1.0), 1.0);
        assert_eq!(lid_progress(1.0, false, LID_SWING_SECONDS / 2.0), 0.5);
        assert_eq!(lid_progress(0.5, false, LID_SWING_SECONDS), 0.0);
        assert_eq!(lid_angle(0.0), 0.0);
    }

    #[test]
    fn a_lid_opens_upward_from_the_front() {
        // the front edge of the lid, a block before its hinge, rises as it opens
        let front = Vec3::new(0.0, 0.0, -1.0);
        let raised = Quat::from_rotation_x(lid_angle(1.0)) * front;
        assert!((raised - Vec3::Y).length() < 1e-5, "{raised}");
    }

    #[test]
    fn a_large_chest_opens_as_one_lid_over_its_two_halves() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(16));
        let (west, east, alone) = (
            IVec3::new(0, 1, 0),
            IVec3::new(1, 1, 0),
            IVec3::new(5, 1, 0),
        );
        for pos in [west, east, alone] {
            world.set_block(pos, BlockData::new(BlockId::Chest, BlockDirection::Front));
            join_placed_chest(&mut world, pos);
        }
        // the server names the lid of a large chest by its first half, whichever was opened
        assert_eq!(shared::world::chest_lid(&world, east), west);
        assert_eq!(lid_cells(&world, west), vec![west, east]);
        assert_eq!(lid_cells(&world, alone), vec![alone]);
        assert_eq!(lid_cells(&world, IVec3::new(9, 1, 0)), Vec::<IVec3>::new());
        // the two halves face alike: their hinges lie on one line, at the back of both
        let hinge = |cell: IVec3| {
            let block = world.get_block(cell).unwrap();
            cell.as_vec3()
                + Vec3::new(0.5, 0.0, 0.5)
                + turn_of(block) * Vec3::new(0.0, CHEST_LID_BOTTOM, 0.5)
        };
        assert_eq!(hinge(west).yz(), hinge(east).yz());
        assert_eq!(hinge(west).z, 1.0);
    }

    #[test]
    fn the_halves_of_a_large_chest_turned_any_way_share_one_hinge() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let front = direction.offset();
            let along = IVec3::new(-front.z, 0, front.x);
            for side in [along, -along] {
                let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(16));
                let first = IVec3::new(0, 1, 0);
                for pos in [first, first + side] {
                    world.set_block(pos, BlockData::new(BlockId::Chest, direction));
                    join_placed_chest(&mut world, pos);
                }
                let lid = shared::world::chest_lid(&world, first + side);
                let cells = lid_cells(&world, lid);
                assert_eq!(cells.len(), 2, "{direction:?} {side}");
                // each hinge at the back of its half, the two on one line along the front
                let hinge = |cell: IVec3| {
                    let block = world.get_block(cell).unwrap();
                    cell.as_vec3()
                        + Vec3::new(0.5, 0.0, 0.5)
                        + turn_of(block) * Vec3::new(0.0, CHEST_LID_BOTTOM, 0.5)
                };
                let (a, b) = (hinge(cells[0]), hinge(cells[1]));
                assert!(((b - a) - (cells[1] - cells[0]).as_vec3()).length() < 1e-5);
                let centre = cells[0].as_vec3() + Vec3::new(0.5, CHEST_LID_BOTTOM, 0.5);
                assert!(
                    ((a - centre) + front.as_vec3() * 0.5).length() < 1e-5,
                    "{direction:?}"
                );
            }
        }
    }

    #[test]
    fn a_chest_is_turned_as_the_chunk_meshes_turn_it() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let block = BlockData::new(BlockId::Chest, direction);
            for local in [
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.3, 0.0),
                Vec3::new(0.2, 1.0, 1.0),
            ] {
                let meshed = Vec3::from(rotate_vertices(&local.to_array(), &direction));
                let turned =
                    turn_of(&block) * (local - Vec3::new(0.5, 0.0, 0.5)) + Vec3::new(0.5, 0.0, 0.5);
                assert!((meshed - turned).length() < 1e-5, "{direction:?} {local}");
            }
        }
    }
}
