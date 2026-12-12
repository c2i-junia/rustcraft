use std::collections::HashMap;
use std::sync::LazyLock;

use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    math::IVec3,
    mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat},
    prelude::*,
};
use shared::{
    vehicles::parts::{PartKind, FACING_DOWN, FACING_UP},
    world::{
        liquid::{corner_heights_by, FALLING_LEVEL, WATER},
        to_global_pos, BlockData, BlockDirection, BlockId, BlockTransparency, Chunk, ChunkMap,
        MAX_BREAKING_LEVEL, SIX_OFFSETS,
    },
    CHUNK_SIZE,
};

use crate::world::{group_of, GROUP_WIDTH};

use super::lighting::{Light, LightVolume, MAX_LIGHT};
use super::lod::CoarseGroup;
use super::materials::MAX_TILES;
use super::voxel::{faces_up_or_down, BiomeTint, Face, FaceColor, FaceDirection, Sway, VoxelShape};

/// The buffers of a chunk mesh while its faces are added one by one. The normals, the tiles
/// and the lights are held in the formats of `NORMAL`, `TILE` and `LIGHT`, a fraction of
/// Bevy's: the meshes of a large render distance are hundreds of MiB to send to the GPU.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MeshCreator {
    vertices: Vec<[f32; 3]>,
    indices: Vec<u32>,
    normals: Vec<[i8; 4]>,
    uvs: Vec<[f32; 2]>,
    /// The block texture of each vertex, in `x`: its index in the table of `BlockLayers`. In
    /// `y`, how it is coloured and how it sways: see `colouring`.
    tiles: Vec<[u16; 2]>,
    lights: Vec<[u8; 4]>,
}

/// `Mesh::ATTRIBUTE_NORMAL`, each coordinate in a signed byte: the faces are square to the
/// axes, but for the tops of sloping liquids.
const NORMAL: MeshVertexAttribute = MeshVertexAttribute {
    format: VertexFormat::Snorm8x4,
    ..Mesh::ATTRIBUTE_NORMAL
};

/// `Mesh::ATTRIBUTE_UV_1`, the block texture in `x` and how it is coloured in `y`, as fractions
/// of `u16::MAX`, which `chunk.wgsl` multiplies back.
const TILE: MeshVertexAttribute = MeshVertexAttribute {
    format: VertexFormat::Unorm16x2,
    ..Mesh::ATTRIBUTE_UV_1
};

/// `Mesh::ATTRIBUTE_COLOR`, which holds how the vertex is lit, each in a byte: the light of the
/// sky, that of the blocks, both from 0 to `MAX_LIGHT`, and the ambient occlusion from 0, the
/// darkest, to 3, then an alpha of 1. The colour of a face is in `TILE`.
const LIGHT: MeshVertexAttribute = MeshVertexAttribute {
    format: VertexFormat::Unorm8x4,
    ..Mesh::ATTRIBUTE_COLOR
};

/// The whole vertex of a solid face of a group in 16 bytes, which `chunk.wgsl` unpacks
/// (`PACKED_VERTEX`), half of the standard attributes above: the geometry passes read the
/// vertices of hundreds of thousands of faces each frame, and are bound by the memory they read.
/// See `pack_vertex` for its bits.
pub(crate) const PACKED: MeshVertexAttribute =
    MeshVertexAttribute::new("RustcraftPacked", 0x5EED_0002, VertexFormat::Uint32x4);

/// The steps of a block along a packed position, and how far before the origin of its group a
/// packed position starts, in blocks: 14 bits reach 64 blocks, the group and 16 around it.
const POSITION_STEPS: f32 = 256.;
const POSITION_OFFSET: f32 = 16.;
/// The steps of a block along a packed UV: 14 bits reach 16 blocks, the widest merged face, from
/// the whole block where its UVs start (`MeshCreator::build_packed`).
const UV_STEPS: f32 = 1024.;

/// The 14 bits of a coordinate packed with `steps` steps a block from `offset`.
fn pack_coordinate(value: f32, offset: f32, steps: f32) -> u32 {
    let packed = ((value + offset) * steps).round();
    debug_assert!(
        (0. ..16384.).contains(&packed),
        "{value} out of the packed range"
    );
    packed.clamp(0., 16383.) as u32
}

/// `normal` (`NORMAL`) in 14 bits, octahedral, 7 a coordinate: the axes are exact, the other
/// directions within about a degree.
fn pack_normal(normal: [i8; 4]) -> u32 {
    let n = Vec3::new(normal[0] as f32, normal[1] as f32, normal[2] as f32);
    let n = n / (n.x.abs() + n.y.abs() + n.z.abs());
    let sign = |c: f32| if c >= 0. { 1. } else { -1. };
    let folded = if n.z >= 0. {
        Vec2::new(n.x, n.y)
    } else {
        Vec2::new((1. - n.y.abs()) * sign(n.x), (1. - n.x.abs()) * sign(n.y))
    };
    let [x, y] = folded.to_array().map(|c| ((c * 63.).round() + 63.) as u32);
    x | y << 7
}

/// The vertex packed in four words, from the lowest bits:
/// - x and y in 14 bits each (`POSITION_STEPS` from `POSITION_OFFSET`), then the ambient
///   occlusion in 2, then bits 0-1 of the block texture;
/// - z, then the light bytes of the sky and of the blocks, as they are (`light_bytes`: the mean
///   of 1 to 4 cells, which no fewer levels hold), then bits 2-3 of the block texture;
/// - the UV in 14 bits each (`UV_STEPS`, from 0), then bits 4-7 of the block texture;
/// - the normal in 14 bits (`pack_normal`), then the colouring (`Colouring::code`), then bits
///   8-9 of the block texture.
fn pack_vertex(
    position: [f32; 3],
    normal: [i8; 4],
    uv: [f32; 2],
    tile: [u16; 2],
    light: [u8; 4],
) -> [u32; 4] {
    let [x, y, z] = position.map(|c| pack_coordinate(c, POSITION_OFFSET, POSITION_STEPS));
    let [u, v] = uv.map(|c| pack_coordinate(c, 0., UV_STEPS));
    let [sky, block] = [light[0], light[1]].map(u32::from);
    let occlusion = u32::from(light[2]) / 85;
    let [texture, code] = tile.map(u32::from);
    debug_assert!(
        (texture as usize) < MAX_TILES && light[2].is_multiple_of(85) && light[3] == u8::MAX
    );
    [
        x | y << 14 | occlusion << 28 | (texture & 3) << 30,
        z | sky << 14 | block << 22 | (texture >> 2 & 3) << 30,
        u | v << 14 | (texture >> 4 & 15) << 28,
        pack_normal(normal) | code << 14 | (texture >> 8) << 30,
    ]
}

/// `LIGHT` of a vertex under the open sky, in no corner: that of an item there (`item_light`).
#[cfg(test)]
const FULL_LIGHT: [u8; 4] = [u8::MAX, 0, u8::MAX, u8::MAX];

fn normal(normal: &[f32; 3]) -> [i8; 4] {
    let [x, y, z] = normal.map(|c| (c.clamp(-1., 1.) * 127.).round() as i8);
    [x, y, z, 0]
}

fn tile(tile: u32, colouring: u16) -> [u16; 2] {
    [tile as u16, colouring]
}

/// The box of the triangle of `corners`, from its least to its greatest corner.
fn bounds(corners: [Vec3; 3]) -> [Vec3; 2] {
    let [a, b, c] = corners;
    [a.min(b).min(c), a.max(b).max(c)]
}

/// How far inside its face a UV stops, in blocks. The texture of a face repeats past 1, and must
/// not wrap around on the edges of the face, where the interpolated UVs may stray a little past
/// 0 or 1: the pixels of the other side of the texture would show there.
const UV_EDGE_INSET: f32 = 1. / 1024.;

/// How the vertices of a face are coloured and how they sway, as `chunk.wgsl` reads them.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Colouring {
    biome_tint: BiomeTint,
    color: FaceColor,
    sway: Sway,
    /// The block texture drawn over the face, if any.
    overlay: Option<u32>,
}

impl Colouring {
    fn of(face: &Face, overlay: Option<u32>) -> Self {
        Self {
            biome_tint: face.biome_tint,
            color: face.color,
            sway: face.sway,
            overlay,
        }
    }

    /// `UV_1.y` of the vertices: from the lowest bits, the colour map (`BiomeTint::index`) and
    /// the colour (`FaceColor::index`) in two bits each, the sway (`Sway::index`) in two more,
    /// and above them one more than the overlay, 0 for none. It fits, as the textures are at
    /// most `MAX_TILES`.
    fn code(self) -> u16 {
        self.biome_tint.index()
            | self.color.index() << 2
            | self.sway.index() << 4
            | self.overlay.map_or(0, |tile| tile as u16 + 1) << 6
    }
}

/// `uv` of a corner of a face moved towards the middle of the face, `centre`.
fn inset_uv(uv: [f32; 2], centre: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|axis| uv[axis] + UV_EDGE_INSET.copysign(centre[axis] - uv[axis]))
}

impl MeshCreator {
    /// Appends `face` of a block at `origin` (in chunk coordinates) turned to `direction`,
    /// drawn with the block texture `tile`, and `overlay` over it if any, each vertex lit by
    /// `lights` (`LIGHT`). A square is split across the corners that are the most alike, so
    /// that the shade of a corner does not spill along the diagonal.
    fn push_face(
        &mut self,
        face: &Face,
        tile: u32,
        overlay: Option<u32>,
        origin: Vec3,
        direction: &BlockDirection,
        lights: &[[u8; 4]],
    ) {
        let first_index = self.vertices.len() as u32;
        match square_corners(&face.indices) {
            Some([a, b, c, d])
                if shade(lights[a]) + shade(lights[c]) < shade(lights[b]) + shade(lights[d]) =>
            {
                self.indices
                    .extend([b, c, d, d, a, b].map(|index| index as u32 + first_index));
            }
            _ => self
                .indices
                .extend(face.indices.iter().map(|index| index + first_index)),
        }
        self.vertices.extend(face.vertices.iter().map(|vertex| {
            let vertex = rotate_vertices(vertex, direction);
            [
                vertex[0] + origin.x,
                vertex[1] + origin.y,
                vertex[2] + origin.z,
            ]
        }));
        self.normals.extend(face.normals.iter().map(|n| {
            let [x, z] = direction.turn([n[0], n[2]]);
            normal(&[x, n[1], z])
        }));
        self.lights.extend_from_slice(lights);
        self.uvs
            .extend(face.uvs.iter().map(|uv| inset_uv(*uv, [0.5, 0.5])));
        let code = Colouring::of(face, overlay).code();
        self.tiles
            .extend(face.uvs.iter().map(|_| self::tile(tile, code)));
    }

    /// Appends the face `face_index` of `CUBE` stretched over `size` blocks along the face, from
    /// the block at `corner`: its texture repeats on each block.
    fn push_rectangle(&mut self, face_index: usize, corner: IVec3, size: Vec2, look: &FaceLook) {
        let face = &CUBE.faces[face_index];
        let [_, along_u, along_v] = CUBE.axes[face_index];
        let [origin, step_u, step_v] = CUBE.uv_steps[face_index];
        let centre = origin + (step_u * size.x + step_v * size.y) / 2.;

        let first_index = self.vertices.len() as u32;
        self.indices
            .extend(face.indices.iter().map(|index| index + first_index));
        for vertex in &face.vertices {
            let mut position = Vec3::from(*vertex);
            if position.y == 1. {
                position.y = look.height;
            }
            position[along_u] *= size.x;
            position[along_v] *= size.y;
            self.vertices.push((corner.as_vec3() + position).into());
            let uv = origin + step_u * vertex[along_u] * size.x + step_v * vertex[along_v] * size.y;
            self.uvs.push(inset_uv(uv.into(), centre.into()));
        }
        self.normals.extend(face.normals.iter().map(normal));
        self.lights.extend(face.vertices.iter().map(|_| look.light));
        let code = look.colouring.code();
        self.tiles
            .extend(face.vertices.iter().map(|_| tile(look.tile, code)));
    }

    /// Makes room for the faces of each of `others`.
    fn reserve<'a>(&mut self, others: impl Iterator<Item = &'a MeshCreator> + Clone) {
        let vertices = others.clone().map(|other| other.vertices.len()).sum();
        self.vertices.reserve(vertices);
        self.normals.reserve(vertices);
        self.uvs.reserve(vertices);
        self.tiles.reserve(vertices);
        self.lights.reserve(vertices);
        self.indices
            .reserve(others.map(|other| other.indices.len()).sum());
    }

    /// Appends the faces of `other`, moved by `offset`.
    fn append(&mut self, other: MeshCreator, offset: Vec3) {
        self.append_copy(&other, offset);
    }

    /// `append`, from a borrowed `other`.
    fn append_copy(&mut self, other: &MeshCreator, offset: Vec3) {
        let first_index = self.vertices.len() as u32;
        self.indices
            .extend(other.indices.iter().map(|index| index + first_index));
        self.vertices.extend(
            other
                .vertices
                .iter()
                .map(|vertex| <[f32; 3]>::from(Vec3::from(*vertex) + offset)),
        );
        self.normals.extend_from_slice(&other.normals);
        self.uvs.extend_from_slice(&other.uvs);
        self.tiles.extend_from_slice(&other.tiles);
        self.lights.extend_from_slice(&other.lights);
    }

    /// The faces added so far, in their buckets (`BUCKETS`), placed in a group `size` blocks
    /// wide: a triangle whose texture has holes, as `looks` says, goes to `CUTOUT_BUCKET` with
    /// the face it is drawn over, if any (`under_overlays`); another to the bucket of the side it
    /// faces when its winding, which the GPU culls it by, says it faces that side, it lies within
    /// the group, and it does not sway, else to `ANY_BUCKET`, as do the sides with fewer than
    /// `min_triangles`.
    fn into_buckets(
        self,
        size: f32,
        min_triangles: usize,
        looks: &BlockLooks,
    ) -> [MeshCreator; BUCKETS] {
        let mut buckets: [MeshCreator; BUCKETS] = default();
        // Where each vertex went first: its bucket and its index there
        let mut placed = vec![(u8::MAX, 0u32); self.vertices.len()];
        let under_overlays = self.under_overlays(looks);
        for triangle in self.indices.as_chunks::<3>().0 {
            let corners =
                [0, 1, 2].map(|corner| Vec3::from(self.vertices[triangle[corner] as usize]));
            let tile = self.tiles[triangle[0] as usize][0];
            let under_overlay =
                !under_overlays.is_empty() && under_overlays.contains(&bounds(corners));
            let bucket = if looks.has_holes(tile) || under_overlay {
                CUTOUT_BUCKET
            } else {
                self.bucket_of(triangle, corners, size)
            };
            let creator = &mut buckets[bucket];
            for &index in triangle {
                let index = index as usize;
                let new_index = match placed[index] {
                    (b, new_index) if b as usize == bucket => new_index,
                    (b, _) => {
                        let new_index = creator.vertices.len() as u32;
                        creator.vertices.push(self.vertices[index]);
                        creator.normals.push(self.normals[index]);
                        creator.uvs.push(self.uvs[index]);
                        creator.tiles.push(self.tiles[index]);
                        creator.lights.push(self.lights[index]);
                        if b == u8::MAX {
                            placed[index] = (bucket as u8, new_index);
                        }
                        new_index
                    }
                };
                creator.indices.push(new_index);
            }
        }
        let [sides @ .., any, _cutout] = &mut buckets;
        for side in sides {
            if side.indices.len() / 3 < min_triangles {
                any.append(std::mem::take(side), Vec3::ZERO);
            }
        }
        buckets
    }

    /// The boxes of the triangles drawn over another face, as the cracks of a block being broken
    /// are: the face under them goes to `CUTOUT_BUCKET` with them, so that it is drawn before
    /// them, in the same mesh. Each triangle of a square face has the box of the face.
    fn under_overlays(&self, looks: &BlockLooks) -> Vec<[Vec3; 2]> {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|triangle| looks.is_overlay(self.tiles[triangle[0] as usize][0]))
            .map(|triangle| {
                bounds(triangle.map(|corner| Vec3::from(self.vertices[corner as usize])))
            })
            .collect()
    }

    /// The bucket of the triangle `triangle`, whose corners are `corners` (`into_buckets`).
    fn bucket_of(&self, triangle: &[u32], corners: [Vec3; 3], size: f32) -> usize {
        let sways = triangle
            .iter()
            .any(|index| (self.tiles[*index as usize][1] >> 4) & 0b11 != 0);
        if sways {
            return ANY_BUCKET;
        }
        // Counter-clockwise is the front, as Bevy draws it
        let [a, b, c] = corners;
        let facing = (b - a).cross(c - a);
        let axis = facing.abs().max_position();
        let along = facing[axis];
        let off_axis = (0..3)
            .filter(|other| *other != axis)
            .any(|other| facing[other] != 0.);
        if along == 0. || off_axis {
            return ANY_BUCKET;
        }
        let positive = along > 0.;
        let within = corners.iter().all(|corner| {
            if positive {
                corner[axis] >= 0.
            } else {
                corner[axis] <= size
            }
        });
        if !within {
            return ANY_BUCKET;
        }
        axis * 2 + usize::from(!positive)
    }

    /// `build`, with each vertex packed in 16 bytes (`PACKED`), and the box that bounds the
    /// mesh, which Bevy cannot compute from a packed position. The UVs of each face start in the
    /// whole block of their lowest, as the textures repeat across a face: the face draws the
    /// same texels.
    fn build_packed(self) -> Option<(Mesh, Aabb)> {
        if self.vertices.is_empty() {
            return None;
        }
        // The faces: the vertices joined by triangles
        let mut parents: Vec<u32> = (0..self.vertices.len() as u32).collect();
        fn root(parents: &mut [u32], mut vertex: u32) -> u32 {
            while parents[vertex as usize] != vertex {
                let parent = parents[vertex as usize];
                parents[vertex as usize] = parents[parent as usize];
                vertex = parent;
            }
            vertex
        }
        for triangle in self.indices.as_chunks::<3>().0 {
            let first = root(&mut parents, triangle[0]);
            for &other in &triangle[1..] {
                let other = root(&mut parents, other);
                parents[other as usize] = first;
            }
        }
        let mut lowest = vec![Vec2::MAX; self.vertices.len()];
        for (vertex, uv) in self.uvs.iter().enumerate() {
            let face = root(&mut parents, vertex as u32) as usize;
            lowest[face] = lowest[face].min(Vec2::from(*uv));
        }
        let mut min = Vec3::MAX;
        let mut max = Vec3::MIN;
        let mut packed = Vec::with_capacity(self.vertices.len());
        for vertex in 0..self.vertices.len() {
            let face = root(&mut parents, vertex as u32) as usize;
            let uv = Vec2::from(self.uvs[vertex]) - lowest[face].floor();
            let words = pack_vertex(
                self.vertices[vertex],
                self.normals[vertex],
                uv.into(),
                self.tiles[vertex],
                self.lights[vertex],
            );
            let position = Vec3::new(
                (words[0] & 0x3fff) as f32,
                (words[0] >> 14 & 0x3fff) as f32,
                (words[1] & 0x3fff) as f32,
            ) / POSITION_STEPS
                - POSITION_OFFSET;
            min = min.min(position);
            max = max.max(position);
            packed.push(words);
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(PACKED, VertexAttributeValues::Uint32x4(packed));
        if *PERF_PAD {
            let pad = vec![[0f32; 4]; mesh.count_vertices()];
            mesh.insert_attribute(PERF_PAD_ATTRIBUTE, pad);
        }
        mesh.insert_indices(indices_of(self.indices, mesh.count_vertices()));
        Some((mesh, Aabb::from_min_max(min, max)))
    }

    /// The mesh of the faces added so far, `None` when there is none. It has no tangents: the
    /// block materials have no normal map to use them. Its data goes to the GPU and leaves the
    /// main world, which never reads it: the meshes of a large render distance weigh hundreds of
    /// MiB, and copying them to the render world would stall the frames that show them.
    fn build(self) -> Option<Mesh> {
        if self.vertices.is_empty() {
            return None;
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.vertices);
        mesh.insert_attribute(NORMAL, VertexAttributeValues::Snorm8x4(self.normals));
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_attribute(TILE, VertexAttributeValues::Unorm16x2(self.tiles));
        mesh.insert_attribute(LIGHT, VertexAttributeValues::Unorm8x4(self.lights));
        if *PERF_PAD {
            let pad = vec![[0f32; 4]; mesh.count_vertices()];
            mesh.insert_attribute(PERF_PAD_ATTRIBUTE, pad);
        }
        mesh.insert_indices(indices_of(self.indices, mesh.count_vertices()));
        Some(mesh)
    }
}

/// `indices` of a mesh of `vertices` vertices, in 16 bits while they reach them all: half the
/// bytes for the GPU to read. A group never has more vertices than 16 bits count (about 35,000
/// at most in the rim world at a render distance of 64).
fn indices_of(indices: Vec<u32>, vertices: usize) -> Indices {
    match u16::try_from(vertices.saturating_sub(1)) {
        Ok(_) => Indices::U16(indices.into_iter().map(|i| i as u16).collect()),
        Err(_) => Indices::U32(indices),
    }
}

/// `RUSTCRAFT_PERF_PAD` (any value) gives each terrain vertex 16 unused bytes, 48 instead of 32:
/// a probe of the performance study, to tell whether the geometry passes are bound by the
/// memory traffic of the vertices (they slow down with the stride) or by their setup (they do
/// not). Read once; off, it costs nothing.
static PERF_PAD: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("RUSTCRAFT_PERF_PAD").is_some());

/// `RUSTCRAFT_PERF_BUCKET_MIN` sets the fewest triangles of a bucket of a side instead of
/// `MIN_BUCKET_TRIANGLES`, a probe of the performance study: a huge one puts every face in
/// `ANY_BUCKET`, one mesh a group as before the buckets. Read once.
static PERF_BUCKET_MIN: LazyLock<usize> = LazyLock::new(|| {
    std::env::var("RUSTCRAFT_PERF_BUCKET_MIN")
        .ok()
        .and_then(|min| min.parse().ok())
        .unwrap_or(MIN_BUCKET_TRIANGLES)
});

