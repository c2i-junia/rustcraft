use super::rendering::meshing::LiquidFaces;
use super::rendering::render::fast;
use bevy::prelude::*;
use shared::world::{BlockData, ChunkMap};
use std::hash::Hash;
use web_time::Instant;

use bevy::math::IVec3;
use bevy::prelude::Resource;
use shared::CHUNK_SIZE;
use std::collections::HashSet;

#[derive(Debug, Hash, Eq, PartialEq, Clone, Copy)]
pub enum GlobalMaterial {
    /// The solid faces of the blocks whose texture may have holes, which it cuts.
    Blocks,
    /// The solid faces of the blocks whose texture is wholly opaque (`meshing::CUTOUT_BUCKET`).
    OpaqueBlocks,
    Liquids,
    Items,
}

/// How many chunks wide a group is, along each axis: a group is a cube of 2×2×2 chunks, 32
/// blocks on a side, drawn as one entity, or two with its liquids. A frame costs the CPU for
/// each entity drawn, far more than for each face, and a large render distance shows tens of
/// thousands of chunks; but the GPU culls the meshes by their box, against the frustum and the
/// depth of what is in front (`OcclusionCulling`), and a smaller box is culled more often. At
/// 32 blocks a render distance of 64 shows about 20,000 groups, and no group mesh has more
/// vertices than 16-bit indices reach.
pub const GROUP_WIDTH: i32 = 2;

/// The group of the chunk at `chunk_pos`.
pub fn group_of(chunk_pos: IVec3) -> IVec3 {
    chunk_pos.div_euclid(IVec3::splat(GROUP_WIDTH))
}

/// The block where the group `group` starts, from which its vertices are placed.
pub fn group_origin(group: IVec3) -> IVec3 {
    group * GROUP_WIDTH * CHUNK_SIZE
}

/// How many columns of chunks wide a group of liquids is, along x and z: the liquid faces of
/// the groups in its columns, at every height, are drawn as one entity. They are blended, and
/// each blended entity seen is a draw of its own (`LiquidFaces`).
pub const LIQUID_GROUP_WIDTH: i32 = 4;

/// The group of liquids (`LIQUID_GROUP_WIDTH`) of the group `group`.
pub fn liquid_group_of(group: IVec3) -> IVec2 {
    (group.xz() * GROUP_WIDTH).div_euclid(IVec2::splat(LIQUID_GROUP_WIDTH))
}

/// The block where the group of liquids `liquids` starts, from which its vertices are placed.
pub fn liquid_group_origin(liquids: IVec2) -> IVec3 {
    IVec3::new(liquids.x, 0, liquids.y) * LIQUID_GROUP_WIDTH * CHUNK_SIZE
}

/// The chunks of the group `group`.
#[cfg(test)]
pub fn group_chunks(group: IVec3) -> impl Iterator<Item = IVec3> {
    let first = group * GROUP_WIDTH;
    (0..GROUP_WIDTH).flat_map(move |x| {
        (0..GROUP_WIDTH)
            .flat_map(move |y| (0..GROUP_WIDTH).map(move |z| first + IVec3::new(x, y, z)))
    })
}

/// The chunks of a group (`group_of`) that are loaded, a bit for each of its
/// `GROUP_WIDTH`³ chunks: no set of its own on the heap for each of the tens of thousands of
/// groups of a large render distance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroupChunks {
    /// The first chunk of the group, set by the first chunk inserted.
    first: IVec3,
    bits: u8,
}

const _: () = assert!(GROUP_WIDTH * GROUP_WIDTH * GROUP_WIDTH <= u8::BITS as i32);

impl GroupChunks {
    /// The bit of the chunk at `chunk_pos` in its group.
    fn bit(chunk_pos: IVec3) -> u8 {
        let at = chunk_pos.rem_euclid(IVec3::splat(GROUP_WIDTH));
        1 << (at.x + GROUP_WIDTH * (at.y + GROUP_WIDTH * at.z))
    }

    pub fn insert(&mut self, chunk_pos: IVec3) {
        self.first = group_of(chunk_pos) * GROUP_WIDTH;
        self.bits |= Self::bit(chunk_pos);
    }

