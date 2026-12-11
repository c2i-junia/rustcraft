use crate::audio::ambience::AmbienceSources;
use crate::frame_work::{self, Work};
use crate::player::CurrentPlayerMarker;
use std::collections::HashSet;
use std::iter;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use web_time::{Duration, Instant};

/// Hash maps faster than the std ones, for the chunks looked up in each frame, each with a
/// hasher of its own: a map filled from another with the same hasher crowds its entries.
pub(crate) mod fast {
    use bevy::platform::hash::RandomState;
    pub type HashMap<K, V> = bevy::platform::collections::HashMap<K, V, RandomState>;
    pub type HashSet<T> = bevy::platform::collections::HashSet<T, RandomState>;
}

use bevy::{
    asset::Assets,
    camera::{
        primitives::Aabb,
        visibility::{CascadesVisibleEntities, NoAutoAabb, RenderLayers},
    },
    light::NotShadowCaster,
    math::IVec3,
    mesh::Indices,
    prelude::*,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, ComputeTaskPool},
};
use shared::world::{
    chunk_in_reach, global_block_to_chunk_pos, vertical_render_distance, within_render_distance,
    world_position_to_chunk_position, BlockData, BlockTransparency, ChunkMap, ChunkReach, Portals,
    HIGHEST_SURFACE, MAX_VERTICAL_RENDER_DISTANCE, SIX_OFFSETS,
};
use shared::{CHUNK_SIZE, UNLOAD_MARGIN};

use crate::{
    camera::CameraController,
    input::{data::GameAction, keyboard::is_action_just_pressed},
    portal::{
        approach::Approach, shot::ShownPortals, PortalCamera, PORTAL_CHUNKS_LAYER,
        TURNED_AWAY_LAYER,
    },
    state::{GameState, KeyMap},
    ui::hud::UIMode,
    world::{self, MaterialResource, WorldRenderRequestUpdateEvent},
};

use crate::world::{
    granted_render_distance, group_of, group_origin, liquid_group_of, liquid_group_origin,
    BlockChanged, ChunkLoadEvent, ChunkRender, ClientWorldMap, GraphicsSettings, RenderDistance,
    ServerRenderDistanceLimit, WorldBiomes, WorldSkyWells, GROUP_WIDTH, LIQUID_GROUP_WIDTH,
};

use super::lighting::{
    chunks_lighting, stops_the_sky, LightVolume, TerrainPrior, TerrainSurfaces, WorldSurfaces,
    MAX_LIGHT,
};
use super::lod;
use super::meshing::{
    liquid_mesh, turned_away, BlockLooks, GroupMeshes, Lighting, LiquidFaces, Unshown,
};

/// How long a task may have been meshing before its outdated meshes are shown all the same
/// (`MeshingTask::stale`): a group whose blocks change more often than a mesh of it takes (the
/// ash and the lava of an eruption falling on it) would otherwise never be shown again, each of
/// its meshes outdated before it is done. Such a mesh is still newer than the one shown.
const OUTDATED_SHOWN_AFTER: Duration = Duration::from_millis(250);

/// The meshes of groups of the same columns, made by one task: lit by one light of them all.
#[derive(Debug)]
pub struct MeshingTask {
    pub groups: Vec<IVec3>,
    /// Of `groups`, those asked for again since the task started: their meshes would be
    /// outdated, and are not shown, unless the task has been meshing for
    /// `OUTDATED_SHOWN_AFTER`. The task goes on for the others.
    pub stale: Vec<IVec3>,
    pub mesh_request_ts: Instant,
    /// The meshes of each of `groups`, in their order
    pub thread: Work<Vec<GroupMeshes>>,
}

/// The most group meshes being made at once: enough to keep the threads of the task pool busy,
/// which also decode the chunks that arrive, while each task done waits for a frame to be shown,
/// few enough that looking at each of them in every frame costs nothing. As many chunks as 128
/// groups of 4×4 columns held, before the groups were cubes: with 128 cubes, the join at a render
/// distance of 64 took 26 s to show its chunks instead of 19.
const MESHES_IN_FLIGHT: usize = 1024;

/// The most group meshes started in a frame. Starting one copies, on the main thread, the
/// chunks it reads and those its light reads, up to the sky: with the room of `MESHES_IN_FLIGHT`
/// taken at once, a frame that finished many meshes started hundreds and stalled
/// (`client.meshing.system` up to 142 ms in a flight at a render distance of 31). The threads
/// of the task pool make far fewer in a frame: this keeps them busy all the same.
const GROUPS_STARTED_PER_FRAME: usize = 64;

impl MeshingTask {
    /// Whether its outdated meshes are shown all the same (`OUTDATED_SHOWN_AFTER`).
    fn shows_outdated(&self) -> bool {
        self.mesh_request_ts.elapsed() >= OUTDATED_SHOWN_AFTER
    }
}

impl QueuedMeshes {
    /// How many group meshes are being made, but those that will not be shown.
    fn in_flight(&self) -> usize {
        self.meshes
            .iter()
            .map(|task| task.groups.len() - task.stale.len())
            .sum()
    }
}

/// How many groups wait for their mesh or are being meshed, for the debug overlay.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct MeshBacklog(pub usize);

/// The group meshes being made, and the groups waiting to be meshed once one is done.
#[derive(Debug, Default)]
pub struct QueuedMeshes {
    pub meshes: Vec<MeshingTask>,
    /// In no order, each once: the nearest to the player are taken first.
    pending: Vec<IVec3>,
    pending_set: HashSet<IVec3>,
}

impl QueuedMeshes {
    /// Asks for a new mesh of each of `groups`: a mesh of one of them still being made would be
    /// outdated, and is not shown (`MeshingTask::stale`). Its task goes on for its other groups:
    /// they were asked to wait again before, while the task, which was dropped but had started,
    /// made their meshes all the same, to throw them away. A task whose every mesh is outdated
    /// is dropped, which cancels it if it has not started, unless it has been meshing for
    /// `OUTDATED_SHOWN_AFTER`: its meshes are shown all the same.
    fn request(&mut self, groups: Vec<IVec3>) {
        if !self.meshes.is_empty() {
            let remeshed: HashSet<IVec3> = groups.iter().copied().collect();
            self.meshes.retain_mut(|task| {
                for group in &task.groups {
                    if remeshed.contains(group) && !task.stale.contains(group) {
                        task.stale.push(*group);
                    }
                }
                task.stale.len() < task.groups.len() || task.shows_outdated()
            });
        }
        for group in groups {
            if self.pending_set.insert(group) {
                self.pending.push(group);
            }
        }
    }

    /// Takes the waiting groups nearest to `center` that the meshes being made leave room for,
    /// `most` at most, nearest first: by their columns, then up or down, so that the groups of
    /// the same columns come together, to be lit at once (`spawn_meshing_tasks`).
    fn take_nearest(&mut self, center: IVec3, most: usize) -> Vec<IVec3> {
        let room = MESHES_IN_FLIGHT.saturating_sub(self.in_flight()).min(most);
        let count = room.min(self.pending.len());
        if count == 0 {
            return Vec::new();
        }
        let nearest = |group: &IVec3| {
            (
                group.xz().distance_squared(center.xz()),
                (group.y - center.y).abs(),
            )
        };
        if count < self.pending.len() {
            self.pending.select_nth_unstable_by_key(count - 1, nearest);
        }
        let mut taken: Vec<IVec3> = self.pending.drain(..count).collect();
        for group in &taken {
            self.pending_set.remove(group);
        }
        taken.sort_by_key(nearest);
        taken
    }
}

/// Shows `new_meshes` for the group: the solid entity of each bucket is kept and only its mesh
/// replaced, so that the group never disappears for a frame, and it has one only while the
/// bucket has faces. A solid entity spawned now casts shadows as `shadow` says
/// (`shadow_casters_system`), and every solid entity is on the layer `view` gives it
/// (`portal_chunks_layers_system`). Its liquid faces are kept, to be drawn with those of its
/// group of liquids (`draw_stale_liquids`): returns whether that group has to be drawn again, as
/// the group has or had some, and they changed.
pub(super) fn update_chunk(
    chunk: &mut ChunkRender,
    origin: IVec3,
    material_resource: &MaterialResource,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    new_meshes: GroupMeshes,
    (shadow, view): (ShadowRole, SolidView),
) -> bool {
    let liquid = &new_meshes.liquid;
    chunk.triangles = [
        new_meshes.solid_triangles(),
        liquid.as_ref().map_or(0, LiquidFaces::triangles),
    ];
    chunk.bucket_triangles = new_meshes.bucket_triangles();
    chunk.vertices = [
        new_meshes.solid_vertices(),
        liquid.as_ref().map_or(0, LiquidFaces::vertices),
    ];
    show_solid_view(chunk, view, commands);
    for (bucket, mesh) in new_meshes.solid.into_iter().enumerate() {
        show_mesh(
            &mut chunk.entities[bucket],
            mesh.map(|(mesh, aabb)| (mesh, Some(aabb))),
            (
                world::meshing::bucket_material(bucket),
                shadow,
                view.layer(bucket),
            ),
            origin,
            material_resource,
            commands,
            meshes,
        );
    }
    // A group meshed again for its solid faces only leaves its group of liquids as drawn
    let liquids_change = chunk.liquid != new_meshes.liquid;
    chunk.liquid = new_meshes.liquid;
    liquids_change
}

/// Draws again each group of liquids whose faces changed (`ClientWorldMap::stale_liquids`): the
/// liquid faces of its groups as one mesh, on an entity that casts no shadow, as the light goes
/// through a liquid, and that is drawn by the portal cameras only if no column of it is within
/// the player's `reach`.
fn draw_stale_liquids(
    world_map: &mut ClientWorldMap,
    reach: &ChunkReach,
    material_resource: &MaterialResource,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
) {
    shared::perf_scope!("client.meshing.liquids");
    let ClientWorldMap {
        render,
        liquids,
        stale_liquids,
        ..
    } = world_map;
    for liquid_group in stale_liquids.drain() {
        let origin = liquid_group_origin(liquid_group);
        let drawn = liquids.entry(liquid_group).or_default();
        drawn
            .groups
            .retain(|group| render.get(group).is_some_and(|r| r.liquid.is_some()));
        let mesh = liquid_mesh(drawn.groups.iter().filter_map(|group| {
            let offset = (group_origin(*group) - origin).as_vec3();
            render[group].liquid.as_ref().map(|faces| (faces, offset))
        }));
        let first = liquid_group * LIQUID_GROUP_WIDTH;
        let portal_only = !columns_drawn_by_player(first, LIQUID_GROUP_WIDTH, reach);
        show_mesh(
            &mut drawn.entity,
            mesh.map(|mesh| (mesh, None)),
            (
                world::GlobalMaterial::Liquids,
                ShadowRole::None,
                portal_only.then_some(PORTAL_CHUNKS_LAYER),
            ),
            origin,
            material_resource,
            commands,
            meshes,
        );
        if drawn.entity.is_none() {
            liquids.remove(&liquid_group);
        }
    }
}

/// Shows `mesh` drawn with `material` on `entity`, spawning it or despawning it as needed, with
/// the box that bounds it if given, for a mesh Bevy cannot bound itself (`PACKED`). An entity
/// spawned casts shadows as `shadow` says, and is on `layer`, if any, instead of layer 0.
pub(super) fn show_mesh(
    entity: &mut Option<Entity>,
    mesh: Option<(Mesh, Option<Aabb>)>,
    (material, shadow, layer): (world::GlobalMaterial, ShadowRole, Option<usize>),
    origin: IVec3,
    material_resource: &MaterialResource,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
) {
    let triangles = mesh.as_ref().map(|(mesh, _)| count_upload(mesh));
    match (mesh, *entity) {
        (Some((mesh, aabb)), Some(entity)) => {
            let mut entity = commands.entity(entity);
            entity.insert((Mesh3d(meshes.add(mesh)), triangles.unwrap_or_default()));
            if let Some(aabb) = aabb {
                entity.insert(aabb);
            }
        }
        (Some((mesh, aabb)), None) => {
            let Some(handle) = material_resource.chunk_materials.get(&material) else {
                // The block textures and materials are created together: nothing is meshed
                // before
                return;
            };
            // Culled on the CPU, not on the GPU only (`NoCpuCulling`): each view then bins
            // only the meshes in its frustum, not every one of tens of thousands
            let mut new_entity = commands.spawn((
                Transform::from_translation(origin.as_vec3()),
                Visibility::Visible,
                DespawnOnExit(GameState::Game),
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(handle.clone()),
                triangles.unwrap_or_default(),
            ));
            if let Some(layer) = layer {
                new_entity.insert(RenderLayers::layer(layer));
            }
            if let Some(aabb) = aabb {
                new_entity.insert((aabb, NoAutoAabb));
            }
            match shadow {
                ShadowRole::None => {
                    new_entity.insert(NotShadowCaster);
                }
                ShadowRole::Own => {}
                ShadowRole::ForTwinsOnly => {
                    new_entity.insert(CastsForTwinsOnly);
                }
            }
            *entity = Some(new_entity.id());
        }
        (None, Some(old_entity)) => {
            commands.entity(old_entity).despawn();
            *entity = None;
        }
        (None, None) => {}
    }
}

/// The triangles of the mesh of a chunk entity, for the performance report (`RenderLoad`): the
/// data of a mesh leaves the main world once on the GPU.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshTriangles(pub u32);

/// The chunk meshes given to the GPU since the last `take_mesh_uploads`, and their bytes.
static MESH_UPLOADS: AtomicU32 = AtomicU32::new(0);
static MESH_UPLOAD_BYTES: AtomicU64 = AtomicU64::new(0);

/// Counts `mesh` as given to the GPU, and returns its triangles.
fn count_upload(mesh: &Mesh) -> MeshTriangles {
    let indices = mesh.indices();
    let index_bytes = indices.map_or(0, |indices| match indices {
        Indices::U16(i) => 2 * i.len(),
        Indices::U32(i) => 4 * i.len(),
    });
    let bytes = mesh.count_vertices() * mesh.get_vertex_size() as usize + index_bytes;
    MESH_UPLOADS.fetch_add(1, Ordering::Relaxed);
    MESH_UPLOAD_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    MeshTriangles(indices.map_or(0, |indices| indices.len() as u32 / 3))
}

/// The chunk meshes given to the GPU since the last call, and their bytes, and starts over.
pub fn take_mesh_uploads() -> (u32, u64) {
    (
        MESH_UPLOADS.swap(0, Ordering::Relaxed),
        MESH_UPLOAD_BYTES.swap(0, Ordering::Relaxed),
    )
}

/// How the solid entities of a group are shown: whether the player's camera draws them, as the
/// group is within the player's reach, else only the portal cameras do
/// (`portal_chunks_layers_system`), and, by bit, which of its buckets the player's camera sees
/// from behind (`meshing::turned_away`), which it does not draw either: on `TURNED_AWAY_LAYER`,
/// they still cast their shadows and show in the portals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolidView {
    pub drawn: bool,
    pub away: u8,
}

/// Drawn by the player's camera, every bucket on layer 0: as an entity spawned with no layer.
impl Default for SolidView {
    fn default() -> Self {
        Self {
            drawn: true,
            away: 0,
        }
    }
}

impl SolidView {
    /// How the group `group` is shown to a player of reach `reach` whose camera is in the group
    /// `eye`.
    fn of(group: IVec3, reach: &ChunkReach, eye: IVec3) -> Self {
        let away = (0..world::meshing::BUCKETS)
            .filter(|bucket| turned_away(*bucket, group, eye))
            .fold(0, |away, bucket| away | 1 << bucket);
        Self {
            drawn: drawn_by_player(group, reach),
            away,
        }
    }

    /// The layer of the entity of the bucket `bucket`, `None` for layer 0.
    pub fn layer(self, bucket: usize) -> Option<usize> {
        if !self.drawn {
            Some(PORTAL_CHUNKS_LAYER)
        } else if self.away & 1 << bucket != 0 {
            Some(TURNED_AWAY_LAYER)
        } else {
            None
        }
    }
}

/// Puts the solid entities of `chunk` on the layers `view` gives them, those that change only.
fn show_solid_view(chunk: &mut ChunkRender, view: SolidView, commands: &mut Commands) {
    if chunk.view == view {
        return;
    }
    for (bucket, entity) in chunk.entities.iter().enumerate() {
        let Some(entity) = entity else {
            continue;
        };
        let layer = view.layer(bucket);
        if chunk.view.layer(bucket) == layer {
            continue;
        }
        commands
            .entity(*entity)
            .try_insert(RenderLayers::layer(layer.unwrap_or(0)));
    }
    chunk.view = view;
}

/// The group of the player's camera, where it draws from: that of `player_chunk` when there is
/// none.
fn eye_group(camera: &Query<&Transform, With<CameraController>>, player_chunk: IVec3) -> IVec3 {
    camera.single().map_or(group_of(player_chunk), |camera| {
        group_of(world_position_to_chunk_position(camera.translation))
    })
}

/// Where the blocks that the mesh of a block reads lie around it: below and on its sides, for
/// the faces they hide, and the cells that share the corners of its top, with the cells above
/// them, for the surface of a liquid. The same offsets give the chunks a chunk mesh reads.
fn read_by_mesh() -> impl Iterator<Item = IVec3> {
    let around_top = (-1..=1)
        .flat_map(|x| (0..=1).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z))));
    around_top.chain(iter::once(IVec3::NEG_Y))
}

/// The chunk that holds the block at `block_pos`, then the neighbouring chunks whose meshes
/// read it: a block on a face of its chunk touches the neighbour across that face, and a block
/// on an edge or a corner the chunks around it too, as a liquid next to it slopes towards it.
pub(crate) fn chunks_touched_by_block(block_pos: IVec3) -> Vec<IVec3> {
    let chunk_pos = global_block_to_chunk_pos(&block_pos);
    let mut touched = vec![chunk_pos];
    for offset in read_by_mesh() {
        let reader = global_block_to_chunk_pos(&(block_pos - offset));
        if !touched.contains(&reader) {
            touched.push(reader);
        }
    }
    touched
}