const PERF_PAD_ATTRIBUTE: MeshVertexAttribute =
    MeshVertexAttribute::new("PerfPad", 0x5EED_0001, VertexFormat::Float32x4);

/// `LIGHT` of the vertices of an item lit by `light`, the light of the cell it lies in, in no
/// corner: `FULL_LIGHT` under the open sky.
pub(crate) fn item_light(light: Light) -> [u8; 4] {
    let level = |level: u8| (u32::from(level.min(MAX_LIGHT)) * 255 / u32::from(MAX_LIGHT)) as u8;
    [level(light.sky), level(light.block), u8::MAX, u8::MAX]
}

/// The mesh of `block` shown as an item lying on the ground: the faces of a whole block, one
/// block wide and centred on the origin, drawn with the chunk material. `None` for a block that
/// is not a whole cube, such as a flower, which is shown as a picture instead. An item keeps
/// its colour wherever it lies, and every face takes `light` (`item_light`): that of the cell
/// it lies in, as the faces of the blocks around it take theirs.
pub(crate) fn block_item_mesh(block: BlockId, looks: &BlockLooks, light: [u8; 4]) -> Option<Mesh> {
    let block = BlockData::new(block, BlockDirection::Front);
    let mut look = looks.get(block.id).clone();
    if look
        .shape
        .faces
        .iter()
        .any(|face| matches!(face.direction, FaceDirection::Inset))
    {
        return None;
    }
    let mut mesh = MeshCreator::default();
    for ((face, tile), overlay) in look
        .shape
        .faces
        .iter_mut()
        .zip(&look.tiles)
        .zip(&look.overlays)
    {
        face.biome_tint = BiomeTint::None;
        face.sway = Sway::None;
        if let Some(tile) = tile {
            let lights = vec![light; face.vertices.len()];
            mesh.push_face(
                face,
                *tile,
                *overlay,
                Vec3::splat(-0.5),
                &block.direction,
                &lights,
            );
        }
    }
    mesh.build()
}

/// The mesh of the cells of a mover (`shared::world::movers`), in its frame: each block whole
/// at its cell, drawn with the chunk material, without the faces between two solid blocks of
/// it, every face lit by `light`. `None` when nothing of it shows.
pub(crate) fn mover_mesh(
    cells: &[shared::world::MoverCell],
    looks: &BlockLooks,
    light: [u8; 4],
) -> Option<Mesh> {
    let solid: std::collections::HashSet<IVec3> = cells
        .iter()
        .filter(|cell| cell.block.get_visibility() == BlockTransparency::Solid)
        .map(|cell| cell.at)
        .collect();
    let mut mesh = MeshCreator::default();
    for cell in cells {
        let block = BlockData::new(cell.block, BlockDirection::Front);
        let mut look = looks.get(block.id).clone();
        for ((face, tile), overlay) in look
            .shape
            .faces
            .iter_mut()
            .zip(&look.tiles)
            .zip(&look.overlays)
        {
            let hidden = face_normal(&face.direction)
                .is_some_and(|normal| solid.contains(&(cell.at + normal)));
            let Some(tile) = tile.filter(|_| !hidden) else {
                continue;
            };
            face.biome_tint = BiomeTint::None;
            face.sway = Sway::None;
            let lights = vec![light; face.vertices.len()];
            mesh.push_face(
                face,
                tile,
                *overlay,
                cell.at.as_vec3(),
                &block.direction,
                &lights,
            );
        }
    }
    if mesh.vertices.is_empty() {
        return None;
    }
    mesh.build()
}

/// Cells on a side of a `Neighbourhood`: the chunk and one layer around it.
const SIDE: i32 = CHUNK_SIZE + 2;

/// The kind of a block and how it hides the faces next to it.
type Kind = (BlockId, BlockTransparency);

fn kind(block: &BlockData) -> Kind {
    (block.id, block.id.get_visibility())
}

/// The blocks a chunk mesh depends on: those of the chunk, and those of the neighbouring chunks
/// that touch its faces, by local position from -1 to `CHUNK_SIZE`. Reading one does not look
/// its chunk up.
struct Neighbourhood {
    cells: Vec<Option<Kind>>,
    /// Whether the neighbouring chunk across each side (`SIX_OFFSETS`) is loaded but not shown
    /// yet (`unshown`): a solid face against it is drawn (`should_render_face`).
    unshown: [bool; 6],
}

/// How far apart in a `Neighbourhood` the cells next to one another are, along x, y and z.
const STRIDES: [usize; 3] = [(SIDE * SIDE) as usize, SIDE as usize, 1];

impl Neighbourhood {
    /// The neighbourhood of `chunk`, held in `cells`, a buffer of an earlier one.
    fn new(
        world_map: &ChunkMap,
        chunk: &Chunk,
        chunk_pos: IVec3,
        unshown: &Unshown,
        mut cells: Vec<Option<Kind>>,
    ) -> Self {
        cells.clear();
        cells.resize((SIDE * SIDE * SIDE) as usize, None);
        let unshown = SIX_OFFSETS.map(|offset| {
            let neighbour = chunk_pos + offset;
            group_of(neighbour) != group_of(chunk_pos) && unshown.contains(&neighbour)
        });
        // A row along z of the chunk is a row of the neighbourhood
        let size = CHUNK_SIZE as usize;
        let ours = chunk.map_cells(|block| block.map(kind));
        for (row, kinds) in ours.chunks_exact(size).enumerate() {
            let start = Self::index(IVec3::new((row / size) as i32, (row % size) as i32, 0));
            cells[start..start + size].copy_from_slice(kinds);
        }
        for offset in SIX_OFFSETS {
            let Some(neighbour) = world_map.chunk(chunk_pos + offset) else {
                continue;
            };
            let uniform = neighbour.uniform().map(|block| block.map(kind));
            let axis = offset.abs().max_position();
            // The layer of the neighbour against the chunk, and where it lies around the chunk
            let (theirs, ours) = if offset[axis] > 0 {
                (0, CHUNK_SIZE)
            } else {
                (CHUNK_SIZE - 1, -1)
            };
            for a in 0..CHUNK_SIZE {
                for b in 0..CHUNK_SIZE {
                    let mut local = IVec3::ZERO;
                    local[(axis + 1) % 3] = a;
                    local[(axis + 2) % 3] = b;
                    local[axis] = theirs;
                    let block = uniform.unwrap_or_else(|| neighbour.get(local).map(kind));
                    local[axis] = ours;
                    cells[Self::index(local)] = block;
                }
            }
        }
        // A chest drawn open as a model of its own hides nothing (`ChunkMap::open_lids`)
        let origin = chunk_pos * CHUNK_SIZE;
        for pos in &world_map.open_lids {
            let local = *pos - origin;
            if local.cmplt(IVec3::NEG_ONE).any() || local.cmpgt(IVec3::splat(CHUNK_SIZE)).any() {
                continue;
            }
            if let Some(cell) = &mut cells[Self::index(local)] {
                cell.1 = BlockTransparency::Decoration;
            }
        }
        Self { cells, unshown }
    }

    /// Whether the cell at `local`, around the chunk, is in a neighbouring chunk not shown yet.
    fn is_unshown(&self, local: IVec3) -> bool {
        let outside = local.cmplt(IVec3::ZERO) | local.cmpge(IVec3::splat(CHUNK_SIZE));
        if outside.bitmask().count_ones() != 1 {
            return false;
        }
        let step = local.clamp(IVec3::splat(-1), IVec3::splat(CHUNK_SIZE))
            - local.clamp(IVec3::ZERO, IVec3::splat(CHUNK_SIZE - 1));
        SIX_OFFSETS
            .iter()
            .position(|offset| *offset == step)
            .is_some_and(|side| self.unshown[side])
    }

    /// The block at a local position from -1 to `CHUNK_SIZE`: `None` for air, in a chunk that
    /// is not loaded, and on the edges and the corners around the chunk, which no face touches.
    fn get(&self, local: IVec3) -> Option<Kind> {
        self.cells[Self::index(local)]
    }

    fn index(local: IVec3) -> usize {
        let cell = local + IVec3::ONE;
        ((cell.x * SIDE + cell.y) * SIDE + cell.z) as usize
    }
}

/// How a kind of block is drawn: its shape, and the block texture of each of its faces, `None` for
/// a face that the texture pack cannot draw.
#[derive(Clone)]
struct BlockLook {
    shape: VoxelShape,
    tiles: Vec<Option<u32>>,
    /// The block texture drawn over each face, if any.
    overlays: Vec<Option<u32>>,
}

impl BlockLook {
    fn new(block: &BlockData, tiles: &HashMap<String, u32>) -> Self {
        let mut shape = VoxelShape::create_from_block(block);
        // A texture pack without an overlay: the face is drawn without it
        let overlays = shape
            .faces
            .iter_mut()
            .map(|face| {
                let overlay = tiles.get(face.overlay.as_ref()?).copied();
                if overlay.is_none() {
                    face.remove_overlay();
                }
                overlay
            })
            .collect();
        // A texture pack without this texture nor a default one: nothing to draw
        let tiles = shape
            .faces
            .iter()
            .map(|face| {
                tiles
                    .get(&face.texture)
                    .or_else(|| tiles.get("_Default"))
                    .copied()
            })
            .collect();
        Self {
            shape,
            tiles,
            overlays,
        }
    }
}

/// How every kind of block is drawn with the block textures of a texture pack, by `BlockId`:
/// made once with the textures, and read by every chunk mesh and every block item.
pub(crate) struct BlockLooks {
    /// By `BlockId::index`.
    looks: Vec<BlockLook>,
    /// The looks of the blocks of the signal and of electricity in each state
    /// (`BlockData::level`) but the first, of the parts of vehicles facing up or down, of the
    /// halves of large chests, of the heads of beds and of falling water.
    states: HashMap<(BlockId, u8), BlockLook>,
    /// The block texture of the cracks of each breaking stage, `None` where the pack lacks it.
    cracks: [Option<u32>; MAX_BREAKING_LEVEL as usize + 1],
    /// By `BlockId::index`: whether the block is heard by a loop (`BlockProps::ambience`), which
    /// the meshing counts (`AmbientBlocks`).
    ambient: Vec<bool>,
    /// By block texture: whether it is wholly opaque, every texel of every frame of an alpha of
    /// 1 (`with_opaque_textures`). The faces of the others are drawn with a material that cuts
    /// their holes (`CUTOUT_BUCKET`), which costs the GPU more on every pixel. None is, unless
    /// the textures were read.
    opaque: Vec<bool>,
    /// The block textures of the inside of a chest drawn open (`chest_faces`), by name.
    chest_insides: HashMap<String, u32>,
}

impl BlockLooks {
    /// The looks of the blocks drawn with the block textures `tiles`, the index of each by name.
    pub(crate) fn new(tiles: &HashMap<String, u32>) -> Self {
        let looks = BlockId::all()
            .map(|id| BlockLook::new(&BlockData::new(id, BlockDirection::Front), tiles))
            .collect();
        let cracks =
            std::array::from_fn(|stage| tiles.get(&format!("DestroyStage{stage}")).copied());
        // a gauge's mode is its fifth bit, the highest any of them uses
        let states = BlockId::ENGINE
            .into_iter()
            .filter(|id| id.signal().is_some())
            .flat_map(|id| (1..32).map(move |level| (id, level)))
            // and those of electricity
            .chain(
                BlockId::ENGINE
                    .into_iter()
                    .filter(|id| id.power().is_some())
                    .flat_map(|id| (1..shared::world::power::state::LEVELS).map(move |l| (id, l))),
            )
            // and the parts of a vehicle facing up or down, in each state of electricity
            .chain(
                BlockId::ENGINE
                    .into_iter()
                    .filter(|id| PartKind::of(*id).is_some_and(PartKind::faces_six_ways))
                    .flat_map(|id| {
                        let states = match id.power() {
                            Some(_) => shared::world::power::state::LEVELS,
                            None => 1,
                        };
                        [FACING_UP, FACING_DOWN]
                            .into_iter()
                            .flat_map(move |way| (0..states).map(move |l| (id, way | l)))
                    }),
            )
            // and the halves of a large chest, by the side of the other half
            .chain((1..=4).map(|level| (BlockId::Chest, level)))
            // and the heads of the beds
            .chain(
                BlockId::all()
                    .filter(|id| id.is_bedroll())
                    .map(|id| (id, shared::world::decor::BED_HEAD)),
            )
            .map(|(id, level)| {
                let block = BlockData {
                    level,
                    ..BlockData::new(id, BlockDirection::Front)
                };
                ((id, level), BlockLook::new(&block, tiles))
            })
            // and falling water, which the shader streaks down (`FaceColor::Falling`)
            .chain(std::iter::once_with(|| {
                let block = WATER.at(FALLING_LEVEL);
                let mut look = BlockLook::new(&block, tiles);
                for face in &mut look.shape.faces {
                    face.color = FaceColor::Falling;
                }
                ((block.id, FALLING_LEVEL), look)
            }))
            .collect();
        let ambient = BlockId::all()
            .map(|id| id.props().ambience.is_some())
            .collect();
        let chest_insides = CHEST_INSIDES
            .iter()
            .flat_map(|(_, body, lid)| [body, lid])
            .filter_map(|name| Some((name.to_string(), *tiles.get(*name)?)))
            .collect();
        Self {
            looks,
            states,
            cracks,
            ambient,
            opaque: Vec::new(),
            chest_insides,
        }
    }

    /// These looks, knowing which block textures are wholly opaque: `opaque`, by index.
    pub(crate) fn with_opaque_textures(mut self, opaque: Vec<bool>) -> Self {
        self.opaque = opaque;
        self
    }

    /// Whether the block texture `tile` may have holes: one not known to be wholly opaque.
    #[inline]
    fn has_holes(&self, tile: u16) -> bool {
        !self.opaque.get(tile as usize).copied().unwrap_or(false)
    }

    /// Whether the block texture `tile` is drawn over other faces: the cracks.
    fn is_overlay(&self, tile: u16) -> bool {
        self.cracks.contains(&Some(tile as u32))
    }

    /// Whether `id` is heard by a loop: none for a block these looks were not made with.
    #[inline]
    fn is_ambient(&self, id: BlockId) -> bool {
        self.ambient.get(id.index()).copied().unwrap_or(false)
    }

    /// The look of `id`, or that of `BlockId::Debug` for a block these looks were not made with:
    /// a mesh may be made with looks older than the content of its chunk.
    fn get(&self, id: BlockId) -> &BlockLook {
        self.looks
            .get(id.index())
            .unwrap_or(&self.looks[BlockId::Debug.index()])
    }

    /// The look of `block`, in its state for a block of the signal or of electricity, a part of
    /// a vehicle facing up or down, a half of a large chest, the head of a bed or falling water.
    fn of(&self, block: &BlockData) -> &BlockLook {
        if block.level != 0
            && (block.id.signal().is_some()
                || block.id.power().is_some()
                || block.id.is_bedroll()
                || is_falling_water(block)
                || faces_up_or_down(block))
        {
            if let Some(look) = self.states.get(&(block.id, block.level)) {
                return look;
            }
        }
        // a half of a large chest, by the side of the other half as it sees it unturned: its
        // look is unturned, and turned with the block
        if let Some(side) = shared::world::joined_side_unturned(block) {
            let level = shared::world::joined_level(side);
            if let Some(look) = self.states.get(&(block.id, level)) {
                return look;
            }
        }
        self.get(block.id)
    }

    /// The shape of `id`, with the names of the textures of its faces.
    pub(crate) fn shape(&self, id: BlockId) -> &VoxelShape {
        &self.get(id).shape
    }

    /// The faces of the chest `block` drawn open (`chest_lids`), as it is drawn closed but cut
    /// at `CHEST_LID_BOTTOM` and not turned: those of its body, its inside on top, then those
    /// of its lid, its inside below, each with its block texture. A half of a large chest has
    /// no face against the other half.
    fn chest_faces(&self, block: &BlockData) -> (Vec<(Face, u32)>, Vec<(Face, u32)>) {
        let look = self.of(block);
        let against = shared::world::joined_side_unturned(block);
        let (mut body, mut lid) = (Vec::new(), Vec::new());
        // `face` from `low` to `high`: its texture is cut likewise, its top at the top of a side
        let cut = |face: &Face, low: f32, high: f32| {
            let mut face = face.clone();
            for (vertex, uv) in face.vertices.iter_mut().zip(face.uvs.iter_mut()) {
                let y = vertex[1].clamp(low, high);
                uv[1] += vertex[1] - y;
                vertex[1] = y;
            }
            face
        };
        // the inside of the chest under the lid, or of the lid, where `face` was
        let inside = |face: &Face, body: bool| {
            let (_, inside_body, inside_lid) = CHEST_INSIDES
                .iter()
                .find(|(top, _, _)| *top == face.texture)
                .unwrap_or(&CHEST_INSIDES[0]);
            let name = if body { inside_body } else { inside_lid };
            let mut face = face.clone();
            for vertex in &mut face.vertices {
                vertex[1] = CHEST_LID_BOTTOM;
            }
            face.texture = name.to_string();
            (face, self.chest_insides.get(*name).copied())
        };
        for (index, (face, tile)) in look.shape.faces.iter().zip(&look.tiles).enumerate() {
            let Some(tile) = *tile else {
                continue;
            };
            let normal = Vec3::from(face.normals[0]).round().as_ivec3();
            if against == Some(normal) {
                continue;
            }
            match index {
                TOP_FACE => {
                    lid.push((face.clone(), tile));
                    let (face, inside) = inside(face, true);
                    body.push((face, inside.unwrap_or(tile)));
                }
                BOTTOM_FACE => {
                    body.push((face.clone(), tile));
                    let (face, inside) = inside(face, false);
                    lid.push((face, inside.unwrap_or(tile)));
                }
                _ => {
                    body.push((cut(face, 0., CHEST_LID_BOTTOM), tile));
                    lid.push((cut(face, CHEST_LID_BOTTOM, 1.), tile));
                }
            }
        }
        (body, lid)
    }

    /// The meshes of the body and of the lid of the chest `block` drawn open (`chest_faces`),
    /// drawn with the chunk material, every face in `light` (`item_light`). Not turned: the
    /// body has the middle of its bottom at the origin, the lid its hinge, the back edge of its
    /// bottom (toward +Z), its front toward -Z.
    pub(crate) fn chest_meshes(
        &self,
        block: &BlockData,
        light: [u8; 4],
    ) -> (Option<Mesh>, Option<Mesh>) {
        let (body, lid) = self.chest_faces(block);
        let mesh = |faces: Vec<(Face, u32)>, origin: Vec3| {
            let mut mesh = MeshCreator::default();
            for (face, tile) in faces {
                let lights = vec![light; face.vertices.len()];
                mesh.push_face(&face, tile, None, origin, &BlockDirection::Front, &lights);
            }
            mesh.build()
        };
        (
            mesh(body, Vec3::new(-0.5, 0., -0.5)),
            mesh(lid, Vec3::new(-0.5, -CHEST_LID_BOTTOM, -1.)),
        )
    }
}

/// The height in its cell where the lid of a chest drawn open meets its body, in blocks: the
/// seam of its front.
pub(crate) const CHEST_LID_BOTTOM: f32 = 9. / 16.;

/// The faces of `VoxelShape::full_cube` that are the top and the bottom of a chest.
const TOP_FACE: usize = 0;
const BOTTOM_FACE: usize = 1;

/// The inside of a chest drawn open, under the texture of its top (or of its bottom): that of
/// its body, and that of its lid. A half of a large chest has no wall toward the other half.
const CHEST_INSIDES: [(&str, &str, &str); 3] = [
    ("ChestTop", "ChestInside", "ChestLidInside"),
    ("ChestTopOpenLeft", "ChestInsideLeft", "ChestLidInsideLeft"),
    (
        "ChestTopOpenRight",
        "ChestInsideRight",
        "ChestLidInsideRight",
    ),
];

impl std::fmt::Debug for BlockLooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockLooks")
            .field("cracks", &self.cracks)
            .finish_non_exhaustive()
    }
}

/// The faces of a whole block, in the order of `VoxelShape::full_cube`: the faces of every
/// block that is a cube come in this order.
const CUBE_FACES: usize = 6;

/// The faces of a whole block, which merged faces stretch, with their axes.
struct Cube {
    faces: Vec<Face>,
    /// For each face, the axis across it, then the two axes along it, u and v.
    axes: [[usize; 3]; CUBE_FACES],
    /// For each face, its UV where u and v are 0, then how the UV changes along u and along v.
    uv_steps: [[Vec2; 3]; CUBE_FACES],
}

static CUBE: LazyLock<Cube> = LazyLock::new(|| {
    let faces = VoxelShape::full_cube(&BlockData::new(BlockId::Stone, BlockDirection::Front)).faces;
    let axes = std::array::from_fn(|index| {
        let across = Vec3::from(faces[index].normals[0]).abs().max_position();
        [across, (across + 1) % 3, (across + 2) % 3]
    });
    let uv_steps = std::array::from_fn(|index| {
        let [_, along_u, along_v] = axes[index];
        let face = &faces[index];
        let uv_at = |u, v| {
            let corner = face
                .vertices
                .iter()
                .position(|vertex| vertex[along_u] == u && vertex[along_v] == v);
            Vec2::from(face.uvs[corner.expect("a face is a unit square")])
        };
        let origin = uv_at(0., 0.);
        [origin, uv_at(1., 0.) - origin, uv_at(0., 1.) - origin]
    });
    Cube {
        faces,
        axes,
        uv_steps,
    }
});

/// What a face of a whole block looks like: neighbouring faces merge when theirs are equal.
#[derive(Clone, Copy)]
struct FaceLook {
    tile: u32,
    colouring: Colouring,
    liquid: bool,
    /// Where the top of the block is: below 1 under the surface of a liquid.
    height: f32,
    /// `LIGHT` of each of its corners, which are lit alike.
    light: [u8; 4],
}

/// Cells in a layer of a chunk.
const LAYER: usize = (CHUNK_SIZE * CHUNK_SIZE) as usize;