    pub fn remove(&mut self, chunk_pos: IVec3) {
        if group_of(chunk_pos) * GROUP_WIDTH == self.first {
            self.bits &= !Self::bit(chunk_pos);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.bits == 0
    }

    pub fn len(&self) -> usize {
        self.bits.count_ones() as usize
    }

    /// The chunks loaded.
    pub fn iter(&self) -> impl Iterator<Item = IVec3> + '_ {
        let width = GROUP_WIDTH;
        (0..width * width * width)
            .filter(|index| self.bits & (1 << index) != 0)
            .map(move |index| {
                self.first + IVec3::new(index % width, index / width % width, index / width / width)
            })
    }
}

/// What the renderer keeps about a group of chunks (`group_of`) of which some are loaded.
#[derive(Clone, Debug)]
pub struct ChunkRender {
    /// The loaded chunks of the group.
    pub chunks: GroupChunks,
    /// The entities of the solid faces, by bucket (`meshing::BUCKETS`).
    pub entities: [Option<Entity>; super::meshing::BUCKETS],
    /// How the solid entities are shown (`SolidView`), as they were last put on their layers.
    pub view: super::SolidView,
    /// The liquid faces, apart because they are blended, drawn with those of the other groups
    /// of its group of liquids (`liquid_group_of`, `LiquidRender`).
    pub liquid: Option<LiquidFaces>,
    /// When the mesh on display was requested, or when the chunk arrived if none is yet.
    pub last_mesh_ts: Instant,
    /// Whether what is on display shows every chunk of the group that arrived: a mesh made
    /// after the last of them is shown, or the group needs none. A chunk held but not shown yet
    /// is a hole, which the fog of a portal camera hides (`portal::held`).
    pub meshed: bool,
    /// The triangles of the solid and the liquid meshes on display, for the benchmarks: the
    /// data of a mesh leaves the main world once on the GPU.
    pub triangles: [usize; 2],
    /// The vertices of the same meshes (perf study).
    pub vertices: [usize; 2],
    /// The triangles of each solid bucket on display (perf study).
    pub bucket_triangles: [u32; super::meshing::BUCKETS],
    /// How the faces of the last mesh asked for are lit, by how far the group is
    /// (`Shading::of`), `None` before any.
    pub shading: Option<super::Shading>,
}

impl ChunkRender {
    pub fn new() -> Self {
        Self {
            chunks: GroupChunks::default(),
            entities: Default::default(),
            view: Default::default(),
            liquid: None,
            last_mesh_ts: Instant::now(),
            meshed: false,
            triangles: [0; 2],
            bucket_triangles: [0; super::meshing::BUCKETS],
            vertices: [0; 2],
            shading: None,
        }
    }

    /// Whether a mesh requested at `request_ts` is more recent than what is displayed, and so
    /// may replace it. A slow task that finishes after a later one must not undo it.
    /// The entities of the solid faces.
    pub fn solid_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.entities.iter().flatten().copied()
    }

    /// Whether the group has solid faces on display.
    pub fn has_solid(&self) -> bool {
        self.entities.iter().any(Option::is_some)
    }

    pub fn is_newer_than_displayed(&self, request_ts: Instant) -> bool {
        request_ts > self.last_mesh_ts
    }
}

/// The entity of a group of liquids (`liquid_group_of`), and its groups that hold liquid faces.
#[derive(Clone, Debug, Default)]
pub struct LiquidRender {
    pub entity: Option<Entity>,
    pub groups: HashSet<IVec3>,
}

#[derive(Resource, Default)]
pub struct ClientWorldMap {
    pub blocks: ChunkMap,
    /// The render bookkeeping of each group of chunks (`group_of`) of which some are loaded
    pub render: fast::HashMap<IVec3, ChunkRender>,
    /// The groups of liquids (`liquid_group_of`) that hold liquid faces, or held some
    pub liquids: fast::HashMap<IVec2, LiquidRender>,
    /// The groups of liquids whose faces changed since they were last drawn
    pub stale_liquids: HashSet<IVec2>,
}

