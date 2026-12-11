//! The light a dropped item is drawn in: that of the cell it lies in, as the faces of the blocks
//! around it take theirs (`lighting.rs`), so that an item in a cave is as dark as the cave, and
//! as bright as the torch beside it.
//!
//! The light of the chunks is worked out as they are meshed and not kept. An item's chunk is lit
//! again here, on the async compute pool, as the meshing lights it: from its blocks, those of the
//! chunks around it and above it, and the terrain the seed generates where none is loaded
//! (`WorldSurfaces`). The light is kept while items lie in the chunk, until the chunk is meshed
//! again (`WorldRenderRequestUpdateEvent`), which a block changed in or near it asks for.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::{
    prelude::*,
    tasks::{block_on, futures_lite::future},
};
use shared::world::ChunkMap;
use shared::CHUNK_SIZE;

use super::mesh::{ItemLook, ItemLooks};
use super::DroppedItemRoot;
use crate::frame_work::{self, Work};
use crate::world::graphics::GraphicsSettings;
use crate::world::lighting::{chunks_lighting, Light, LightVolume, TerrainPrior, WorldSurfaces};
use crate::world::{ClientWorldMap, MaterialResource, WorldRenderRequestUpdateEvent};

/// The light a dropped item is drawn in, once its chunk is lit.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ItemLight(pub Light);

/// A copy of the look of a dropped item: its mesh and its material follow the item's light.
#[derive(Component, Debug)]
pub(super) struct ItemCopy;

/// The light of the chunks dropped items lie in, and those being worked out.
#[derive(Resource, Default)]
pub(super) struct ChunkLights {
    volumes: HashMap<IVec3, Arc<LightVolume>>,
    tasks: HashMap<IVec3, Work<LightVolume>>,
    /// The chunks being lit whose blocks changed since: lit again once done.
    stale: HashSet<IVec3>,
}

impl ChunkLights {
    /// Forgets the light of the chunk at `chunk_pos`, which is meshed again.
    fn forget(&mut self, chunk_pos: IVec3) {
        self.volumes.remove(&chunk_pos);
        if self.tasks.contains_key(&chunk_pos) {
            self.stale.insert(chunk_pos);
        }
    }
}

/// The light of the cell an item whose centre is at `position` lies in, from `volume`: that of
/// the cell above when its own is filled, as an item sunk into a block a little.
pub(crate) fn light_at(volume: &LightVolume, position: Vec3) -> Light {
    let cell = position.floor().as_ivec3();
    let (light, opaque) = volume.cell(cell);
    if opaque {
        volume.light(cell + IVec3::Y)
    } else {
        light
    }
}

/// The chunk the cell of an item whose centre is at `position` is in.
fn chunk_of(position: Vec3) -> IVec3 {
    position
        .floor()
        .as_ivec3()
        .div_euclid(IVec3::splat(CHUNK_SIZE))
}

/// Lights the chunks the dropped items lie in, and gives each item the light of its cell.
pub(super) fn light_dropped_items(
    mut lights: ResMut<ChunkLights>,
    mut meshed_again: MessageReader<WorldRenderRequestUpdateEvent>,
    world_map: Res<ClientWorldMap>,
    surfaces: Option<Res<WorldSurfaces>>,
    mut items: Query<(Entity, &Transform, Option<&mut ItemLight>), With<DroppedItemRoot>>,
    mut commands: Commands,
) {
    for WorldRenderRequestUpdateEvent::ChunkToReload(chunk_pos) in meshed_again.read() {
        lights.forget(*chunk_pos);
    }
    let lights = &mut *lights;
    lights.tasks.retain(|chunk_pos, task| {
        let Some(volume) = block_on(future::poll_once(task)) else {
            return true;
        };
        if !lights.stale.remove(chunk_pos) {
            lights.volumes.insert(*chunk_pos, Arc::new(volume));
        }
        false
    });

    let mut occupied = HashSet::new();
    for (entity, transform, shown) in &mut items {
        let position = transform.translation;
        let chunk_pos = chunk_of(position);
        occupied.insert(chunk_pos);
        let Some(volume) = lights.volumes.get(&chunk_pos) else {
            lights.tasks.entry(chunk_pos).or_insert_with(|| {
                let surfaces = surfaces.as_ref().and_then(|surfaces| surfaces.0.clone());
                light_chunk(&world_map.blocks, chunk_pos, surfaces)
            });
            continue;
        };
        let light = ItemLight(light_at(volume, position));
        match shown {
            Some(mut shown) => {
                shown.set_if_neq(light);
            }
            None => {
                commands.entity(entity).insert(light);
            }
        }
    }
    // The light of a chunk no item lies in any more is worked out again when one comes
    lights
        .volumes
        .retain(|chunk_pos, _| occupied.contains(chunk_pos));
}