/// The faces of whole blocks, waiting to be merged into rectangles: for each face of the cube,
/// the layers of the chunk across it, and in each layer what face lies on each cell.
struct FaceLayers {
    /// By face of the cube, layer, then cell `u * CHUNK_SIZE + v`: 0 for no face, else 1 + the
    /// index of the face in `looks`.
    cells: Vec<u32>,
    /// By face of the cube then layer, whether the layer has a face: most have none.
    used: [bool; CUBE_FACES * CHUNK_SIZE as usize],
    looks: Vec<FaceLook>,
    /// The index in `looks` of each look, by what it comes from.
    ids: bevy::platform::collections::HashMap<(BlockId, u32, usize, u32, [u8; 4]), u32>,
}

impl FaceLayers {
    fn new() -> Self {
        Self {
            cells: vec![0; CUBE_FACES * CHUNK_SIZE as usize * LAYER],
            used: [false; CUBE_FACES * CHUNK_SIZE as usize],
            looks: Vec::new(),
            ids: default(),
        }
    }

    /// Empties the layers merged (`merge_into`) for the faces of another chunk, keeping their
    /// buffers. Merging leaves no face on a cell.
    fn clear(&mut self) {
        debug_assert!(self.cells.iter().all(|cell| *cell == 0));
        self.used = [false; CUBE_FACES * CHUNK_SIZE as usize];
        self.looks.clear();
        self.ids.clear();
    }

    /// Lays the face `face_index` of `CUBE` of the block at `local`, which looks like `look` as
    /// all the faces of `block_id` that are at that index, of that tile (a block's state may
    /// change it: the bars of a battery), that `height` and that light do.
    fn add(
        &mut self,
        face_index: usize,
        local: IVec3,
        block_id: BlockId,
        mut look: FaceLook,
        merge: Merge,
    ) {
        // The dark faces merged across their ambient occlusion are drawn without it, as a flat
        // light would draw them
        if merge == Merge::DarkAlike && is_dark(look.light) {
            look.light = DARK;
        }
        let next_id = self.looks.len() as u32 + 1;
        // The census's variants merge across what they ignore
        let (block_id, tile) = match merge {
            Merge::IgnoreLook | Merge::GeometryOnly if look.liquid => (BlockId::Water, 0),
            Merge::IgnoreLook | Merge::GeometryOnly => (BlockId::Stone, 0),
            _ => (block_id, look.tile),
        };
        let light = match merge {
            Merge::IgnoreLight | Merge::GeometryOnly => [0; 4],
            Merge::DarkAlike if is_dark(look.light) => [0; 4],
            _ => look.light,
        };
        let id = *self
            .ids
            .entry((block_id, tile, face_index, look.height.to_bits(), light))
            .or_insert_with(|| {
                self.looks.push(look);
                next_id
            });
        let [across, along_u, along_v] = CUBE.axes[face_index].map(|axis| local[axis] as usize);
        let size = CHUNK_SIZE as usize;
        self.cells[(face_index * size + across) * LAYER + along_u * size + along_v] = id;
        self.used[face_index * size + across] = true;
    }

    /// Merges the faces of each layer into rectangles of one look, and appends them to the
    /// solid or the liquid faces. A rectangle grows along v first, then along u as long as the
    /// next row matches.
    fn merge_into<O: FaceObserver>(
        &mut self,
        solid: &mut MeshCreator,
        liquid: &mut MeshCreator,
        chunk_pos: IVec3,
        observer: &mut O,
    ) {
        let size = CHUNK_SIZE as usize;
        for (face_index, &[axis, along_u, along_v]) in CUBE.axes.iter().enumerate() {
            for across in 0..size {
                if !self.used[face_index * size + across] {
                    continue;
                }
                let start = (face_index * size + across) * LAYER;
                let cells = &mut self.cells[start..start + LAYER];
                for u in 0..size {
                    let mut v = 0;
                    while v < size {
                        let id = cells[u * size + v];
                        if id == 0 {
                            v += 1;
                            continue;
                        }
                        let mut length = 1;
                        while v + length < size && cells[u * size + v + length] == id {
                            length += 1;
                        }
                        let row = |u: usize| u * size + v..u * size + v + length;
                        let mut width = 1;
                        while u + width < size && cells[row(u + width)].iter().all(|c| *c == id) {
                            width += 1;
                        }
                        for row_u in u..u + width {
                            cells[row(row_u)].fill(0);
                        }

                        let look = &self.looks[id as usize - 1];
                        let mut corner = IVec3::ZERO;
                        corner[axis] = across as i32;
                        corner[along_u] = u as i32;
                        corner[along_v] = v as i32;
                        let mesh_creator = if look.liquid {
                            &mut *liquid
                        } else {
                            &mut *solid
                        };
                        let size = Vec2::new(width as f32, length as f32);
                        mesh_creator.push_rectangle(face_index, corner, size, look);
                        if O::WATCHES {
                            observer.rect(&RectEvent::new(
                                chunk_pos,
                                face_index,
                                corner,
                                size,
                                look,
                                width * length,
                            ));
                        }
                        v += length;
                    }
                }
            }
        }
    }
}

/// How `chunk_faces` merges the faces of whole blocks: `On` in the game, `Off` to compare with
/// it, and the census's variants (`census.rs`), which also merge across the light of the
/// corners, across the look of the blocks, or both, to count what each keeps apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Merge {
    Off,
    On,
    IgnoreLight,
    /// Merges across the ambient occlusion of the faces lit by neither the sky nor a block.
    DarkAlike,
    IgnoreLook,
    GeometryOnly,
}

/// Why a face stays one square, the first reason in this order.
// read by the census only (`census.rs`)
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unmerged {
    /// The faces are not merged at all (`Merge::Off`).
    Off,
    /// It lies inside its block: a plant, a cross.
    Inset,
    /// Its block is turned, or a part facing up or down.
    Turned,
    /// Its block is being broken.
    Cracked,
    /// A side or the top of a liquid that is not level.
    SlopedLiquid,
    /// It sways.
    Sway,
    /// Its corners are not lit alike (smooth light, ambient occlusion).
    UnevenLight,
}

/// A face of a block `chunk_faces` draws, as a `FaceObserver` sees it.
// read by the census only (`census.rs`)
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct FaceEvent<'a> {
    /// The block, in the world.
    pub block: IVec3,
    /// The side of the block it lies on, `None` inside it.
    pub side: Option<IVec3>,
    pub block_id: BlockId,
    /// Its own, and its cracks' when drawn over it.
    pub triangles: usize,
    pub vertices: usize,
    /// `LIGHT` of each of its corners.
    pub lights: &'a [[u8; 4]],
    /// Drawn with the liquids.
    pub blended: bool,
    /// Why it stays one square, `None` when it goes to be merged (into a `RectEvent`).
    pub unmerged: Option<Unmerged>,
    /// Whether its corners all lie on its side.
    pub covers_side: bool,
}

/// A rectangle of merged faces `chunk_faces` draws.
// read by the census only (`census.rs`)
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct RectEvent {
    /// The side it faces.
    pub normal: IVec3,
    /// The box it spans, in the world: flat across `normal`.
    pub min: Vec3,
    pub max: Vec3,
    /// How many faces it merges.
    pub faces: usize,
    pub liquid: bool,
    /// `LIGHT` of its corners.
    pub light: [u8; 4],
}

impl RectEvent {
    fn new(
        chunk_pos: IVec3,
        face_index: usize,
        corner: IVec3,
        size: Vec2,
        look: &FaceLook,
        faces: usize,
    ) -> Self {
        let face = &CUBE.faces[face_index];
        let [_, along_u, along_v] = CUBE.axes[face_index];
        let origin = (chunk_pos * CHUNK_SIZE + corner).as_vec3();
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        // as `push_rectangle` places its corners
        for vertex in &face.vertices {
            let mut position = Vec3::from(*vertex);
            if position.y == 1. {
                position.y = look.height;
            }
            position[along_u] *= size.x;
            position[along_v] *= size.y;
            min = min.min(origin + position);
            max = max.max(origin + position);
        }
        Self {
            normal: face_normal(&face.direction).expect("a face of the cube"),
            min,
            max,
            faces,
            liquid: look.liquid,
            light: look.light,
        }
    }
}

/// What sees each face `chunk_faces` draws: nothing in the game (`()`, which `WATCHES` nothing,
/// so that no event is even made), the census of the terrain study in its tests.
pub(crate) trait FaceObserver {
    const WATCHES: bool = true;
    fn face(&mut self, _face: &FaceEvent) {}
    fn rect(&mut self, _rect: &RectEvent) {}
}

impl FaceObserver for () {
    const WATCHES: bool = false;
}

/// The meshes of one chunk, for the tests: the game draws them by group (`GroupMeshes`).
#[cfg(test)]
#[derive(Debug, Default, Clone)]
pub struct ChunkMeshResponse {
    pub solid_mesh: Option<Mesh>,
    /// The same faces packed, as the game draws those of a group (`build_packed`).
    pub solid_packed: Option<(Mesh, Aabb)>,
    /// The faces of the liquids, drawn apart with a blended material.
    pub liquid_mesh: Option<Mesh>,
}

/// How the faces are lit: by the light of the cells in front of them, from `volume`, which
/// holds those of the chunks meshed.
#[derive(Clone, Copy)]
pub(crate) struct Lighting<'a> {
    pub volume: &'a LightVolume,
    /// Whether each corner of a face takes the mean light of the four cells in front of it,
    /// darkened by the blocks next to them (ambient occlusion), as Minecraft's smooth lighting.
    /// Otherwise a face takes the light of the cell in front of it.
    pub smooth: bool,
    /// Whether the faces no light reaches, of neither the sky nor a block, merge across their
    /// ambient occlusion, as if lit alike: `chunk.wgsl` draws them at 3 % of the light the sky
    /// would give, where their shading does not show far away (`Shading::Dark`).
    pub merge_dark: bool,
}

/// The mesh of `chunk`: the faces of its blocks that are not hidden by a neighbouring block,
/// in this chunk or in the ones around it, each block drawn as `looks` says. Every
/// face is lit as under the open sky.
///
/// Neighbouring faces of whole blocks that look the same are merged into one rectangle (greedy
/// meshing), which keeps the meshes far smaller than one square per face.
#[cfg(test)]
pub(crate) fn generate_chunk_mesh(
    world_map: &ChunkMap,
    chunk: &Chunk,
    chunk_pos: &IVec3,
    looks: &BlockLooks,
) -> ChunkMeshResponse {
    let lighting = Lighting {
        volume: &LightVolume::open_sky(),
        smooth: true,
        merge_dark: false,
    };
    mesh_chunk(world_map, chunk, chunk_pos, looks, lighting, true)
}

/// `generate_chunk_mesh`, with the faces lit smoothly by the light of the chunk and of those
/// around it, where what is not loaded is air.
#[cfg(test)]
pub(crate) fn generate_lit_chunk_mesh(
    world_map: &ChunkMap,
    chunk: &Chunk,
    chunk_pos: &IVec3,
    looks: &BlockLooks,
) -> ChunkMeshResponse {
    let prior = &mut super::lighting::TerrainPrior::new(None);
    let volume = LightVolume::of_chunks(world_map, &[*chunk_pos], prior);
    let lighting = Lighting {
        volume: &volume,
        smooth: true,
        merge_dark: false,
    };
    mesh_chunk(world_map, chunk, chunk_pos, looks, lighting, true)
}

/// The faces of a chunk, solid and liquid, before they are drawn with those of its group, and
/// its blocks heard by a loop.
pub(crate) struct ChunkFaces(MeshCreator, MeshCreator, Vec<AmbientBlocks>);

/// The blocks of one kind heard by a loop (`BlockProps::ambience`) in a chunk: how many, and
/// their centre, in blocks of the world (the middle of their cells).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AmbientBlocks {
    pub chunk: IVec3,
    pub block: BlockId,
    pub count: u32,
    pub centre: Vec3,
}

/// The blocks heard by a loop of a chunk being meshed, by kind: how many, and the sum of their
/// local positions. A chunk rarely holds any, and then one or two kinds.
#[derive(Default)]
struct AmbientCount(Vec<(BlockId, u32, IVec3)>);

impl AmbientCount {
    #[inline]
    fn add(&mut self, block: BlockId, local: IVec3) {
        match self.0.iter_mut().find(|(id, _, _)| *id == block) {
            Some((_, count, sum)) => {
                *count += 1;
                *sum += local;
            }
            None => self.0.push((block, 1, local)),
        }
    }

    /// The blocks counted in the chunk at `chunk_pos`, by kind.
    fn of_chunk(self, chunk_pos: IVec3) -> Vec<AmbientBlocks> {
        let origin = (chunk_pos * CHUNK_SIZE).as_vec3();
        self.0
            .into_iter()
            .map(|(block, count, sum)| AmbientBlocks {
                chunk: chunk_pos,
                block,
                count,
                centre: origin + sum.as_vec3() / count as f32 + Vec3::splat(0.5),
            })
            .collect()
    }
}

/// The loaded chunks not shown yet: those of the groups whose mesh on display was made before
/// they arrived (`ChunkRender::meshed`). A chunk of another group meshed beside one of them
/// draws its solid faces against it, as against air: the faces it would hide may show before
/// it does, and a hole would open into the terrain until it shows (#185). Once it shows they
/// lie hidden behind it, until the chunk is meshed again.
pub(crate) type Unshown = std::collections::HashSet<IVec3>;

/// The faces of the chunk at `chunk_pos` that `generate_chunk_mesh` draws, lit by `lighting`,
/// `None` when it is not loaded, beside the chunks `unshown`.
pub(crate) fn chunk_faces_at(
    world_map: &ChunkMap,
    chunk_pos: IVec3,
    looks: &BlockLooks,
    lighting: Lighting,
    unshown: &Unshown,
) -> Option<ChunkFaces> {
    let chunk = world_map.chunk(chunk_pos)?;
    let (solid, liquid, ambient) = chunk_faces(
        world_map,
        chunk,
        &chunk_pos,
        looks,
        lighting,
        Merge::On,
        &mut (),
        WHOLE_CHUNK,
        unshown,
    );
    Some(ChunkFaces(solid, liquid, ambient.of_chunk(chunk_pos)))
}

/// The triangles and the vertices of the solid then the liquid faces of the chunk at
/// `chunk_pos`, as `chunk_faces_at` makes them but merged as `merge` says, each face shown to
/// `observer`: the census of the terrain study (`census.rs`). `None` when it is not loaded.
#[cfg(test)]
pub(super) fn observed_chunk_faces<O: FaceObserver>(
    world_map: &ChunkMap,
    chunk_pos: IVec3,
    looks: &BlockLooks,
    lighting: Lighting,
    merge: Merge,
    observer: &mut O,
) -> Option<[usize; 4]> {
    let chunk = world_map.chunk(chunk_pos)?;
    let (solid, liquid, _) = chunk_faces(
        world_map,
        chunk,
        &chunk_pos,
        looks,
        lighting,
        merge,
        observer,
        WHOLE_CHUNK,
        &Unshown::new(),
    );
    Some([
        solid.indices.len() / 3,
        solid.vertices.len(),
        liquid.indices.len() / 3,
        liquid.vertices.len(),
    ])
}

/// The meshes of a group of chunks: its solid faces, by bucket (`BUCKETS`), and its liquid
/// faces, kept on the CPU to be drawn with those of the groups around them (`liquid_mesh`).
#[derive(Debug, Default)]
pub(crate) struct GroupMeshes {
    /// Packed (`MeshCreator::build_packed`), with the box that bounds each.
    pub solid: [Option<(Mesh, Aabb)>; BUCKETS],
    pub liquid: Option<LiquidFaces>,
    /// The blocks heard by a loop of each of its chunks; none for a coarse group.
    pub ambient: Vec<AmbientBlocks>,
}

impl GroupMeshes {
    /// The vertices of the solid meshes.
    pub fn solid_vertices(&self) -> usize {
        self.solid
            .iter()
            .flatten()
            .map(|(mesh, _)| mesh.count_vertices())
            .sum()
    }

    /// The triangles of the solid meshes.
    pub fn solid_triangles(&self) -> usize {
        self.bucket_triangles().iter().map(|t| *t as usize).sum()
    }

    /// The triangles of the solid mesh of each bucket.
    pub fn bucket_triangles(&self) -> [u32; BUCKETS] {
        self.solid.each_ref().map(|mesh| {
            mesh.as_ref().map_or(0, |(mesh, _)| {
                mesh.indices().map_or(0, |indices| indices.len() as u32 / 3)
            })
        })
    }
}

/// The solid faces of a group are drawn in buckets, by the side they face: one mesh for each of
/// the six sides, one, `ANY_BUCKET`, for the faces that face no side or sway, and one,
/// `CUTOUT_BUCKET`, for the faces whose texture has holes. A bucket whose group lies wholly
/// behind its faces as the camera sees them has no face turned towards the camera, and is left
/// out of the camera's view (`turned_away`): about half the faces in view are seen from behind,
/// which the GPU would otherwise read and cull one by one.
pub(crate) const BUCKETS: usize = 8;

/// The bucket of the faces that face no side, or that sway: never left out.
pub(crate) const ANY_BUCKET: usize = 6;

/// The bucket of the faces whose texture has holes (leaves, plants, glass, cracks), never left
/// out. It alone is drawn with the material that cuts the holes, `GlobalMaterial::Blocks`: the
/// others are drawn with `GlobalMaterial::OpaqueBlocks`, whose shader can discard no fragment,
/// so that the GPU tests the depth of a fragment before it shades it and writes it at once,
/// and the faces hidden behind those drawn before are never shaded.
pub(crate) const CUTOUT_BUCKET: usize = 7;

/// The fewest triangles a bucket of a side has: those of a side with fewer go to `ANY_BUCKET`,
/// as each mesh drawn costs the CPU more than so few triangles cost the GPU. 1024 rather than
/// 256 on the rim at RD 64, the terrain culled on the CPU: 27 000 entities instead of 84 000,
/// up to 0.6 ms more of GPU but 1.2 to 1.8 ms less on the main thread, a frame 1.0 to 1.5 ms
/// shorter (0.4 ms longer in the one view of the rim, G64r).
const MIN_BUCKET_TRIANGLES: usize = 1024;

/// The material the faces of the bucket `bucket` are drawn with: only those of `CUTOUT_BUCKET`
/// have holes to cut.
pub(crate) fn bucket_material(bucket: usize) -> crate::world::GlobalMaterial {
    if bucket == CUTOUT_BUCKET {
        crate::world::GlobalMaterial::Blocks
    } else {
        crate::world::GlobalMaterial::OpaqueBlocks
    }
}

/// The side the faces of the bucket `bucket` face, for the six of the sides: +x, -x, +y, -y,
/// +z then -z.
pub(crate) fn bucket_side(bucket: usize) -> Option<(usize, bool)> {
    (bucket < ANY_BUCKET).then_some((bucket / 2, bucket.is_multiple_of(2)))
}

/// Whether the faces of the bucket `bucket` of the group `group` all turn their backs to an
/// eye in the group `eye`: the group lies wholly behind the planes of its faces, on the side
/// they face from. Its faces lie within the group (`MeshCreator::into_buckets`).
pub(crate) fn turned_away(bucket: usize, group: IVec3, eye: IVec3) -> bool {
    match bucket_side(bucket) {
        Some((axis, true)) => group[axis] > eye[axis],
        Some((axis, false)) => group[axis] < eye[axis],
        None => false,
    }
}

/// The liquid faces of a group of chunks, placed from its origin. A liquid is blended, drawn
/// sorted, one draw for each mesh, which costs the CPU of the render far more than the opaque
/// meshes drawn many at once: they are drawn by a mesh for many groups (`liquid_mesh`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LiquidFaces(MeshCreator);

impl LiquidFaces {
    pub fn triangles(&self) -> usize {
        self.0.indices.len() / 3
    }

    pub fn vertices(&self) -> usize {
        self.0.vertices.len()
    }

    /// No face, for the tests of the bookkeeping.
    #[cfg(test)]
    pub fn none() -> Self {
        LiquidFaces(MeshCreator::default())
    }

    /// One square, of a block, lying flat: for the tests, and to make the pipelines of the
    /// liquids in the menus (`warm_up`).
    pub fn square() -> Self {
        LiquidFaces(MeshCreator::square())
    }
}

impl MeshCreator {
    /// One square face, of a block, lying flat.
    fn square() -> Self {
        MeshCreator {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
            indices: vec![0, 1, 2, 0, 2, 3],
            normals: vec![[0, 127, 0, 0]; 4],
            uvs: vec![[0.; 2]; 4],
            tiles: vec![[0; 2]; 4],
            lights: vec![[255; 4]; 4],
        }
    }
}

/// A square face of a block lying flat, packed as the solid faces of the groups are
/// (`build_packed`), with its box: to make the pipelines of the terrain in the menus
/// (`warm_up`).
pub(crate) fn packed_square() -> Option<(Mesh, Aabb)> {
    MeshCreator::square().build_packed()
}

/// The mesh of the liquid faces of each of `parts`, moved by its offset. `None` for no face.
pub(crate) fn liquid_mesh<'a>(
    parts: impl IntoIterator<Item = (&'a LiquidFaces, Vec3)>,
) -> Option<Mesh> {
    let parts: Vec<_> = parts.into_iter().collect();
    let mut liquid = MeshCreator::default();
    liquid.reserve(parts.iter().map(|(faces, _)| &faces.0));
    for (faces, offset) in parts {
        liquid.append_copy(&faces.0, offset);
    }
    liquid.build()
}

/// The meshes of the faces of `chunks`, each made by `chunk_faces_at` for the chunk at its
/// position, drawn as one: a vertex is placed from the block `origin`.
pub(crate) fn group_mesh(
    chunks: impl IntoIterator<Item = (IVec3, ChunkFaces)>,
    origin: IVec3,
    looks: &BlockLooks,
) -> GroupMeshes {
    let (solid, liquid, ambient) = group_faces(chunks, origin);
    GroupMeshes {
        solid: solid
            .into_buckets(GROUP_SIZE, *PERF_BUCKET_MIN, looks)
            .map(MeshCreator::build_packed),
        liquid: (!liquid.vertices.is_empty()).then_some(LiquidFaces(liquid)),
        ambient,
    }
}