impl ClientWorldMap {
    /// Notes that the chunk at `chunk_pos` arrived: meshes of its group requested before are
    /// outdated.
    pub fn chunk_arrived(&mut self, chunk_pos: IVec3) {
        let render = self
            .render
            .entry(group_of(chunk_pos))
            .and_modify(|render| {
                render.last_mesh_ts = Instant::now();
                render.meshed = false;
            })
            .or_insert_with(ChunkRender::new);
        render.chunks.insert(chunk_pos);
    }

    /// Forgets the chunk at `chunk_pos`: its blocks, and the meshes of its group once it was the
    /// last of the group, which are despawned. A mesh still being made for the group is dropped
    /// when done then, as the group has no render any more. Otherwise the group is to be meshed
    /// again.
    pub fn unload_chunk(&mut self, chunk_pos: IVec3, commands: &mut Commands) {
        // The client sends no block: what the server would send from is forgotten here, not
        // walked again for each chunk that goes
        self.blocks.forget_unsent();
        self.blocks.remove_chunk(chunk_pos);
        let group = group_of(chunk_pos);
        let Some(render) = self.render.get_mut(&group) else {
            return;
        };
        render.chunks.remove(chunk_pos);
        if render.chunks.is_empty() {
            for entity in render.solid_entities() {
                commands.entity(entity).despawn();
            }
            if render.liquid.is_some() {
                self.stale_liquids.insert(liquid_group_of(group));
            }
            self.render.remove(&group);
        }
    }
}

#[derive(Message, Debug, Copy, Clone, Hash, Eq, PartialEq)]
pub enum WorldRenderRequestUpdateEvent {
    /// Mesh this chunk again, and only this one. Ignored when the chunk is not loaded.
    ChunkToReload(IVec3),
}

/// A chunk came into `ClientWorldMap` from the server, or was unloaded from it.
#[derive(Message, Debug, Copy, Clone, PartialEq, Eq)]
pub enum ChunkLoadEvent {
    Loaded(IVec3),
    Unloaded {
        chunk: IVec3,
        /// Whether the chunks under it are lit as they were with it: it was air higher than any
        /// surface, with nothing loaded over it (`lets_the_sky_down_as_before`).
        sky_as_before: bool,
    },
}

/// A block of `ClientWorldMap` changed: the local player predicted it, or the server sent it.
#[derive(Message, Debug, Copy, Clone, PartialEq)]
pub struct BlockChanged {
    pub position: IVec3,
    pub before: Option<BlockData>,
    pub after: Option<BlockData>,
    pub by_local_player: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::world::CommandQueue;
    use shared::world::Chunk;
    use web_time::Duration;

    #[test]
    fn an_unloaded_chunk_leaves_its_group_and_the_last_one_takes_the_entity_and_liquids_with_it() {
        let mut world = World::new();
        let mut map = ClientWorldMap::default();
        let first = IVec3::ZERO;
        let second = IVec3::splat(GROUP_WIDTH - 1);
        let other = IVec3::X * GROUP_WIDTH;
        for pos in [first, second, other] {
            map.blocks.insert_chunk(pos, Chunk::new());
            map.chunk_arrived(pos);
        }
        assert_eq!(map.render.len(), 2);
        let mut entities = |map: &mut ClientWorldMap, pos| {
            let render = map.render.get_mut(&group_of(pos)).unwrap();
            render.entities[0] = Some(world.spawn_empty().id());
            render.liquid = Some(LiquidFaces::none());
            render.entities[0]
        };
        let group = entities(&mut map, first);
        let kept = entities(&mut map, other);

        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        map.unload_chunk(first, &mut commands);
        // a chunk the client does not have is ignored
        map.unload_chunk(IVec3::new(7, 7, 7), &mut commands);
        queue.apply(&mut world);
        assert!(!map.blocks.is_chunk_loaded(first));
        let chunks: Vec<IVec3> = map.render[&group_of(first)].chunks.iter().collect();
        assert_eq!(chunks, [second]);
        assert!(world.get_entity(group.unwrap()).is_ok());
        assert!(map.stale_liquids.is_empty());

        let mut commands = Commands::new(&mut queue, &world);
        map.unload_chunk(second, &mut commands);
        queue.apply(&mut world);
        assert!(!map.render.contains_key(&group_of(first)));
        assert!(world.get_entity(group.unwrap()).is_err());
        // Its liquids are to be drawn again without it, with those of the groups around
        assert_eq!(
            map.stale_liquids,
            HashSet::from([liquid_group_of(group_of(first))])
        );
        assert!(map.blocks.is_chunk_loaded(other));
        assert!(world.get_entity(kept.unwrap()).is_ok());
    }