/// Works out the light of the chunk at `chunk_pos` beside the frames (`frame_work`: on the async
/// compute pool, or in a page's queue), from a copy of the chunks of `blocks` it depends on, as
/// the meshing does.
pub(crate) fn light_chunk(
    blocks: &ChunkMap,
    chunk_pos: IVec3,
    surfaces: Option<Arc<crate::world::lighting::TerrainSurfaces>>,
) -> Work<LightVolume> {
    let mut nearby = ChunkMap::default();
    nearby.set_vault(blocks.vault());
    for read in chunks_lighting(blocks, &[chunk_pos]) {
        if let Some(chunk) = blocks.chunk(read) {
            nearby.insert_chunk(read, chunk.clone());
        }
    }
    frame_work::spawn(async move {
        LightVolume::of_chunks(&nearby, &[chunk_pos], &mut TerrainPrior::new(surfaces))
    })
}

/// Draws the copies of each item whose light changed in that light, and all of them again when
/// the brightness of the settings changes.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_item_lights(
    items: Query<(Ref<ItemLight>, &DroppedItemRoot, &Children)>,
    children: Query<&Children>,
    mut copies: Query<(&mut Mesh3d, Option<&mut MeshMaterial3d<StandardMaterial>>), With<ItemCopy>>,
    graphics: Res<GraphicsSettings>,
    mut looks: ResMut<ItemLooks>,
    materials: Res<MaterialResource>,
    (mut meshes, mut standard): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    images: Res<Assets<Image>>,
) {
    let every_item = graphics.is_changed();
    for (light, root, root_children) in &items {
        if !every_item && !light.is_changed() {
            continue;
        }
        let Some(item) = root.item else {
            continue;
        };
        let Some(look) = looks.get_lit(
            item,
            (light.0, graphics.brightness),
            &materials,
            (&mut meshes, &mut standard),
            &images,
        ) else {
            continue;
        };
        for child in root_children.iter() {
            for copy in children.iter_descendants(child) {
                let Ok((mut mesh, material)) = copies.get_mut(copy) else {
                    continue;
                };
                match (&look, material) {
                    (ItemLook::Cube(lit, _), _) => {
                        if mesh.0 != *lit {
                            mesh.0 = lit.clone();
                        }
                    }
                    (ItemLook::Sprite(_, lit), Some(mut material)) => {
                        if material.0 != *lit {
                            material.0 = lit.clone();
                        }
                    }
                    (ItemLook::Sprite(..), None) => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::lighting::MAX_LIGHT;
    use shared::world::{BlockData, BlockDirection, BlockId, Chunk};

    /// A cave: a chunk of stone with a hollow, a torch in it, under chunks of stone up to where
    /// the sky would be.
    fn cave() -> ChunkMap {
        let mut map = ChunkMap::default();
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        for x in -1..=1 {
            for z in -1..=1 {
                for y in -1..=2 {
                    map.insert_chunk(IVec3::new(x, y, z), Chunk::filled(stone));
                }
            }
        }
        for x in 4..12 {
            for y in 4..8 {
                for z in 4..12 {
                    map.remove_block(IVec3::new(x, y, z));
                }
            }
        }
        map.set_block(
            IVec3::new(4, 4, 4),
            BlockData::new(BlockId::Torch, BlockDirection::Front),
        );
        map
    }

    /// An item in a cave is drawn in the dark of the cave, brighter by a torch (#187).
    #[test]
    fn an_item_takes_the_light_of_the_cave_it_lies_in() {
        let map = cave();
        let volume = LightVolume::of_chunks(&map, &[IVec3::ZERO], &mut TerrainPrior::new(None));
        let far = light_at(&volume, Vec3::new(11.5, 4.125, 11.5));
        let near = light_at(&volume, Vec3::new(5.5, 4.125, 4.5));
        assert_eq!(far.sky, 0, "no sky in a cave");
        assert_eq!(near.sky, 0);
        assert!(near.block > far.block, "{near:?} {far:?}");
        assert!(near.block < MAX_LIGHT);
        // sunk into the stone floor, it takes the light of the cell above
        assert_eq!(light_at(&volume, Vec3::new(5.5, 3.99, 4.5)), near);
    }

    #[test]
    fn the_chunk_of_an_item_is_that_of_its_cell() {
        assert_eq!(chunk_of(Vec3::new(0.5, 15.9, -0.1)), IVec3::new(0, 0, -1));
        assert_eq!(chunk_of(Vec3::new(16.0, -16.0, 31.9)), IVec3::new(1, -1, 1));
    }
}