/// The meshes of a group drawn from its coarse cells `coarse` (`lod::coarse_group`), each
/// `k` blocks wide: its faces as `group_mesh` makes them, the coarse cells lit flat, then placed
/// `k` times larger. The texture of a face repeats on each coarse cell.
pub(crate) fn coarse_group_mesh(coarse: &CoarseGroup, k: i32, looks: &BlockLooks) -> GroupMeshes {
    let lighting = Lighting {
        volume: &coarse.light,
        smooth: false,
        merge_dark: false,
    };
    let Some(chunk) = coarse.map.chunk(coarse.chunk) else {
        return GroupMeshes::default();
    };
    let (mut solid, mut liquid, _) = chunk_faces(
        &coarse.map,
        chunk,
        &coarse.chunk,
        looks,
        lighting,
        Merge::On,
        &mut (),
        coarse.region,
        &Unshown::new(),
    );
    let offset = coarse.offset.as_vec3();
    for vertex in solid.vertices.iter_mut().chain(liquid.vertices.iter_mut()) {
        *vertex = (Vec3::from(*vertex) * k as f32 + offset).into();
    }
    GroupMeshes {
        solid: solid
            .into_buckets(GROUP_SIZE, *PERF_BUCKET_MIN, looks)
            .map(MeshCreator::build_packed),
        liquid: (!liquid.vertices.is_empty()).then_some(LiquidFaces(liquid)),
        ambient: Vec::new(),
    }
}

/// Whether `block` is falling water, drawn streaking down and heard as a waterfall.
fn is_falling_water(block: &BlockData) -> bool {
    block.id == WATER.block && block.level == FALLING_LEVEL
}

/// How many blocks wide a group is.
const GROUP_SIZE: f32 = (GROUP_WIDTH * CHUNK_SIZE) as f32;

/// The solid and the liquid faces of `chunks`, placed from the block `origin` (`group_mesh`),
/// and their blocks heard by a loop.
fn group_faces(
    chunks: impl IntoIterator<Item = (IVec3, ChunkFaces)>,
    origin: IVec3,
) -> (MeshCreator, MeshCreator, Vec<AmbientBlocks>) {
    let chunks: Vec<_> = chunks.into_iter().collect();
    let mut solid = MeshCreator::default();
    let mut liquid = MeshCreator::default();
    // At once, rather than growing chunk after chunk
    solid.reserve(chunks.iter().map(|(_, ChunkFaces(faces, _, _))| faces));
    liquid.reserve(chunks.iter().map(|(_, ChunkFaces(_, faces, _))| faces));
    let mut ambient = Vec::new();
    for (chunk_pos, ChunkFaces(chunk_solid, chunk_liquid, chunk_ambient)) in chunks {
        let offset = (chunk_pos * CHUNK_SIZE - origin).as_vec3();
        solid.append(chunk_solid, offset);
        liquid.append(chunk_liquid, offset);
        ambient.extend(chunk_ambient);
    }
    (solid, liquid, ambient)
}

/// `generate_chunk_mesh`, lit by `lighting`, with the faces merged or not.
#[cfg(test)]
fn mesh_chunk(
    world_map: &ChunkMap,
    chunk: &Chunk,
    chunk_pos: &IVec3,
    looks: &BlockLooks,
    lighting: Lighting,
    merge: bool,
) -> ChunkMeshResponse {
    let start = web_time::Instant::now();
    let merge = if merge { Merge::On } else { Merge::Off };
    let (solid, liquid, _) = chunk_faces(
        world_map,
        chunk,
        chunk_pos,
        looks,
        lighting,
        merge,
        &mut (),
        WHOLE_CHUNK,
        &Unshown::new(),
    );
    let response = ChunkMeshResponse {
        solid_packed: solid.clone().build_packed(),
        solid_mesh: solid.build(),
        liquid_mesh: liquid.build(),
    };
    trace!("Render time : {:?}", start.elapsed());
    response
}

/// Every block of a chunk, as a region of it (`chunk_faces`): from the first local position to
/// past the last.
const WHOLE_CHUNK: (IVec3, IVec3) = (IVec3::ZERO, IVec3::splat(CHUNK_SIZE));

/// The solid and the liquid faces of the blocks of `chunk` in `region` (local, from the first to
/// past the last) that `mesh_chunk` draws, lit by `lighting`, merged as `merge` says, each shown
/// to `observer` (`()` in the game), and its blocks heard by a loop, hidden or not.
#[allow(clippy::too_many_arguments)]
fn chunk_faces<O: FaceObserver>(
    world_map: &ChunkMap,
    chunk: &Chunk,
    chunk_pos: &IVec3,
    looks: &BlockLooks,
    lighting: Lighting,
    merge: Merge,
    observer: &mut O,
    (first, end): (IVec3, IVec3),
    unshown: &Unshown,
) -> (MeshCreator, MeshCreator, AmbientCount) {
    // The game's own merge, with the dark faces merged as the lighting says
    let merge = match merge {
        Merge::On if lighting.merge_dark => Merge::DarkAlike,
        merge => merge,
    };
    // The buffers of the chunk meshed last on this thread; new ones if it panicked
    let mut scratch = SCRATCH.take().unwrap_or_default();
    let Scratch {
        cells,
        lowered_shapes,
        layers,
        lights,
    } = &mut *scratch;
    let blocks = Neighbourhood::new(world_map, chunk, *chunk_pos, unshown, std::mem::take(cells));
    lowered_shapes.clear();
    layers.clear();
    let mut solid = MeshCreator::default();
    let mut liquid = MeshCreator::default();
    let mut ambient = AmbientCount::default();
    // Read once a liquid of the chunk is drawn
    let mut around: Option<AroundLiquid> = None;

    for local_block_pos in chunk_positions() {
        if local_block_pos.cmplt(first).any() || local_block_pos.cmpge(end).any() {
            continue;
        }
        let index = Neighbourhood::index(local_block_pos);
        let Some(kind) = blocks.cells[index] else {
            continue;
        };
        // A chest drawn open as a model of its own (`chest_lids`)
        if !world_map.open_lids.is_empty()
            && world_map
                .open_lids
                .contains(&to_global_pos(chunk_pos, &local_block_pos))
        {
            continue;
        }
        // a liquid is heard where it falls only
        if looks.is_ambient(kind.0)
            && (kind.1 != BlockTransparency::Liquid
                || chunk.get(local_block_pos).is_some_and(is_falling_water))
        {
            ambient.add(kind.0, local_block_pos);
        }
        // A plant of the sea is seen through the water around it
        if !kind.0.is_submerged() && is_block_surrounded(&blocks, index, kind) {
            continue;
        }
        let Some(block) = chunk.get(local_block_pos) else {
            continue;
        };
        let visibility = kind.1;

        let origin = local_block_pos.as_vec3();
        // How much a liquid is seen through is the alpha of its texture. Lava is not seen
        // through, and the material of the liquids draws the waves and the mirror of water:
        // it goes with the solid faces, sloping as water
        let blended = visibility == BlockTransparency::Liquid && block.id != BlockId::Lava;
        // The cracks of a block being broken (stages 0 to 9), an overlay of the blocks
        // (`ChunkMap::cracks`), are drawn over each of its faces. A custom texture folder may
        // lack the texture: no cracks then.
        let progress = if world_map.cracks().is_empty() {
            0
        } else {
            world_map
                .cracks()
                .progress(to_global_pos(chunk_pos, &local_block_pos))
        };
        let cracks = (progress > 0)
            .then(|| looks.cracks[shared::world::breaking_level(block.id, progress) as usize])
            .flatten();

        let look = looks.of(block);
        // The water around a plant of the sea is under more water: whole
        let corners = (visibility == BlockTransparency::Liquid && !block.id.is_submerged())
            .then(|| {
                let around = around.get_or_insert_with(|| AroundLiquid::new(world_map, *chunk_pos));
                corner_heights_by(
                    |pos| around.cell(pos),
                    to_global_pos(chunk_pos, &local_block_pos),
                )
            })
            .flatten();
        // Most of the surface of a liquid is level: its blocks share a few shapes
        let shape = match corners {
            Some(corners) => &*lowered_shapes
                .entry((block.id, is_falling_water(block), corners.map(f32::to_bits)))
                .or_insert_with(|| look.shape.clone().with_top_corners(corners)),
            None => &look.shape,
        };
        // A face that is not drawn the same everywhere stays one square, as do the faces of
        // the shapes that are not whole blocks
        let turned = block.direction != BlockDirection::Front;
        // a part facing up or down shows other textures on its sides than the others of its id
        let vertical = faces_up_or_down(block);
        let mergeable = merge != Merge::Off && !turned && !vertical && cracks.is_none();
        let block_pos = to_global_pos(chunk_pos, &local_block_pos);
        // Where the top of the block is when it is level, `None` on a sloping liquid
        let level_top = match corners {
            Some(corners) => corners
                .iter()
                .all(|c| *c == corners[0])
                .then_some(corners[0]),
            None => Some(1.),
        };
        let faces = shape.faces.iter().zip(&look.tiles).zip(&look.overlays);
        for (face_index, ((face, tile), overlay)) in faces.enumerate() {
            let Some(tile) = *tile else {
                continue;
            };
            // The plant of a cell of water is drawn with the blocks, its water with the liquids
            let blended =
                blended && (!block.id.is_submerged() || VoxelShape::is_water_face(block.id, face));
            let mesh_creator = if blended { &mut liquid } else { &mut solid };
            // An arm of a fence only reaches to what it connects to. The arms are drawn turned
            // with the block, as a pane of a building turned by the generation: the side the
            // arm reaches to is turned likewise
            if let Some(step) = VoxelShape::arm_side(block.id, face_index) {
                let step = turn(step, &block.direction);
                let reaches = if block.id == BlockId::CopperWire {
                    shared::world::signal::wire_reaches(world_map, block_pos, step)
                } else if block.id == BlockId::PowerCable {
                    shared::world::power::cable_reaches(world_map, block_pos, step)
                } else {
                    let next = world_map.get_block(block_pos + step);
                    next.is_some_and(|next| block.id.connects_to(next.id))
                };
                if !reaches {
                    continue;
                }
            }
            // A side of a turned block lies on the side it is turned to
            let side = face_normal(&face.direction).map(|normal| turn(normal, &block.direction));
            if !should_render_face(&blocks, local_block_pos, side, &visibility) {
                continue;
            }
            if covered_by_portal(world_map, chunk_pos, local_block_pos, side) {
                continue;
            }
            lighting.light_face(face, block_pos, side, turned, lights);
            // A swaying face moves at each of its corners: it cannot stretch over several
            let lit_alike = face.sway == Sway::None
                && (matches!(merge, Merge::IgnoreLight | Merge::GeometryOnly)
                    || lights.iter().all(|l| *l == lights[0])
                    || merge == Merge::DarkAlike && lights.iter().all(|l| is_dark(*l)));
            let (merges, face_height) = match face.direction {
                FaceDirection::Inset => (false, 1.),
                FaceDirection::Top => (mergeable && level_top.is_some(), level_top.unwrap_or(1.)),
                FaceDirection::Bottom => (mergeable, 1.),
                // Below the surface of a liquid, a side is shorter than a block
                _ => (mergeable && level_top == Some(1.), 1.),
            };
            if O::WATCHES {
                let level = match face.direction {
                    FaceDirection::Top => level_top.is_some(),
                    FaceDirection::Bottom | FaceDirection::Inset => true,
                    _ => level_top == Some(1.),
                };
                let unmerged = if matches!(face.direction, FaceDirection::Inset) {
                    Some(Unmerged::Inset)
                } else if merge == Merge::Off {
                    Some(Unmerged::Off)
                } else if turned || vertical {
                    Some(Unmerged::Turned)
                } else if cracks.is_some() {
                    Some(Unmerged::Cracked)
                } else if !level {
                    Some(Unmerged::SlopedLiquid)
                } else if face.sway != Sway::None {
                    Some(Unmerged::Sway)
                } else if !lit_alike {
                    Some(Unmerged::UnevenLight)
                } else {
                    None
                };
                let copies = 1 + cracks.is_some() as usize;
                observer.face(&FaceEvent {
                    block: block_pos,
                    side,
                    block_id: block.id,
                    triangles: face.indices.len() / 3 * copies,
                    vertices: face.vertices.len() * copies,
                    lights,
                    blended,
                    unmerged,
                    covers_side: side.is_some_and(|normal| {
                        face.vertices.iter().all(|vertex| on_side(vertex, normal))
                    }),
                });
            }
            // The face of the cube it is: the faces of a shape need not come in its order
            if let Some(cube_face) = cube_face(&face.direction).filter(|_| merges && lit_alike) {
                let look = FaceLook {
                    tile,
                    colouring: Colouring::of(face, *overlay),
                    liquid: blended,
                    height: face_height,
                    light: lights[0],
                };
                layers.add(cube_face, local_block_pos, block.id, look, merge);
                continue;
            }
            mesh_creator.push_face(face, tile, *overlay, origin, &block.direction, lights);
            if let Some(cracks) = cracks {
                mesh_creator.push_face(face, cracks, None, origin, &block.direction, lights);
            }
        }
    }

    layers.merge_into(&mut solid, &mut liquid, *chunk_pos, observer);
    *cells = blocks.cells;
    SCRATCH.set(Some(scratch));
    (solid, liquid, ambient)
}

/// The buffers `chunk_faces` needs for a chunk but does not return, kept for the next chunk
/// meshed on the same thread rather than allocated anew: the meshing threads mesh chunk after
/// chunk. Taken out while a chunk is meshed, so that a panic leaves none half-filled behind.
struct Scratch {
    /// Of the `Neighbourhood`.
    cells: Vec<Option<Kind>>,
    /// The shapes of the liquids whose top is lowered, by block, falling, and the heights of
    /// their corners: most of the surface of a liquid is level, and its blocks share a few.
    lowered_shapes: bevy::platform::collections::HashMap<(BlockId, bool, [u32; 4]), VoxelShape>,
    layers: FaceLayers,
    /// Of the face being lit.
    lights: Vec<[u8; 4]>,
}

impl Default for Scratch {
    fn default() -> Self {
        Self {
            cells: Vec::new(),
            lowered_shapes: default(),
            layers: FaceLayers::new(),
            lights: Vec::new(),
        }
    }
}

thread_local! {
    static SCRATCH: std::cell::Cell<Option<Box<Scratch>>> = const { std::cell::Cell::new(None) };
}

/// The chunks the surface of a liquid of a chunk reads (`corner_heights_by`): those beside it
/// and across its vertical edges, at its level and the level above, looked up in the map once
/// for the chunk rather than for each cell of each liquid block.
struct AroundLiquid<'a> {
    /// By x, y then z from the chunk at `origin` / `CHUNK_SIZE` + (-1, 0, -1).
    chunks: [Option<&'a Chunk>; 18],
    /// The first block of the chunk meshed, in the world.
    origin: IVec3,
}

impl<'a> AroundLiquid<'a> {
    fn new(world_map: &'a ChunkMap, chunk_pos: IVec3) -> Self {
        Self {
            chunks: std::array::from_fn(|index| {
                let offset = IVec3::new(
                    index as i32 / 6 - 1,
                    index as i32 / 3 % 2,
                    index as i32 % 3 - 1,
                );
                world_map.chunk(chunk_pos + offset)
            }),
            origin: chunk_pos * CHUNK_SIZE,
        }
    }

    /// The cell at `pos` in the world, as `corner_heights_by` reads it: `None` in a chunk not
    /// loaded, else its block, `None` for air.
    fn cell(&self, pos: IVec3) -> Option<Option<&'a BlockData>> {
        let local = pos - self.origin;
        // By axis: `IVec3::div_euclid` is not always inlined, and this runs for each cell
        let chunk = IVec3::new(
            local.x.div_euclid(CHUNK_SIZE),
            local.y.div_euclid(CHUNK_SIZE),
            local.z.div_euclid(CHUNK_SIZE),
        );
        let local = local - chunk * CHUNK_SIZE;
        debug_assert!(
            chunk.x.abs() <= 1 && (0..=1).contains(&chunk.y) && chunk.z.abs() <= 1,
            "{pos} is out of the chunks read around a liquid"
        );
        let index = ((chunk.x + 1) * 6 + chunk.y * 3 + chunk.z + 1) as usize;
        self.chunks[index].map(|chunk| chunk.get(local))
    }
}

/// The four corners of a square split in two triangles by `indices`, in the order they go
/// round, from the first corner of the first triangle: the first and the third are those it is
/// split across. `None` for another shape.
fn square_corners(indices: &[u32]) -> Option<[usize; 4]> {
    let [a, b, c, d, e, f] = *indices else {
        return None;
    };
    // The second triangle shares the side from c to a, and brings the fourth corner
    let second = [d, e, f];
    let fourth = second.into_iter().find(|i| ![a, b, c].contains(i))?;
    let at = second.iter().position(|i| *i == fourth)?;
    (second[(at + 1) % 3] == a && second[(at + 2) % 3] == c)
        .then_some([a, b, c, fourth].map(|i| i as usize))
}

/// `LIGHT` of a corner of no light, of the sky nor of a block, in no corner.
const DARK: [u8; 4] = [0, 0, 255, 255];

/// Whether `LIGHT` `light` has no light of the sky nor of a block.
fn is_dark(light: [u8; 4]) -> bool {
    light[0] == 0 && light[1] == 0
}

/// How bright a corner looks, to split a square across the corners most alike.
fn shade(light: [u8; 4]) -> u32 {
    let [sky, block, occlusion, _] = light.map(u32::from);
    occlusion * 2 + sky.max(block)
}

/// `LIGHT` of `light`, the sums of the light of the sky and of the blocks of `count` cells, in
/// a corner of ambient occlusion `occlusion`.
fn light_bytes(light: [u32; 2], count: u32, occlusion: u8) -> [u8; 4] {
    let full = count * u32::from(MAX_LIGHT);
    let [sky, block] = light.map(|sum| ((sum * 255 + full / 2) / full) as u8);
    [sky, block, occlusion * 85, u8::MAX]
}

/// `step`, a step from a block turned to the front, turned to `direction` with the block.
fn turn(step: IVec3, direction: &BlockDirection) -> IVec3 {
    let [x, z] = direction.turn([step.x as f32, step.z as f32]);
    IVec3::new(x as i32, step.y, z as i32)
}

/// The face of `CUBE` that a face lying on the side `direction` of its block covers, in the
/// order of `VoxelShape::full_cube`: `None` for a face inside the block.
fn cube_face(direction: &FaceDirection) -> Option<usize> {
    Some(match direction {
        FaceDirection::Top => 0,
        FaceDirection::Bottom => 1,
        FaceDirection::Front => 2,
        FaceDirection::Back => 3,
        FaceDirection::Left => 4,
        FaceDirection::Right => 5,
        FaceDirection::Inset => return None,
    })
}

/// The side of a block a face of it lies on, `None` for a face inside it.
fn face_normal(direction: &FaceDirection) -> Option<IVec3> {
    Some(match direction {
        FaceDirection::Top => IVec3::Y,
        FaceDirection::Bottom => IVec3::NEG_Y,
        FaceDirection::Front => IVec3::NEG_Z,
        FaceDirection::Back => IVec3::Z,
        FaceDirection::Left => IVec3::NEG_X,
        FaceDirection::Right => IVec3::X,
        FaceDirection::Inset => return None,
    })
}

impl Lighting<'_> {
    /// Writes into `lights` the `LIGHT` of each vertex of `face`, of the block at `block` in the
    /// world, which is `turned` away from the front, the face lying on the side `side` of the
    /// block once turned (`None` inside it). A face that covers a side of the block is lit by
    /// the cells in front of it; one inside the block, sunk under a liquid or of a turned
    /// block, as a whole by the brightest of its own cell and the one it looks to.
    fn light_face(
        &self,
        face: &Face,
        block: IVec3,
        side: Option<IVec3>,
        turned: bool,
        lights: &mut Vec<[u8; 4]>,
    ) {
        lights.clear();
        let covers_side = side.filter(|normal| {
            !turned && face.vertices.iter().all(|vertex| on_side(vertex, *normal))
        });
        match covers_side {
            Some(normal) if self.smooth => {
                let front = self.front_cells(block + normal, normal);
                lights.extend(
                    face.vertices
                        .iter()
                        .map(|vertex| corner(&front, normal, vertex)),
                );
            }
            Some(normal) => lights.resize(face.vertices.len(), self.brightest(&[block + normal])),
            None => {
                let ahead = block + side.unwrap_or_default();
                lights.resize(face.vertices.len(), self.brightest(&[block, ahead]));
            }
        }
    }

    /// `LIGHT` of the brightest of `cells` that let light through, in no corner.
    fn brightest(&self, cells: &[IVec3]) -> [u8; 4] {
        let mut light = [0, 0];
        for cell in cells {
            if !self.volume.is_opaque(*cell) {
                let lit = self.volume.light(*cell);
                light = [light[0].max(lit.sky), light[1].max(lit.block)];
            }
        }
        light_bytes(light.map(u32::from), 1, 3)
    }

    /// The cells of the plane of the cell `front` across `normal`, the face of a block looks to:
    /// by step along the two other axes, in their order after the axis of `normal`, from -1.
    fn front_cells(&self, front: IVec3, normal: IVec3) -> FrontCells {
        let across = normal.abs().max_position();
        let (axis_a, axis_b) = ((across + 1) % 3, (across + 2) % 3);
        std::array::from_fn(|a| {
            std::array::from_fn(|b| {
                let mut cell = front;
                cell[axis_a] += a as i32 - 1;
                cell[axis_b] += b as i32 - 1;
                self.volume.cell(cell)
            })
        })
    }
}

/// The light of the cells of a plane in front of a face, and whether each is opaque, as
/// `Lighting::front_cells` reads them.
type FrontCells = [[(Light, bool); 3]; 3];