/// A chunk of each group whose light the block at `block_pos` may change: the light goes no
/// farther than `MAX_LIGHT` blocks, but the sky comes straight down through every block that
/// lets it through. So if `sky`, the block lets the sky through differently, the loaded chunks
/// under those come too, down to the first the sky cannot go through (`lit_from_above`).
fn chunks_lit_by_block(blocks: &ChunkMap, block_pos: IVec3, sky: bool) -> Vec<IVec3> {
    let reach = i32::from(MAX_LIGHT);
    let mut groups = Vec::new();
    let mut lit = Vec::new();
    let mut add = |chunk_pos: IVec3, lit: &mut Vec<IVec3>| {
        if !groups.contains(&group_of(chunk_pos)) {
            groups.push(group_of(chunk_pos));
            lit.push(chunk_pos);
        }
    };
    for x in [-reach, 0, reach] {
        for z in [-reach, 0, reach] {
            for y in [reach, 0, -reach] {
                let pos = block_pos + IVec3::new(x, y, z);
                add(global_block_to_chunk_pos(&pos), &mut lit);
            }
            if sky {
                let lowest = global_block_to_chunk_pos(&(block_pos + IVec3::new(x, -reach, z)));
                for chunk_pos in lit_from_above(blocks, lowest) {
                    add(chunk_pos, &mut lit);
                }
            }
        }
    }
    lit
}

/// The loaded chunks under the chunk at `chunk_pos`, from the top down, whose light the sky
/// coming down through it may change: down to the first that lets none through, included, as
/// its top faces show the light above it. A group is lit with the chunks around it only, and
/// the sky that comes into them from above (`LightVolume::of_chunks`).
fn lit_from_above(blocks: &ChunkMap, chunk_pos: IVec3) -> impl Iterator<Item = IVec3> + '_ {
    let mut open = true;
    (1..)
        .map(move |below| chunk_pos - IVec3::Y * below)
        .map_while(move |pos| {
            let chunk = blocks.chunk(pos).filter(|_| open)?;
            open = !stops_the_sky(chunk);
            Some(pos)
        })
}

/// Whether a block that went from `before` to `after` lets the light of the sky through
/// differently.
fn shades_differently(before: Option<BlockData>, after: Option<BlockData>) -> bool {
    let opacity =
        |block: Option<BlockData>| block.map_or(Some(0), |block| block.id.light_opacity());
    opacity(before) != opacity(after)
}

/// Whether a block that went from `before` to `after` changes the light around it: what it
/// lets through or the light it gives.
fn lit_differently(before: Option<BlockData>, after: Option<BlockData>) -> bool {
    let light = |block: Option<BlockData>| {
        block.map(|block| (block.id.light_opacity(), block.id.light_emission()))
    };
    let clear = Some((Some(0), 0));
    light(before).or(clear) != light(after).or(clear)
}

/// Whether a block that went from `before` to `after` is drawn the same: only the hits it took
/// changed, and its cracks stay at the same stage.
fn drawn_the_same(before: Option<BlockData>, after: Option<BlockData>) -> bool {
    let (Some(before), Some(after)) = (before, after) else {
        return false;
    };
    let cracks =
        |block: &BlockData| (block.breaking_progress > 0).then(|| block.get_breaking_level());
    let unhit = |block: BlockData| BlockData {
        breaking_progress: 0,
        ..block
    };
    unhit(before) == unhit(after) && cracks(&before) == cracks(&after)
}

/// Asks for a new mesh of every chunk that a block changed since the last call: by the server,
/// or by this client's own prediction, and of the groups whose light it may change. A hit that
/// leaves the cracks of a block at the same stage changes nothing on screen: mining a block
/// would otherwise mesh its chunk again on each hit.
pub fn request_remesh_of_changed_blocks_system(
    mut world_map: ResMut<ClientWorldMap>,
    mut block_changes: MessageReader<BlockChanged>,
    mut ev_render: MessageWriter<WorldRenderRequestUpdateEvent>,
) {
    shared::perf_scope!("client.meshing.remesh_changed");
    // A position is left out only when every change told of it looks the same: a change
    // nobody told of is meshed
    let mut drawn_again = HashSet::new();
    let mut unchanged_look = HashSet::new();
    // Likewise, the light is lit again around a change nobody told of
    let mut unchanged_light = HashSet::new();
    let mut lit_again = HashSet::new();
    // And the sky lit again down under a change nobody told of
    let mut unchanged_sky = HashSet::new();
    let mut sky_again = HashSet::new();
    for change in block_changes.read() {
        if drawn_the_same(change.before, change.after) {
            unchanged_look.insert(change.position);
        } else {
            drawn_again.insert(change.position);
        }
        if lit_differently(change.before, change.after) {
            lit_again.insert(change.position);
        } else {
            unchanged_light.insert(change.position);
        }
        if shades_differently(change.before, change.after) {
            sky_again.insert(change.position);
        } else {
            unchanged_sky.insert(change.position);
        }
    }
    let changed = world_map.blocks.take_changed_blocks();
    // A crack drawn at a new stage meshes its block's chunk; one that grew within its stage,
    // nothing (`shared::world::mining`)
    let cracks = world_map.blocks.take_changed_cracks();
    let blocks = &world_map.blocks;
    let stage = |position: IVec3, crack: Option<shared::world::Crack>| {
        let block = blocks.get_block(position)?;
        let crack = crack.filter(|crack| crack.progress > 0)?;
        Some(shared::world::breaking_level(block.id, crack.progress))
    };
    let cracked: Vec<IVec3> = cracks
        .into_iter()
        .filter(|&(position, before)| {
            stage(position, before) != stage(position, blocks.crack(position))
        })
        .map(|(position, _)| global_block_to_chunk_pos(&position))
        .collect();
    let chunks_to_remesh: HashSet<IVec3> = changed
        .into_iter()
        .filter(|pos| !unchanged_look.contains(pos) || drawn_again.contains(pos))
        .flat_map(|pos| {
            let relit = !unchanged_light.contains(&pos) || lit_again.contains(&pos);
            let sky = !unchanged_sky.contains(&pos) || sky_again.contains(&pos);
            let lit = relit.then(|| chunks_lit_by_block(blocks, pos, sky));
            chunks_touched_by_block(pos)
                .into_iter()
                .chain(lit.into_iter().flatten())
        })
        .chain(cracked)
        .collect();
    for chunk_pos in chunks_to_remesh {
        ev_render.write(WorldRenderRequestUpdateEvent::ChunkToReload(chunk_pos));
    }
}

/// Whether the group `group` is to be meshed: some of its chunks are loaded, and have blocks
/// whose faces may show, or it shows faces it has to clear. Most chunks a player receives are
/// air, with nothing to show, or buried in the ground.
fn needs_mesh(world_map: &ClientWorldMap, group: IVec3) -> bool {
    world_map.render.get(&group).is_some_and(|render| {
        render.has_solid()
            || render.liquid.is_some()
            || chunks_to_mesh(world_map, group).next().is_some()
    })
}

/// The loaded chunks of the group `group` whose faces may show.
fn chunks_to_mesh(world_map: &ClientWorldMap, group: IVec3) -> impl Iterator<Item = IVec3> + '_ {
    world_map
        .render
        .get(&group)
        .into_iter()
        .flat_map(|render| render.chunks.iter())
        .filter(|chunk_pos| {
            world_map
                .blocks
                .chunk(*chunk_pos)
                .is_some_and(|chunk| !chunk.is_empty())
                && !is_buried(&world_map.blocks, *chunk_pos)
        })
}

/// Whether every face of the chunk at `chunk_pos` is hidden: it is filled with one opaque block,
/// and so are the six chunks around it.
pub(super) fn is_buried(blocks: &ChunkMap, chunk_pos: IVec3) -> bool {
    let opaque = |pos: IVec3| {
        blocks
            .chunk(pos)
            .and_then(|chunk| chunk.uniform())
            .flatten()
            .is_some_and(|block| block.id.get_visibility() == BlockTransparency::Solid)
    };
    opaque(chunk_pos) && SIX_OFFSETS.iter().all(|offset| opaque(chunk_pos + *offset))
}

/// How long no chunk must arrive for the stream of chunks to be over: the server sends them at
/// every tick, 50 ms apart, while it has some.
const STREAM_PAUSE: Duration = Duration::from_millis(100);

/// The chunks asked for that wait for their neighbours, by group, and when the last chunk
/// arrived.
#[derive(Default)]
pub struct WaitingChunks {
    chunks: fast::HashMap<IVec3, fast::HashSet<IVec3>>,
    /// For the groups found waiting, a chunk they wait for: while it is missing, a group need not
    /// be looked at whole again.
    missing: fast::HashMap<IVec3, IVec3>,
    last_arrival: Option<Instant>,
    /// While the player arrives (`arrival::Arriving`), the chunk around which and how far the
    /// chunks with their six neighbours are meshed at once, without waiting for the rest of
    /// their columns: the sky not yet in comes down as the terrain says it does
    /// (`lets_the_sky_down_as_before`), and the player waits for that terrain to be shown.
    pub(super) hurried: Option<(IVec3, i32)>,
}

impl WaitingChunks {
    /// The groups with chunks waiting whose wait the chunk arriving at `arrived` may end
    /// (`Awaited`): those of its columns and of the columns along their sides, at its
    /// height and under it, as far as the vertical render distance reaches. A chunk arriving
    /// asks for its neighbours only, which leaves out the groups far under it.
    fn woken_by(&self, arrived: IVec3) -> Vec<IVec3> {
        if self.chunks.is_empty() {
            return Vec::new();
        }
        // The groups whose columns from one before to one after them hold it
        let first = (arrived - IVec3::ONE).div_euclid(IVec3::splat(GROUP_WIDTH));
        let last = (arrived + IVec3::ONE).div_euclid(IVec3::splat(GROUP_WIDTH));
        let lowest = last.y - (2 * MAX_VERTICAL_RENDER_DISTANCE + 1) / GROUP_WIDTH - 1;
        let mut woken = Vec::new();
        for x in first.x..=last.x {
            for z in first.z..=last.z {
                for y in lowest..=last.y {
                    let group = IVec3::new(x, y, z);
                    if self.chunks.contains_key(&group) {
                        woken.push(group);
                    }
                }
            }
        }
        woken
    }

    /// Of `requested`, the chunks to mesh now: while chunks keep arriving, a chunk waits for
    /// the chunks it is sent with that its mesh depends on: those within the render distance of
    /// each of `reaches`, a chunk and a distance (the player's, and the area around each twin of
    /// a portal, `ChunkReach::areas`), among its six neighbours, and those of its group and
    /// around it, as each of them would mesh the whole group again. Once no chunk arrived for
    /// `STREAM_PAUSE`, those that wait are meshed too: the player may have moved, or the server
    /// grant less.
    pub(super) fn ready(
        &mut self,
        blocks: &ChunkMap,
        reaches: &[(IVec3, i32)],
        requested: impl Iterator<Item = IVec3>,
        now: Instant,
    ) -> Vec<IVec3> {
        let hurried_area = self.hurried;
        let streaming = self
            .last_arrival
            .is_some_and(|arrival| now.duration_since(arrival) < STREAM_PAUSE);
        let has_neighbours = |chunk: IVec3| {
            SIX_OFFSETS.iter().all(|offset| {
                let neighbour = chunk + *offset;
                blocks.is_chunk_loaded(neighbour)
                    || !reaches.iter().any(|&(center, distance)| {
                        within_render_distance(neighbour, center, distance)
                    })
            })
        };
        let Self {
            chunks: waiting,
            missing,
            ..
        } = self;
        // Which have their neighbours, on every thread of the compute pool: thousands of chunks
        // are asked for in a frame of a dive, each looking up its six neighbours
        let requested: Vec<IVec3> = requested.collect();
        let with_neighbours = if streaming {
            on_the_compute_pool(&requested, 256, |chunk| has_neighbours(*chunk))
        } else {
            vec![false; requested.len()]
        };
        let requested: Vec<(IVec3, bool)> = requested.into_iter().zip(with_neighbours).collect();
        // Whether every chunk the group waits for within each reach is loaded (`Awaited`), for
        // the groups of the chunks with their neighbours
        let mut complete: fast::HashMap<IVec3, bool> = fast::HashMap::default();
        let mut to_look_at = Vec::new();
        for &(chunk, with_neighbours) in &requested {
            let group = group_of(chunk);
            if !with_neighbours || complete.contains_key(&group) {
                continue;
            }
            // The chunk it was found waiting for last is most often still missing: as the
            // player climbs, the groups under them all wait for the new layer at the top
            let still_missing = missing.get(&group).is_some_and(|&chunk| {
                !blocks.is_chunk_loaded(chunk)
                    && reaches.iter().any(|&(center, distance)| {
                        Awaited::new(group, center, distance).contains(chunk)
                    })
            });
            complete.insert(group, false);
            if !still_missing {
                to_look_at.push(group);
            }
        }
        // The others are looked at whole, on every thread of the compute pool: as the player
        // dives into the Abyss, thousands of groups wait for each new layer, and looking at
        // the columns of chunks around each took up to 53 ms of a frame on the main thread
        for (group, first_missing) in
            to_look_at
                .iter()
                .zip(first_missing_of(&to_look_at, blocks, reaches))
        {
            match first_missing {
                Some(chunk) => {
                    missing.insert(*group, chunk);
                }
                None => {
                    missing.remove(group);
                    complete.insert(*group, true);
                }
            }
        }
        let hurried = |chunk: IVec3| {
            hurried_area.is_some_and(|(center, radius)| {
                chunk_in_reach(chunk, center, radius, vertical_render_distance(radius))
            })
        };
        let mut ready = Vec::new();
        for (chunk, with_neighbours) in requested {
            let group = group_of(chunk);
            if !streaming || (with_neighbours && (complete[&group] || hurried(chunk))) {
                // The whole group is meshed: the other chunks of it no longer wait
                waiting.remove(&group);
                ready.push(chunk);
            } else {
                waiting.entry(group).or_default().insert(chunk);
            }
        }
        // A waiting chunk is asked for again with each neighbour that arrives
        if !streaming {
            ready.extend(waiting.drain().flat_map(|(_, chunks)| chunks));
            missing.clear();
        }
        ready
    }
}

/// Of each of `groups`, a chunk it waits for that is not loaded, within any of `reaches`
/// (`Awaited::first_missing`), looked for on every thread of the compute pool, 32 groups a
/// task: each looks up hundreds of chunks.
fn first_missing_of(
    groups: &[IVec3],
    blocks: &ChunkMap,
    reaches: &[(IVec3, i32)],
) -> Vec<Option<IVec3>> {
    on_the_compute_pool(groups, 32, |group| {
        reaches.iter().find_map(|&(center, distance)| {
            Awaited::new(*group, center, distance).first_missing(blocks)
        })
    })
}

/// `f` of each of `items`, in their order, on every thread of the compute pool, `batch` items
/// a task: the main thread waits for them, and takes a share. Fewer items than a batch, or no
/// pool (in tests), are done here.
fn on_the_compute_pool<T: Sync, R: Send + 'static>(
    items: &[T],
    batch: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    match ComputeTaskPool::try_get().filter(|_| items.len() > batch) {
        Some(pool) => {
            let f = &f;
            pool.scope(|scope| {
                for items in items.chunks(batch) {
                    scope.spawn(async move { items.iter().map(f).collect::<Vec<_>>() });
                }
            })
            .into_iter()
            .flatten()
            .collect()
        }
        None => items.iter().map(f).collect(),
    }
}

/// Whether the chunk at `chunk_pos` lights the chunks under it as they are lit without it: it
/// is air, higher than any surface, with no chunk loaded over it. Without it, the sky comes down
/// from where it lies, open as the terrain prior says the air is up there (`sky_from_above`);
/// through it, the sky comes down the same. Flying, the layers that come and go at the top of
/// the render distance are such air, and would mesh every column under them again.
pub(crate) fn lets_the_sky_down_as_before(blocks: &ChunkMap, chunk_pos: IVec3) -> bool {
    chunk_pos.y * CHUNK_SIZE > HIGHEST_SURFACE
        && blocks
            .chunk(chunk_pos)
            .is_some_and(|chunk| chunk.uniform() == Some(None))
        && !blocks.is_chunk_loaded(chunk_pos + IVec3::Y)
}

/// Asks for the chunks that the chunks coming or going (`loads`) change: as one arrives, those
/// that wait around it (`WaitingChunks::woken_by`); as one goes, it, for the other chunks of its
/// group are drawn without it; and those the sky comes down to through it, or no longer, unless
/// it comes down the same (`lets_the_sky_down_as_before`, `ChunkLoadEvent::Unloaded`).
///
/// A chunk going asks for nothing that `kept` says goes too, the chunks the client no longer
/// keeps (`kept_chunks`): at the trailing edge of a flight, the chunks under it, in the same
/// column, and the other chunks of its group leave with it or a few ticks later, and meshing
/// them again in the meantime is thrown away.
pub(super) fn ask_for_loads<'a>(
    waiting: &mut WaitingChunks,
    requested: &mut fast::HashSet<IVec3>,
    blocks: &ChunkMap,
    loads: impl Iterator<Item = &'a ChunkLoadEvent>,
    now: Instant,
    kept: impl Fn(IVec3) -> bool,
) {
    // The chunks of a group woken are asked for once, however many chunks arrive around it
    let mut woken: fast::HashSet<IVec3> = fast::HashSet::default();
    for load in loads {
        let chunk_pos = match load {
            ChunkLoadEvent::Loaded(chunk_pos) => {
                waiting.last_arrival = Some(now);
                for group in waiting.woken_by(*chunk_pos) {
                    if woken.insert(group) {
                        requested.extend(waiting.chunks[&group].iter().copied());
                    }
                }
                if lets_the_sky_down_as_before(blocks, *chunk_pos) {
                    continue;
                }
                chunk_pos
            }
            ChunkLoadEvent::Unloaded {
                chunk,
                sky_as_before,
            } => {
                let first = group_of(*chunk) * GROUP_WIDTH;
                let group_kept = (0..GROUP_WIDTH).any(|x| {
                    (0..GROUP_WIDTH).any(|y| {
                        (0..GROUP_WIDTH).any(|z| {
                            let other = first + IVec3::new(x, y, z);
                            blocks.is_chunk_loaded(other) && kept(other)
                        })
                    })
                });
                if group_kept {
                    requested.insert(*chunk);
                }
                if !*sky_as_before {
                    requested.extend(lit_from_above(blocks, *chunk).filter(|c| kept(*c)));
                }
                continue;
            }
        };
        requested.extend(lit_from_above(blocks, *chunk_pos));
    }
}