    /// The client sends no block: the changes it applied are not kept to send, which each
    /// chunk unloaded walked, and the blocks changed in the chunks it keeps are still drawn.
    #[test]
    fn unloading_a_chunk_leaves_no_block_change_waiting_to_be_sent() {
        let mut world = World::new();
        let mut map = ClientWorldMap::default();
        let (gone, kept) = (IVec3::ZERO, IVec3::X);
        for pos in [gone, kept] {
            map.blocks.insert_chunk(pos, Chunk::new());
            map.chunk_arrived(pos);
        }
        let changed = kept * CHUNK_SIZE + IVec3::ONE;
        let stone = BlockData::new(
            shared::world::BlockId::Stone,
            shared::world::BlockDirection::Front,
        );
        map.blocks.set_block(changed, stone);
        map.blocks.set_crack(changed, 1, None);

        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        map.unload_chunk(gone, &mut commands);
        queue.apply(&mut world);

        assert!(map.blocks.take_unsent_blocks().is_empty());
        assert!(map.blocks.take_unsent_cracks().is_empty());
        assert_eq!(map.blocks.take_changed_blocks(), vec![changed]);
    }

    #[test]
    fn the_chunks_of_a_group_are_kept_one_bit_each() {
        for group in [IVec3::ZERO, IVec3::new(-3, 5, -1)] {
            let mut chunks = GroupChunks::default();
            assert!(chunks.is_empty());
            let all: Vec<IVec3> = group_chunks(group).collect();
            for &chunk in &all {
                chunks.insert(chunk);
            }
            assert_eq!(chunks.len(), all.len());
            let mut held: Vec<IVec3> = chunks.iter().collect();
            held.sort_by_key(|chunk| chunk.to_array());
            let mut expected = all.clone();
            expected.sort_by_key(|chunk| chunk.to_array());
            assert_eq!(held, expected);
            // A chunk of another group is not one of these
            chunks.remove(all[0] + IVec3::X * GROUP_WIDTH);
            assert_eq!(chunks.len(), all.len());
            for &chunk in &all {
                chunks.remove(chunk);
            }
            assert!(chunks.is_empty());
        }
    }

    #[test]
    fn a_group_is_a_cube_of_chunks() {
        assert_eq!(group_of(IVec3::splat(GROUP_WIDTH - 1)), IVec3::ZERO);
        assert_eq!(group_of(IVec3::new(-1, 0, 0)), IVec3::new(-1, 0, 0));
        assert_eq!(
            group_of(IVec3::new(GROUP_WIDTH, -1, -GROUP_WIDTH)),
            IVec3::new(1, -1, -1)
        );
        assert_eq!(
            group_origin(IVec3::new(1, -2, -1)),
            IVec3::new(1, -2, -1) * GROUP_WIDTH * CHUNK_SIZE
        );
        let chunks: Vec<_> = group_chunks(IVec3::new(1, 0, 0)).collect();
        assert_eq!(chunks.len(), 8);
        assert!(chunks.iter().all(|c| group_of(*c) == IVec3::new(1, 0, 0)));
    }

    #[test]
    fn only_a_mesh_requested_after_the_displayed_one_may_replace_it() {
        let mut render = ChunkRender::new();
        let first = render.last_mesh_ts + Duration::from_millis(10);
        let second = first + Duration::from_millis(10);

        assert!(render.is_newer_than_displayed(first));
        assert!(render.is_newer_than_displayed(second));

        // the later request finishes first and is displayed
        render.last_mesh_ts = second;
        assert!(!render.is_newer_than_displayed(first));
        assert!(!render.is_newer_than_displayed(second));
        assert!(render.is_newer_than_displayed(second + Duration::from_millis(1)));
    }

    #[test]
    fn a_mesh_requested_before_the_chunk_arrived_is_outdated() {
        let before = Instant::now();
        let render = ChunkRender::new();
        assert!(!render.is_newer_than_displayed(before));
    }
}