/// `LIGHT` of the corner `vertex` of a face that looks along `normal` to the cells `front`:
/// the mean light of the four cells around the corner in front of the face, but for those no
/// light goes through, which shade it instead (ambient occlusion). With both cells along the
/// sides blocked, the one across the corner is hidden.
fn corner(front: &FrontCells, normal: IVec3, vertex: &[f32; 3]) -> [u8; 4] {
    let across = normal.abs().max_position();
    let toward = |axis: usize| if vertex[axis] > 0.5 { 2 } else { 0 };
    let (a, b) = (toward((across + 1) % 3), toward((across + 2) % 3));
    let side_a = front[a][1].1;
    let side_b = front[1][b].1;
    let diagonal = (side_a && side_b) || front[a][b].1;
    let occlusion = if side_a && side_b {
        0
    } else {
        3 - side_a as u8 - side_b as u8 - diagonal as u8
    };
    let mut light = [0, 0];
    let mut count = 0;
    for (lit, blocked) in [
        (front[1][1].0, false),
        (front[a][1].0, side_a),
        (front[1][b].0, side_b),
        (front[a][b].0, diagonal),
    ] {
        if !blocked {
            light[0] += u32::from(lit.sky);
            light[1] += u32::from(lit.block);
            count += 1;
        }
    }
    light_bytes(light, count, occlusion)
}

/// Whether `vertex`, in the unit cube of a block, is a corner of the side `normal` looks to.
fn on_side(vertex: &[f32; 3], normal: IVec3) -> bool {
    (0..3).all(|axis| match normal[axis] {
        1 => vertex[axis] == 1.,
        -1 => vertex[axis] == 0.,
        _ => vertex[axis] == 0. || vertex[axis] == 1.,
    })
}

/// The local positions of a chunk, in the order of their indices in the chunk.
fn chunk_positions() -> impl Iterator<Item = IVec3> {
    (0..CHUNK_SIZE).flat_map(|x| {
        (0..CHUNK_SIZE).flat_map(move |y| (0..CHUNK_SIZE).map(move |z| IVec3::new(x, y, z)))
    })
}

/// Whether every face of the block of `kind` at the index `index` of `blocks` is hidden by the
/// block next to it.
fn is_block_surrounded(
    blocks: &Neighbourhood,
    index: usize,
    (block_id, block_visibility): Kind,
) -> bool {
    for stride in STRIDES {
        for neighbour in [index - stride, index + stride] {
            let hides = match blocks.cells[neighbour] {
                Some((_, BlockTransparency::Solid)) => true,
                Some((_, BlockTransparency::Decoration)) | None => false,
                Some((_, BlockTransparency::Liquid)) => {
                    block_visibility == BlockTransparency::Liquid
                }
                Some((id, BlockTransparency::Transparent)) => block_id == id,
            };
            if !hides {
                return false;
            }
        }
    }
    true
}

/// `v`, a point of a shape in its cell, turned to `direction` about the vertical axis through
/// the centre of the cell: `Right` turns the front of the shape, toward -Z, toward +X.
pub fn rotate_vertices(v: &[f32; 3], direction: &BlockDirection) -> [f32; 3] {
    let [x, z] = direction.turn([v[0] - 0.5, v[2] - 0.5]);
    [x + 0.5, v[1], z + 0.5]
}

/// Whether a portal lies on the side `side` of the block at `local_block_pos`, which a face
/// of it lies on once turned (`None` inside it): the portal shows there, from the box it draws
/// behind the face.
fn covered_by_portal(
    world_map: &ChunkMap,
    chunk_pos: &IVec3,
    local_block_pos: IVec3,
    side: Option<IVec3>,
) -> bool {
    use shared::world::FaceDirection as Side;

    let side = match side {
        Some(IVec3::NEG_Z) => Side::MinusZ,
        Some(IVec3::Z) => Side::PlusZ,
        Some(IVec3::NEG_X) => Side::MinusX,
        Some(IVec3::X) => Side::PlusX,
        Some(IVec3::Y) => Side::PlusY,
        Some(IVec3::NEG_Y) => Side::MinusY,
        _ => return false,
    };
    !world_map.portals().is_empty()
        && world_map
            .portals()
            .covers(to_global_pos(chunk_pos, &local_block_pos), side)
}