/// Whether the client keeps the chunk at `chunk` for the player in `player_chunk` with the
/// render distance `distance`: the server unloads it otherwise (`ChunkReach::kept`). Along x and
/// z only for the player's own chunks: a chunk going up or down leaves the rest of its column.
/// The areas around the twins of the portals are kept whole, with the margin.
fn kept_chunks(
    player_chunk: IVec3,
    distance: i32,
    areas: &[shared::world::TwinArea],
) -> impl Fn(IVec3) -> bool + '_ {
    move |chunk| {
        let gap = (chunk - player_chunk).abs();
        gap.x.max(gap.z) <= distance + UNLOAD_MARGIN
            || areas.iter().any(|area| area.contains(chunk, UNLOAD_MARGIN))
    }
}

/// The chunks the group `group` waits for within the render distance `distance` of the chunk
/// `center`: those of its columns and of the columns along its sides, which its faces touch,
/// from the layer under it up: the sky comes down to it through the chunks above. The columns
/// at its corners touch none: a chunk arriving there does not ask for the group again.
struct Awaited {
    inside: std::ops::Range<IVec3>,
    first: IVec3,
    last: IVec3,
}

impl Awaited {
    fn new(group: IVec3, center: IVec3, distance: i32) -> Self {
        let inside = group * GROUP_WIDTH..group * GROUP_WIDTH + IVec3::splat(GROUP_WIDTH);
        let vertical = vertical_render_distance(distance);
        let lowest = center - IVec3::new(distance, vertical, distance);
        let highest = center + IVec3::new(distance, vertical, distance);
        let first = (inside.start - IVec3::ONE).max(lowest);
        let last = inside.end.min(highest).with_y(highest.y);
        Self {
            inside,
            first,
            last,
        }
    }

    fn corner(&self, x: i32, z: i32) -> bool {
        !(self.inside.start.x..self.inside.end.x).contains(&x)
            && !(self.inside.start.z..self.inside.end.z).contains(&z)
    }

    fn contains(&self, chunk: IVec3) -> bool {
        chunk.cmpge(self.first).all()
            && chunk.cmple(self.last).all()
            && !self.corner(chunk.x, chunk.z)
    }

    /// One of the chunks it waits for that is not loaded, if any.
    fn first_missing(&self, blocks: &ChunkMap) -> Option<IVec3> {
        for x in self.first.x..=self.last.x {
            for z in self.first.z..=self.last.z {
                if self.corner(x, z) {
                    continue;
                }
                for y in self.first.y..=self.last.y {
                    let chunk = IVec3::new(x, y, z);
                    if !blocks.is_chunk_loaded(chunk) {
                        return Some(chunk);
                    }
                }
            }
        }
        None
    }
}

/// Meshes the chunks that were asked for, nearest to the player first, on the task pool, and
/// shows each mesh once its task is done. While chunks arrive, a chunk waits for its neighbours
/// (`WaitingChunks`), and at most `MESHES_IN_FLIGHT` are meshed at once (`QueuedMeshes`).
#[allow(clippy::too_many_arguments)]
pub fn world_render_system(
    mut world_map: ResMut<ClientWorldMap>,
    material_resource: Res<MaterialResource>,
    mut ev_render: MessageReader<WorldRenderRequestUpdateEvent>,
    mut chunk_loads: MessageReader<ChunkLoadEvent>,
    mut requested_chunks: Local<fast::HashSet<IVec3>>,
    mut waiting: Local<WaitingChunks>,
    mut queued_meshes: Local<QueuedMeshes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
    player: Query<(&Transform, Option<&shared::players::Player>), With<CurrentPlayerMarker>>,
    (render_distance, server_limit): (Res<RenderDistance>, Option<Res<ServerRenderDistanceLimit>>),
    (biomes, graphics, shown, approach, wells): (
        Option<Res<WorldBiomes>>,
        Res<GraphicsSettings>,
        Res<ShownPortals>,
        Option<Res<Approach>>,
        Option<Res<WorldSkyWells>>,
    ),
    mut surfaces: Local<Option<Arc<TerrainSurfaces>>>,
    mut shaded_for: Local<(Option<(IVec3, bool, Vec<IVec3>)>, Vec<IVec3>)>,
    camera: Query<&Transform, With<CameraController>>,
    (backlog, mut ambience, shared_surfaces, arriving): (
        Option<ResMut<MeshBacklog>>,
        Option<ResMut<AmbienceSources>>,
        Option<ResMut<WorldSurfaces>>,
        Option<Res<crate::world::arrival::Arriving>>,
    ),
) {
    shared::perf_scope!("client.meshing.system");
    // While the world is hidden for the player's arrival, no frame is to be kept smooth: every
    // mesh is started and shown as soon as it can be
    let arriving = arriving.is_some();
    let requests_zone = shared::perf::scope("client.meshing.requests");
    let approach = approach
        .map(|approach| approach.clone())
        .unwrap_or_default();
    // A set, so that a chunk asked for several times is meshed once
    requested_chunks.extend(
        ev_render
            .read()
            .map(|WorldRenderRequestUpdateEvent::ChunkToReload(chunk_pos)| *chunk_pos),
    );
    let now = Instant::now();
    let loads_zone = shared::perf::scope("client.meshing.requests.loads");
    let player = player.single().ok();
    let player_chunk =
        world_position_to_chunk_position(player.map_or(Vec3::ZERO, |(t, _)| t.translation));
    let distance = granted_render_distance(Some(&render_distance), server_limit.as_deref()) as i32;
    let kept_areas = if chunk_loads.is_empty() {
        Vec::new()
    } else {
        approach
            .reach(player_chunk, distance, &world_map)
            .areas_within(UNLOAD_MARGIN)
    };
    ask_for_loads(
        &mut waiting,
        &mut requested_chunks,
        &world_map.blocks,
        chunk_loads.read(),
        now,
        kept_chunks(player_chunk, distance, &kept_areas),
    );
    drop(loads_zone);

    // The requests wait until the textures are ready
    let Some(block_textures) = material_resource.blocks.as_ref() else {
        return;
    };

    let night_vision = player.and_then(|(_, player)| player).is_some_and(|player| {
        player
            .effects
            .get(shared::players::effects::EffectKind::NightVision)
            .is_some()
    });
    // Whether a group is to be meshed is asked once it is taken: each chunk that arrives asks for
    // its group seven times, with its neighbours
    let requested = requested_chunks
        .drain()
        .filter(|chunk_pos| world_map.render.contains_key(&group_of(*chunk_pos)))
        .collect::<Vec<_>>();
    // The player's chunks, and those around the twins, which come with them
    let mut reaches = vec![(player_chunk, distance)];
    reaches.extend(
        approach
            .reach(player_chunk, distance, &world_map)
            .areas()
            .into_iter()
            .map(|area| (area.twin, area.radius)),
    );
    // The groups are shaded by how far they are from the player and the twins (`Shading`):
    // those whose shading changes as they move are meshed again, a few in each frame
    let mut centres = vec![player_chunk];
    centres.extend(approach.twins.iter().copied());
    let shading_view = (player_chunk, night_vision, centres.clone());
    // Every group is looked at once the view changes, then only those still to reshade: at a
    // large render distance, going through the tens of thousands of groups in each frame while
    // some were left cost milliseconds of every frame of a flight
    let (seen_view, to_reshade) = &mut *shaded_for;
    if seen_view.as_ref() != Some(&shading_view) {
        *to_reshade = world_map.render.keys().copied().collect();
        *seen_view = Some(shading_view);
    }
    if !to_reshade.is_empty() {
        let reshade_zone = shared::perf::scope("client.meshing.reshade");
        let busy = !queued_meshes.pending.is_empty() || queued_meshes.in_flight() > 0;
        let reshaded = reshade_among(&mut world_map, to_reshade, &centres, night_vision, busy);
        queued_meshes.request(reshaded);
        drop(reshade_zone);
    }
    let ready_zone = shared::perf::scope("client.meshing.requests.ready");
    waiting.hurried = arriving.then_some((player_chunk, crate::world::arrival::ARRIVAL_RADIUS + 1));
    let ready: fast::HashSet<IVec3> = waiting
        .ready(&world_map.blocks, &reaches, requested.into_iter(), now)
        .into_iter()
        .map(group_of)
        .collect();
    drop(ready_zone);
    let queue_zone = shared::perf::scope("client.meshing.requests.queue");
    queued_meshes.request(ready.into_iter().collect());
    drop(queue_zone);
    drop(requests_zone);
    let start_zone = shared::perf::scope("client.meshing.start");
    let mut groups: Vec<GroupToMesh> = Vec::new();
    let most_started = if arriving {
        MESHES_IN_FLIGHT
    } else {
        GROUPS_STARTED_PER_FRAME
    };
    for group in queued_meshes.take_nearest(group_of(player_chunk), most_started) {
        if needs_mesh(&world_map, group) {
            let render = world_map.render.get_mut(&group).expect("a group to mesh");
            let distance = group_distance(group, &centres);
            let shading = Shading::of(distance, render.shading, night_vision);
            render.shading = Some(shading);
            let chunks = if shading.coarseness() > 1 {
                held_chunks(&world_map, group)
            } else {
                chunks_to_mesh(&world_map, group).collect()
            };
            groups.push((group, chunks, shading, 0));
        } else if let Some(render) = world_map.render.get_mut(&group) {
            // Nothing to show: what it holds is shown
            render.meshed = true;
        }
    }
    // Once the shading of every group of them is known
    for (group, _, shading, sides) in &mut groups {
        *sides = skirts(&world_map, *group, *shading, &centres, night_vision);
    }
    if !groups.is_empty() {
        // Kept for the world, whose terrain they are
        // a void world has no ground where its chunks are not loaded
        let noises = biomes
            .map(|biomes| biomes.0.clone())
            .filter(|noises| !noises.is_void());
        let wells = wells.map(|wells| wells.0.clone());
        let same_world = match (surfaces.as_ref(), noises.as_ref()) {
            (Some(surfaces), Some(noises)) => {
                Arc::ptr_eq(&surfaces.noises, noises)
                    && wells.as_ref().map_or(surfaces.wells.is_empty(), |wells| {
                        Arc::ptr_eq(&surfaces.wells, wells)
                    })
            }
            (kept, noises) => kept.is_none() && noises.is_none(),
        };
        if !same_world {
            let wells = wells.unwrap_or_else(|| Arc::from([]));
            *surfaces = noises.map(|noises| TerrainSurfaces::new(noises, wells));
            if let Some(mut shared) = shared_surfaces {
                shared.0 = surfaces.clone();
            }
        }
        // a page has one thread: its chunks are meshed in turn all the same
        let alone = queued_meshes.meshes.is_empty() && groups.len() == 1 && !crate::web::IS_WEB;
        queued_meshes.meshes.extend(spawn_meshing_tasks(
            &world_map.blocks,
            shown.get(world_map.blocks.portals()),
            &block_textures.looks,
            groups,
            (surfaces.clone(), graphics.smooth_lighting, alone),
            |chunk_pos| {
                world_map
                    .render
                    .get(&group_of(chunk_pos))
                    .is_some_and(|render| render.meshed)
            },
        ));
    }

    drop(start_zone);

    // The meshes shown in a frame go to the GPU before it is drawn
    let show_zone = shared::perf::scope("client.meshing.show");
    let mut vertices_left = VERTICES_SHOWN_PER_FRAME;
    let showing = Instant::now();
    let player_reach = ChunkReach::new(player_chunk, distance, &Default::default());
    let eye = eye_group(&camera, player_chunk);
    let ClientWorldMap {
        render,
        liquids,
        stale_liquids,
        ..
    } = &mut *world_map;
    queued_meshes.meshes.retain_mut(|task| {
        if !arriving && (vertices_left == 0 || showing.elapsed() >= SHOW_TIME_PER_FRAME) {
            return true;
        }
        // The groups gone want no mesh, nor those shown with a mesh requested after this one,
        // which it must not replace
        let request_ts = task.mesh_request_ts;
        let stale = &task.stale;
        let outdated_shown = task.shows_outdated();
        let wanted = |render: &fast::HashMap<IVec3, ChunkRender>, group: &IVec3| {
            (outdated_shown || !stale.contains(group))
                && render
                    .get(group)
                    .is_some_and(|chunk| chunk.is_newer_than_displayed(request_ts))
        };
        if !task.groups.iter().any(|group| wanted(render, group)) {
            return false;
        }
        let Some(new_meshes) = block_on(future::poll_once(&mut task.thread)) else {
            // Keep the task until it is done
            return true;
        };
        for (group, mut new_meshes) in task.groups.iter().zip(new_meshes) {
            if !wanted(render, group) {
                continue;
            }
            if let Some(ambience) = ambience.as_mut() {
                ambience.set_group(*group, std::mem::take(&mut new_meshes.ambient));
            }
            let chunk = render.get_mut(group).expect("a group wanted");
            chunk.last_mesh_ts = task.mesh_request_ts;
            chunk.meshed = true;
            let vertices = new_meshes.solid_vertices()
                + new_meshes.liquid.as_ref().map_or(0, LiquidFaces::vertices);
            vertices_left = vertices_left.saturating_sub(vertices);
            MESHES_SHOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let liquids_change = update_chunk(
                chunk,
                group_origin(*group),
                &material_resource,
                &mut commands,
                &mut meshes,
                new_meshes,
                (
                    shadow_role(*group, player_chunk, &approach.twins, distance),
                    SolidView::of(*group, &player_reach, eye),
                ),
            );
            if liquids_change {
                let liquid_group = liquid_group_of(*group);
                let groups = &mut liquids.entry(liquid_group).or_default().groups;
                if chunk.liquid.is_some() {
                    groups.insert(*group);
                } else {
                    groups.remove(group);
                }
                stale_liquids.insert(liquid_group);
            }
        }
        false
    });
    drop(show_zone);
    draw_stale_liquids(
        &mut world_map,
        &player_reach,
        &material_resource,
        &mut commands,
        &mut meshes,
    );
    if let Some(mut backlog) = backlog {
        backlog.set_if_neq(MeshBacklog(
            queued_meshes.pending.len() + queued_meshes.in_flight(),
        ));
    }
}

/// About the most vertices of the meshes shown in a frame, give or take a mesh: a group of
/// chunks far away may have a hundred thousand, and sending many to the GPU at once would stall
/// the frame.
const VERTICES_SHOWN_PER_FRAME: usize = 200_000;

/// About the most time spent showing the meshes made in a frame, give or take a task's: each
/// group shown spawns or updates up to `meshing::BUCKETS` entities, whose commands, transforms,
/// visibility and extraction cost the frame again later; the meshes left are shown in the next
/// frames, the nearest first, as their tasks were started.
const SHOW_TIME_PER_FRAME: Duration = Duration::from_millis(2);

/// How far from the player, in chunks along x and z, the chunks cast shadows: the shadows are
/// drawn within 150 blocks of the camera (`CascadeShadowConfig`), and a chunk farther than 192
/// only shades them with the sun on the horizon. The others are not tested against the
/// frusta of the shadow cascades in every frame.
pub const SHADOW_CASTER_DISTANCE: i32 = 12;

/// Whether the solid faces of the group `group` cast shadows, around the chunks `centres`: some
/// of its columns are within `SHADOW_CASTER_DISTANCE` of one.
fn casts_shadow(group: IVec3, centres: &[IVec3]) -> bool {
    group_distance(group, centres) <= SHADOW_CASTER_DISTANCE
}

/// How far, in chunks along x or z, the nearest column of the group `group` is from the nearest
/// of the chunks `centres` (`i32::MAX` for none). Its height does not count: the render distance
/// is far shorter up and down than across.
pub(super) fn group_distance(group: IVec3, centres: &[IVec3]) -> i32 {
    let first = group.xz() * GROUP_WIDTH;
    let last = first + IVec2::splat(GROUP_WIDTH - 1);
    centres
        .iter()
        .map(|centre| {
            let column = centre.xz();
            // How far the column is from the nearest column of the group, along each axis
            let apart = (first - column).max(column - last).max(IVec2::ZERO);
            apart.max_element()
        })
        .min()
        .unwrap_or(i32::MAX)
}

/// How the faces of a group are lit, by how far it is from the player and from the twins of the
/// portals it approaches (`Shading::of`), from the nearest to the farthest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shading {
    /// As the settings say: smoothly, with ambient occlusion, if `smooth_lighting`.
    #[default]
    Near,
    /// As `Near`, but the faces no light reaches, of neither the sky nor a block, merge across
    /// their ambient occlusion (`Lighting::merge_dark`). `chunk.wgsl` draws them at 3 % of the
    /// light the sky would give: the shading of a dark cave shows up close, not so far away.
    Dark,
    /// Flat: each face takes the light of the cell in front of it, without ambient occlusion
    /// (`Lighting::smooth` off), so that far more of them merge. Past `FAR_FLAT_LIGHT` a block
    /// is a pixel or two wide, too small for its corners to show.
    Far,
    /// As `Far`, from the blocks downsampled 2 times along each axis (`lod`): past
    /// `HALF_DETAIL_FROM` a block is about a pixel wide.
    Half,
    /// As `Half`, 4 times (`lod`), past `QUARTER_DETAIL_FROM`.
    Quarter,
}

/// From how far, in chunks, the dark faces merge (`Shading::Dark`): 128 blocks, past the reach
/// of the light of a torch and of any cave a player looks into from inside it.
pub const DARK_MERGE_FROM: i32 = 8;

/// From how far, in chunks, the faces are lit flat (`Shading::Far`): 384 blocks.
pub const FAR_FLAT_LIGHT: i32 = 24;

/// From how far, in chunks, the groups are meshed from their blocks downsampled 2 times
/// (`Shading::Half`): 512 blocks, where a block is 2 pixels wide on a window 2000 pixels wide.
pub const HALF_DETAIL_FROM: i32 = 32;

/// From how far, in chunks, the groups are meshed from their blocks downsampled 4 times
/// (`Shading::Quarter`): 1024 blocks, past a render distance of 64. From 48 chunks it saved
/// only 0.1 to 0.3 ms of GPU at RD 64 (lot T8), and its cells of 4 blocks showed on the far
/// mountains: it is kept for larger render distances.
pub const QUARTER_DETAIL_FROM: i32 = 64;

/// `HALF_DETAIL_FROM` and `QUARTER_DETAIL_FROM`, or the two distances of
/// `RUSTCRAFT_PERF_LOD="HALF,QUARTER"` (`off`: none), a probe of the performance study. Read
/// once.
static DETAIL_FROM: LazyLock<[i32; 2]> = LazyLock::new(|| {
    let Ok(value) = std::env::var("RUSTCRAFT_PERF_LOD") else {
        return [HALF_DETAIL_FROM, QUARTER_DETAIL_FROM];
    };
    let mut distances = value
        .split(',')
        .map(|d| d.trim().parse().unwrap_or(i32::MAX));
    let half = distances.next().unwrap_or(i32::MAX);
    [half, distances.next().unwrap_or(i32::MAX)]
});

/// How many chunks past the distance it starts from a group must be to take a farther shading:
/// it takes a nearer one again as soon as it is nearer than that distance. A player who walks
/// to and fro across the border of a chunk does not have the groups there meshed again.
pub const SHADING_HYSTERESIS: i32 = 2;

/// The most groups asked to be meshed again in a frame because their shading changed.
const SHADING_REMESHES_PER_FRAME: usize = 8;

impl Shading {
    /// Each shading, by its distance.
    const ALL: [Shading; 5] = [
        Shading::Near,
        Shading::Dark,
        Shading::Far,
        Shading::Half,
        Shading::Quarter,
    ];

    /// The distance from which each shading of `ALL` but the first starts.
    fn from() -> [i32; 4] {
        let [half, quarter] = *DETAIL_FROM;
        [DARK_MERGE_FROM, FAR_FLAT_LIGHT, half, quarter]
    }

    /// The shading of a group `distance` chunks away (`group_distance`), which had `was`
    /// (`None` for a group never meshed): a farther one from `SHADING_HYSTERESIS` past the
    /// distance it starts from, a nearer one as soon as nearer than it. Under night vision,
    /// which lights the dark faces as a light of the blocks would, they are not merged.
    pub fn of(distance: i32, was: Option<Shading>, night_vision: bool) -> Shading {
        let level = |shading: Shading| Self::ALL.iter().position(|s| *s == shading).unwrap_or(0);
        let mut at = 0;
        for (threshold, from) in Self::from().iter().enumerate() {
            // Already past it, or first meshed: no margin
            let margin = match was {
                Some(was) if level(was) <= threshold => SHADING_HYSTERESIS,
                _ => 0,
            };
            if distance >= from.saturating_add(margin) {
                at = threshold + 1;
            }
        }
        match Self::ALL[at] {
            Shading::Dark if night_vision => Shading::Near,
            shading => shading,
        }
    }

    /// How the faces are lit with this shading, by the light of `volume`, and smoothly if the
    /// settings say `smooth`.
    pub fn lighting(self, volume: &LightVolume, smooth: bool) -> Lighting<'_> {
        Lighting {
            volume,
            smooth: smooth && matches!(self, Shading::Near | Shading::Dark),
            merge_dark: self == Shading::Dark,
        }
    }

    /// How many blocks wide a cell of the group is drawn: 1, or 2 or 4 for the coarse levels
    /// (`lod`).
    pub fn coarseness(self) -> i32 {
        match self {
            Shading::Half => 2,
            Shading::Quarter => 4,
            _ => 1,
        }
    }
}

/// The step to the group across the side `side`, in the order of `meshing::bucket_side`: +x,
/// -x, +y, -y, +z then -z.
fn side_offset(side: usize) -> IVec3 {
    let mut offset = IVec3::ZERO;
    offset[side / 2] = if side.is_multiple_of(2) { 1 } else { -1 };
    offset
}

/// The sides of the group `group`, of shading `shading`, across which the group is finer
/// (`Shading::coarseness`), by bit (`side_offset`): its coarse cells are drawn against them as
/// against air, a skirt that leaves no gap where its coarse ground is lower than their blocks.
/// A group never meshed is taken as shaded by its distance to the chunks `centres`.
fn skirts(
    world_map: &ClientWorldMap,
    group: IVec3,
    shading: Shading,
    centres: &[IVec3],
    night_vision: bool,
) -> u8 {
    let coarseness = shading.coarseness();
    if coarseness == 1 {
        return 0;
    }
    (0..6).fold(0, |skirts, side| {
        let neighbour = group + side_offset(side);
        let theirs = world_map
            .render
            .get(&neighbour)
            .and_then(|render| render.shading)
            .unwrap_or_else(|| Shading::of(group_distance(neighbour, centres), None, night_vision));
        if theirs.coarseness() < coarseness {
            skirts | 1 << side
        } else {
            skirts
        }
    })
}

/// The loaded chunks of the group `group` that hold some block: a coarse level reads them all,
/// those buried too, which fill their coarse cells.
fn held_chunks(world_map: &ClientWorldMap, group: IVec3) -> Vec<IVec3> {
    world_map
        .render
        .get(&group)
        .into_iter()
        .flat_map(|render| render.chunks.iter())
        .filter(|chunk_pos| {
            world_map
                .blocks
                .chunk(*chunk_pos)
                .is_some_and(|chunk| !chunk.is_empty())
        })
        .collect()
}

/// Of the groups of `world_map` that show a mesh, the nearest `SHADING_REMESHES_PER_FRAME`
/// whose shading should change (`Shading::of`) for the chunks `centres` and `night_vision`,
/// their new shading set: they are to be meshed again. Also whether more are left.
#[cfg(test)]
fn reshaded_groups(
    world_map: &mut ClientWorldMap,
    centres: &[IVec3],
    night_vision: bool,
) -> (Vec<IVec3>, bool) {
    let mut candidates: Vec<IVec3> = world_map.render.keys().copied().collect();
    let groups = reshade_among(world_map, &mut candidates, centres, night_vision, false);
    (groups, !candidates.is_empty())
}

/// `reshaded_groups` among the groups `candidates` only, which keeps those whose shading is
/// still to change once these are taken. While `busy`, with groups waiting for their mesh or
/// being meshed, a group that goes from `Shading::Near` to `Shading::Dark` waits, kept among
/// the candidates: its mesh is right at any distance, only heavier, and in a flight the
/// threads are to mesh the chunks coming in ahead rather than those left behind.
fn reshade_among(
    world_map: &mut ClientWorldMap,
    candidates: &mut Vec<IVec3>,
    centres: &[IVec3],
    night_vision: bool,
    busy: bool,
) -> Vec<IVec3> {
    let shows = |render: &ChunkRender| render.has_solid() || render.liquid.is_some();
    let mut deferred = Vec::new();
    let mut changed: Vec<(i32, IVec3, Shading)> = candidates
        .iter()
        .filter_map(|group| {
            let render = world_map.render.get(group).filter(|render| shows(render))?;
            let distance = group_distance(*group, centres);
            let shading = Shading::of(distance, render.shading, night_vision);
            if busy && render.shading == Some(Shading::Near) && shading == Shading::Dark {
                deferred.push(*group);
                return None;
            }
            (render.shading != Some(shading)).then_some((distance, *group, shading))
        })
        .collect();
    if changed.len() > SHADING_REMESHES_PER_FRAME {
        changed.select_nth_unstable_by_key(SHADING_REMESHES_PER_FRAME - 1, |c| c.0);
        *candidates = changed[SHADING_REMESHES_PER_FRAME..]
            .iter()
            .map(|c| c.1)
            .collect();
        changed.truncate(SHADING_REMESHES_PER_FRAME);
    } else {
        candidates.clear();
    }
    candidates.extend(deferred);
    let mut groups: Vec<IVec3> = Vec::with_capacity(changed.len());
    let mut finer = Vec::new();
    for (_, group, shading) in changed {
        if let Some(render) = world_map.render.get_mut(&group) {
            let was = render.shading.map_or(1, Shading::coarseness);
            if shading.coarseness() < was {
                finer.push((group, shading.coarseness()));
            }
            render.shading = Some(shading);
        }
        groups.push(group);
    }
    // The coarser groups around a group that became finer are drawn with a skirt against it
    // (`skirts`): they are meshed again too
    for (group, coarseness) in finer {
        for side in 0..6 {
            let neighbour = group + side_offset(side);
            let coarser = world_map.render.get(&neighbour).is_some_and(|render| {
                shows(render) && render.shading.map_or(1, Shading::coarseness) > coarseness
            });
            if coarser && !groups.contains(&neighbour) {
                groups.push(neighbour);
            }
        }
    }
    groups
}

/// What shadows the solid faces of a group cast (`shadow_role`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShadowRole {
    /// None.
    None,
    /// Shadows in every view.
    Own,
    /// Shadows in the views of the portal cameras only (`CastsForTwinsOnly`).
    ForTwinsOnly,
}

/// What shadows the group `group` casts, for a player in the chunk `player_chunk` who
/// approaches the twins `twins` (`Approach::twins`), at the render distance `distance`: within
/// `SHADOW_CASTER_DISTANCE` of the player and within its own reach, in every view; else within
/// it of a twin and within the reach the player will have there, whose portal camera draws the
/// shadows the player will see there after crossing, in the views of the portal cameras only, so
/// that the player's own view does not change with a portal
/// (`keep_twin_shadows_to_portal_cameras`). The sky light shadows `PORTAL_CHUNKS_LAYER` too, for
/// the groups around a far twin: a group past the player's own reach, on that layer, never casts
/// in every view, as it would into the player's cascades from beyond its fog. Nor does a group
/// beyond the vertical render distance, reached only as part of a body of the sky (a sky islet
/// overhead, `BODY_VERTICAL_REACH`), which would cast into every cascade.
fn shadow_role(group: IVec3, player_chunk: IVec3, twins: &[IVec3], distance: i32) -> ShadowRole {
    let casts_around = |centre: IVec3| {
        casts_shadow(group, &[centre])
            && within_vertical_reach(group, centre, distance)
            && drawn_by_player(
                group,
                &ChunkReach::new(centre, distance, &Default::default()),
            )
    };
    if casts_around(player_chunk) {
        ShadowRole::Own
    } else if twins.iter().any(|twin| casts_around(*twin)) {
        ShadowRole::ForTwinsOnly
    } else {
        ShadowRole::None
    }
}

/// Whether some chunk of the group `group` is within the vertical render distance of the chunk
/// `centre` at the render distance `distance`, the margin included.
fn within_vertical_reach(group: IVec3, centre: IVec3, distance: i32) -> bool {
    let first = group.y * GROUP_WIDTH;
    let last = first + GROUP_WIDTH - 1;
    let apart = (first - centre.y).max(centre.y - last).max(0);
    apart <= vertical_render_distance(distance) + UNLOAD_MARGIN
}

/// Marks a group that casts shadows for the twins only (`ShadowRole::ForTwinsOnly`). Bevy lists
/// per camera the meshes each shadow cascade draws, and `keep_twin_shadows_to_portal_cameras`
/// takes it out of the lists of the other cameras.
#[derive(Component)]
pub(crate) struct CastsForTwinsOnly;

/// Makes the groups within `SHADOW_CASTER_DISTANCE` of the player and of the twins it
/// approaches, and only them, cast shadows as `shadow_role` says, once these change. A group
/// shown since was spawned as it should be.
pub fn shadow_casters_system(
    world_map: Res<ClientWorldMap>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    approach: Option<Res<Approach>>,
    (render_distance, server_limit): (Res<RenderDistance>, Option<Res<ServerRenderDistanceLimit>>),
    mut last: Local<Option<(IVec3, Vec<IVec3>, i32)>>,
    mut commands: Commands,
) {
    shared::perf_scope!("client.shadow_casters");
    let Ok(player) = player.single() else {
        return;
    };
    let twins = approach
        .map(|approach| approach.twins.clone())
        .unwrap_or_default();
    let distance = granted_render_distance(Some(&render_distance), server_limit.as_deref()) as i32;
    let now = (
        world_position_to_chunk_position(player.translation),
        twins,
        distance,
    );
    let Some(before) = last.replace(now.clone()) else {
        return;
    };
    if before == now {
        return;
    }
    for (group, render) in &world_map.render {
        let role = shadow_role(*group, now.0, &now.1, now.2);
        if shadow_role(*group, before.0, &before.1, before.2) == role {
            continue;
        }
        for entity in render.solid_entities() {
            set_shadow_role(&mut commands.entity(entity), role);
        }
    }
}

/// Makes the solid entity `entity` cast shadows as `role` says (`shadow_casters_system`).
fn set_shadow_role(entity: &mut EntityCommands, role: ShadowRole) {
    match role {
        ShadowRole::None => {
            entity
                .try_insert(NotShadowCaster)
                .try_remove::<CastsForTwinsOnly>();
        }
        ShadowRole::Own => {
            entity.try_remove::<(NotShadowCaster, CastsForTwinsOnly)>();
        }
        ShadowRole::ForTwinsOnly => {
            entity
                .try_insert(CastsForTwinsOnly)
                .try_remove::<NotShadowCaster>();
        }
    }
}

/// Takes the groups that cast shadows for the twins only (`CastsForTwinsOnly`) out of the
/// shadow cascades of every camera but the portal cameras, once Bevy has listed what each
/// cascade draws: around a close twin, they are among the player's own chunks, and at a low sun
/// their shadows reach the player's own view, which must not change with a portal.
pub fn keep_twin_shadows_to_portal_cameras(
    for_twins_only: Query<(), With<CastsForTwinsOnly>>,
    portal_cameras: Query<(), With<PortalCamera>>,
    mut lights: Query<&mut CascadesVisibleEntities>,
) {
    if for_twins_only.is_empty() {
        return;
    }
    for mut lists in &mut lights {
        for (camera, cascades) in &mut lists.entities {
            if portal_cameras.contains(*camera) {
                continue;
            }
            for cascade in cascades {
                cascade
                    .entities
                    .retain(|entity| !for_twins_only.contains(*entity));
            }
        }
    }
}

/// Puts each group the player has within its own reach (`ChunkReach::within`, its render
/// distance plus `UNLOAD_MARGIN`) on layer 0, which the player's camera draws, and the others,
/// which the server sent for a portal (`ChunkReach::portal_chunks`), on `PORTAL_CHUNKS_LAYER`,
/// which only the portal cameras draw: past the player's fog they would show as dark shapes on
/// the sky, and cost a draw for nothing. A group changes layer as the player moves; a group
/// shown since is spawned on its layer (`update_chunk`). Tens of thousands of groups are held at
/// a large render distance: they are gone through only when the reach changes.
pub fn portal_chunks_layers_system(
    mut world_map: ResMut<ClientWorldMap>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    camera: Query<&Transform, With<CameraController>>,
    render_distance: Res<RenderDistance>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    layers: Query<Option<&RenderLayers>>,
    mut last: Local<Option<(IVec3, i32, IVec3)>>,
    mut commands: Commands,
) {
    shared::perf_scope!("client.portal_layers");
    let Ok(player) = player.single() else {
        return;
    };
    let distance = granted_render_distance(Some(&render_distance), server_limit.as_deref()) as i32;
    let centre = world_position_to_chunk_position(player.translation);
    let eye = eye_group(&camera, centre);
    if last.replace((centre, distance, eye)) == Some((centre, distance, eye)) {
        return;
    }
    let reach = ChunkReach::new(centre, distance, &Default::default());
    for (group, render) in &mut world_map.render {
        show_solid_view(render, SolidView::of(*group, &reach, eye), &mut commands);
    }
    let player_layer = RenderLayers::layer(0);
    let portal_layer = RenderLayers::layer(PORTAL_CHUNKS_LAYER);
    let liquids = world_map.liquids.iter().filter_map(|(liquids, render)| {
        let first = *liquids * LIQUID_GROUP_WIDTH;
        Some((
            columns_drawn_by_player(first, LIQUID_GROUP_WIDTH, &reach),
            render.entity?,
        ))
    });
    for (drawn, entity) in liquids {
        let wanted = if drawn { &player_layer } else { &portal_layer };
        let Ok(layers) = layers.get(entity) else {
            continue;
        };
        if layers.unwrap_or(&player_layer) == wanted {
            continue;
        }
        commands.entity(entity).try_insert(wanted.clone());
    }
}

/// Whether some column of `group` is within the player's own reach, the margin included.
fn drawn_by_player(group: IVec3, reach: &ChunkReach) -> bool {
    columns_drawn_by_player(group.xz() * GROUP_WIDTH, GROUP_WIDTH, reach)
}

/// Whether some of the `width` × `width` columns from the column `first` is within the player's
/// own reach, the margin included.
fn columns_drawn_by_player(first: IVec2, width: i32, reach: &ChunkReach) -> bool {
    (0..width).any(|x| {
        (0..width).any(|z| {
            let column = IVec3::new(first.x + x, reach.center.y, first.y + z);
            reach.within(column, UNLOAD_MARGIN)
        })
    })
}

/// How many group meshes were started, for the benchmarks.
pub(crate) static MESHES_STARTED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// How many group meshes were shown, for the benchmarks.
pub(crate) static MESHES_SHOWN: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// A group to mesh (`spawn_meshing_tasks`): its position, its chunks to mesh, its shading, and
/// the sides it is drawn with a skirt against (`skirts`).
pub(super) type GroupToMesh = (IVec3, Vec<IVec3>, Shading, u8);