/// Whether the face of a block lying on its side `side` (`None` inside it) is seen: a
/// neighbouring block there may hide it.
fn should_render_face(
    blocks: &Neighbourhood,
    local_block_pos: IVec3,
    side: Option<IVec3>,
    block_visibility: &BlockTransparency,
) -> bool {
    let Some(offset) = side else {
        return true;
    };
    // Against a chunk not shown yet, a solid face is drawn: hidden by the chunk once it shows,
    // never a hole through which the inside of the terrain is seen while it does not (#185).
    // Only a solid one: any other would lie on a face of the chunk, or inside its liquid.
    if *block_visibility == BlockTransparency::Solid && blocks.is_unshown(local_block_pos + offset)
    {
        return true;
    }

    if let Some((_, vis)) = blocks.get(local_block_pos + offset) {
        match vis {
            BlockTransparency::Solid => false,
            BlockTransparency::Decoration => true,
            BlockTransparency::Transparent | BlockTransparency::Liquid => *block_visibility != vis,
        }
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::VINE_GAP;

    /// A chunk loaded beside another group but not shown yet is drawn against as air by the
    /// solid faces, which would otherwise leave a hole into the terrain until it shows (#185);
    /// the faces of the blocks that are not solid stay hidden against it, nor does a chunk of
    /// the same group, meshed with it, count.
    #[test]
    fn the_solid_faces_against_a_chunk_not_shown_yet_are_drawn() {
        let looks = BlockLooks::new(&HashMap::from([("_Default".to_string(), 0)]));
        let lighting = Lighting {
            volume: &LightVolume::open_sky(),
            smooth: false,
            merge_dark: false,
        };
        let filled = |id| Chunk::filled(BlockData::new(id, BlockDirection::Front));
        // the group of the origin, the chunk west of it in another, the one east in the same
        let (west, east) = (IVec3::NEG_X, IVec3::X);
        assert_ne!(group_of(west), group_of(IVec3::ZERO));
        assert_eq!(group_of(east), group_of(IVec3::ZERO));
        let vertices = |id, unshown: &[IVec3]| {
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, filled(id));
            for neighbour in [west, east] {
                world.insert_chunk(neighbour, filled(BlockId::Stone));
            }
            let unshown = unshown.iter().copied().collect();
            let ChunkFaces(solid, liquid, _) =
                chunk_faces_at(&world, IVec3::ZERO, &looks, lighting, &unshown).unwrap();
            solid.vertices.len() + liquid.vertices.len()
        };
        let shown = vertices(BlockId::Stone, &[]);
        assert_eq!(shown, vertices(BlockId::Stone, &[east]), "the same group");
        // the west side, in a few merged rectangles
        assert!(vertices(BlockId::Stone, &[west]) > shown);
        assert_eq!(
            vertices(BlockId::Glass, &[west]),
            vertices(BlockId::Glass, &[])
        );
    }

    #[test]
    fn a_mesh_has_16_bit_indices_while_they_reach_every_vertex_of_it() {
        let built = |vertices: usize| {
            MeshCreator {
                vertices: vec![[0.; 3]; vertices],
                indices: vec![0, 1, vertices as u32 - 1],
                normals: vec![[0; 4]; vertices],
                uvs: vec![[0.; 2]; vertices],
                tiles: vec![[0; 2]; vertices],
                lights: vec![[0; 4]; vertices],
            }
            .build()
            .unwrap()
        };
        let small = built(1 << 16);
        let Some(Indices::U16(indices)) = small.indices() else {
            panic!("16-bit indices");
        };
        assert_eq!(indices, &[0, 1, u16::MAX]);
        let large = built((1 << 16) + 1);
        let Some(Indices::U32(indices)) = large.indices() else {
            panic!("32-bit indices");
        };
        assert_eq!(indices, &[0, 1, 1 << 16]);
    }

    /// The blocks heard by a loop are counted by kind with their centre, those hidden among
    /// others too, a liquid where it falls only, and a chunk without any has none.
    #[test]
    fn a_chunk_counts_its_blocks_heard_by_a_loop_and_their_centre() {
        let tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .zip(0..)
            .collect();
        let mut looks = BlockLooks::new(&tiles);
        // the content of the process gives no block an ambience: the glass and the ice stand in
        looks.ambient[BlockId::Glass.index()] = true;
        looks.ambient[BlockId::Ice.index()] = true;
        looks.ambient[BlockId::Water.index()] = true;
        let mut chunk = Chunk::new();
        // falling water over a source: the falling one alone is heard
        chunk.set(IVec3::new(14, 3, 14), WATER.at(FALLING_LEVEL));
        chunk.set(IVec3::new(14, 2, 14), WATER.at(0));
        // a cube of 3 by 3 by 3 glass, its middle hidden, and one ice among stone
        for x in 2..5 {
            for y in 6..9 {
                for z in 10..13 {
                    chunk.set(
                        IVec3::new(x, y, z),
                        BlockData::new(BlockId::Glass, BlockDirection::Front),
                    );
                }
            }
        }
        chunk.set(
            IVec3::new(9, 9, 9),
            BlockData::new(BlockId::Ice, BlockDirection::Front),
        );
        chunk.set(
            IVec3::new(9, 10, 9),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let chunk_pos = IVec3::new(1, -2, 0);
        let mut world = ChunkMap::default();
        world.insert_chunk(chunk_pos, chunk);
        world.insert_chunk(IVec3::ZERO, Chunk::new());
        let lighting = Lighting {
            volume: &LightVolume::open_sky(),
            smooth: false,
            merge_dark: false,
        };
        let ChunkFaces(_, _, mut ambient) =
            chunk_faces_at(&world, chunk_pos, &looks, lighting, &Unshown::new()).unwrap();
        ambient.sort_by_key(|blocks| blocks.block.index());
        let origin = (chunk_pos * CHUNK_SIZE).as_vec3();
        let mut expected = vec![
            AmbientBlocks {
                chunk: chunk_pos,
                block: BlockId::Glass,
                count: 27,
                centre: origin + Vec3::new(3.5, 7.5, 11.5),
            },
            AmbientBlocks {
                chunk: chunk_pos,
                block: BlockId::Ice,
                count: 1,
                centre: origin + Vec3::splat(9.5),
            },
            AmbientBlocks {
                chunk: chunk_pos,
                block: BlockId::Water,
                count: 1,
                centre: origin + Vec3::new(14.5, 3.5, 14.5),
            },
        ];
        expected.sort_by_key(|blocks| blocks.block.index());
        assert_eq!(ambient, expected);
        let ChunkFaces(_, _, none) =
            chunk_faces_at(&world, IVec3::ZERO, &looks, lighting, &Unshown::new()).unwrap();
        assert!(none.is_empty());
        // and a group's meshes carry those of its chunks
        let group = group_mesh(
            [(
                chunk_pos,
                chunk_faces_at(&world, chunk_pos, &looks, lighting, &Unshown::new()).unwrap(),
            )],
            chunk_pos * CHUNK_SIZE,
            &looks,
        );
        assert_eq!(group.ambient.len(), 3);
    }

    /// Falling water has a look of its own, its faces of the colour `chunk.wgsl` streaks down;
    /// the rest of the water has the water's.
    #[test]
    fn falling_water_is_coloured_to_be_streaked() {
        let tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .zip(0..)
            .collect();
        let looks = BlockLooks::new(&tiles);
        let colours = |level: u8| -> Vec<FaceColor> {
            let look = looks.of(&WATER.at(level));
            look.shape.faces.iter().map(|face| face.color).collect()
        };
        assert!(!colours(FALLING_LEVEL).is_empty());
        assert!(colours(FALLING_LEVEL)
            .iter()
            .all(|&color| color == FaceColor::Falling));
        for level in [0, 1, 7] {
            assert!(colours(level)
                .iter()
                .all(|&color| color == FaceColor::Water));
        }
    }

    /// A chest drawn open is cut where its lid meets its body: the body keeps the bottom and
    /// the lower part of the sides, the lid the top and the upper part, each with the inside
    /// where it was cut. A half of a large chest has no face against the other half.
    #[test]
    fn a_chest_drawn_open_is_cut_into_its_body_and_its_lid() {
        use shared::world::join_placed_chest;
        let names = [
            "ChestTop",
            "Chest",
            "ChestSide",
            "ChestLeft",
            "ChestRight",
            "ChestTopOpenLeft",
            "ChestTopOpenRight",
            "ChestInside",
            "ChestLidInside",
            "ChestInsideLeft",
            "ChestInsideRight",
            "ChestLidInsideLeft",
            "ChestLidInsideRight",
            "ChestBackLeft",
            "ChestBackRight",
        ];
        let tiles: HashMap<String, u32> = names.iter().map(|n| n.to_string()).zip(0..).collect();
        let looks = BlockLooks::new(&tiles);
        // every texture is one of the textures of the game
        let folder = shared::paths::source_assets().join("graphics/base_textures/blocks");
        for name in names {
            assert!(folder.join(format!("{name}.png")).is_file(), "{name}");
        }
        let textures = |faces: &[(Face, u32)]| {
            faces
                .iter()
                .map(|(face, tile)| {
                    assert_eq!(names[*tile as usize], face.texture);
                    face.texture.clone()
                })
                .collect::<Vec<_>>()
        };
        let heights = |faces: &[(Face, u32)]| {
            let ys = faces
                .iter()
                .flat_map(|(face, _)| face.vertices.iter().map(|v| v[1]));
            ys.fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)))
        };
        let alone = BlockData::new(BlockId::Chest, BlockDirection::Front);
        let (body, lid) = looks.chest_faces(&alone);
        assert_eq!(
            textures(&body),
            [
                "ChestInside",
                "ChestTop",
                "Chest",
                "ChestSide",
                "ChestSide",
                "ChestSide"
            ]
        );
        assert_eq!(
            textures(&lid),
            [
                "ChestTop",
                "ChestLidInside",
                "Chest",
                "ChestSide",
                "ChestSide",
                "ChestSide"
            ]
        );
        assert_eq!(heights(&body), (0., CHEST_LID_BOTTOM));
        assert_eq!(heights(&lid), (CHEST_LID_BOTTOM, 1.));
        // the front of the body shows the lower part of the texture, of the lid the upper
        let v = |face: &Face| {
            let vs = face.uvs.iter().map(|uv| uv[1]);
            vs.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        assert_eq!(v(&body[2].0), (1. - CHEST_LID_BOTTOM, 1.));
        assert_eq!(v(&lid[2].0), (0., 1. - CHEST_LID_BOTTOM));
        // a large chest along x: the west half, its other half toward +X
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        let (west, east) = (IVec3::new(1, 1, 1), IVec3::new(2, 1, 1));
        for pos in [west, east] {
            world.set_block(pos, alone);
            join_placed_chest(&mut world, pos);
        }
        let (body, lid) = looks.chest_faces(world.get_block(west).unwrap());
        assert_eq!(
            textures(&body),
            [
                "ChestInsideRight",
                "ChestTopOpenLeft",
                "ChestRight",
                "ChestBackLeft",
                "ChestSide"
            ]
        );
        assert_eq!(
            textures(&lid),
            [
                "ChestTopOpenRight",
                "ChestLidInsideLeft",
                "ChestRight",
                "ChestBackLeft",
                "ChestSide"
            ]
        );
        let (body, lid) = looks.chest_meshes(world.get_block(east).unwrap(), [255; 4]);
        assert_eq!(body.unwrap().count_vertices(), 5 * 4);
        assert_eq!(lid.unwrap().count_vertices(), 5 * 4);
    }

    /// A half of a large chest turned any way is drawn with the look of its unturned side
    /// (`joined_side_unturned`), the same as `VoxelShape::create_from_block` gives it, which the
    /// meshes and the model of a chest open then turn.
    #[test]
    fn a_turned_half_of_a_large_chest_takes_the_look_of_its_unturned_side() {
        use shared::world::join_placed_chest;
        let looks = engine_looks();
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let front = direction.offset();
            let along = IVec3::new(-front.z, 0, front.x);
            for side in [along, -along] {
                let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
                let first = IVec3::new(5, 1, 5);
                for pos in [first, first + side] {
                    world.set_block(pos, BlockData::new(BlockId::Chest, direction));
                    join_placed_chest(&mut world, pos);
                }
                for pos in [first, first + side] {
                    let block = world.get_block(pos).unwrap();
                    let names = |shape: &VoxelShape| {
                        shape
                            .faces
                            .iter()
                            .map(|f| f.texture.clone())
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(
                        names(&looks.of(block).shape),
                        names(&VoxelShape::create_from_block(block)),
                        "{direction:?} {side}"
                    );
                }
            }
        }
    }

    /// The chunk mesh leaves out a chest drawn open as a model of its own, and draws the faces
    /// of the blocks around it toward it.
    #[test]
    fn a_chest_drawn_open_is_left_out_of_the_chunk_mesh() {
        // the blocks' textures, and the sides of a chest, which are not named after a block
        let tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .chain(["ChestSide".to_string()])
            .zip(0..)
            .collect();
        let looks = BlockLooks::new(&tiles).with_opaque_textures(vec![true; tiles.len()]);
        let mut chunk = Chunk::new();
        let chest = IVec3::new(4, 4, 4);
        chunk.set(chest, BlockData::new(BlockId::Chest, BlockDirection::Front));
        chunk.set(
            chest + IVec3::X,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, chunk.clone());
        let vertices = |world: &ChunkMap| {
            generate_chunk_mesh(world, &chunk, &IVec3::ZERO, &looks)
                .solid_mesh
                .map_or(0, |mesh| mesh.count_vertices())
        };
        let closed = vertices(&world);
        world.open_lids.insert(chest);
        // the stone alone, whole, as if the chest were not there
        assert_eq!(vertices(&world), 6 * 4);
        assert_ne!(closed, 6 * 4);
    }

    fn cracked_stone_mesh(tiles: &HashMap<String, u32>, progress: u8) -> usize {
        let mut chunk = Chunk::new();
        let block = BlockData::new(BlockId::Stone, BlockDirection::Front);
        chunk.set(IVec3::new(1, 1, 1), block);
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, chunk.clone());
        world.set_crack(IVec3::new(1, 1, 1), progress, None);
        generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(tiles))
            .solid_mesh
            .map_or(0, |mesh| mesh.count_vertices())
    }

    /// The looks of the blocks of the engine, a texture each, every texture wholly opaque.
    fn engine_looks() -> BlockLooks {
        let tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .zip(0..)
            .collect();
        BlockLooks::new(&tiles).with_opaque_textures(vec![true; tiles.len()])
    }

    /// The faces of a group at `group` holding every block in many places, each turned every
    /// way, over a floor of stone with a pit of lava, lit as under the open sky.
    fn faces_of_every_block(group: IVec3) -> MeshCreator {
        let mut world = ChunkMap::default();
        let first = group * GROUP_WIDTH;
        for x in 0..GROUP_WIDTH {
            for y in 0..GROUP_WIDTH {
                for z in 0..GROUP_WIDTH {
                    world.insert_chunk(first + IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        let origin = group_origin_of(group);
        let size = GROUP_WIDTH * CHUNK_SIZE;
        for x in 0..size {
            for z in 0..size {
                let id = if (10..14).contains(&x) && (10..14).contains(&z) {
                    BlockId::Lava
                } else {
                    BlockId::Stone
                };
                world.set_block(
                    origin + IVec3::new(x, 0, z),
                    BlockData::new(id, BlockDirection::Front),
                );
            }
        }
        let directions = [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ];
        // Every block, each in four places turned four ways, some on the edges of the group
        let mut seed = 7u32;
        let mut next = |below: i32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as i32 % below
        };
        for id in BlockId::ENGINE {
            for direction in directions {
                let at = IVec3::new(next(size), 1 + next(size - 1), next(size));
                world.set_block(origin + at, BlockData::new(id, direction));
            }
        }
        let looks = engine_looks();
        let lighting = Lighting {
            volume: &LightVolume::open_sky(),
            smooth: true,
            merge_dark: false,
        };
        let chunks: Vec<_> = world
            .chunk_positions()
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|pos| {
                Some((
                    pos,
                    chunk_faces_at(&world, pos, &looks, lighting, &Unshown::new())?,
                ))
            })
            .collect();
        group_faces(chunks, origin).0
    }

    fn group_origin_of(group: IVec3) -> IVec3 {
        group * GROUP_WIDTH * CHUNK_SIZE
    }

    #[test]
    fn the_buckets_hold_every_face_once_and_each_side_only_faces_of_its_side() {
        let faces = faces_of_every_block(IVec3::ZERO);
        let triangles = faces.indices.len() / 3;
        let buckets = faces.clone().into_buckets(GROUP_SIZE, 0, &engine_looks());
        let in_buckets: usize = buckets.iter().map(|b| b.indices.len() / 3).sum();
        assert_eq!(in_buckets, triangles);
        for (bucket, creator) in buckets.iter().enumerate() {
            let Some((axis, positive)) = bucket_side(bucket) else {
                // Plants, sloping lava and swaying leaves are there; every texture is opaque
                assert_eq!(
                    creator.indices.is_empty(),
                    bucket == CUTOUT_BUCKET,
                    "{bucket}"
                );
                continue;
            };
            assert!(creator.indices.len() > 6, "{bucket}");
            for triangle in creator.indices.as_chunks::<3>().0 {
                let [a, b, c] =
                    [0, 1, 2].map(|k| Vec3::from(creator.vertices[triangle[k] as usize]));
                let facing = (b - a).cross(c - a).normalize();
                let mut side = Vec3::ZERO;
                side[axis] = if positive { 1. } else { -1. };
                assert_eq!(facing, side, "{bucket}");
                // As the normals say, give or take what shades a few shapes
                let normal = creator.normals[triangle[0] as usize];
                let normal = Vec3::new(normal[0] as f32, normal[1] as f32, normal[2] as f32);
                assert!(normal.normalize().dot(side) > 0.99, "{bucket}: {normal}");
            }
        }
        // Few triangles of a side go with those that face none
        let folded = faces.into_buckets(GROUP_SIZE, usize::MAX, &engine_looks());
        assert_eq!(folded[ANY_BUCKET].indices.len() / 3, triangles);
    }

    #[test]
    fn the_faces_of_a_texture_with_holes_go_to_the_cutout_bucket_alone() {
        let faces = faces_of_every_block(IVec3::ZERO);
        let tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .zip(0..)
            .collect();
        let leaves = tiles[&format!("{:?}", BlockId::OakLeaves)] as u16;
        let mut opaque = vec![true; tiles.len()];
        opaque[leaves as usize] = false;
        let looks = BlockLooks::new(&tiles).with_opaque_textures(opaque);
        let of_leaves = |creator: &MeshCreator| {
            creator
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|t| creator.tiles[t[0] as usize][0] == leaves)
                .count()
        };
        let expected = of_leaves(&faces);
        assert!(expected > 0);
        let buckets = faces.into_buckets(GROUP_SIZE, 0, &looks);
        for (bucket, creator) in buckets.iter().enumerate() {
            let triangles = creator.indices.len() / 3;
            if bucket == CUTOUT_BUCKET {
                assert_eq!(of_leaves(creator), triangles);
                assert_eq!(triangles, expected);
            } else {
                assert_eq!(of_leaves(creator), 0, "{bucket}");
            }
        }
        // Not knowing the textures, every face may have holes
        let unknown = BlockLooks::new(&tiles);
        let buckets = faces_of_every_block(IVec3::ZERO).into_buckets(GROUP_SIZE, 0, &unknown);
        assert!(buckets[..CUTOUT_BUCKET]
            .iter()
            .all(|b| b.indices.is_empty()));
    }

    #[test]
    fn a_cracked_face_goes_to_the_cutout_bucket_before_its_cracks() {
        let mut tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .zip(0..)
            .collect();
        let cracks = tiles.len() as u32;
        for stage in 0..=MAX_BREAKING_LEVEL as u32 {
            tiles.insert(format!("DestroyStage{stage}"), cracks + stage);
        }
        let mut opaque = vec![true; tiles.len()];
        opaque[cracks as usize..].fill(false);
        let looks = BlockLooks::new(&tiles).with_opaque_textures(opaque);
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, Chunk::new());
        let cracked = BlockData::new(BlockId::Stone, BlockDirection::Front);
        world.set_block(IVec3::new(3, 3, 3), cracked);
        world.set_crack(
            IVec3::new(3, 3, 3),
            shared::world::BREAK_PROGRESS_FULL / 2,
            None,
        );
        world.set_block(
            IVec3::new(9, 3, 3),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let lighting = Lighting {
            volume: &LightVolume::open_sky(),
            smooth: true,
            merge_dark: false,
        };
        let faces = chunk_faces_at(&world, IVec3::ZERO, &looks, lighting, &Unshown::new()).unwrap();
        let (solid, _, _) = group_faces([(IVec3::ZERO, faces)], IVec3::ZERO);
        let buckets = solid.into_buckets(GROUP_SIZE, 0, &looks);
        let cutout = &buckets[CUTOUT_BUCKET];
        let triangles: Vec<(u16, [Vec3; 2])> = cutout
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let corners = t.map(|i| Vec3::from(cutout.vertices[i as usize]));
                (cutout.tiles[t[0] as usize][0], bounds(corners))
            })
            .collect();
        // The six faces of the cracked block and their cracks, the other block elsewhere
        assert_eq!(triangles.len(), 24);
        let others: usize = buckets[..CUTOUT_BUCKET]
            .iter()
            .map(|b| b.indices.len() / 3)
            .sum();
        assert_eq!(others, 12);
        let is_crack = |tile: u16| tile as u32 >= cracks;
        assert_eq!(triangles.iter().filter(|(t, _)| is_crack(*t)).count(), 12);
        for (i, (tile, bounds)) in triangles.iter().enumerate() {
            if is_crack(*tile) {
                assert!(
                    triangles[..i]
                        .iter()
                        .any(|(under, b)| !is_crack(*under) && b == bounds),
                    "the cracks at {bounds:?} come before their face"
                );
            }
        }
    }

    /// The brute force check: from eyes all around and within a group, no triangle turned
    /// towards the eye, which the GPU would draw, is in a bucket left out.
    #[test]
    fn no_face_turned_towards_the_eye_is_in_a_bucket_left_out() {
        let group = IVec3::new(1, -1, 2);
        let origin = group_origin_of(group).as_vec3();
        let buckets = faces_of_every_block(group).into_buckets(GROUP_SIZE, 0, &engine_looks());
        let mut left_out = 0;
        let steps = [-40., -0.5, 0., 0.5, 1., 15.5, 31., 31.5, 32., 32.5, 70.];
        for x in steps {
            for y in steps {
                for z in steps {
                    let eye = origin + Vec3::new(x, y, z);
                    let eye_group = IVec3::from_array(
                        [eye.x, eye.y, eye.z].map(|c| (c / GROUP_SIZE).floor() as i32),
                    );
                    for (bucket, creator) in buckets.iter().enumerate() {
                        if !turned_away(bucket, group, eye_group) {
                            continue;
                        }
                        for triangle in creator.indices.as_chunks::<3>().0 {
                            let [a, b, c] = [0, 1, 2].map(|k| {
                                origin + Vec3::from(creator.vertices[triangle[k] as usize])
                            });
                            let facing = (b - a).cross(c - a);
                            assert!(facing.dot(eye - a) <= 0., "{bucket} from {eye}");
                            left_out += 1;
                        }
                    }
                }
            }
        }
        assert!(left_out > 10_000, "{left_out}");
    }

    /// What `chunk.wgsl` unpacks of a packed vertex: position, normal, UV, `TILE`, `LIGHT`.
    fn unpack_vertex(w: [u32; 4]) -> (Vec3, Vec3, Vec2, [u16; 2], [u8; 4]) {
        let position = Vec3::new(
            (w[0] & 0x3fff) as f32,
            (w[0] >> 14 & 0x3fff) as f32,
            (w[1] & 0x3fff) as f32,
        ) / POSITION_STEPS
            - POSITION_OFFSET;
        let folded = (Vec2::new((w[3] & 127) as f32, (w[3] >> 7 & 127) as f32) - 63.) / 63.;
        let mut n = Vec3::new(folded.x, folded.y, 1. - folded.x.abs() - folded.y.abs());
        let t = (-n.z).max(0.);
        n.x += if n.x >= 0. { -t } else { t };
        n.y += if n.y >= 0. { -t } else { t };
        let uv = Vec2::new((w[2] & 0x3fff) as f32, (w[2] >> 14 & 0x3fff) as f32) / UV_STEPS;
        let texture =
            (w[0] >> 30 | (w[1] >> 30) << 2 | (w[2] >> 28) << 4 | (w[3] >> 30) << 8) as u16;
        let light = [
            (w[1] >> 14 & 255) as u8,
            (w[1] >> 22 & 255) as u8,
            ((w[0] >> 28 & 3) * 85) as u8,
            u8::MAX,
        ];
        (
            position,
            n.normalize(),
            uv,
            [texture, (w[3] >> 14 & 0xffff) as u16],
            light,
        )
    }

    #[test]
    fn a_vertex_keeps_the_index_of_every_texture_the_table_holds() {
        for texture in [0, 511, 512, MAX_TILES - 1] {
            let words = pack_vertex(
                [1., 2., 3.],
                normal(&[0., 1., 0.]),
                [0.5, 0.5],
                [texture as u16, u16::MAX],
                FULL_LIGHT,
            );
            assert_eq!(unpack_vertex(words).3, [texture as u16, u16::MAX]);
        }
    }

    #[test]
    fn a_packed_vertex_unpacks_to_the_vertex_of_every_face_of_every_block() {
        let faces = faces_of_every_block(IVec3::ZERO);
        let (mesh, aabb) = faces.clone().build_packed().unwrap();
        let Some(VertexAttributeValues::Uint32x4(packed)) = mesh.attribute(PACKED) else {
            panic!("not packed");
        };
        assert_eq!(packed.len(), faces.vertices.len());
        for (index, words) in packed.iter().enumerate() {
            let (position, normal, uv, tile, light) = unpack_vertex(*words);
            let original = Vec3::from(faces.vertices[index]);
            assert!((position - original).abs().max_element() <= 0.5 / POSITION_STEPS);
            assert!(
                aabb.min().cmple(position.into()).all() && aabb.max().cmpge(position.into()).all()
            );
            let n = faces.normals[index];
            let n = Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32).normalize();
            assert!(normal.dot(n) > 0.9998, "{normal} for {n}");
            if n.abs().max_element() == 1. {
                assert_eq!(normal, n);
            }
            assert_eq!(tile, faces.tiles[index]);
            assert_eq!(light, faces.lights[index]);
            // A whole number of blocks off, as the texture repeats
            let shift = Vec2::from(faces.uvs[index]) - uv;
            assert!(
                (shift - shift.round()).abs().max_element() <= 0.5 / UV_STEPS,
                "{shift}"
            );
            assert!(uv.cmpge(Vec2::ZERO).all() && uv.cmplt(Vec2::splat(16.)).all());
        }
        // The vertices of a triangle are shifted alike
        for triangle in faces.indices.as_chunks::<3>().0 {
            let shift = |index: u32| {
                Vec2::from(faces.uvs[index as usize]) - unpack_vertex(packed[index as usize]).2
            };
            let first = shift(triangle[0]).round();
            assert!(triangle.iter().all(|index| shift(*index).round() == first));
        }
        // Lit at every light of the sky and the blocks, in every corner
        for (sky, block, occlusion) in
            (0..=255).flat_map(|sky| (0..=255).map(move |b| (sky, b, sky % 4)))
        {
            let light = [sky, block, occlusion * 85, u8::MAX];
            let words = pack_vertex([0.; 3], [0, 127, 0, 0], [0.5; 2], [511, u16::MAX], light);
            let (_, normal, _, tile, unpacked) = unpack_vertex(words);
            assert_eq!((unpacked, tile, normal), (light, [511, u16::MAX], Vec3::Y));
        }
    }

    #[test]
    fn each_block_has_the_look_made_from_its_own_shape() {
        let tiles: HashMap<String, u32> = BlockId::ENGINE
            .iter()
            .map(|id| format!("{id:?}"))
            .chain(["DestroyStage3".to_string()])
            .zip(0..)
            .collect();
        let looks = BlockLooks::new(&tiles);
        for id in BlockId::ENGINE {
            let shape = VoxelShape::create_from_block(&BlockData::new(id, BlockDirection::Front));
            let textures: Vec<_> = looks.shape(id).faces.iter().map(|f| &f.texture).collect();
            let expected: Vec<_> = shape.faces.iter().map(|f| &f.texture).collect();
            assert_eq!(textures, expected, "{id:?}");
        }
        let cracks: Vec<_> = (0..=MAX_BREAKING_LEVEL as usize)
            .filter_map(|stage| looks.cracks[stage].map(|tile| (stage, tile)))
            .collect();
        assert_eq!(cracks, [(3, tiles["DestroyStage3"])]);
    }

    #[test]
    fn a_missing_cracks_texture_draws_no_cracks_instead_of_panicking() {
        let mut tiles = HashMap::new();
        tiles.insert("_Default".to_string(), 0);
        let plain = cracked_stone_mesh(&tiles, 0);
        // Mid-way, last hit and beyond the break time: the block is drawn without cracks
        let full = shared::world::BREAK_PROGRESS_FULL;
        for progress in [full / 2, full - 1, u8::MAX] {
            assert_eq!(cracked_stone_mesh(&tiles, progress), plain, "{progress}");
        }

        tiles.insert("DestroyStage9".to_string(), 1);
        assert!(cracked_stone_mesh(&tiles, u8::MAX) > plain);
    }

    /// The corners of the faces of `mesh`, sorted: its geometry, whatever the order of its faces.
    fn sorted_positions(mesh: &Option<Mesh>) -> Vec<[u32; 3]> {
        let Some(VertexAttributeValues::Float32x3(positions)) = mesh
            .as_ref()
            .and_then(|mesh| mesh.attribute(Mesh::ATTRIBUTE_POSITION))
        else {
            return Vec::new();
        };
        let mut positions: Vec<[u32; 3]> = positions
            .iter()
            .map(|position| position.map(f32::to_bits))
            .collect();
        positions.sort_unstable();
        positions
    }

    /// A pane turned, as the villages turn their buildings, reaches to the same neighbours as
    /// one that is not: its arms go to the glass beside it, not across.
    #[test]
    fn a_turned_pane_reaches_to_its_neighbours_as_an_unturned_one() {
        let mesh = |direction| {
            let mut chunk = Chunk::new();
            for x in [4, 6] {
                chunk.set(
                    IVec3::new(x, 5, 5),
                    BlockData::new(BlockId::Glass, BlockDirection::Front),
                );
            }
            chunk.set(
                IVec3::new(5, 5, 5),
                BlockData::new(BlockId::GlassPane, direction),
            );
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, chunk.clone());
            let mut tiles = HashMap::new();
            tiles.insert("_Default".to_string(), 0);
            let response =
                generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles));
            [response.solid_mesh, response.liquid_mesh].map(|mesh| sorted_positions(&mesh))
        };
        let front = mesh(BlockDirection::Front);
        assert!(!front.iter().all(Vec::is_empty));
        for direction in [
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            assert_eq!(mesh(direction), front, "{direction:?}");
        }
    }

    /// The bug caught: a part of a vehicle facing up or down (a thruster, a ship plug) meshed
    /// with the look of one facing ahead, or its faces merged with those of one beside it that
    /// faces ahead, which show another texture.
    #[test]
    fn parts_side_by_side_facing_up_ahead_and_down_each_show_their_own_front() {
        use shared::vehicles::parts::{facing_block, PartKind};
        use shared::world::power::state::LEVELS;
        let lighting = Lighting {
            volume: &LightVolume::open_sky(),
            smooth: false,
            merge_dark: false,
        };
        let cell = |x: i32| IVec3::new(x, 4, 4);
        let mut fronted = 0;
        for id in BlockId::ENGINE {
            if !PartKind::of(id).is_some_and(PartKind::faces_six_ways) {
                continue;
            }
            let states = if id.power().is_some() { LEVELS } else { 1 };
            for state in 0..states {
                let placed = |toward: IVec3| {
                    let mut block = facing_block(id, toward);
                    block.level |= state;
                    block
                };
                let blocks = [
                    (cell(4), placed(IVec3::Y)),
                    (cell(5), placed(IVec3::NEG_Z)),
                    (cell(6), placed(IVec3::NEG_Y)),
                ];
                let ahead = VoxelShape::create_from_block(&blocks[1].1);
                // top, bottom, front, as `VoxelShape::full_cube`
                let [top, bottom, front] = [0, 1, 2].map(|face| &ahead.faces[face].texture);
                if ahead.faces.len() != 6 || front == top {
                    continue;
                }
                fronted += 1;
                let tiles: HashMap<String, u32> = blocks
                    .iter()
                    .flat_map(|(_, block)| VoxelShape::create_from_block(block).faces)
                    .map(|face| face.texture)
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .zip(0..)
                    .collect();
                let mut world = ChunkMap::default();
                let mut chunk = Chunk::new();
                for (at, block) in blocks {
                    chunk.set(at, block);
                }
                world.insert_chunk(IVec3::ZERO, chunk);
                let ChunkFaces(solid, ..) = chunk_faces_at(
                    &world,
                    IVec3::ZERO,
                    &BlockLooks::new(&tiles),
                    lighting,
                    &Unshown::new(),
                )
                .unwrap();
                // the texture drawn on the side `normal` of the block at `at`
                let drawn = |at: IVec3, normal: IVec3| {
                    let middle = at.as_vec3() + 0.5 + normal.as_vec3() * 0.5;
                    solid
                        .indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .find_map(|triangle| {
                            let corners =
                                triangle.map(|index| Vec3::from(solid.vertices[index as usize]));
                            let [a, b, c] = corners;
                            let facing = (b - a).cross(c - a).normalize();
                            let [low, high] = bounds(corners);
                            let tile = solid.tiles[triangle[0] as usize][0] as u32;
                            (facing.dot(normal.as_vec3()) > 0.99
                                && middle.cmpge(low - 1e-3).all()
                                && middle.cmple(high + 1e-3).all())
                            .then(|| tiles.iter().find(|(_, index)| **index == tile).unwrap().0)
                        })
                };
                let case = format!("{id:?} in state {state}");
                assert_eq!(drawn(cell(4), IVec3::Y), Some(front), "{case}, up");
                assert_eq!(drawn(cell(4), IVec3::NEG_Z), Some(top), "{case}, up: ahead");
                assert_eq!(drawn(cell(5), IVec3::Y), Some(top), "{case}, ahead: top");
                assert_eq!(drawn(cell(5), IVec3::NEG_Z), Some(front), "{case}, ahead");
                assert_eq!(
                    drawn(cell(5), IVec3::NEG_Y),
                    Some(bottom),
                    "{case}, ahead: bottom"
                );
                assert_eq!(drawn(cell(6), IVec3::NEG_Y), Some(front), "{case}, down");
            }
        }
        assert!(fronted > 0, "a part with a front of its own");
    }

    fn mesh_of(blocks: &[(IVec3, BlockId)]) -> ChunkMeshResponse {
        let mut chunk = Chunk::new();
        for (position, id) in blocks {
            chunk.set(*position, BlockData::new(*id, BlockDirection::Front));
        }
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, chunk.clone());
        let mut tiles = HashMap::new();
        tiles.insert("_Default".to_string(), 0);
        generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
    }

    fn vertices(mesh: &Option<Mesh>) -> usize {
        mesh.as_ref().map_or(0, |mesh| mesh.count_vertices())
    }

    #[test]
    fn the_face_a_portal_covers_is_not_meshed() {
        use shared::world::{Portal, PortalColor};

        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.fill_box(IVec3::new(4, 4, 4), IVec3::new(7, 8, 4), BlockId::Stone);
        let mut tiles = HashMap::new();
        tiles.insert("_Default".to_string(), 0);
        let mesh = |world: &ChunkMap| {
            let chunk = world.chunk(IVec3::ZERO).unwrap();
            generate_chunk_mesh(world, chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
                .solid_mesh
                .unwrap()
        };
        let facing_z = |mesh: &Mesh| {
            normals_of(mesh)
                .into_iter()
                .filter(|normal| normal.z > 0.5)
                .count()
        };
        let wall = mesh(&world);

        world.portals_mut().insert(Portal {
            owner: 1,
            color: PortalColor::Blue,
            anchor: IVec3::new(5, 5, 4),
            face: shared::world::FaceDirection::PlusZ,
            up: shared::world::FaceDirection::PlusY,
        });
        let pierced = mesh(&world);
        // The front of the wall is no longer one rectangle: it goes round the six faces
        assert!(facing_z(&pierced) > facing_z(&wall));
        let front_cells: Vec<Vec3> = lowest_corners_facing_z(&pierced);
        for cell in [IVec3::new(5, 5, 4), IVec3::new(6, 7, 4)] {
            assert!(
                !front_cells.contains(&cell.as_vec3()),
                "the face of {cell} is drawn"
            );
        }
        assert!(front_cells.contains(&Vec3::new(4.0, 4.0, 4.0)));
    }

    /// The lowest corner of each cell under a face of `mesh` facing +Z.
    fn lowest_corners_facing_z(mesh: &Mesh) -> Vec<Vec3> {
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("a chunk mesh has positions");
        };
        let normals = normals_of(mesh);
        // Each face is four vertices; its cells span from its lowest corner
        let mut cells = Vec::new();
        for (face, normals) in positions.chunks(4).zip(normals.chunks(4)) {
            if normals[0].z < 0.5 {
                continue;
            }
            let min = face
                .iter()
                .map(|p| Vec3::from(*p))
                .fold(Vec3::MAX, Vec3::min);
            let max = face
                .iter()
                .map(|p| Vec3::from(*p))
                .fold(Vec3::MIN, Vec3::max);
            for x in min.x as i32..max.x as i32 {
                for y in min.y as i32..max.y as i32 {
                    cells.push(Vec3::new(x as f32, y as f32, max.z - 1.0));
                }
            }
        }
        cells
    }

    /// The cells under the faces of `mesh` facing along `normal`, one of the six directions.
    fn cells_under_faces(mesh: &Mesh, normal: IVec3) -> Vec<IVec3> {
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("a chunk mesh has positions");
        };
        let axis = normal.abs().max_position();
        let mut cells = Vec::new();
        for (face, normals) in positions.chunks(4).zip(normals_of(mesh).chunks(4)) {
            if normals[0].distance(normal.as_vec3()) > 0.1 {
                continue;
            }
            let corners = face.iter().map(|p| Vec3::from(*p).round().as_ivec3());
            let min = corners.clone().fold(IVec3::MAX, IVec3::min);
            let mut max = corners.fold(IVec3::MIN, IVec3::max);
            // The face lies on the side of its cell its normal points to
            let layer = if normal[axis] > 0 {
                max[axis] - 1
            } else {
                min[axis]
            };
            max[axis] = min[axis] + 1;
            for x in min.x..max.x {
                for y in min.y..max.y {
                    for z in min.z..max.z {
                        let mut cell = IVec3::new(x, y, z);
                        cell[axis] = layer;
                        cells.push(cell);
                    }
                }
            }
        }
        cells
    }

    #[test]
    fn the_top_or_bottom_face_a_portal_covers_is_not_meshed() {
        use shared::world::{FaceDirection, Portal, PortalColor};

        // A floor at y = 4 and a ceiling at y = 10, x and z in 4..=9
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.fill_box(IVec3::new(4, 4, 4), IVec3::new(9, 4, 9), BlockId::Stone);
        world.fill_box(IVec3::new(4, 10, 4), IVec3::new(9, 10, 9), BlockId::Stone);
        let mut tiles = HashMap::new();
        tiles.insert("_Default".to_string(), 0);
        let mesh = |world: &ChunkMap| {
            let chunk = world.chunk(IVec3::ZERO).unwrap();
            generate_chunk_mesh(world, chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
                .solid_mesh
                .unwrap()
        };
        let portals = world.portals_mut();
        // On the floor, x in 5..=6 and z in 6..=8; on the ceiling, x in 5..=7 and z in 4..=5
        portals.insert(Portal {
            owner: 1,
            color: PortalColor::Blue,
            anchor: IVec3::new(5, 4, 8),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
        });
        portals.insert(Portal {
            owner: 1,
            color: PortalColor::Orange,
            anchor: IVec3::new(5, 10, 5),
            face: FaceDirection::MinusY,
            up: FaceDirection::PlusX,
        });
        let pierced = mesh(&world);

        let tops = cells_under_faces(&pierced, IVec3::Y);
        for cell in [IVec3::new(5, 4, 8), IVec3::new(6, 4, 6)] {
            assert!(!tops.contains(&cell), "the top of {cell} is drawn");
        }
        assert!(tops.contains(&IVec3::new(7, 4, 8)));
        assert!(tops.contains(&IVec3::new(5, 4, 5)));
        let bottoms = cells_under_faces(&pierced, IVec3::NEG_Y);
        for cell in [IVec3::new(5, 10, 5), IVec3::new(7, 10, 4)] {
            assert!(!bottoms.contains(&cell), "the bottom of {cell} is drawn");
        }
        assert!(bottoms.contains(&IVec3::new(8, 10, 5)));
        assert!(bottoms.contains(&IVec3::new(5, 10, 6)));
        // Their other faces are drawn
        assert!(cells_under_faces(&pierced, IVec3::NEG_Y).contains(&IVec3::new(5, 4, 8)));
    }

    #[test]
    fn water_is_drawn_in_the_liquid_mesh_and_solid_blocks_in_the_solid_one() {
        let stone = mesh_of(&[(IVec3::ONE, BlockId::Stone)]);
        assert!(vertices(&stone.solid_mesh) > 0);
        assert_eq!(vertices(&stone.liquid_mesh), 0);

        let water = mesh_of(&[(IVec3::ONE, BlockId::Water)]);
        assert_eq!(vertices(&water.solid_mesh), 0);
        assert_eq!(vertices(&water.liquid_mesh), vertices(&stone.solid_mesh));
    }

    #[test]
    fn lava_is_drawn_with_the_solid_faces_and_slopes_as_water() {
        let stone = mesh_of(&[(IVec3::ONE, BlockId::Stone)]);
        let lava = mesh_of(&[(IVec3::ONE, BlockId::Lava)]);
        assert_eq!(vertices(&lava.liquid_mesh), 0);
        assert_eq!(vertices(&lava.solid_mesh), vertices(&stone.solid_mesh));
        // a source alone sinks towards the air around it, as water does
        let highest = top_vertices(&lava.solid_mesh)
            .iter()
            .map(|p| p.y)
            .fold(f32::MIN, f32::max);
        assert_eq!(highest, 1.0 + 80.0 / 117.0);
    }

    /// The normal of each vertex of `mesh`.
    fn normals_of(mesh: &Mesh) -> Vec<Vec3> {
        let Some(VertexAttributeValues::Snorm8x4(normals)) = mesh.attribute(NORMAL) else {
            panic!("a chunk mesh has normals");
        };
        normals
            .iter()
            .map(|n| Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32) / 127.)
            .collect()
    }

    /// The block texture of each vertex of `mesh`.
    fn tiles_of(mesh: &Mesh) -> Vec<u32> {
        let Some(VertexAttributeValues::Unorm16x2(tiles)) = mesh.attribute(TILE) else {
            panic!("a chunk mesh has tiles");
        };
        tiles.iter().map(|tile| tile[0] as u32).collect()
    }

    /// The light of each vertex of `mesh`.
    fn lights_of(mesh: &Mesh) -> Vec<[u8; 4]> {
        let Some(VertexAttributeValues::Unorm8x4(colors)) = mesh.attribute(LIGHT) else {
            panic!("a chunk mesh has lights");
        };
        colors.clone()
    }

    /// The positions of the vertices of the faces of `mesh` that face up, level or sloping.
    fn top_vertices(mesh: &Option<Mesh>) -> Vec<Vec3> {
        use bevy::mesh::VertexAttributeValues::Float32x3;
        let Some(mesh) = mesh else {
            return Vec::new();
        };
        let Some(Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("a chunk mesh has positions");
        };
        positions
            .iter()
            .zip(normals_of(mesh))
            .filter(|(_, normal)| normal[1] > 0.5)
            .map(|(position, _)| Vec3::from(*position))
            .collect()
    }

    /// `blocks`, each walled with stone on its four sides.
    fn walled(blocks: &[(IVec3, BlockId)]) -> Vec<(IVec3, BlockId)> {
        let walls = blocks.iter().flat_map(|(position, _)| {
            [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
                .map(|side| *position + side)
                .into_iter()
                .filter(|wall| blocks.iter().all(|(position, _)| position != wall))
                .map(|wall| (wall, BlockId::Stone))
        });
        blocks.iter().copied().chain(walls).collect()
    }

    #[test]
    fn the_water_around_a_plant_of_the_sea_is_drawn_as_a_whole_block() {
        let stone = mesh_of(&[(IVec3::ONE, BlockId::Stone)]);
        let mut expected = positions_of(stone.solid_mesh.as_ref().unwrap());
        expected.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
        for plant in [BlockId::Seagrass, BlockId::Kelp] {
            // Against air on every side, as at the edge of a chunk whose neighbour is not loaded
            let mesh = mesh_of(&[(IVec3::ONE, plant)]);
            let mut positions = positions_of(mesh.liquid_mesh.as_ref().unwrap());
            positions.sort_by(|a, b| a.to_array().partial_cmp(&b.to_array()).unwrap());
            assert_eq!(positions, expected, "{plant:?}");
        }
    }

    #[test]
    fn the_surface_of_the_water_is_below_the_top_of_its_cell() {
        let highest = |response: ChunkMeshResponse| {
            top_vertices(&response.liquid_mesh)
                .iter()
                .map(|p| p.y)
                .fold(f32::MIN, f32::max)
        };
        assert_eq!(
            highest(mesh_of(&walled(&[(IVec3::ONE, BlockId::Water)]))),
            1.0 + 8.0 / 9.0
        );
        // Under more water, a block fills its cell
        let column = mesh_of(&walled(&[
            (IVec3::ONE, BlockId::Water),
            (IVec3::new(1, 2, 1), BlockId::Water),
        ]));
        assert_eq!(highest(column), 2.0 + 8.0 / 9.0);
        // In the open, the surface goes down towards the air on every side
        assert_eq!(
            highest(mesh_of(&[(IVec3::ONE, BlockId::Water)])),
            1.0 + 80.0 / 117.0
        );
    }

    #[test]
    fn the_surface_of_a_flow_has_no_steps() {
        let mut chunk = Chunk::new();
        for x in 0..8 {
            for z in 0..8 {
                chunk.set(
                    IVec3::new(x, 0, z),
                    BlockData::new(BlockId::Stone, BlockDirection::Front),
                );
            }
        }
        // A source and the flow around it, as the server spreads it, down to the air
        let source = IVec3::new(3, 1, 3);
        for x in 1..6 {
            for z in 1..6 {
                let pos = IVec3::new(x, 1, z);
                let distance = (pos - source).abs();
                chunk.set(
                    pos,
                    BlockData {
                        level: (distance.x + distance.z) as u8,
                        ..BlockData::new(BlockId::Water, BlockDirection::Front)
                    },
                );
            }
        }
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, chunk.clone());
        let tiles = HashMap::from([("_Default".to_string(), 0)]);
        let water = generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles));

        let mut heights: HashMap<[i32; 2], f32> = HashMap::new();
        let tops = top_vertices(&water.liquid_mesh);
        assert_eq!(
            tops.len(),
            4 * 25,
            "one square for each cell, as none is level"
        );
        for vertex in tops {
            let corner = [vertex.x as i32, vertex.z as i32];
            let height = *heights.entry(corner).or_insert(vertex.y);
            assert_eq!(height, vertex.y, "two heights at {corner:?}");
        }
        assert!(heights[&[3, 3]] > heights[&[1, 1]]);
    }

    /// The corners of the surface of a liquid read from the chunks around its chunk are those
    /// `corner_heights` reads from the map, to the bit: in flows, sources, falls, lava, against
    /// air, plants, blocks and chunks not loaded, on the faces, the edges and the corners of
    /// chunks at positive and negative positions.
    #[test]
    fn the_corners_of_a_liquid_read_around_its_chunk_are_those_read_from_the_map() {
        use shared::world::liquid::corner_heights;

        let decoration = BlockId::ENGINE
            .into_iter()
            .find(|id| id.get_visibility() == BlockTransparency::Decoration)
            .expect("a decoration");
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = move |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % below
        };
        let mut world = ChunkMap::default();
        for x in -2..=1 {
            for y in -1..=1 {
                for z in -2..=1 {
                    let chunk_pos = IVec3::new(x, y, z);
                    // Chunks not loaded across an edge, beside and above the chunks tested
                    if [
                        IVec3::new(1, 0, 1),
                        IVec3::new(0, 1, -1),
                        IVec3::new(-2, -1, -1),
                    ]
                    .contains(&chunk_pos)
                    {
                        continue;
                    }
                    let mut chunk = Chunk::new();
                    for local in chunk_positions() {
                        let block = match random(16) {
                            0..=5 => Some(BlockData {
                                level: random(9) as u8,
                                ..BlockData::new(BlockId::Water, BlockDirection::Front)
                            }),
                            6 => Some(BlockData {
                                level: random(9) as u8,
                                ..BlockData::new(BlockId::Lava, BlockDirection::Front)
                            }),
                            7 | 8 => Some(BlockData::new(BlockId::Stone, BlockDirection::Front)),
                            9 => Some(BlockData::new(decoration, BlockDirection::Front)),
                            _ => None,
                        };
                        if let Some(block) = block {
                            chunk.set(local, block);
                        }
                    }
                    world.insert_chunk(chunk_pos, chunk);
                }
            }
        }
        let (mut liquids, mut whole, mut sloped) = (0, 0, 0);
        for chunk_pos in [IVec3::ZERO, IVec3::NEG_ONE] {
            let around = AroundLiquid::new(&world, chunk_pos);
            for local in chunk_positions() {
                let pos = to_global_pos(&chunk_pos, &local);
                let read = corner_heights_by(|pos| around.cell(pos), pos);
                let expected = corner_heights(&world, pos);
                assert_eq!(
                    read.map(|corners| corners.map(f32::to_bits)),
                    expected.map(|corners| corners.map(f32::to_bits)),
                    "at {pos}"
                );
                if let Some(corners) = read {
                    liquids += 1;
                    whole += corners.iter().filter(|c| **c == 1.).count();
                    sloped += corners.iter().any(|c| *c != corners[0]) as usize;
                }
            }
        }
        assert!(
            liquids > 3000 && whole > 1000 && sloped > 1000,
            "{liquids} {whole} {sloped}"
        );
    }

    #[test]
    fn the_faces_between_two_water_blocks_are_hidden() {
        let two = mesh_of(&[
            (IVec3::ONE, BlockId::Water),
            (IVec3::new(2, 1, 1), BlockId::Water),
        ]);
        let cells = drawn_cells(&two.liquid_mesh);
        // Eight faces across an axis: the two cubes less the two faces they share, at x = 2,
        // and their tops, which slope down to the air
        assert_eq!(cells.values().sum::<usize>(), 8);
        assert_eq!(top_vertices(&two.liquid_mesh).len(), 2 * 4);
        assert!(cells
            .keys()
            .all(|cell| cell.normal[0] == 0 || cell.plane != 2 * 9));
    }

    /// What a face draws on a block it covers, in a plane across an axis.
    #[derive(Hash, PartialEq, Eq, Debug)]
    struct DrawnCell {
        normal: [i32; 3],
        /// Where the plane is along the normal, in ninths of a block: liquids end at ninths.
        plane: i32,
        /// The block covered in the plane, along the two other axes.
        cell: [i32; 2],
        tile: u32,
        color: [u8; 4],
        /// The texel of a 16 by 16 texture drawn at a point of the block.
        texel: [i32; 2],
    }

    /// The cells drawn by the faces of `mesh` across an axis, each with how many faces draw it.
    /// A point of each block is looked up in the triangles: it never lies on their edges.
    fn drawn_cells(mesh: &Option<Mesh>) -> HashMap<DrawnCell, usize> {
        use bevy::mesh::VertexAttributeValues::{Float32x2, Float32x3};
        let mut cells = HashMap::new();
        let Some(mesh) = mesh else {
            return cells;
        };
        let (Some(Float32x3(positions)), Some(Float32x2(uvs)), Some(indices)) = (
            mesh.attribute(Mesh::ATTRIBUTE_POSITION),
            mesh.attribute(Mesh::ATTRIBUTE_UV_0),
            mesh.indices(),
        ) else {
            panic!("a chunk mesh has positions, UVs and indices");
        };
        let indices: Vec<usize> = indices.iter().collect();
        let (normals, tiles, colors) = (normals_of(mesh), tiles_of(mesh), lights_of(mesh));
        for triangle in indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| triangle[k]);
            let normal = normals[a];
            let across = normal.abs().max_position();
            if normal.abs().cmpgt(Vec3::ZERO).bitmask().count_ones() != 1 {
                // The crossed squares of the plants are never merged
                continue;
            }
            let (along_u, along_v) = ((across + 1) % 3, (across + 2) % 3);
            let corners =
                [a, b, c].map(|k| Vec2::new(positions[k][along_u], positions[k][along_v]));
            let low = corners[0]
                .min(corners[1])
                .min(corners[2])
                .floor()
                .as_ivec2();
            let high = corners[0].max(corners[1]).max(corners[2]).ceil().as_ivec2();
            for u in low.x..high.x {
                for v in low.y..high.y {
                    let point = Vec2::new(u as f32 + 0.3141, v as f32 + 0.2718);
                    let Some(weights) = barycentric(corners, point) else {
                        continue;
                    };
                    let uv = weights[0] * Vec2::from(uvs[a])
                        + weights[1] * Vec2::from(uvs[b])
                        + weights[2] * Vec2::from(uvs[c]);
                    let texel = (uv.fract_gl() * 16.).floor().as_ivec2();
                    let cell = DrawnCell {
                        normal: normal.round().as_ivec3().into(),
                        plane: (positions[a][across] * 9.).round() as i32,
                        cell: [u, v],
                        tile: tiles[a],
                        color: colors[a],
                        texel: texel.into(),
                    };
                    *cells.entry(cell).or_default() += 1;
                }
            }
        }
        cells
    }

    /// The weights of the corners of a triangle at `point`, `None` outside it.
    fn barycentric([a, b, c]: [Vec2; 3], point: Vec2) -> Option<[f32; 3]> {
        let area = (b - a).perp_dot(c - a);
        let weight_b = (point - a).perp_dot(c - a) / area;
        let weight_c = (b - a).perp_dot(point - a) / area;
        let weight_a = 1. - weight_b - weight_c;
        [weight_a, weight_b, weight_c]
            .iter()
            .all(|weight| *weight >= 0.)
            .then_some([weight_a, weight_b, weight_c])
    }

    #[test]
    fn merged_faces_draw_the_same_texels_on_the_same_blocks_as_one_square_per_face() {
        let tiles: HashMap<String, u32> = ["_Default", "Grass", "GrassTop", "OakLog", "OakLogTop"]
            .into_iter()
            .chain((0..10).map(|_| "DestroyStage"))
            .enumerate()
            .map(|(index, name)| match name {
                "DestroyStage" => (format!("DestroyStage{}", index - 5), index as u32),
                _ => (name.to_string(), index as u32),
            })
            .collect();
        let mut water = 0;
        // A snow plain, then the shallow sea along a coast, with its water
        for center in [IVec3::new(-22, 4, 29), IVec3::new(-21, 3, 15)] {
            let mut world = ChunkMap::default();
            for chunk_pos in std::iter::once(center).chain(SIX_OFFSETS.map(|o| center + o)) {
                world.insert_chunk(chunk_pos, server::generate_chunk(chunk_pos, 42));
            }
            // A block being broken, and a turned one: neither is merged
            let surface = |x, z| {
                let column = center * CHUNK_SIZE + IVec3::new(x, 0, z);
                (0..CHUNK_SIZE)
                    .rev()
                    .map(|y| column.with_y(column.y + y))
                    .find(|pos| world.get_block(*pos).is_some())
                    .expect("the chunk has ground")
            };
            let (cracked, turned) = (surface(5, 5), surface(9, 3));
            let mut block = *world.get_block(cracked).unwrap();
            block.breaking_progress = 30;
            world.set_block(cracked, block);
            let mut block = *world.get_block(turned).unwrap();
            block.direction = BlockDirection::Right;
            world.set_block(turned, block);

            let chunk = world.chunk(center).unwrap();
            let prior = &mut crate::world::lighting::TerrainPrior::new(None);
            let volume = LightVolume::of_chunks(&world, &[center], prior);
            let lighting = Lighting {
                volume: &volume,
                smooth: true,
                merge_dark: false,
            };
            let merged = mesh_chunk(
                &world,
                chunk,
                &center,
                &BlockLooks::new(&tiles),
                lighting,
                true,
            );
            let squares = mesh_chunk(
                &world,
                chunk,
                &center,
                &BlockLooks::new(&tiles),
                lighting,
                false,
            );
            assert!(vertices(&merged.solid_mesh) < vertices(&squares.solid_mesh));
            water += vertices(&squares.liquid_mesh);
            for (merged, squares) in [
                (&merged.solid_mesh, &squares.solid_mesh),
                (&merged.liquid_mesh, &squares.liquid_mesh),
            ] {
                assert_eq!(drawn_cells(merged), drawn_cells(squares), "{center}");
            }
        }
        assert!(water > 0, "the shore has water");
    }

    #[test]
    fn a_block_the_looks_were_not_made_with_looks_like_debug() {
        let mut looks = BlockLooks::new(&HashMap::from([("_Default".to_string(), 0)]));
        looks.looks.truncate(BlockId::Stone.index());
        assert!(std::ptr::eq(
            looks.get(BlockId::Magma),
            looks.get(BlockId::Debug)
        ));
        assert!(!std::ptr::eq(
            looks.get(BlockId::Dirt),
            looks.get(BlockId::Debug)
        ));
    }

    #[test]
    fn each_face_of_the_cube_is_the_cube_face_of_its_side() {
        for (index, face) in CUBE.faces.iter().enumerate() {
            assert_eq!(cube_face(&face.direction), Some(index));
        }
    }

    /// The faces of the water around a plant of the sea are merged as the faces of the cube they
    /// are, whatever their place in its shape.
    #[test]
    fn a_plant_of_the_sea_out_of_the_water_draws_its_six_faces_of_water_merged_or_not() {
        for plant in [BlockId::Kelp, BlockId::Seagrass] {
            let mut chunk = Chunk::new();
            chunk.set(IVec3::ONE, BlockData::new(plant, BlockDirection::Front));
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, chunk.clone());
            let tiles = HashMap::from([("_Default".to_string(), 0)]);
            let lighting = Lighting {
                volume: &LightVolume::open_sky(),
                smooth: true,
                merge_dark: false,
            };
            let mesh = |merge| {
                let looks = BlockLooks::new(&tiles);
                mesh_chunk(&world, &chunk, &IVec3::ZERO, &looks, lighting, merge)
            };
            let (merged, squares) = (mesh(true), mesh(false));

            let water = drawn_cells(&merged.liquid_mesh);
            assert_eq!(water.values().sum::<usize>(), 6, "{plant:?}");
            assert_eq!(water, drawn_cells(&squares.liquid_mesh), "{plant:?}");
            assert_eq!(
                vertices(&merged.solid_mesh),
                vertices(&squares.solid_mesh),
                "{plant:?}: the plant"
            );
            assert!(vertices(&merged.solid_mesh) > 0, "{plant:?}");
        }
    }

    #[test]
    fn a_floor_of_one_block_is_one_rectangle_on_each_side() {
        let floor: Vec<_> = (0..CHUNK_SIZE)
            .flat_map(|x| (0..CHUNK_SIZE).map(move |z| (IVec3::new(x, 0, z), BlockId::Stone)))
            .collect();
        let mesh = mesh_of(&floor).solid_mesh;
        assert_eq!(vertices(&mesh), 6 * 4);
        // The texture repeats on each block: across the top, the UVs go from 0 to 16
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            mesh.unwrap().attribute(Mesh::ATTRIBUTE_UV_0).cloned()
        else {
            panic!("no UVs");
        };
        let top = &uvs[..4];
        let span = |axis: usize| {
            let values = top.iter().map(|uv| uv[axis]);
            values.clone().fold(f32::MIN, f32::max) - values.fold(f32::MAX, f32::min)
        };
        assert!((span(0) - 16.).abs() < 0.01 && (span(1) - 16.).abs() < 0.01);
    }

    #[test]
    fn only_faces_that_look_the_same_merge() {
        // Stone, stone, dirt: two rectangles on top
        let row = mesh_of(&[
            (IVec3::new(0, 0, 0), BlockId::Stone),
            (IVec3::new(1, 0, 0), BlockId::Stone),
            (IVec3::new(2, 0, 0), BlockId::Dirt),
        ]);
        let tops = |mesh: &Option<Mesh>| {
            drawn_cells(mesh)
                .keys()
                .filter(|cell| cell.normal == [0, 1, 0])
                .count()
        };
        assert_eq!(tops(&row.solid_mesh), 3);
        assert_eq!(vertices(&row.solid_mesh), 4 * (2 + 2 + 2 + 2 + 2));

        // A level pool of water is one rectangle on top, but a sloping surface is not merged
        let pool = [IVec3::new(1, 1, 1), IVec3::new(2, 1, 1)].map(|pos| (pos, BlockId::Water));
        assert_eq!(top_vertices(&mesh_of(&walled(&pool)).liquid_mesh).len(), 4);
        assert_eq!(top_vertices(&mesh_of(&pool).liquid_mesh).len(), 2 * 4);
    }

    /// The bug caught: every battery of a chunk that faces north drawn with the bars of the first.
    #[test]
    fn blocks_of_one_id_in_two_states_keep_their_own_faces() {
        use shared::world::power::state;
        let tiles: HashMap<String, u32> = (0..=4)
            .map(|bars| (format!("BatteryFront{bars}"), 10 + bars))
            .chain([("_Default".to_string(), 0)])
            .collect();
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, Chunk::new());
        for (x, bars) in [(4, 1), (5, 3)] {
            let battery = BlockData {
                level: bars & state::BARS,
                ..BlockData::new(BlockId::Battery, BlockDirection::Front)
            };
            world.set_block(IVec3::new(x, 4, 4), battery);
        }
        let chunk = world.chunk(IVec3::ZERO).unwrap();
        let mesh = generate_chunk_mesh(&world, chunk, &IVec3::ZERO, &BlockLooks::new(&tiles));
        let drawn = tiles_of(&mesh.solid_mesh.unwrap());
        assert!(drawn.contains(&11) && drawn.contains(&13), "{drawn:?}");
    }

    #[test]
    fn a_block_against_a_block_of_a_neighbouring_chunk_hides_that_face_on_every_side() {
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        let mut tiles = HashMap::new();
        tiles.insert("_Default".to_string(), 0);
        for offset in shared::world::SIX_OFFSETS {
            // A block on the face of the chunk turned to `offset`, and one beyond it
            let block = IVec3::splat(CHUNK_SIZE / 2) + offset * (CHUNK_SIZE / 2);
            let block = block.min(IVec3::splat(CHUNK_SIZE - 1));
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, Chunk::new());
            world.insert_chunk(offset, Chunk::new());
            world.set_block(block, stone);
            world.set_block(block + offset, stone);

            let chunk = world.chunk(IVec3::ZERO).unwrap();
            let mesh = generate_chunk_mesh(&world, chunk, &IVec3::ZERO, &BlockLooks::new(&tiles));
            assert_eq!(vertices(&mesh.solid_mesh), 5 * 4, "{offset}");
        }
    }

    /// The `UV_1` and normal of each vertex of the mesh of a lone grass block, drawn with
    /// `tiles`.
    fn grass_block_tiles(tiles: &[(&str, u32)]) -> Vec<([u16; 2], Vec3)> {
        let mut chunk = Chunk::new();
        chunk.set(
            IVec3::ONE,
            BlockData::new(BlockId::Grass, BlockDirection::Front),
        );
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, chunk.clone());
        let tiles = tiles
            .iter()
            .map(|(name, tile)| (name.to_string(), *tile))
            .collect();
        let mesh = generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
            .solid_mesh
            .unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("no UVs");
        };
        for uv in uvs {
            assert!(uv.iter().all(|c| 0. < *c && *c < 1.), "{uv:?}");
        }
        let Some(bevy::mesh::VertexAttributeValues::Unorm16x2(tiles)) = mesh.attribute(TILE) else {
            panic!("a chunk mesh has tiles");
        };
        tiles.iter().copied().zip(normals_of(&mesh)).collect()
    }

    #[test]
    fn each_vertex_names_the_block_texture_of_its_face_and_a_point_inside_it() {
        let tiles = [
            ("_Default", 0),
            ("Grass", 1),
            ("GrassTop", 2),
            ("Dirt", 3),
            ("GrassSideOverlay", 4),
        ];
        // The colour map of the grass, and the colour of the grass where the climate is not
        // known yet
        let grass = 1 | 1 << 2;
        for (tile, normal) in grass_block_tiles(&tiles) {
            // The top is coloured by the climate, the sides under their overlay, one more than
            // its tile, and the bottom is dirt
            let expected = match normal.y {
                1. => [2, grass],
                -1. => [3, 0],
                _ => [1, grass | (4 + 1) << 6],
            };
            assert_eq!(tile, expected, "normal {normal:?}");
        }
    }

    #[test]
    fn a_texture_pack_without_the_overlay_draws_the_sides_uncoloured() {
        let tiles = [("_Default", 0), ("Grass", 1), ("GrassTop", 2)];
        for (tile, normal) in grass_block_tiles(&tiles) {
            if normal.y == 0. {
                assert_eq!(tile, [1, 0], "normal {normal:?}");
            }
        }
    }

    #[test]
    fn an_item_keeps_its_colour_and_is_lit_as_under_the_sky_wherever_it_lies() {
        let tiles = HashMap::from([("_Default".to_string(), 0)]);
        let open_sky = item_light(Light {
            sky: MAX_LIGHT,
            block: 0,
        });
        assert_eq!(open_sky, FULL_LIGHT);
        for block in [BlockId::Grass, BlockId::OakLeaves] {
            let mesh = block_item_mesh(block, &BlockLooks::new(&tiles), open_sky).unwrap();
            let Some(bevy::mesh::VertexAttributeValues::Unorm16x2(tiles)) = mesh.attribute(TILE)
            else {
                panic!("no tiles");
            };
            // No colour map nor sway: the colour of the face, from bits 2 and 3, stays
            assert!(
                tiles.iter().all(|tile| tile[1] & !(3 << 2) == 0),
                "{block:?}"
            );
            assert!(tiles.iter().any(|tile| tile[1] == 1 << 2), "{block:?}");
            assert!(lights_of(&mesh).iter().all(|light| *light == FULL_LIGHT));
        }
    }

    /// A mover draws the faces of its blocks that show, none between two of its solid blocks.
    #[test]
    fn a_mover_hides_the_faces_between_its_blocks() {
        let tiles = HashMap::from([("_Default".to_string(), 0)]);
        let looks = BlockLooks::new(&tiles);
        let cell = |x| shared::world::MoverCell {
            at: IVec3::new(x, 0, 0),
            block: BlockId::Stone,
        };
        let one = mover_mesh(&[cell(0)], &looks, FULL_LIGHT).unwrap();
        let two = mover_mesh(&[cell(0), cell(1)], &looks, FULL_LIGHT).unwrap();
        // two cubes side by side: twice the faces of one, less the two they share
        assert_eq!(
            two.count_vertices() * 6,
            one.count_vertices() * 10,
            "the faces between them are hidden"
        );
    }

    /// An item in a cave lit by a torch takes the light of its cell, as the blocks around (#187).
    #[test]
    fn an_item_takes_the_light_of_its_cell() {
        let tiles = HashMap::from([("_Default".to_string(), 0)]);
        let cave = item_light(Light { sky: 0, block: 12 });
        assert_eq!(cave, [0, 204, u8::MAX, u8::MAX]);
        let mesh = block_item_mesh(BlockId::Stone, &BlockLooks::new(&tiles), cave).unwrap();
        assert!(lights_of(&mesh).iter().all(|light| *light == cave));
    }

    /// The mesh of `blocks` in the chunk at the origin, lit by their light.
    fn lit_mesh_of(blocks: &[(IVec3, BlockId)]) -> ChunkMeshResponse {
        let mut chunk = Chunk::new();
        for (position, id) in blocks {
            chunk.set(*position, BlockData::new(*id, BlockDirection::Front));
        }
        let mut world = ChunkMap::default();
        world.insert_chunk(IVec3::ZERO, chunk.clone());
        let tiles = HashMap::from([("_Default".to_string(), 0)]);
        generate_lit_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
    }

    /// The light of the vertices of the faces of `mesh` that look along `normal`, by position.
    fn lights_toward(mesh: &Mesh, normal: Vec3) -> Vec<(Vec3, [u8; 4])> {
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("a chunk mesh has positions");
        };
        positions
            .iter()
            .zip(normals_of(mesh))
            .zip(lights_of(mesh))
            .filter(|((_, n), _)| n.distance(normal) < 0.01)
            .map(|((position, _), light)| (Vec3::from(*position), light))
            .collect()
    }

    #[test]
    fn a_face_is_lit_by_the_cell_in_front_of_it() {
        // A slab of stone, a block thick: its top is under the sky, its bottom too, through
        // the air around the chunk, but a level a block darker
        let mut blocks = Vec::new();
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                blocks.push((IVec3::new(x, 8, z), BlockId::Stone));
            }
        }
        let mesh = lit_mesh_of(&blocks).solid_mesh.unwrap();
        for (_, light) in lights_toward(&mesh, Vec3::Y) {
            assert_eq!(light, [255, 0, 255, 255]);
        }
        let below = lights_toward(&mesh, Vec3::NEG_Y);
        let darkest = below.iter().map(|(_, light)| light[0]).min().unwrap();
        assert!(darkest < 255 - 6 * 17, "{darkest}");
        // From the edge, where the sky comes in, to the middle
        let at = |x: f32| below.iter().find(|(p, _)| p.x == x && p.z == 8.).unwrap().1[0];
        assert!(at(0.) > at(4.) && at(4.) > at(8.));
    }

    #[test]
    fn a_corner_against_two_walls_is_shaded_and_lit_by_the_open_cells_only() {
        // A floor block with walls along -x and -z above it
        let mesh = lit_mesh_of(&[
            (IVec3::new(5, 5, 5), BlockId::Stone),
            (IVec3::new(4, 6, 5), BlockId::Stone),
            (IVec3::new(5, 6, 4), BlockId::Stone),
        ])
        .solid_mesh
        .unwrap();
        let top: Vec<_> = lights_toward(&mesh, Vec3::Y)
            .into_iter()
            .filter(|(p, _)| p.y == 6. && (5. ..=6.).contains(&p.x) && (5. ..=6.).contains(&p.z))
            .collect();
        let corner = |x: f32, z: f32| top.iter().find(|(p, _)| p.x == x && p.z == z).unwrap().1;
        // Both sides blocked: the darkest corner, lit by the cell in front only
        assert_eq!(corner(5., 5.), [255, 0, 0, 255]);
        // One side blocked
        assert_eq!(corner(6., 5.)[2], 170);
        assert_eq!(corner(5., 6.)[2], 170);
        // In the open
        assert_eq!(corner(6., 6.)[2], 255);
    }

    #[test]
    fn faces_lit_alike_merge_and_shaded_ones_stay_squares() {
        // A floor of 4 blocks in a row, a wall along one end of it
        let row: Vec<_> = (0..4)
            .map(|x| (IVec3::new(x + 2, 5, 5), BlockId::Stone))
            .collect();
        let open = lit_mesh_of(&row).solid_mesh.unwrap();
        assert_eq!(lights_toward(&open, Vec3::Y).len(), 4);
        let mut walled = row.clone();
        walled.push((IVec3::new(1, 6, 5), BlockId::Stone));
        let walled = lit_mesh_of(&walled).solid_mesh.unwrap();
        // The square next to the wall stands apart, shaded on one side: the rest merge
        let tops: Vec<_> = lights_toward(&walled, Vec3::Y)
            .into_iter()
            .filter(|(p, _)| p.y == 6. && p.x >= 2.)
            .collect();
        assert_eq!(tops.len(), 8);
    }

    /// The floor of a cave of 6 by 6 blocks, 2 high, in a chunk of stone, and its light, with
    /// the dark faces merged or not: open to the sky through a shaft in its ceiling if `open`.
    fn cave_floor(open: bool, merge_dark: bool) -> Vec<(Vec3, [u8; 4])> {
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.fill_box(IVec3::ZERO, IVec3::splat(15), BlockId::Stone);
        let cave = (IVec3::new(5, 5, 5), IVec3::new(10, 6, 10));
        let mut hollow = |(min, max): (IVec3, IVec3)| {
            for x in min.x..=max.x {
                for y in min.y..=max.y {
                    for z in min.z..=max.z {
                        world.remove_block(IVec3::new(x, y, z));
                    }
                }
            }
        };
        hollow(cave);
        if open {
            hollow((IVec3::new(7, 7, 7), IVec3::new(7, 15, 7)));
        }
        let chunk = world.chunk(IVec3::ZERO).unwrap().clone();
        let prior = &mut super::super::lighting::TerrainPrior::new(None);
        let volume = LightVolume::of_chunks(&world, &[IVec3::ZERO], prior);
        let lighting = Lighting {
            volume: &volume,
            smooth: true,
            merge_dark,
        };
        let tiles = HashMap::from([("_Default".to_string(), 0)]);
        let looks = BlockLooks::new(&tiles);
        let mesh = mesh_chunk(&world, &chunk, &IVec3::ZERO, &looks, lighting, true);
        lights_toward(&mesh.solid_mesh.unwrap(), Vec3::Y)
            .into_iter()
            .filter(|(p, _)| p.y == 5.)
            .collect()
    }

    #[test]
    fn the_dark_faces_merge_across_their_shading_only_when_asked_and_drawn_without_it() {
        // Its corners along the walls are shaded: it stays in several rectangles
        let shaded = cave_floor(false, false);
        assert!(shaded.iter().all(|(_, light)| is_dark(*light)));
        assert!(shaded.iter().any(|(_, light)| light[2] < 255));
        assert!(shaded.len() > 4, "{}", shaded.len());
        // One rectangle, unshaded
        let merged = cave_floor(false, true);
        assert_eq!(merged.len(), 4);
        assert!(merged.iter().all(|(_, light)| *light == DARK));
    }

    #[test]
    fn a_floor_some_light_reaches_is_shaded_as_ever_with_the_dark_faces_merged() {
        let lit = cave_floor(true, false);
        assert!(lit.iter().any(|(_, light)| !is_dark(*light)));
        assert_eq!(cave_floor(true, true), lit);
    }

    #[test]
    fn a_square_is_split_across_its_brightest_corners() {
        // `CLOCKWISE` splits across the corners 0 and 2
        assert_eq!(square_corners(&[0, 1, 2, 2, 3, 0]), Some([0, 1, 2, 3]));
        assert_eq!(square_corners(&[3, 0, 1, 1, 2, 3]), Some([3, 0, 1, 2]));
        assert_eq!(square_corners(&[0, 5, 7, 7, 5, 0]), None);

        let face = &CUBE.faces[0];
        let dark = [255, 0, 0, 255];
        let bright = FULL_LIGHT;
        let mut mesh = MeshCreator::default();
        mesh.push_face(
            face,
            0,
            None,
            Vec3::ZERO,
            &BlockDirection::Front,
            &[dark, bright, dark, bright],
        );
        // Split across the bright corners 1 and 3, which both triangles share
        let shared: Vec<_> = mesh.indices[..3]
            .iter()
            .filter(|i| mesh.indices[3..].contains(i))
            .collect();
        assert_eq!(shared, [&1, &3]);
        // Each triangle keeps the winding of the face
        let normal = |t: &[u32]| {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(mesh.vertices[t[k] as usize]));
            (b - a).cross(c - a).normalize()
        };
        assert_eq!(normal(&mesh.indices[..3]), normal(&face.indices[..3]));
        assert_eq!(normal(&mesh.indices[3..]), normal(&mesh.indices[..3]));
    }

    #[test]
    fn swaying_faces_never_merge() {
        let leaves: Vec<_> = (0..4)
            .map(|x| (IVec3::new(x + 2, 5, 5), BlockId::OakLeaves))
            .collect();
        let mesh = mesh_of(&leaves).solid_mesh.unwrap();
        assert_eq!(lights_toward(&mesh, Vec3::Y).len(), 4 * 4);
    }

    const DIRECTIONS: [BlockDirection; 4] = [
        BlockDirection::Front,
        BlockDirection::Right,
        BlockDirection::Back,
        BlockDirection::Left,
    ];

    #[test]
    fn a_turned_shape_turns_about_the_centre_of_its_cell_with_its_normals() {
        // the front face of a cube, at z = 0, looking toward -Z
        let front = &CUBE.faces[2];
        for direction in DIRECTIONS {
            let mut mesh = MeshCreator::default();
            mesh.push_face(front, 0, None, Vec3::ZERO, &direction, &[FULL_LIGHT; 4]);
            let side = direction.offset().as_vec3();
            for (vertex, normal) in mesh.vertices.iter().zip(&mesh.normals) {
                let vertex = Vec3::from(*vertex);
                assert!(
                    vertex.min_element() > -1e-6 && vertex.max_element() < 1. + 1e-6,
                    "{direction:?}: {vertex} out of the cell"
                );
                let across = (vertex - 0.5).dot(side);
                assert!((across - 0.5).abs() < 1e-6, "{direction:?}: {vertex}");
                assert_eq!(*normal, super::normal(&side.into()), "{direction:?}");
            }
        }
    }

    /// The position of each vertex of `mesh`.
    fn positions_of(mesh: &Mesh) -> Vec<Vec3> {
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("a chunk mesh has positions");
        };
        positions.iter().map(|p| Vec3::from(*p)).collect()
    }

    #[test]
    fn a_vine_lies_against_the_block_that_holds_it_and_hides_none_of_its_faces() {
        let tiles = HashMap::from([("_Default".to_string(), 0), ("Vine".to_string(), 1)]);
        let stone = IVec3::splat(5);
        for direction in DIRECTIONS {
            let vine = stone - direction.offset();
            let mut chunk = Chunk::new();
            chunk.set(stone, BlockData::new(BlockId::Stone, BlockDirection::Front));
            chunk.set(vine, BlockData::new(BlockId::Vine, direction));
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, chunk.clone());
            let mesh = generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
                .solid_mesh
                .unwrap();

            let side = direction.offset().as_vec3();
            let centre = vine.as_vec3() + 0.5;
            let mut stone_faces = 0;
            let vertices = positions_of(&mesh).into_iter().zip(normals_of(&mesh));
            for ((position, normal), tile) in vertices.zip(tiles_of(&mesh)) {
                if tile == 0 {
                    stone_faces += 1;
                    continue;
                }
                // in the vine's cell, 1/16 off the stone, seen from both sides
                let offset = position - centre;
                assert!(offset.abs().max_element() <= 0.5 + 1e-6, "{direction:?}");
                let gap = 0.5 - offset.dot(side);
                assert!((gap - VINE_GAP).abs() < 1e-6, "{direction:?}: {gap}");
                assert!((normal.dot(side).abs() - 1.).abs() < 0.01, "{direction:?}");
            }
            // every face of the stone, the one behind the vine too
            assert_eq!(stone_faces, 6 * 4, "{direction:?}");
            assert_eq!(mesh.count_vertices(), 6 * 4 + 8, "{direction:?}");
        }
    }

    #[test]
    fn a_cocoa_pod_hangs_against_the_log_that_holds_it_and_hides_none_of_its_faces() {
        let tiles = HashMap::from([("_Default".to_string(), 0), ("Cocoa".to_string(), 1)]);
        let log = IVec3::splat(5);
        for direction in DIRECTIONS {
            let pod = log - direction.offset();
            let mut chunk = Chunk::new();
            chunk.set(
                log,
                BlockData::new(BlockId::JungleLog, BlockDirection::Front),
            );
            chunk.set(pod, BlockData::new(BlockId::Cocoa, direction));
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, chunk.clone());
            let mesh = generate_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
                .solid_mesh
                .unwrap();

            let side = direction.offset().as_vec3();
            let centre = pod.as_vec3() + 0.5;
            let (mut log_vertices, mut toward_the_log, mut on_the_log) = (0, 0, 0);
            let vertices = positions_of(&mesh).into_iter().zip(normals_of(&mesh));
            for ((position, normal), tile) in vertices.zip(tiles_of(&mesh)) {
                if tile == 0 {
                    log_vertices += 1;
                    continue;
                }
                let offset = position - centre;
                assert!(offset.abs().max_element() <= 0.5 + 1e-6, "{direction:?}");
                let gap = 0.5 - offset.dot(side);
                // the face of the pod toward the log, 1/16 off it
                if normal.dot(side) > 0.99 {
                    assert!((gap - 1. / 16.).abs() < 1e-6, "{direction:?}: {gap}");
                    toward_the_log += 1;
                }
                on_the_log += usize::from(gap.abs() < 1e-6);
            }
            assert_eq!(toward_the_log, 4, "{direction:?}");
            // the edge of each square of the stem
            assert_eq!(on_the_log, 2 * 2, "{direction:?}");
            // every face of the log, the one behind the pod too
            assert_eq!(log_vertices, 6 * 4, "{direction:?}");
            assert_eq!(mesh.count_vertices(), 6 * 4 + 8 * 4, "{direction:?}");
        }
    }

    #[test]
    fn a_turned_block_hides_and_lights_each_side_by_the_side_it_is_turned_to() {
        let tiles = HashMap::from([
            ("_Default".to_string(), 0),
            ("Furnace".to_string(), 1),
            ("FurnaceTop".to_string(), 1),
            ("FurnaceBottom".to_string(), 1),
            ("FurnaceSide".to_string(), 1),
        ]);
        let (furnace, stone) = (IVec3::splat(5), IVec3::new(5, 5, 4));
        for direction in DIRECTIONS {
            let mut chunk = Chunk::new();
            chunk.set(stone, BlockData::new(BlockId::Stone, BlockDirection::Front));
            chunk.set(furnace, BlockData::new(BlockId::Furnace, direction));
            let mut world = ChunkMap::default();
            world.insert_chunk(IVec3::ZERO, chunk.clone());
            let mesh =
                generate_lit_chunk_mesh(&world, &chunk, &IVec3::ZERO, &BlockLooks::new(&tiles))
                    .solid_mesh
                    .unwrap();

            let mut sides = std::collections::HashSet::new();
            let vertices = normals_of(&mesh).into_iter().zip(lights_of(&mesh));
            for ((normal, light), tile) in vertices.zip(tiles_of(&mesh)) {
                if tile != 1 {
                    continue;
                }
                // the side against the stone is hidden, the others are lit by the air
                assert!(normal.dot(Vec3::NEG_Z) < 0.99, "{direction:?}");
                assert!(light[0] > 0, "{direction:?}: {normal} {light:?}");
                sides.insert(normal.round().as_ivec3());
            }
            assert_eq!(sides.len(), 5, "{direction:?}");
        }
    }

    #[test]
    fn a_chunk_mesh_has_no_tangents_as_no_normal_map_reads_them() {
        let mesh = mesh_of(&[(IVec3::ONE, BlockId::Stone)]).solid_mesh.unwrap();
        assert!(mesh.attribute(Mesh::ATTRIBUTE_TANGENT).is_none());
    }

    #[test]
    fn a_block_without_any_texture_is_not_drawn_instead_of_panicking() {
        assert_eq!(cracked_stone_mesh(&HashMap::new(), 0), 0);
    }
}