/// Starts meshing each of `groups`, in this order: one mesh of the chunks given with each, lit
/// by the light of the groups of its columns among them (`LightVolume`), a task for them all,
/// where the terrain `surfaces` say what the chunks that are not loaded hold, and smoothly if
/// `smooth` (`Lighting`). The chunks of a group are
/// meshed side by side if it is `alone`, the only mesh being made. The tasks share a copy of the
/// chunks they read: those of their groups, those around each that `read_by_mesh` gives, as a
/// mesh depends on the neighbours of its chunk, and those their light depends on, up to the top
/// of the loaded column over an open sky. Copying the whole world instead would stall the frame
/// once it is large. One copy for every task: the columns side by side read most of the same
/// chunks (a box one chunk larger than theirs on every side), and a copy for each read each
/// chunk up to four times. What each reads is found on every thread of the compute pool: over
/// the Abyss, the columns read thousands of chunks in a frame. A loaded chunk beside them that
/// `shown` says is not shown yet is drawn against as air by the solid faces
/// (`meshing::Unshown`).
pub(super) fn spawn_meshing_tasks(
    blocks: &ChunkMap,
    portals: &Portals,
    looks: &Arc<BlockLooks>,
    groups: Vec<GroupToMesh>,
    (surfaces, smooth, alone): (Option<Arc<TerrainSurfaces>>, bool, bool),
    shown: impl Fn(IVec3) -> bool,
) -> Vec<MeshingTask> {
    let pool = AsyncComputeTaskPool::get();
    let unshown: Arc<Unshown> = Arc::new(
        groups
            .iter()
            .flat_map(|(_, chunks, _, _)| chunks.iter())
            .flat_map(|chunk_pos| SIX_OFFSETS.map(|offset| *chunk_pos + offset))
            .filter(|neighbour| blocks.is_chunk_loaded(*neighbour) && !shown(*neighbour))
            .collect(),
    );
    // The groups of the same columns are lit at once: the light of a group reads the chunks
    // around it and above it, which those above and below it share
    let mut columns: Vec<Vec<GroupToMesh>> = Vec::new();
    for group in groups {
        match columns
            .iter_mut()
            .find(|column| column[0].0.xz() == group.0.xz())
        {
            Some(column) => column.push(group),
            None => columns.push(vec![group]),
        }
    }
    let nearby = {
        shared::perf_scope!("client.meshing.start.copy");
        // The chunks each column reads that are loaded
        let reads = on_the_compute_pool(&columns, 1, |column| {
            let read = column.iter().flat_map(|(_, chunks, _, _)| {
                let around = chunks
                    .iter()
                    .flat_map(|chunk_pos| read_by_mesh().map(move |offset| *chunk_pos + offset));
                around.chain(chunks_lighting(blocks, chunks))
            });
            read.filter(|chunk_pos| blocks.is_chunk_loaded(*chunk_pos))
                .collect::<Vec<IVec3>>()
        });
        let mut nearby = ChunkMap::default();
        // with the vault, under whose Void the sky lights from every side
        nearby.set_vault(blocks.vault());
        for chunk_pos in reads.into_iter().flatten() {
            if !nearby.is_chunk_loaded(chunk_pos) {
                if let Some(chunk) = blocks.chunk(chunk_pos) {
                    nearby.insert_chunk(chunk_pos, chunk.clone());
                }
            }
        }
        // The faces the portals shown cover are not drawn
        *nearby.portals_mut() = portals.clone();
        // and the chests drawn open, as models of their own, not at all
        nearby.open_lids.clone_from(&blocks.open_lids);
        // and the cracks of the blocks being mined over them
        nearby.clone_cracks_from(blocks);
        Arc::new(nearby)
    };
    columns
        .into_iter()
        .map(|column| {
            let blocks = Arc::clone(&nearby);
            MESHES_STARTED.fetch_add(column.len(), std::sync::atomic::Ordering::Relaxed);
            let looks = Arc::clone(looks);
            let surfaces = surfaces.clone();
            let unshown = Arc::clone(&unshown);
            MeshingTask {
                groups: column.iter().map(|(group, _, _, _)| *group).collect(),
                stale: Vec::new(),
                mesh_request_ts: Instant::now(),
                thread: frame_work::spawn(async move {
                    // with the waits for the chunk tasks it spawned
                    shared::perf_scope!("client.meshing.task");
                    let mut prior = TerrainPrior::new(surfaces);
                    let every_chunk: Vec<IVec3> = column
                        .iter()
                        .flat_map(|(_, chunks, _, _)| chunks.iter().copied())
                        .collect();
                    let light = {
                        shared::perf_scope!("client.meshing.light");
                        Arc::new(LightVolume::of_chunks(&blocks, &every_chunk, &mut prior))
                    };
                    frame_work::step().await;
                    let mut group_meshes = Vec::with_capacity(column.len());
                    for (group, chunks, shading, skirts) in column {
                        let coarseness = shading.coarseness();
                        if coarseness > 1 {
                            let coarse =
                                lod::coarse_group(&blocks, &light, group, coarseness, skirts);
                            group_meshes.push(world::meshing::coarse_group_mesh(
                                &coarse, coarseness, &looks,
                            ));
                            frame_work::step().await;
                            continue;
                        }
                        let mut meshed = Vec::with_capacity(chunks.len());
                        if alone {
                            // Side by side: a block broken is shown as soon as when each chunk
                            // was drawn alone
                            let faces: Vec<_> = chunks
                                .into_iter()
                                .map(|chunk_pos| {
                                    let blocks = Arc::clone(&blocks);
                                    let looks = Arc::clone(&looks);
                                    let light = Arc::clone(&light);
                                    let unshown = Arc::clone(&unshown);
                                    pool.spawn(async move {
                                        let lighting = shading.lighting(&light, smooth);
                                        world::meshing::chunk_faces_at(
                                            &blocks, chunk_pos, &looks, lighting, &unshown,
                                        )
                                        .map(|faces| (chunk_pos, faces))
                                    })
                                })
                                .collect();
                            for task in faces {
                                meshed.extend(task.await);
                            }
                        } else {
                            // In turn: tasks of its own would wait behind the light of every
                            // other column, which delays the nearest
                            let lighting = shading.lighting(&light, smooth);
                            for chunk_pos in chunks {
                                let faces = world::meshing::chunk_faces_at(
                                    &blocks, chunk_pos, &looks, lighting, &unshown,
                                );
                                meshed.extend(faces.map(|faces| (chunk_pos, faces)));
                                frame_work::step().await;
                            }
                        }
                        group_meshes.push(world::meshing::group_mesh(
                            meshed,
                            group_origin(group),
                            &looks,
                        ));
                        frame_work::step().await;
                    }
                    group_meshes
                }),
            }
        })
        .collect()
}

/// Meshes every loaded chunk again when the reload key is pressed.
pub fn chunk_force_reload_system(
    mut world_map: ResMut<ClientWorldMap>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    mut ev_writer: MessageWriter<WorldRenderRequestUpdateEvent>,
    mut commands: Commands,
    ui_mode: Res<UIMode>,
) {
    if *ui_mode == UIMode::Closed
        && is_action_just_pressed(GameAction::ReloadChunks, &keyboard_input, &key_map)
    {
        respawn_every_group(&mut world_map, &mut commands, &mut ev_writer);
    }
}

/// Despawns the entities of every group and meshes each again, into new entities.
pub(crate) fn respawn_every_group(
    world_map: &mut ClientWorldMap,
    commands: &mut Commands,
    ev_writer: &mut MessageWriter<WorldRenderRequestUpdateEvent>,
) {
    for liquids in world_map
        .liquids
        .drain()
        .filter_map(|(_, liquids)| liquids.entity)
    {
        commands.entity(liquids).despawn();
    }
    world_map.stale_liquids.clear();
    for chunk in world_map.render.values_mut() {
        chunk.liquid = None;
        for entity in chunk.solid_entities() {
            commands.entity(entity).despawn();
        }
        chunk.entities = Default::default();
        for pos in chunk.chunks.iter() {
            ev_writer.write(WorldRenderRequestUpdateEvent::ChunkToReload(pos));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::meshing::{ANY_BUCKET, BUCKETS};
    use bevy::ecs::message::Messages;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::ecs::world::CommandQueue;
    use bevy::mesh::PrimitiveTopology;
    use shared::world::{BlockData, BlockDirection, BlockId, Chunk, BREAK_PROGRESS_FULL};
    use shared::CHUNK_SIZE;
    use std::collections::HashMap;

    /// The chunks a remesh is asked for after the block at (5, 5, 5) goes from `before` to
    /// `after`, as told by a `BlockChanged`.
    fn remeshed_after(before: BlockData, after: BlockData) -> usize {
        let mut world = World::new();
        let mut map = ClientWorldMap::default();
        map.blocks.insert_chunk(IVec3::ZERO, Chunk::new());
        map.blocks.set_block(IVec3::splat(5), before);
        map.blocks.take_changed_blocks();
        map.blocks.set_block(IVec3::splat(5), after);
        world.insert_resource(map);
        world.init_resource::<Messages<BlockChanged>>();
        world.init_resource::<Messages<WorldRenderRequestUpdateEvent>>();
        world.write_message(BlockChanged {
            position: IVec3::splat(5),
            before: Some(before),
            after: Some(after),
            by_local_player: true,
        });
        world
            .run_system_once(request_remesh_of_changed_blocks_system)
            .unwrap();
        world
            .resource_mut::<Messages<WorldRenderRequestUpdateEvent>>()
            .drain()
            .count()
    }

    /// How many meshes of its chunk mining each block takes, one hit at a time, before and
    /// after the hits that do not change the cracks were left out.
    #[test]
    #[ignore = "benchmark: run it with --ignored"]
    fn bench_mining_remeshes() {
        let (mut hits, mut meshes) = (0, 0);
        let mined = [
            BlockId::Dirt,
            BlockId::Grass,
            BlockId::Sand,
            BlockId::Stone,
            BlockId::Cobblestone,
            BlockId::OakLog,
            BlockId::OakPlanks,
            BlockId::OakLeaves,
        ];
        for id in mined {
            let break_hits = id.break_hits(None, 1).unwrap();
            let hit = |hits: u32| BlockData {
                breaking_progress: (u32::from(BREAK_PROGRESS_FULL) * hits / break_hits) as u8,
                ..BlockData::new(id, BlockDirection::Front)
            };
            // The last hit breaks the block, which always changes its chunk
            hits += break_hits as usize;
            meshes += 1
                + (1..break_hits)
                    .filter(|&n| !drawn_the_same(Some(hit(n - 1)), Some(hit(n))))
                    .count();
        }
        println!(
            "mining {} kinds of block: {hits} meshes before, {meshes} now",
            mined.len()
        );
    }

    #[test]
    fn an_empty_group_is_meshed_only_to_clear_what_it_showed() {
        let mut map = ClientWorldMap::default();
        let empty = IVec3::new(0, 2, 0);
        let full = IVec3::X * GROUP_WIDTH;
        for pos in [empty, full] {
            map.blocks.insert_chunk(pos, Chunk::new());
            map.chunk_arrived(pos);
        }
        map.blocks.set_block(
            full * CHUNK_SIZE,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        assert!(!needs_mesh(&map, group_of(empty)), "empty, nothing shown");
        assert_eq!(chunks_to_mesh(&map, group_of(empty)).count(), 0);
        assert!(needs_mesh(&map, group_of(full)), "a block");
        assert_eq!(
            chunks_to_mesh(&map, group_of(full)).collect::<Vec<_>>(),
            vec![full]
        );
        assert!(!needs_mesh(&map, IVec3::Y), "not loaded");

        // Its last block broken, a group clears the faces it shows
        let mut world = World::new();
        map.render.get_mut(&group_of(empty)).unwrap().entities[ANY_BUCKET] =
            Some(world.spawn_empty().id());
        assert!(needs_mesh(&map, group_of(empty)));
    }

    #[test]
    fn a_hit_remeshes_only_when_the_cracks_of_the_block_change() {
        let hit = |progress| BlockData {
            breaking_progress: progress,
            ..BlockData::new(BlockId::Stone, BlockDirection::Front)
        };
        let level = |progress| hit(progress).get_breaking_level();
        // A stage every tenth of `BREAK_PROGRESS_FULL`
        assert_eq!((level(25), level(26), level(50)), (1, 1, 2));
        assert_eq!(remeshed_after(hit(25), hit(26)), 0, "same stage");
        assert_eq!(remeshed_after(hit(26), hit(50)), 1, "next stage");
        assert_eq!(remeshed_after(hit(0), hit(1)), 1, "the cracks appear");
        let turned = BlockData {
            direction: BlockDirection::Back,
            ..hit(26)
        };
        assert_eq!(remeshed_after(hit(25), turned), 1, "turned");
    }

    fn sorted(mut chunks: Vec<IVec3>) -> Vec<IVec3> {
        chunks.sort_by_key(|c| (c.x, c.y, c.z));
        chunks
    }

    /// The groups `chunks_lit_by_block` gives for the block at `pos`, sorted.
    fn lit_groups(blocks: &ChunkMap, pos: IVec3, sky: bool) -> Vec<IVec3> {
        let mut groups: Vec<_> = chunks_lit_by_block(blocks, pos, sky)
            .into_iter()
            .map(group_of)
            .collect();
        groups.sort_by_key(|g| g.to_array());
        groups
    }

    #[test]
    fn a_block_relights_the_groups_within_the_reach_of_the_light() {
        let blocks = ChunkMap::default();
        // In the middle of a group, the light stays in it
        let middle = IVec3::splat(GROUP_WIDTH * CHUNK_SIZE / 2);
        assert_eq!(lit_groups(&blocks, middle, true), vec![IVec3::ZERO]);
        // Near a corner, it reaches the seven groups around the corner
        let corner = lit_groups(&blocks, IVec3::splat(2), false);
        let around: Vec<_> = (-1..=0)
            .flat_map(|x| (-1..=0).flat_map(move |y| (-1..=0).map(move |z| IVec3::new(x, y, z))))
            .collect();
        assert_eq!(corner, around);
    }

    #[test]
    fn a_block_that_lets_the_sky_through_otherwise_relights_the_chunks_under_it_down_to_the_rock() {
        let mut blocks = ChunkMap::default();
        for y in -5..=2 {
            blocks.insert_chunk(IVec3::new(0, y, 0), Chunk::new());
        }
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        blocks.insert_chunk(IVec3::new(0, -4, 0), Chunk::filled(stone));
        let block = IVec3::new(5, 40, 5);
        let around = lit_groups(&blocks, block, false);
        let column = |groups: &[IVec3]| {
            groups
                .iter()
                .filter(|g| g.xz() == IVec2::ZERO)
                .map(|g| g.y)
                .collect::<Vec<_>>()
        };
        // The light of a block reaches 15 blocks up and down: chunks 1 to 3
        assert_eq!(column(&around), vec![0, 1]);
        // The sky goes down through the air of chunks 0 to -3, and lights the top of the stone
        // of chunk -4, but no farther
        let under = lit_groups(&blocks, block, true);
        assert_eq!(column(&under), vec![-2, -1, 0, 1]);
        assert!(under.iter().all(|g| g.y >= -2));
    }

    #[test]
    fn only_a_block_that_lets_another_light_through_or_gives_another_relights() {
        let block = |id| Some(BlockData::new(id, BlockDirection::Front));
        assert!(lit_differently(None, block(BlockId::Stone)));
        assert!(lit_differently(
            block(BlockId::Glass),
            block(BlockId::OakLeaves)
        ));
        assert!(!lit_differently(
            block(BlockId::Stone),
            block(BlockId::Dirt)
        ));
        // Air and a flower let the light through alike
        assert!(!lit_differently(None, block(BlockId::Poppy)));
        // A torch gives light, but lets the sky through as the air does
        assert!(!shades_differently(None, block(BlockId::Torch)));
        assert!(shades_differently(None, block(BlockId::Stone)));
        assert!(shades_differently(
            block(BlockId::Glass),
            block(BlockId::OakLeaves)
        ));
    }

    #[test]
    fn an_inner_block_touches_only_its_own_chunk() {
        assert_eq!(
            chunks_touched_by_block(IVec3::new(5, 6, 7)),
            vec![IVec3::ZERO]
        );
        assert_eq!(
            chunks_touched_by_block(IVec3::new(-5, 33, 20)),
            vec![IVec3::new(-1, 2, 1)]
        );
    }

    #[test]
    fn a_block_on_a_chunk_face_touches_the_neighbour_on_that_side() {
        let last = CHUNK_SIZE - 1;
        assert_eq!(
            chunks_touched_by_block(IVec3::new(0, 5, 5)),
            vec![IVec3::ZERO, IVec3::new(-1, 0, 0)]
        );
        assert_eq!(
            chunks_touched_by_block(IVec3::new(5, last, 5)),
            vec![IVec3::ZERO, IVec3::new(0, 1, 0)]
        );
        // The water below a block at the bottom of a chunk fills its cell under it
        assert_eq!(
            chunks_touched_by_block(IVec3::new(5, 0, 5)),
            vec![IVec3::ZERO, IVec3::new(0, -1, 0)]
        );
        assert_eq!(
            sorted(chunks_touched_by_block(IVec3::new(5, 5, CHUNK_SIZE))),
            vec![IVec3::new(0, 0, 0), IVec3::new(0, 0, 1)]
        );
    }

    #[test]
    fn a_block_on_a_vertical_edge_touches_the_chunk_across_the_edge_too() {
        let last = CHUNK_SIZE - 1;
        // A liquid across the edge shares a corner with the block
        assert_eq!(
            sorted(chunks_touched_by_block(IVec3::new(0, 5, last))),
            sorted(vec![
                IVec3::ZERO,
                IVec3::new(-1, 0, 0),
                IVec3::new(0, 0, 1),
                IVec3::new(-1, 0, 1),
            ])
        );
        // The corner of the chunk (-1, -1, -1) that faces the origin: the chunks of the cells
        // beside and above it read it, the chunks below it do not
        assert_eq!(
            sorted(chunks_touched_by_block(IVec3::splat(-1))),
            sorted(vec![
                IVec3::splat(-1),
                IVec3::new(0, -1, -1),
                IVec3::new(-1, -1, 0),
                IVec3::new(0, -1, 0),
                IVec3::new(-1, 0, -1),
            ])
        );
    }

    #[test]
    fn a_meshing_task_leaves_out_the_faces_of_the_portals_it_is_given() {
        use bevy::tasks::TaskPool;
        use shared::world::{FaceDirection, Portal, PortalColor};
        AsyncComputeTaskPool::get_or_init(TaskPool::default);
        // A stone wall facing +Z, a portal on it in the map
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.fill_box(IVec3::new(2, 2, 2), IVec3::new(5, 6, 2), BlockId::Stone);
        let portal = Portal {
            owner: 1,
            color: PortalColor::Blue,
            anchor: IVec3::new(3, 3, 2),
            face: FaceDirection::PlusZ,
            up: FaceDirection::PlusY,
        };
        world.portals_mut().insert(portal);
        let looks = Arc::new(BlockLooks::new(&HashMap::from([(
            "_Default".to_string(),
            0,
        )])));
        let vertices = |world: &ChunkMap, portals: &Portals| {
            let tasks = spawn_meshing_tasks(
                world,
                portals,
                &looks,
                vec![(IVec3::ZERO, vec![IVec3::ZERO], Shading::Near, 0)],
                (None, true, true),
                |_| true,
            );
            block_on(tasks.into_iter().next().unwrap().thread)
                .remove(0)
                .solid_vertices()
        };
        // The portal not shown yet, its wall is drawn whole, as with no portal at all
        let pierced = vertices(&world, world.portals());
        let whole = vertices(&world, &Portals::default());
        world.portals_mut().remove(1, PortalColor::Blue);
        assert_eq!(whole, vertices(&world, world.portals()));
        assert_ne!(whole, pierced);
    }

    #[test]
    fn a_meshing_task_sees_the_blocks_of_the_neighbouring_chunks() {
        use bevy::tasks::TaskPool;
        use shared::world::{BlockData, BlockDirection, BlockId};
        AsyncComputeTaskPool::get_or_init(TaskPool::default);
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        let mut world = ChunkMap::default();
        for chunk_pos in [IVec3::ZERO, IVec3::X, IVec3::new(5, 0, 0)] {
            world.insert_chunk(chunk_pos, Default::default());
        }
        world.set_block(IVec3::new(CHUNK_SIZE - 1, 5, 5), stone);
        // Against the block above, in the next chunk
        world.set_block(IVec3::new(CHUNK_SIZE, 5, 5), stone);
        let looks = Arc::new(BlockLooks::new(&HashMap::from([(
            "_Default".to_string(),
            0,
        )])));

        let tasks = spawn_meshing_tasks(
            &world,
            world.portals(),
            &looks,
            vec![(IVec3::ZERO, vec![IVec3::ZERO], Shading::Near, 0)],
            (None, true, true),
            |_| true,
        );

        let meshes = block_on(tasks.into_iter().next().unwrap().thread).remove(0);
        let in_place = world::meshing::generate_chunk_mesh(
            &world,
            world.chunk(IVec3::ZERO).unwrap(),
            &IVec3::ZERO,
            &looks,
        );
        assert_eq!(
            meshes.solid_vertices(),
            in_place.solid_mesh.unwrap().count_vertices()
        );
    }

    #[test]
    fn a_group_mesh_holds_the_faces_of_each_of_its_chunks_in_place() {
        use bevy::tasks::TaskPool;
        AsyncComputeTaskPool::get_or_init(TaskPool::default);
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        let mut world = ChunkMap::default();
        // Two chunks of the group west of the origin: its first, and its last, on top
        let chunks = [
            IVec3::new(-GROUP_WIDTH, 0, 0),
            IVec3::new(-1, GROUP_WIDTH - 1, GROUP_WIDTH - 1),
        ];
        for chunk_pos in chunks {
            world.insert_chunk(chunk_pos, Default::default());
            world.set_block(chunk_pos * CHUNK_SIZE, stone);
        }
        let looks = Arc::new(BlockLooks::new(&HashMap::from([(
            "_Default".to_string(),
            0,
        )])));
        let group = group_of(chunks[0]);
        assert_eq!(group, group_of(chunks[1]));

        let tasks = spawn_meshing_tasks(
            &world,
            world.portals(),
            &looks,
            vec![(group, chunks.to_vec(), Shading::Near, 0)],
            (None, true, true),
            |_| true,
        );
        let meshes = block_on(tasks.into_iter().next().unwrap().thread).remove(0);

        // A lone block shows its six faces, four vertices each
        assert_eq!(meshes.solid_vertices(), 2 * 6 * 4);
        let (min, max) = meshes
            .solid
            .iter()
            .flatten()
            .map(|(_, aabb)| *aabb)
            .fold((Vec3::MAX, Vec3::MIN), |(min, max), aabb| {
                (min.min(aabb.min().into()), max.max(aabb.max().into()))
            });
        let last_column = (GROUP_WIDTH - 1) * CHUNK_SIZE;
        assert_eq!(min, Vec3::ZERO);
        assert_eq!(
            max,
            Vec3::new(1., 0., 0.)
                + IVec3::new(last_column, last_column + 1, last_column + 1).as_vec3()
        );
    }

    fn empty_mesh() -> Option<Mesh> {
        Some(Mesh::new(
            PrimitiveTopology::TriangleList,
            Default::default(),
        ))
    }

    /// The solid buckets of a group with faces in `ANY_BUCKET` only.
    fn any_bucket(mesh: Option<Mesh>) -> [Option<(Mesh, Aabb)>; BUCKETS] {
        let mut solid: [Option<(Mesh, Aabb)>; BUCKETS] = Default::default();
        solid[ANY_BUCKET] = mesh.map(|mesh| (mesh, Aabb::from_min_max(Vec3::ZERO, Vec3::ONE)));
        solid
    }

    /// The solid entities of a group whose faces are in `ANY_BUCKET` only.
    fn any_entity(entity: Entity) -> [Option<Entity>; BUCKETS] {
        let mut entities = [None; BUCKETS];
        entities[ANY_BUCKET] = Some(entity);
        entities
    }

    fn some_mesh() -> GroupMeshes {
        GroupMeshes {
            solid: any_bucket(empty_mesh()),
            liquid: None,
            ambient: Vec::new(),
        }
    }

    fn materials() -> MaterialResource {
        let mut materials = MaterialResource::default();
        for material in [
            world::GlobalMaterial::Blocks,
            world::GlobalMaterial::OpaqueBlocks,
            world::GlobalMaterial::Liquids,
        ] {
            materials
                .chunk_materials
                .insert(material, Handle::default());
        }
        materials
    }

    /// Runs `update_chunk` on a fresh `chunk` state and applies its commands.
    fn show(
        world: &mut World,
        meshes: &mut Assets<Mesh>,
        chunk: &mut ChunkRender,
        response: GroupMeshes,
    ) {
        show_on(world, meshes, chunk, response, false);
    }

    /// `show`, the entities spawned for the portal cameras only if `portal_only`.
    fn show_on(
        world: &mut World,
        meshes: &mut Assets<Mesh>,
        chunk: &mut ChunkRender,
        response: GroupMeshes,
        portal_only: bool,
    ) {
        let materials = materials();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, world);
        update_chunk(
            chunk,
            IVec3::new(1, -2, 3) * CHUNK_SIZE,
            &materials,
            &mut commands,
            meshes,
            response,
            (
                ShadowRole::Own,
                SolidView {
                    drawn: !portal_only,
                    away: 0,
                },
            ),
        );
        queue.apply(world);
    }

    #[test]
    fn a_group_shown_beyond_the_players_reach_is_spawned_for_the_portal_cameras_only() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let (mut near, mut far) = (ChunkRender::new(), ChunkRender::new());
        show_on(&mut world, &mut meshes, &mut near, some_mesh(), false);
        show_on(&mut world, &mut meshes, &mut far, some_mesh(), true);
        let layers = |entity: Option<Entity>| world.get::<RenderLayers>(entity.unwrap()).cloned();
        assert_eq!(layers(near.entities[ANY_BUCKET]), None);
        assert_eq!(
            layers(far.entities[ANY_BUCKET]),
            Some(RenderLayers::layer(PORTAL_CHUNKS_LAYER))
        );
    }

    #[test]
    fn a_group_is_shaded_by_how_far_it_is_with_a_margin_outward() {
        use Shading::*;
        let from = DARK_MERGE_FROM;
        // First meshed: by the distance alone
        assert_eq!(Shading::of(from - 1, None, false), Near);
        assert_eq!(Shading::of(from, None, false), Dark);
        // Outward, past the margin only
        assert_eq!(Shading::of(from, Some(Near), false), Near);
        assert_eq!(
            Shading::of(from + SHADING_HYSTERESIS - 1, Some(Near), false),
            Near
        );
        assert_eq!(
            Shading::of(from + SHADING_HYSTERESIS, Some(Near), false),
            Dark
        );
        // Inward, as soon as nearer
        assert_eq!(Shading::of(from, Some(Dark), false), Dark);
        assert_eq!(Shading::of(from - 1, Some(Dark), false), Near);
        // Night vision lights the dark faces: their shading shows
        assert_eq!(Shading::of(from + 5, Some(Dark), true), Near);
        assert_eq!(Shading::of(from + 5, None, true), Near);
    }

    #[test]
    fn the_far_groups_are_lit_flat_and_the_night_vision_leaves_them_so() {
        use Shading::*;
        let far = FAR_FLAT_LIGHT;
        assert_eq!(Shading::of(far - 1, None, false), Dark);
        assert_eq!(Shading::of(far, None, false), Far);
        assert_eq!(Shading::of(far + 1, Some(Dark), false), Dark);
        assert_eq!(
            Shading::of(far + SHADING_HYSTERESIS, Some(Dark), false),
            Far
        );
        assert_eq!(
            Shading::of(far + SHADING_HYSTERESIS, Some(Near), false),
            Far
        );
        assert_eq!(Shading::of(far, Some(Far), false), Far);
        assert_eq!(Shading::of(far - 1, Some(Far), false), Dark);
        // From far to near at once, as when the player goes through a portal
        assert_eq!(Shading::of(0, Some(Far), false), Near);
        assert_eq!(Shading::of(far + 5, Some(Far), true), Far);
        // Flat past it, as the settings say before it
        let volume = LightVolume::open_sky();
        assert!(!Far.lighting(&volume, true).smooth);
        assert!(Dark.lighting(&volume, true).smooth);
        assert!(!Near.lighting(&volume, false).smooth);
    }

    #[test]
    fn the_far_groups_are_drawn_coarser_by_rings_with_the_same_margin() {
        use Shading::*;
        let (half, quarter) = (HALF_DETAIL_FROM, QUARTER_DETAIL_FROM);
        assert_eq!(Shading::of(half - 1, None, false), Far);
        assert_eq!(Shading::of(half, None, false), Half);
        assert_eq!(Shading::of(half + 1, Some(Far), false), Far);
        assert_eq!(
            Shading::of(half + SHADING_HYSTERESIS, Some(Far), false),
            Half
        );
        assert_eq!(Shading::of(half - 1, Some(Half), false), Far);
        assert_eq!(Shading::of(quarter - 1, Some(Half), false), Half);
        assert_eq!(Shading::of(quarter, None, false), Quarter);
        assert_eq!(Shading::of(quarter + 1, Some(Half), false), Half);
        assert_eq!(
            Shading::of(quarter + SHADING_HYSTERESIS, Some(Half), false),
            Quarter
        );
        assert_eq!(Shading::of(0, Some(Quarter), false), Near);
        assert_eq!(
            [Near, Dark, Far, Half, Quarter].map(Shading::coarseness),
            [1, 1, 1, 2, 4]
        );
        let volume = LightVolume::open_sky();
        assert!(!Half.lighting(&volume, true).smooth && !Quarter.lighting(&volume, true).smooth);
    }

    #[test]
    fn a_coarse_group_has_a_skirt_against_each_finer_neighbour_and_is_meshed_again_with_it() {
        let mut world = World::new();
        let mut map = ClientWorldMap::default();
        let half = IVec3::new(20, 0, 0);
        let shown = |shading, entity| ChunkRender {
            entities: any_entity(entity),
            shading: Some(shading),
            ..ChunkRender::new()
        };
        map.render
            .insert(half, shown(Shading::Half, world.spawn_empty().id()));
        map.render.insert(
            half - IVec3::X,
            shown(Shading::Far, world.spawn_empty().id()),
        );
        map.render.insert(
            half + IVec3::X,
            shown(Shading::Quarter, world.spawn_empty().id()),
        );
        map.render.insert(
            half + IVec3::Z,
            shown(Shading::Half, world.spawn_empty().id()),
        );
        // A player at the origin: the group is 40 chunks away. Against the far group at -x
        // only; the groups not held, above, below and at -z, are as far as it
        let centres = [IVec3::ZERO];
        assert_eq!(skirts(&map, half, Shading::Half, &centres, false), 1 << 1);
        // The quarter group has one against it, and against the groups not held around it,
        // 42 chunks away: half
        assert_eq!(
            skirts(&map, half + IVec3::X, Shading::Quarter, &centres, false),
            0b11_1111
        );
        // A group of whole blocks has none
        assert_eq!(
            skirts(&map, half - IVec3::X, Shading::Far, &centres, false),
            0
        );
        // A group not held is shaded by its distance: at +x, 29 chunks away, far; at -x, 33
        // chunks away, half
        let alone = IVec3::new(-16, 0, 0);
        let sides = skirts(&map, alone, Shading::Half, &centres, false);
        assert_eq!(sides & 0b11, 1);

        // The player comes nearer: the half group turns far, and its coarser neighbours are
        // meshed again with a skirt against it, not those as fine as it
        let near = [IVec3::new(12, 0, 0)];
        let (groups, _) = reshaded_groups(&mut map, &near, false);
        assert!(groups.contains(&half) && groups.contains(&(half + IVec3::X)));
        assert_eq!(map.render[&half].shading, Some(Shading::Far));
        assert!(!groups.contains(&(half - IVec3::X)));
    }

    #[test]
    fn the_distance_of_a_group_is_to_its_nearest_column_from_the_nearest_centre() {
        let group = IVec3::new(4, 0, 0); // columns x 8..=9, z 0..=1, at every height
        assert_eq!(group_distance(group, &[IVec3::new(9, 5, 1)]), 0);
        assert_eq!(group_distance(group, &[IVec3::new(9, 40, 1)]), 0);
        assert_eq!(group_distance(group, &[IVec3::new(0, 5, 0)]), 8);
        assert_eq!(group_distance(group, &[IVec3::new(20, 0, 3)]), 11);
        assert_eq!(
            group_distance(group, &[IVec3::new(0, 5, 0), IVec3::new(12, 0, -2)]),
            3
        );
    }

    #[test]
    fn the_groups_whose_shading_changes_are_meshed_again_nearest_first_a_few_at_a_time() {
        let mut map = ClientWorldMap::default();
        let mut world = World::new();
        // The groups around a player at the origin, near, dark and far, each shown
        let distance = |group: IVec3| group_distance(group, &[IVec3::ZERO]);
        for x in -16..16 {
            for z in -16..16 {
                let group = IVec3::new(x, 0, z);
                map.render.insert(
                    group,
                    ChunkRender {
                        entities: any_entity(world.spawn_empty().id()),
                        shading: Some(Shading::of(distance(group), None, false)),
                        ..ChunkRender::new()
                    },
                );
            }
        }
        // A group with nothing shown has nothing to mesh again
        map.render.insert(IVec3::new(-20, 0, 0), ChunkRender::new());
        let (groups, more) = reshaded_groups(&mut map, &[IVec3::ZERO], false);
        assert!(groups.is_empty() && !more);

        // Under night vision, every dark group is meshed again, nearest first, a few at a time
        let dark: HashSet<IVec3> = map
            .render
            .iter()
            .filter(|(_, render)| render.shading == Some(Shading::Dark))
            .map(|(group, _)| *group)
            .collect();
        assert!(dark.len() > SHADING_REMESHES_PER_FRAME);
        let mut reshaded = Vec::new();
        loop {
            let (groups, more) = reshaded_groups(&mut map, &[IVec3::ZERO], true);
            assert!(groups.len() <= SHADING_REMESHES_PER_FRAME);
            assert!(groups
                .iter()
                .all(|g| map.render[g].shading == Some(Shading::Near)));
            let mut nearest: Vec<i32> = groups.iter().map(|g| distance(*g)).collect();
            nearest.sort();
            reshaded.push(nearest);
            if !more {
                break;
            }
            assert_eq!(groups.len(), SHADING_REMESHES_PER_FRAME);
        }
        // Each frame takes groups no farther than those of the next
        for pair in reshaded.windows(2) {
            assert!(pair[0].last() <= pair[1].first());
        }
        assert_eq!(reshaded.iter().map(Vec::len).sum::<usize>(), dark.len());
        assert!(reshaded_groups(&mut map, &[IVec3::ZERO], true).0.is_empty());
        // The far groups stay flat
        assert!(map
            .render
            .iter()
            .filter(|(g, render)| render.has_solid() && distance(**g) >= FAR_FLAT_LIGHT)
            .all(|(_, render)| render.shading == Some(Shading::Far)));
    }

    #[test]
    fn while_meshes_wait_the_groups_left_behind_keep_their_near_shading() {
        let mut map = ClientWorldMap::default();
        let mut world = World::new();
        // Two groups shown near the player at the origin
        let (behind, ahead) = (IVec3::new(-1, 0, 0), IVec3::new(6, 0, 0));
        for (group, shading) in [(behind, Shading::Near), (ahead, Shading::Dark)] {
            map.render.insert(
                group,
                ChunkRender {
                    entities: any_entity(world.spawn_empty().id()),
                    shading: Some(shading),
                    ..ChunkRender::new()
                },
            );
        }
        // The player flies on to the group x = 8: the one behind should merge its dark faces,
        // the one ahead no longer
        let centre = [IVec3::new(8 * GROUP_WIDTH, 0, 0)];
        let mut candidates = vec![behind, ahead];
        let groups = reshade_among(&mut map, &mut candidates, &centre, false, true);
        assert_eq!(groups, vec![ahead]);
        assert_eq!(map.render[&behind].shading, Some(Shading::Near));
        // it waits among the candidates until no mesh does
        assert_eq!(candidates, vec![behind]);
        let groups = reshade_among(&mut map, &mut candidates, &centre, false, false);
        assert_eq!(groups, vec![behind]);
        assert_eq!(map.render[&behind].shading, Some(Shading::Dark));
        assert!(candidates.is_empty());
    }

    #[test]
    fn only_the_groups_near_the_player_cast_shadows_as_it_moves() {
        let mut world = World::new();
        // Its nearest column is as far as shadows are cast
        let near = IVec3::X * SHADOW_CASTER_DISTANCE / GROUP_WIDTH;
        assert!(casts_shadow(near, &[IVec3::ZERO]));
        let mut map = ClientWorldMap::default();
        let mut entity_at = |world: &mut World, pos: IVec3| {
            let entity = world.spawn_empty().id();
            map.render.insert(
                pos,
                ChunkRender {
                    entities: any_entity(entity),
                    ..ChunkRender::new()
                },
            );
            entity
        };
        let near_entity = entity_at(&mut world, near);
        let far_entity = entity_at(&mut world, near + IVec3::X);
        world.entity_mut(far_entity).insert(NotShadowCaster);
        world.insert_resource(map);
        // Its reach holds every group within shadow distance
        world.insert_resource(RenderDistance {
            distance: SHADOW_CASTER_DISTANCE as u32,
        });
        let player = world
            .spawn((CurrentPlayerMarker {}, Transform::default()))
            .id();
        let mut system = IntoSystem::into_system(shadow_casters_system);
        system.initialize(&mut world);
        let casts = |world: &World, entity| world.get::<NotShadowCaster>(entity).is_none();

        system.run((), &mut world).unwrap();
        world.flush();
        assert!(casts(&world, near_entity) && !casts(&world, far_entity));

        // One group along x: the far group comes within reach, the near one stays
        world.get_mut::<Transform>(player).unwrap().translation.x =
            (GROUP_WIDTH * CHUNK_SIZE) as f32;
        system.run((), &mut world).unwrap();
        world.flush();
        assert!(casts(&world, near_entity) && casts(&world, far_entity));

        // Back and one more chunk the other way: both are out of reach
        world.get_mut::<Transform>(player).unwrap().translation.x = -1.;
        system.run((), &mut world).unwrap();
        world.flush();
        assert!(!casts(&world, near_entity) && !casts(&world, far_entity));
    }

    #[test]
    fn the_groups_around_the_twin_of_an_approached_portal_cast_shadows_too() {
        let mut world = World::new();
        let twin = IVec3::new(40, 4, 0);
        let mut map = ClientWorldMap::default();
        let entity = world.spawn(NotShadowCaster).id();
        map.render.insert(
            group_of(twin),
            ChunkRender {
                entities: any_entity(entity),
                ..ChunkRender::new()
            },
        );
        world.insert_resource(map);
        world.init_resource::<Approach>();
        world.insert_resource(RenderDistance {
            distance: SHADOW_CASTER_DISTANCE as u32,
        });
        world.spawn((CurrentPlayerMarker {}, Transform::from_xyz(8.0, 70.0, 8.0)));
        let mut system = IntoSystem::into_system(shadow_casters_system);
        system.initialize(&mut world);
        system.run((), &mut world).unwrap();
        let casts = |world: &World| world.get::<NotShadowCaster>(entity).is_none();
        assert!(!casts(&world));

        // The player approaches a portal whose twin is there: the group casts for the portal
        // cameras only
        world.resource_mut::<Approach>().twins = vec![twin];
        system.run((), &mut world).unwrap();
        world.flush();
        assert!(casts(&world));
        assert!(world.get::<CastsForTwinsOnly>(entity).is_some());
        // And leaves it
        world.resource_mut::<Approach>().twins.clear();
        system.run((), &mut world).unwrap();
        world.flush();
        assert!(!casts(&world));
        assert!(world.get::<CastsForTwinsOnly>(entity).is_none());
    }

    #[test]
    fn a_group_near_both_the_player_and_a_twin_casts_in_every_view() {
        let twin = IVec3::new(2 * SHADOW_CASTER_DISTANCE, 4, 0);
        let player = IVec3::new(0, 4, 0);
        let near_both = group_of(IVec3::new(SHADOW_CASTER_DISTANCE, 4, 0));
        let distance = SHADOW_CASTER_DISTANCE;
        assert!(casts_shadow(near_both, &[player]) && casts_shadow(near_both, &[twin]));
        assert_eq!(
            shadow_role(near_both, player, &[twin], distance),
            ShadowRole::Own
        );
        assert_eq!(
            shadow_role(group_of(twin), player, &[twin], distance),
            ShadowRole::ForTwinsOnly
        );
        assert_eq!(
            shadow_role(group_of(twin), player, &[], distance),
            ShadowRole::None
        );
    }

    /// A sky islet is reached far above the vertical render distance (`BODY_VERTICAL_REACH`):
    /// its groups there cast no shadow into every cascade, while the ground under the player
    /// and the groups within the vertical reach still cast.
    #[test]
    fn a_group_far_overhead_casts_no_shadow() {
        let distance = 12;
        let player = IVec3::new(0, 4, 0);
        let at_height = |y: i32| group_of(player + IVec3::new(2, y, 0));
        assert_eq!(
            shadow_role(at_height(0), player, &[], distance),
            ShadowRole::Own
        );
        let reach = vertical_render_distance(distance);
        assert_eq!(
            shadow_role(at_height(reach), player, &[], distance),
            ShadowRole::Own
        );
        assert_eq!(
            shadow_role(
                at_height(shared::world::BODY_VERTICAL_REACH),
                player,
                &[],
                distance
            ),
            ShadowRole::None
        );
        // Nor around a twin, for its portal cameras
        let twin = IVec3::new(400, 4, 0);
        let over_twin = group_of(twin + IVec3::Y * shared::world::BODY_VERTICAL_REACH);
        assert_eq!(
            shadow_role(over_twin, player, &[twin], distance),
            ShadowRole::None
        );
        assert_eq!(
            shadow_role(group_of(twin), player, &[twin], distance),
            ShadowRole::ForTwinsOnly
        );
    }

    /// A group casts as the player sees it from where it stands or would after crossing: only
    /// within its reach there (`drawn_by_player`), as past it the group is on
    /// `PORTAL_CHUNKS_LAYER`, which the sky light shadows for the portal cameras. At a render
    /// distance of 8, the groups 10 to 12 chunks from the player cast in no view, as they did
    /// when the light left that layer out; around a far twin, they cast for the portal cameras
    /// within the reach the player will have there, and only within it.
    #[test]
    fn a_group_casts_only_within_the_reach_of_where_the_player_stands_or_will_stand() {
        let distance = 8;
        let player = IVec3::new(0, 4, 0);
        let twin = IVec3::new(400, 4, 0);
        // Its nearest column 12 chunks along x: within shadow distance, beyond the reach
        let beyond = |centre: IVec3| group_of(centre + IVec3::X * 12);
        let near = |centre: IVec3| group_of(centre + IVec3::X * 4);
        assert!(casts_shadow(beyond(player), &[player]));
        assert!(!drawn_by_player(
            beyond(player),
            &ChunkReach::new(player, distance, &Default::default())
        ));
        assert_eq!(
            shadow_role(near(player), player, &[twin], distance),
            ShadowRole::Own
        );
        assert_eq!(
            shadow_role(beyond(player), player, &[twin], distance),
            ShadowRole::None
        );
        assert_eq!(
            shadow_role(near(twin), player, &[twin], distance),
            ShadowRole::ForTwinsOnly
        );
        assert_eq!(
            shadow_role(beyond(twin), player, &[twin], distance),
            ShadowRole::None
        );
        // Farther, the reach holds all within shadow distance
        assert_eq!(
            shadow_role(beyond(twin), player, &[twin], 12),
            ShadowRole::ForTwinsOnly
        );
    }

    /// No group past the player's own reach, on `PORTAL_CHUNKS_LAYER`, which the sky light
    /// shadows for the far twins, ever casts in every view: its shadows would reach the
    /// player's cascades from beyond its fog. The groups are shown with their roles as the
    /// meshing gives them, then the systems of a frame run in their order as the player walks
    /// past a twin 40 chunks away and its render distance changes, a portal camera starting on
    /// the way: after each frame, a group on that layer casts no shadow or for the twins only.
    #[test]
    fn no_group_past_the_players_reach_ever_casts_in_every_view() {
        let twin = IVec3::new(40, 4, 0);
        let at = |chunk: i32| Vec3::new((chunk * CHUNK_SIZE) as f32 + 8.0, 70.0, 8.0);
        let mut world = World::new();
        world.insert_resource(RenderDistance { distance: 8 });
        world.insert_resource(Approach {
            twins: vec![twin],
            ..default()
        });
        let player = world
            .spawn((CurrentPlayerMarker {}, Transform::from_translation(at(0))))
            .id();
        let mut meshes = Assets::<Mesh>::default();
        let mut map = ClientWorldMap::default();
        let mut materials = MaterialResource::default();
        for material in [
            world::GlobalMaterial::Blocks,
            world::GlobalMaterial::OpaqueBlocks,
        ] {
            materials
                .chunk_materials
                .insert(material, Handle::default());
        }
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        for x in -4..=20 {
            for z in -3..=3 {
                let group = IVec3::new(x, 0, z);
                let mut render = ChunkRender::new();
                update_chunk(
                    &mut render,
                    group_origin(group),
                    &materials,
                    &mut commands,
                    &mut meshes,
                    some_mesh(),
                    (
                        shadow_role(group, IVec3::new(0, 4, 0), &[twin], 8),
                        SolidView::default(),
                    ),
                );
                map.render.insert(group, render);
            }
        }
        queue.apply(&mut world);
        world.insert_resource(map);
        let mut frame = Schedule::default();
        frame.add_systems((shadow_casters_system, portal_chunks_layers_system).chain());
        let check = |world: &mut World, when: &str| {
            let mut groups = world.query::<(
                Option<&RenderLayers>,
                Has<NotShadowCaster>,
                Has<CastsForTwinsOnly>,
            )>();
            let portal_layer = RenderLayers::layer(PORTAL_CHUNKS_LAYER);
            let mut past_the_reach = 0;
            for (layers, not_caster, for_twins) in groups.iter(world) {
                if layers == Some(&portal_layer) {
                    past_the_reach += 1;
                    assert!(
                        not_caster || for_twins,
                        "{when}: a group past the reach casts"
                    );
                }
            }
            past_the_reach
        };
        frame.run(&mut world);
        let mut past = 0;
        for chunk in 0..=60 {
            world.get_mut::<Transform>(player).unwrap().translation = at(chunk);
            for distance in [8, 12, 5] {
                if chunk % 10 == 0 || distance == 8 {
                    world.resource_mut::<RenderDistance>().distance = distance;
                    frame.run(&mut world);
                    frame.run(&mut world);
                    past += check(&mut world, &format!("chunk {chunk}, distance {distance}"));
                }
            }
        }
        // Many groups were past the reach on the way
        assert!(past > 1000, "{past}");
    }

    #[test]
    fn the_groups_casting_for_the_twins_only_are_left_out_of_the_players_shadows() {
        use bevy::camera::visibility::VisibleMeshEntities;
        use shared::world::PortalColor;
        let mut world = World::new();
        let own = world.spawn_empty().id();
        let for_twins = world.spawn(CastsForTwinsOnly).id();
        let player_camera = world.spawn_empty().id();
        let portal_camera = world
            .spawn(PortalCamera {
                owner: 1,
                color: PortalColor::Blue,
                level: 1,
            })
            .id();
        let cascades = || {
            vec![
                VisibleMeshEntities {
                    entities: vec![own, for_twins],
                };
                2
            ]
        };
        let mut lists = CascadesVisibleEntities::default();
        lists.entities.insert(player_camera, cascades());
        lists.entities.insert(portal_camera, cascades());
        let light = world.spawn(lists).id();

        world
            .run_system_once(keep_twin_shadows_to_portal_cameras)
            .unwrap();
        let lists = &world
            .get::<CascadesVisibleEntities>(light)
            .unwrap()
            .entities;
        for cascade in &lists[&player_camera] {
            assert_eq!(cascade.entities, vec![own]);
        }
        for cascade in &lists[&portal_camera] {
            assert_eq!(cascade.entities, vec![own, for_twins]);
        }
    }

    #[test]
    fn the_buckets_the_camera_sees_from_behind_leave_its_view_as_it_crosses_the_groups() {
        use crate::portal::TURNED_AWAY_LAYER;
        let mut world = World::new();
        let mut map = ClientWorldMap::default();
        // A group east of the player, with faces turned east, west and every way
        let group = IVec3::X;
        let [east, west, any] = [0, 1, ANY_BUCKET].map(|_| world.spawn_empty().id());
        let mut render = ChunkRender::new();
        render.entities[0] = Some(east);
        render.entities[1] = Some(west);
        render.entities[ANY_BUCKET] = Some(any);
        map.render.insert(group, render);
        world.insert_resource(map);
        world.insert_resource(RenderDistance { distance: 8 });
        world.spawn((CurrentPlayerMarker {}, Transform::default()));
        let camera = world
            .spawn((CameraController::default(), Transform::from_xyz(5., 5., 5.)))
            .id();
        let mut system = IntoSystem::into_system(portal_chunks_layers_system);
        system.initialize(&mut world);
        let layer = |world: &World, entity| {
            world
                .get::<RenderLayers>(entity)
                .cloned()
                .unwrap_or_default()
        };
        let away = RenderLayers::layer(TURNED_AWAY_LAYER);
        let mut look_from = |world: &mut World, x: f32| {
            world.get_mut::<Transform>(camera).unwrap().translation.x = x;
            system.run((), world).unwrap();
            world.flush();
            [east, west, any].map(|entity| layer(world, entity) == away)
        };
        // From the west, the faces turned east are seen from behind
        assert_eq!(look_from(&mut world, 5.), [true, false, false]);
        // From within, every face may be seen
        assert_eq!(look_from(&mut world, 40.), [false, false, false]);
        // From the east, the faces turned west are seen from behind
        assert_eq!(look_from(&mut world, 70.), [false, true, false]);
        assert_eq!(look_from(&mut world, 71.), [false, true, false]);
    }

    #[test]
    fn the_groups_beyond_the_players_reach_are_drawn_by_the_portal_cameras_only() {
        use crate::portal::PORTAL_CHUNKS_LAYER;
        use bevy::camera::visibility::RenderLayers;
        let mut world = World::new();
        let mut map = ClientWorldMap::default();
        // The group of the player, and one 40 chunks east, each with a solid entity and the
        // entity of its group of liquids
        let far = IVec3::X * 40 / GROUP_WIDTH;
        let mut entities_at = |world: &mut World, group: IVec3| {
            let solid = world.spawn_empty().id();
            let liquid = world.spawn_empty().id();
            map.render.insert(
                group,
                ChunkRender {
                    entities: any_entity(solid),
                    ..ChunkRender::new()
                },
            );
            map.liquids.insert(
                liquid_group_of(group),
                crate::world::LiquidRender {
                    entity: Some(liquid),
                    groups: HashSet::from([group]),
                },
            );
            [solid, liquid]
        };
        let near_entities = entities_at(&mut world, IVec3::ZERO);
        let far_entities = entities_at(&mut world, far);
        world.insert_resource(map);
        world.insert_resource(RenderDistance { distance: 2 });
        let player = world
            .spawn((CurrentPlayerMarker {}, Transform::default()))
            .id();
        let mut system = IntoSystem::into_system(portal_chunks_layers_system);
        system.initialize(&mut world);
        let portal_only = |world: &World, entity| {
            world
                .get::<RenderLayers>(entity)
                .is_some_and(|layers| *layers == RenderLayers::layer(PORTAL_CHUNKS_LAYER))
        };
        let drawn_by_player = |world: &World, entity| {
            world
                .get::<RenderLayers>(entity)
                .is_none_or(|layers| *layers == RenderLayers::layer(0))
        };

        system.run((), &mut world).unwrap();
        world.flush();
        assert!(near_entities.iter().all(|e| drawn_by_player(&world, *e)));
        assert!(far_entities.iter().all(|e| portal_only(&world, *e)));

        // The player goes to the far group: the two swap
        world.get_mut::<Transform>(player).unwrap().translation.x = (40 * CHUNK_SIZE) as f32;
        system.run((), &mut world).unwrap();
        world.flush();
        assert!(near_entities.iter().all(|e| portal_only(&world, *e)));
        assert!(far_entities.iter().all(|e| drawn_by_player(&world, *e)));
    }

    #[test]
    fn the_waiting_chunks_nearest_to_the_player_are_meshed_first_as_many_as_there_is_room() {
        let mut queued = QueuedMeshes::default();
        let far: Vec<IVec3> = (0..MESHES_IN_FLIGHT as i32 * 2)
            .map(|x| IVec3::new(x + 10, 0, 0))
            .collect();
        queued.request(far.clone());
        // Asked for twice, waiting once
        queued.request(vec![
            IVec3::new(3, 0, 0),
            IVec3::new(0, 0, -2),
            IVec3::new(3, 0, 0),
        ]);

        let taken = queued.take_nearest(IVec3::ZERO, usize::MAX);
        assert_eq!(taken.len(), MESHES_IN_FLIGHT);
        assert_eq!(&taken[..2], &[IVec3::new(0, 0, -2), IVec3::new(3, 0, 0)]);
        assert_eq!(&taken[2..], &far[..MESHES_IN_FLIGHT - 2]);
        // No mesh is being made in this test: there is room for as many again, as many as a
        // frame starts
        assert_eq!(
            queued.take_nearest(IVec3::ZERO, 10),
            &far[MESHES_IN_FLIGHT - 2..][..10]
        );
        assert_eq!(
            queued.take_nearest(IVec3::ZERO, usize::MAX).len(),
            MESHES_IN_FLIGHT + 2 - 10
        );
        assert!(queued.take_nearest(IVec3::ZERO, usize::MAX).is_empty());
    }

    #[test]
    fn the_groups_of_a_column_come_together_and_wait_again_when_one_is_asked_for_anew() {
        use bevy::tasks::TaskPool;
        AsyncComputeTaskPool::get_or_init(TaskPool::default);
        let mut queued = QueuedMeshes::default();
        // The groups of the player's columns before those of the next, whatever their height
        let (below, above, next) = (IVec3::new(0, -3, 0), IVec3::new(0, 2, 0), IVec3::X);
        queued.request(vec![next, above, below]);
        let taken = queued.take_nearest(IVec3::ZERO, usize::MAX);
        assert_eq!(taken, vec![above, below, next]);

        let world = ChunkMap::default();
        let looks = Arc::new(BlockLooks::new(&HashMap::from([(
            "_Default".to_string(),
            0,
        )])));
        let groups = taken
            .iter()
            .map(|group| (*group, Vec::new(), Shading::Near, 0))
            .collect();
        let tasks = spawn_meshing_tasks(
            &world,
            world.portals(),
            &looks,
            groups,
            (None, true, false),
            |_| true,
        );
        let columns: Vec<_> = tasks.iter().map(|task| task.groups.clone()).collect();
        assert_eq!(columns, vec![vec![above, below], vec![next]]);
        queued.meshes = tasks;
        assert_eq!(queued.in_flight(), 3);

        // One group asked for again: it waits again, and the mesh its task makes is not shown;
        // the other one of its task is still made there
        queued.request(vec![below]);
        assert_eq!(queued.in_flight(), 2);
        assert_eq!(queued.meshes.len(), 2);
        assert_eq!(queued.meshes[0].stale, vec![below]);
        let waiting = queued.take_nearest(IVec3::ZERO, usize::MAX);
        assert_eq!(waiting, vec![below]);

        // Every group of a task asked for again: the task is dropped
        queued.request(vec![above, next]);
        assert_eq!(queued.meshes.len(), 0);

        // Unless it has been meshing long: a group whose blocks keep changing is still shown
        let mut tasks = spawn_meshing_tasks(
            &world,
            world.portals(),
            &looks,
            vec![(next, Vec::new(), Shading::Near, 0)],
            (None, true, false),
            |_| true,
        );
        tasks[0].mesh_request_ts = Instant::now() - OUTDATED_SHOWN_AFTER * 2;
        queued.meshes = tasks;
        queued.request(vec![next]);
        assert_eq!(queued.meshes.len(), 1, "an old task is kept");
        assert!(queued.meshes[0].shows_outdated());
        assert_eq!(queued.in_flight(), 0);
    }

    #[test]
    fn a_chunk_arriving_over_a_group_or_beside_it_wakes_the_group_waiting_there() {
        let mut waiting = WaitingChunks::default();
        assert!(waiting.woken_by(IVec3::ZERO).is_empty());
        let low = IVec3::new(0, -6, 1);
        waiting
            .chunks
            .insert(group_of(low), [low].into_iter().collect());
        // High up its columns, or those beside them
        assert_eq!(waiting.woken_by(IVec3::new(1, 4, 0)), vec![group_of(low)]);
        assert_eq!(waiting.woken_by(IVec3::new(-1, 4, 2)), vec![group_of(low)]);
        // Not under it, nor two columns away
        assert!(waiting.woken_by(IVec3::new(0, -9, 0)).is_empty());
        assert!(waiting.woken_by(IVec3::new(3, 4, 0)).is_empty());
    }

    #[test]
    fn while_chunks_arrive_a_chunk_waits_for_the_chunks_of_its_group_and_around_within_reach() {
        let mut blocks = ChunkMap::default();
        for x in -1..=1 {
            blocks.insert_chunk(IVec3::new(x, 0, 0), Chunk::new());
        }
        let start = Instant::now();
        let mut waiting = WaitingChunks {
            last_arrival: Some(start),
            ..default()
        };
        // Within reach: the cube from -1 to 1
        let reach = (IVec3::ZERO, 1);
        let requested = [IVec3::ZERO, IVec3::X];
        // The neighbours of the middle chunk above, below and on the sides are missing
        assert!(waiting
            .ready(&blocks, &[reach], requested.into_iter(), start)
            .is_empty());
        for offset in [IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            blocks.insert_chunk(offset, Chunk::new());
        }
        // Its neighbours are in, the rest of its group and around it is not
        assert!(waiting
            .ready(&blocks, &[reach], [IVec3::ZERO].into_iter(), start)
            .is_empty());
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    blocks.insert_chunk(IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        // Asked for again as the chunks arrive: its group is meshed, and the other chunk of the
        // group that waited no longer does, as it would mesh the group again
        assert_eq!(
            waiting.ready(&blocks, &[reach], [IVec3::ZERO].into_iter(), start),
            vec![IVec3::ZERO]
        );
        assert!(waiting.chunks.is_empty());

        // The stream pauses: a chunk that still waits is meshed as it is
        let lacking = IVec3::new(5, 0, 0);
        assert!(waiting
            .ready(&blocks, &[(lacking, 1)], [lacking].into_iter(), start)
            .is_empty());
        let later = start + STREAM_PAUSE;
        assert_eq!(
            waiting.ready(&blocks, &[(lacking, 1)], iter::empty(), later),
            vec![lacking]
        );
        assert!(waiting
            .ready(&blocks, &[reach], iter::empty(), later)
            .is_empty());
    }

    #[test]
    fn air_coming_or_going_over_the_highest_surface_asks_for_no_chunk_under_it() {
        let top = HIGHEST_SURFACE.div_euclid(CHUNK_SIZE) + 3;
        let column = |blocks: &mut ChunkMap, x: i32, top: i32| {
            for y in top - 4..=top {
                blocks.insert_chunk(IVec3::new(x, y, 0), Chunk::new());
            }
        };
        let asked = |blocks: &ChunkMap, arrived: IVec3| {
            let mut requested = fast::HashSet::default();
            let loads = [ChunkLoadEvent::Loaded(arrived)];
            let mut waiting = WaitingChunks::default();
            ask_for_loads(
                &mut waiting,
                &mut requested,
                blocks,
                loads.iter(),
                Instant::now(),
                |_| true,
            );
            requested
        };
        let mut blocks = ChunkMap::default();
        column(&mut blocks, 0, top);
        assert!(asked(&blocks, IVec3::new(0, top, 0)).is_empty());
        // Under the highest surface, the prior may have taken it for ground
        let low = HIGHEST_SURFACE.div_euclid(CHUNK_SIZE);
        column(&mut blocks, 5, low);
        assert!(asked(&blocks, IVec3::new(5, low, 0)).contains(&IVec3::new(5, low - 1, 0)));
        // With a chunk over it, the sky came down to it through that chunk
        assert!(!asked(&blocks, IVec3::new(0, top - 1, 0)).is_empty());
        // Nor does it going, as it went
        let mut requested = fast::HashSet::default();
        let gone = |sky_as_before| ChunkLoadEvent::Unloaded {
            chunk: IVec3::new(0, top, 0),
            sky_as_before,
        };
        let mut waiting = WaitingChunks::default();
        let now = Instant::now();
        ask_for_loads(
            &mut waiting,
            &mut requested,
            &blocks,
            [gone(true)].iter(),
            now,
            |_| true,
        );
        assert_eq!(requested, [IVec3::new(0, top, 0)].into_iter().collect());
        ask_for_loads(
            &mut waiting,
            &mut requested,
            &blocks,
            [gone(false)].iter(),
            now,
            |_| true,
        );
        assert!(requested.contains(&IVec3::new(0, top - 1, 0)));
        // A chunk that is not all air shades what is under it
        blocks.set_block(
            IVec3::new(0, top, 0) * CHUNK_SIZE,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        assert!(!asked(&blocks, IVec3::new(0, top, 0)).is_empty());
    }

    #[test]
    fn a_chunk_going_with_its_group_and_its_column_asks_for_none_of_them() {
        // A player at the origin with a render distance of 4: kept up to 5 chunks away
        let kept_areas = Vec::new();
        let kept = kept_chunks(IVec3::ZERO, 4, &kept_areas);
        assert!(kept(IVec3::new(5, -40, 0)) && !kept(IVec3::new(6, 0, 0)));
        let mut blocks = ChunkMap::default();
        // The columns 5 to 7 along x, two chunks high, in groups of two columns: 4-5 and 6-7
        for x in 5..=7 {
            for y in 0..2 {
                blocks.insert_chunk(IVec3::new(x, y, 0), Chunk::new());
            }
        }
        let gone = |blocks: &mut ChunkMap, chunk: IVec3| {
            blocks.remove_chunk(chunk);
            let mut requested = fast::HashSet::default();
            let loads = [ChunkLoadEvent::Unloaded {
                chunk,
                sky_as_before: false,
            }];
            let kept = kept_chunks(IVec3::ZERO, 4, &kept_areas);
            let mut waiting = WaitingChunks::default();
            ask_for_loads(
                &mut waiting,
                &mut requested,
                blocks,
                loads.iter(),
                Instant::now(),
                kept,
            );
            requested
        };
        // Beyond the margin, with the rest of its group and of its column: nothing to mesh
        assert!(gone(&mut blocks, IVec3::new(6, 1, 0)).is_empty());
        // Within the margin, as the player climbs: its group is drawn without it, and the
        // chunk under it with the sky it lets down
        let asked = gone(&mut blocks, IVec3::new(5, 1, 0));
        assert_eq!(
            asked,
            [IVec3::new(5, 1, 0), IVec3::new(5, 0, 0)]
                .into_iter()
                .collect::<fast::HashSet<_>>()
        );
    }

    #[test]
    fn a_group_no_longer_waits_for_a_chunk_that_left_the_render_distance() {
        let mut blocks = ChunkMap::default();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    blocks.insert_chunk(IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        // Along the side of the group, at the top
        let gap = IVec3::new(-1, 1, 0);
        blocks.remove_chunk(gap);
        let now = Instant::now();
        let mut waiting = WaitingChunks {
            last_arrival: Some(now),
            ..default()
        };
        assert!(waiting
            .ready(&blocks, &[(IVec3::ZERO, 1)], [IVec3::ZERO].into_iter(), now)
            .is_empty());
        assert_eq!(waiting.missing.get(&group_of(IVec3::ZERO)), Some(&gap));
        // The player went down: the chunk it waited for is out of reach, the rest is in
        let lower = IVec3::new(0, -1, 0);
        assert_eq!(
            waiting.ready(&blocks, &[(lower, 1)], [IVec3::ZERO].into_iter(), now),
            vec![IVec3::ZERO]
        );
        assert!(waiting.missing.is_empty());
    }

    #[test]
    fn a_chunk_around_a_twin_waits_for_its_neighbours_there_as_around_the_player() {
        let twin = IVec3::new(40, 0, 0);
        let mut blocks = ChunkMap::default();
        blocks.insert_chunk(twin, Chunk::new());
        let now = Instant::now();
        let mut waiting = WaitingChunks {
            last_arrival: Some(now),
            ..default()
        };
        // Far beyond the player's reach, but in the area around the twin
        let reaches = [(IVec3::ZERO, 2), (twin, 1)];
        assert!(waiting
            .ready(&blocks, &reaches, [twin].into_iter(), now)
            .is_empty());
        // Around the player only, it would not wait
        assert_eq!(
            waiting.ready(&blocks, &reaches[..1], [twin].into_iter(), now),
            vec![twin]
        );
    }

    #[test]
    fn a_chunk_at_the_edge_of_the_render_distance_does_not_wait_for_what_lies_beyond() {
        let mut blocks = ChunkMap::default();
        blocks.insert_chunk(IVec3::ZERO, Chunk::new());
        let now = Instant::now();
        let mut waiting = WaitingChunks {
            last_arrival: Some(now),
            ..default()
        };
        assert_eq!(
            waiting.ready(&blocks, &[(IVec3::ZERO, 0)], [IVec3::ZERO].into_iter(), now),
            vec![IVec3::ZERO]
        );
    }

    #[test]
    fn a_new_mesh_replaces_the_mesh_of_the_same_entity() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut chunk = ChunkRender::new();

        show(&mut world, &mut meshes, &mut chunk, some_mesh());
        let entity = chunk.entities[ANY_BUCKET].expect("the chunk has an entity");
        assert_eq!(
            world.get::<Transform>(entity).unwrap().translation,
            Vec3::new(16.0, -32.0, 48.0)
        );
        let first_mesh = world.get::<Mesh3d>(entity).unwrap().0.clone();

        show(&mut world, &mut meshes, &mut chunk, some_mesh());

        assert_eq!(chunk.entities[ANY_BUCKET], Some(entity));
        assert_ne!(world.get::<Mesh3d>(entity).unwrap().0, first_mesh);
        assert!(world
            .get::<MeshMaterial3d<world::ChunkMaterial>>(entity)
            .is_some());
        assert_eq!(world.query::<&Mesh3d>().iter(&world).count(), 1);
    }

    #[test]
    fn a_chunk_without_faces_has_no_entity_and_gets_one_back_with_a_mesh() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut chunk = ChunkRender::new();
        show(&mut world, &mut meshes, &mut chunk, some_mesh());
        let entity = chunk.entities[ANY_BUCKET].unwrap();

        show(&mut world, &mut meshes, &mut chunk, GroupMeshes::default());

        assert!(!chunk.has_solid());
        assert!(world.get_entity(entity).is_err());
        show(&mut world, &mut meshes, &mut chunk, GroupMeshes::default());
        assert!(!chunk.has_solid());

        show(&mut world, &mut meshes, &mut chunk, some_mesh());
        assert!(chunk.has_solid());
    }

    #[test]
    fn the_liquid_faces_of_the_groups_of_a_group_of_liquids_are_drawn_as_one_casting_no_shadow() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut map = ClientWorldMap::default();
        // Two groups of the same columns of liquids, at different heights, and one east of them
        let (low, high, east) = (IVec3::ZERO, IVec3::new(1, 3, 1), IVec3::new(2, 0, 0));
        assert_eq!(liquid_group_of(low), liquid_group_of(high));
        assert_ne!(liquid_group_of(low), liquid_group_of(east));
        let mut solid = None;
        for group in [low, high, east] {
            let mut render = ChunkRender::new();
            let response = GroupMeshes {
                solid: any_bucket(empty_mesh()),
                liquid: Some(LiquidFaces::square()),
                ambient: Vec::new(),
            };
            let mut queue = CommandQueue::default();
            let mut commands = Commands::new(&mut queue, &world);
            let changed = update_chunk(
                &mut render,
                group_origin(group),
                &materials(),
                &mut commands,
                &mut meshes,
                response,
                (ShadowRole::Own, SolidView::default()),
            );
            queue.apply(&mut world);
            assert!(changed);
            solid = render.entities[ANY_BUCKET];
            // Meshed again with the same liquid faces, its group of liquids is left as drawn
            let again = GroupMeshes {
                solid: any_bucket(empty_mesh()),
                liquid: Some(LiquidFaces::square()),
                ambient: Vec::new(),
            };
            let mut queue = CommandQueue::default();
            let mut commands = Commands::new(&mut queue, &world);
            let changed = update_chunk(
                &mut render,
                group_origin(group),
                &materials(),
                &mut commands,
                &mut meshes,
                again,
                (ShadowRole::Own, SolidView::default()),
            );
            queue.apply(&mut world);
            assert!(!changed);
            map.liquids
                .entry(liquid_group_of(group))
                .or_default()
                .groups
                .insert(group);
            map.stale_liquids.insert(liquid_group_of(group));
            map.render.insert(group, render);
        }
        // The player stands by the first group of liquids: the second is past its reach
        let reach = ChunkReach::new(IVec3::ZERO, 2, &Default::default());
        let draw = |world: &mut World, map: &mut ClientWorldMap, meshes: &mut Assets<Mesh>| {
            let mut queue = CommandQueue::default();
            let mut commands = Commands::new(&mut queue, world);
            draw_stale_liquids(map, &reach, &materials(), &mut commands, meshes);
            queue.apply(world);
        };
        draw(&mut world, &mut map, &mut meshes);
        assert!(map.stale_liquids.is_empty());
        let liquid = map.liquids[&IVec2::ZERO].entity.unwrap();
        let mesh = &world.get::<Mesh3d>(liquid).unwrap().0;
        assert_eq!(
            meshes.get(mesh).unwrap().count_vertices(),
            8,
            "both squares"
        );
        assert!(world.get::<NotShadowCaster>(liquid).is_some());
        assert!(world.get::<NotShadowCaster>(solid.unwrap()).is_none());
        assert!(world.get::<RenderLayers>(liquid).is_none());
        let east_liquid = map.liquids[&IVec2::X].entity.unwrap();
        assert_eq!(
            world.get::<RenderLayers>(east_liquid),
            Some(&RenderLayers::layer(PORTAL_CHUNKS_LAYER))
        );

        // The water of the lower group is gone: the upper one's stays
        map.render.get_mut(&low).unwrap().liquid = None;
        map.stale_liquids.insert(IVec2::ZERO);
        draw(&mut world, &mut map, &mut meshes);
        assert_eq!(map.liquids[&IVec2::ZERO].entity, Some(liquid));
        let mesh = &world.get::<Mesh3d>(liquid).unwrap().0;
        assert_eq!(meshes.get(mesh).unwrap().count_vertices(), 4);
        // And then the upper one's, unloaded: no liquid is left there
        map.render.remove(&high);
        map.stale_liquids.insert(IVec2::ZERO);
        draw(&mut world, &mut map, &mut meshes);
        assert!(!map.liquids.contains_key(&IVec2::ZERO));
        assert!(world.get_entity(liquid).is_err());
    }
}
