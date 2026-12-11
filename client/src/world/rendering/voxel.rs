use crate::constants::{GRASS_COLOR, WATER_COLOR};
use bevy::math::bounding::Aabb3d;
use bevy::math::{IVec3, Vec3};
pub use shared::content::Sway;
use shared::content::{Shape, Tint};
use shared::vehicles::parts::{self, PartKind};
use shared::world::blocks::{
    BEDROLL, DOOR, HANGING_LANTERN, LANTERN, OPEN_DOOR, SIGN, SLAB, STAIR_BACK, TRAPDOOR,
};
use shared::world::decor::{CARPET, FLOWER_POT, ITEM_FRAME, PAINTING};
use shared::world::power::PowerKind;
use shared::world::signal::{state, DIODE, SENSOR};
use shared::world::{
    BlockData, BlockDirection, BlockHitbox, BlockId, Decor, DecorKind, Form, Palette, SignalKind,
    VINE_GAP,
};

/// Specifies which position in the voxel this face occupies
///
/// These faces do not render under certain circumstances to preserve resources
#[derive(Clone)]
pub enum FaceDirection {
    /// The face is at the top of the voxel. Won't render if the block above this one is full
    Top,
    /// The face is at the bottom of the voxel. Won't render if the block under this one is full
    Bottom,
    /// The face is at the front of the voxel. Won't render if the block in front of this one is full
    Front,
    /// The face is at the back of the voxel. Won't render if the block behind this one is full
    Back,
    /// The face is at the right of the voxel. Won't render if the block at the right of this one is full
    Right,
    /// The face is at the left of the voxel. Won't render if the block at the left of this one is full
    Left,
    /// The face is inside of the voxel. Will always render, except if the block is hidden on _all_ 6 sides
    Inset,
}

/// Which colour map of the texture pack colours a face, from the climate of its column: see
/// `climate.rs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BiomeTint {
    /// The face keeps the colour of its vertices.
    #[default]
    None,
    Grass,
    Foliage,
}

impl BiomeTint {
    /// The number that names the colour map in `UV_1.y` of a chunk mesh, as `chunk.wgsl` reads it.
    pub fn index(self) -> u16 {
        match self {
            BiomeTint::None => 0,
            BiomeTint::Grass => 1,
            BiomeTint::Foliage => 2,
        }
    }
}

/// The colour a face is drawn with where no colour map colours it: one of the few that
/// `chunk.wgsl` holds, by `index` (`ChunkShading::palette`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FaceColor {
    #[default]
    White,
    Grass,
    Water,
    /// The water's colour, on the faces of falling water, which `chunk.wgsl` streaks down.
    Falling,
}

impl FaceColor {
    /// Every colour, in the order of their indices.
    pub const ALL: [FaceColor; 4] = [
        FaceColor::White,
        FaceColor::Grass,
        FaceColor::Water,
        FaceColor::Falling,
    ];

    /// The number that names the colour in `UV_1.y` of a chunk mesh, as `chunk.wgsl` reads it.
    pub fn index(self) -> u16 {
        self as u16
    }

    pub fn rgba(self) -> [f32; 4] {
        match self {
            FaceColor::White => [1.0; 4],
            FaceColor::Grass => GRASS_COLOR,
            FaceColor::Water | FaceColor::Falling => WATER_COLOR,
        }
    }
}

/// Structure for cube voxel rendering
#[derive(Clone)]
pub struct Face {
    pub direction: FaceDirection,
    pub vertices: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub texture: String,
    /// The colour of the face where no colour map colours it: an item keeps it.
    pub color: FaceColor,
    /// The colour map that replaces `color` in the world, where the climate is known.
    pub biome_tint: BiomeTint,
    /// A texture drawn over `texture`, as the second element of a Minecraft model: the colour
    /// of the face, `color` or from its colour map, then colours the overlay only.
    pub overlay: Option<String>,
    pub sway: Sway,
}

impl Face {
    /// A flat square: four vertices that share one normal, split in two triangles by `indices`.
    fn quad(
        texture: &str,
        direction: FaceDirection,
        vertices: [[f32; 3]; 4],
        indices: [u32; 6],
        normal: [f32; 3],
        uvs: [[f32; 2]; 4],
    ) -> Self {
        Face {
            direction,
            vertices: vertices.to_vec(),
            indices: indices.to_vec(),
            normals: vec![normal; 4],
            uvs: uvs.to_vec(),
            texture: texture.to_string(),
            color: FaceColor::White,
            biome_tint: BiomeTint::None,
            overlay: None,
            sway: Sway::None,
        }
    }

    /// The face whose normal is `normal` of the box from `from` to `to` of a Minecraft block
    /// model, never culled, showing the part `[u1, v1, u2, v2]` of its texture as Minecraft
    /// does: `u1` on the left of the face seen from outside and `v1` at its top, the top of an
    /// upward face toward the north (-Z) and of a downward one toward the south.
    fn of_model(texture: &str, from: Vec3, to: Vec3, normal: Vec3, uvs: [f32; 4]) -> Self {
        let [u1, v1, u2, v2] = uvs;
        let right = if normal.y == 0. {
            Vec3::new(normal.z, 0., -normal.x)
        } else {
            Vec3::X
        };
        let up = normal.cross(right);
        // the corner of the box toward `side`, a mix of the three axes
        let corner = |side: Vec3| Vec3::select(side.cmpgt(Vec3::ZERO), to, from).to_array();
        let corners = [-right + up, right + up, right - up, -right - up];
        Face::quad(
            texture,
            FaceDirection::Inset,
            corners.map(|side| corner(normal + side)),
            // counter-clockwise seen from outside
            [0, 3, 2, 2, 1, 0],
            normal.to_array(),
            [[u1, v1], [u2, v1], [u2, v2], [u1, v2]],
        )
    }

    /// Colours the face with the colour map `biome_tint` in the world, and with `color` where the
    /// climate is not known.
    fn biome_tint(&mut self, biome_tint: BiomeTint, color: FaceColor) {
        self.color = color;
        self.biome_tint = biome_tint;
    }

    /// Takes the overlay away, for a texture pack without it: its colour went to the overlay
    /// only, so the face is not coloured either.
    pub fn remove_overlay(&mut self) {
        self.overlay = None;
        self.biome_tint(BiomeTint::None, FaceColor::White);
    }
}

/// Structure for voxel rendering
#[derive(Clone)]
pub struct VoxelShape {
    pub faces: Vec<Face>,
}

/// Index of the faces of `full_cube` whose texture differs on some blocks.
const TOP: usize = 0;
const BOTTOM: usize = 1;
const FRONT: usize = 2;

/// Whether `block` is a part of a vehicle facing up or down (`parts::facing`): its direction
/// only turns it about the vertical, and its front is drawn on its top or its bottom
/// (`VoxelShape::fronted`).
pub fn faces_up_or_down(block: &BlockData) -> bool {
    PartKind::of(block.id).is_some_and(PartKind::faces_six_ways) && parts::facing(block).y != 0
}

impl VoxelShape {
    /// Creates a VoxelShape based on the given BlockData, as its look says
    /// (`shared::content::Look`): the shape and the textures, then their tint and their sway.
    pub fn create_from_block(block: &BlockData) -> VoxelShape {
        // A bedroll is a half of a bed, its head or its foot (`bed`)
        if block.id.is_bedroll() {
            return Self::bed(block);
        }
        // The furniture is drawn as a family of its own, as its kind says (`of_decor`)
        if let Some(decor) = block.id.decor() {
            return Self::of_decor(block.id, decor);
        }
        // The signal too, in the state its `level` holds (`of_signal`)
        if let Some(signal) = block.id.signal() {
            if let Some(shape) = Self::of_signal(block, signal.kind) {
                return shape;
            }
        }
        // The electricity too (`of_power`)
        if let Some(kind) = block.id.power() {
            if let Some(shape) = Self::of_power(block, kind) {
                return shape;
            }
        }
        let look = block.id.look();
        let texture = look.faces[0].as_str();
        if let Some(palette) = block.id.palette() {
            if palette.form != Form::Cube {
                return Self::of_palette(block.id, palette, texture);
            }
        }
        let shape = match look.shape {
            Shape::Cube => {
                let mut shape = Self::full_cube(block);
                for (face, texture) in shape.faces.iter_mut().zip(&look.faces) {
                    face.texture.clone_from(texture);
                }
                // A half of a large chest: the two are drawn as one chest, unturned as its
                // faces are, then turned with them
                match shared::world::joined_side_unturned(block) {
                    Some(step) => shape.joined_chest(step),
                    None => shape.fronted(block),
                }
            }
            Shape::Flora => Self::flora(block).textured(texture),
            Shape::Plate => Self::plate(block).textured(texture),
            Shape::Torch => Self::torch(block).textured(texture),
            Shape::WallTorch => Self::wall_torch(block).textured(texture),
            Shape::Pod => Self::pod(block).textured(texture),
            Shape::Box => Self::boxes(texture, &[Self::drawn_box(block.id)]),
            Shape::Fence => Self::arms(texture, 6., 10., &[(7., 9., 6., 9.), (7., 9., 12., 15.)]),
            Shape::Sign => {
                let post = Aabb3d {
                    min: Vec3::new(7., 0., 7.).to_vec3a() / 16.,
                    max: Vec3::new(9., 8., 9.).to_vec3a() / 16.,
                };
                Self::boxes(texture, &[SIGN, post])
            }
            Shape::Campfire => {
                let mut shape = Self::boxes(texture, &[Self::drawn_box(block.id)]);
                shape
                    .faces
                    .extend(Self::flora(block).textured("CampfireFlame").faces);
                shape
            }
        };
        let shape = shape
            .coloured(look.tint, look.overlay.as_deref())
            .swaying(look.sway);
        // The water around a plant of the sea (`VoxelShape::is_water_face`), then it
        if block.id.is_submerged() {
            shape.in_water()
        } else {
            shape
        }
    }

    /// The faces of a chest drawn as the half of a large chest whose other half is a `step`
    /// away, unturned (`joined_side_unturned`): its front (-Z) is a half of the front of a chest
    /// two blocks wide, its latch astride the two (`ChestLeft` and `ChestRight`), its back a
    /// half of a back without a latch (`ChestBackLeft` and `ChestBackRight`), its far end a side
    /// without a latch, and its top and bottom lose their rim toward the other half. A face is
    /// told which half it shows by the edge of its texture toward the other half. Two chests
    /// joined front to back, as before the joins asked for chests side by side, show their
    /// latches on their long sides.
    fn joined_chest(mut self, step: IVec3) -> Self {
        for face in self.faces.iter_mut() {
            let normal = Vec3::from(face.normals[0]).round().as_ivec3();
            if normal == -step {
                face.texture = "ChestSide".into();
                continue;
            }
            // against the other half, hidden
            if normal == step {
                continue;
            }
            // whether the edge of the texture where `edge` holds is toward the other half
            let toward = |edge: fn(&[f32; 2]) -> bool| {
                let corners: Vec<Vec3> = (face.vertices.iter().zip(&face.uvs))
                    .filter(|(_, uv)| edge(uv))
                    .map(|(vertex, _)| Vec3::from(*vertex))
                    .collect();
                !corners.is_empty()
                    && corners
                        .iter()
                        .all(|c| (*c - 0.5).dot(step.as_vec3()) > 0.25)
            };
            let right = toward(|uv| uv[0] == 1.);
            let left = toward(|uv| uv[0] == 0.);
            if normal == IVec3::Z && step.z == 0 {
                if right {
                    face.texture = "ChestBackLeft".into();
                } else if left {
                    face.texture = "ChestBackRight".into();
                }
            } else if normal.y == 0 {
                if right {
                    face.texture = "ChestLeft".into();
                } else if left {
                    face.texture = "ChestRight".into();
                }
            } else if right {
                face.texture = "ChestTopOpenRight".into();
            } else if left {
                face.texture = "ChestTopOpenLeft".into();
            }
        }
        self
    }

    /// A whole block whose front is drawn on its top or its bottom when it faces up or down
    /// (`faces_up_or_down`), and the texture of that side where its front was.
    fn fronted(mut self, block: &BlockData) -> Self {
        if faces_up_or_down(block) {
            let end = if parts::facing(block).y > 0 {
                TOP
            } else {
                BOTTOM
            };
            let front = self.faces[FRONT].texture.clone();
            self.faces[FRONT].texture = std::mem::replace(&mut self.faces[end].texture, front);
        }
        self
    }

    /// The box a block of `id` is drawn as in its cell: its collision, or its outline if it has
    /// none, the whole cell without either.
    fn drawn_box(id: BlockId) -> Aabb3d {
        let collision = match id.get_hitbox() {
            BlockHitbox::None => id.get_ray_hitbox(),
            hitbox => hitbox,
        };
        match collision {
            BlockHitbox::Aabb(hitbox) => hitbox,
            BlockHitbox::FullBlock | BlockHitbox::None => Aabb3d {
                min: Vec3::ZERO.to_vec3a(),
                max: Vec3::ONE.to_vec3a(),
            },
        }
    }

    /// Every face showing `texture`.
    fn textured(mut self, texture: &str) -> Self {
        for face in self.faces.iter_mut() {
            face.texture = texture.to_string();
        }
        self
    }

    /// The faces coloured as `tint` says: all of them, or with an `overlay` on the sides the
    /// top and the overlays only.
    fn coloured(mut self, tint: Tint, overlay: Option<&str>) -> Self {
        let (biome_tint, color) = match tint {
            Tint::None => return self,
            Tint::Grass => (BiomeTint::Grass, FaceColor::Grass),
            Tint::Foliage => (BiomeTint::Foliage, FaceColor::Grass),
            Tint::Green => (BiomeTint::None, FaceColor::Grass),
            Tint::Water => (BiomeTint::None, FaceColor::Water),
        };
        let Some(overlay) = overlay else {
            for face in self.faces.iter_mut() {
                face.biome_tint(biome_tint, color);
            }
            return self;
        };
        self.faces[TOP].biome_tint(biome_tint, color);
        for side in self.faces.iter_mut().skip(BOTTOM + 1) {
            side.biome_tint(biome_tint, color);
            side.overlay = Some(overlay.to_string());
        }
        self
    }

    /// A block of the palette that is not a whole block, showing `texture`: a slab, a stair, a
    /// low wall or a fence gate that of the block it is made of, a door or a trapdoor its own,
    /// open or shut, and a pane its glass.
    fn of_palette(id: BlockId, palette: Palette, texture: &str) -> VoxelShape {
        let of = |a: [f32; 3], b: [f32; 3]| Aabb3d {
            min: (Vec3::from(a) / 16.).to_vec3a(),
            max: (Vec3::from(b) / 16.).to_vec3a(),
        };
        match palette.form {
            Form::Slab => Self::boxes(texture, &[SLAB]),
            Form::Stairs => Self::boxes(texture, &[SLAB, STAIR_BACK]),
            Form::LowWall => Self::arms(texture, 4., 12., &[(5., 11., 0., 14.)]),
            Form::Door { open: false, .. } => Self::boxes(texture, &[DOOR]),
            Form::Door { open: true, .. } => Self::boxes(texture, &[OPEN_DOOR]),
            Form::Trapdoor { open: false } => Self::boxes(texture, &[TRAPDOOR]),
            Form::Trapdoor { open: true } => Self::boxes(texture, &[DOOR]),
            Form::FenceGate { open } => {
                // two posts, and between them two rails, swung back toward +Z once open
                let mut parts = vec![
                    of([0., 5., 7.], [2., 16., 9.]),
                    of([14., 5., 7.], [16., 16., 9.]),
                ];
                for (low, high) in [(6., 9.), (12., 15.)] {
                    if open {
                        parts.push(of([0., low, 9.], [2., high, 15.]));
                        parts.push(of([14., low, 9.], [16., high, 15.]));
                    } else {
                        parts.push(of([2., low, 7.], [14., high, 9.]));
                    }
                }
                Self::boxes(texture, &parts)
            }
            Form::Pane => Self::arms(texture, 7., 9., &[(7., 9., 0., 16.)]),
            Form::Cube => {
                Self::full_cube(&BlockData::new(id, shared::world::BlockDirection::Front))
            }
        }
    }

    /// A half of a bed (`decor::BED_HEAD`), as Minecraft draws it: a mattress 6/16 thick on two
    /// legs 3/16 high at the corners of its end, its top `decor::BED_HEIGHT` high. The head is
    /// toward +Z (the back of the cell, `decor::bed_head_step`), the foot toward -Z: the head
    /// shows the pillow on its top and the head board at its end, the foot the end of the
    /// blanket. Neither has a face where the two halves meet. Its faces are cut from the bed
    /// sheet of its colour (`tools/assetgen/generate_beds.py`).
    fn bed(block: &BlockData) -> VoxelShape {
        let head = block.level & shared::world::decor::BED_HEAD != 0;
        let half = if head { "Head" } else { "Foot" };
        let top = format!("{:?}{half}Top", block.id);
        let sides = format!("{:?}{half}Sides", block.id);
        let sixteenths = |v: [f32; 3]| Vec3::from(v) / 16.;
        let (from, to) = (sixteenths([0., 3., 0.]), sixteenths([16., 9., 16.]));
        // the side seen from the west is in the first six rows of `sides`, the east one its
        // mirror; the end in the next six
        let end = if head { Vec3::Z } else { Vec3::NEG_Z };
        let mut faces = vec![
            Face::of_model(&top, from, to, Vec3::Y, [0., 0., 1., 1.]),
            Face::of_model("BedBottom", from, to, Vec3::NEG_Y, [0., 0., 1., 1.]),
            Face::of_model(&sides, from, to, Vec3::NEG_X, [0., 0., 1., 6. / 16.]),
            Face::of_model(&sides, from, to, Vec3::X, [1., 0., 0., 6. / 16.]),
            Face::of_model(&sides, from, to, end, [0., 6. / 16., 1., 12. / 16.]),
        ];
        // The legs, at the corners of the end: their four sides side by side in `BedLeg`, their
        // bottom below the first
        let z = if head { 13. } else { 0. };
        for x in [0., 13.] {
            let (from, to) = (sixteenths([x, 0., z]), sixteenths([x + 3., 3., z + 3.]));
            let leg_sides = [Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X];
            for (k, normal) in leg_sides.into_iter().enumerate() {
                let u = 3. * k as f32 / 16.;
                faces.push(Face::of_model(
                    "BedLeg",
                    from,
                    to,
                    normal,
                    [u, 0., u + 3. / 16., 3. / 16.],
                ));
            }
            faces.push(Face::of_model(
                "BedLeg",
                from,
                to,
                Vec3::NEG_Y,
                [0., 3. / 16., 3. / 16., 6. / 16.],
            ));
        }
        VoxelShape { faces }
    }

    /// A block of the furniture: a bedroll, a carpet, a pot, a frame, a canvas, a banner or a
    /// lantern shows its own texture, or that of its wool, on its box; a table and a chair are
    /// made of boxes of the planks of their wood, the chair's back on the back of its cell; a
    /// bookshelf is a whole block with planks above and below.
    fn of_decor(id: BlockId, decor: Decor) -> VoxelShape {
        let own = format!("{id:?}");
        let base = format!("{:?}", decor.base);
        let of = |a: [f32; 3], b: [f32; 3]| Aabb3d {
            min: (Vec3::from(a) / 16.).to_vec3a(),
            max: (Vec3::from(b) / 16.).to_vec3a(),
        };
        let legs = |near: f32, far: f32, height: f32| {
            [(near, near), (far, near), (near, far), (far, far)]
                .map(|(x, z)| of([x, 0., z], [x + 2., height, z + 2.]))
        };
        match decor.kind {
            DecorKind::Bedroll => Self::boxes(&own, &[BEDROLL]),
            DecorKind::Table => {
                let mut parts = vec![of([0., 13., 0.], [16., 16., 16.])];
                parts.extend(legs(1., 13., 13.));
                Self::boxes(&base, &parts)
            }
            DecorKind::Chair => {
                let mut parts = vec![
                    of([2., 6., 2.], [14., 8., 14.]),
                    of([2., 8., 12.], [14., 16., 14.]),
                ];
                parts.extend(legs(3., 11., 6.));
                Self::boxes(&base, &parts)
            }
            DecorKind::Bookshelf => {
                let mut shape = Self::full_cube(&BlockData::new(id, BlockDirection::Front));
                shape.faces[TOP].texture = base.clone();
                shape.faces[BOTTOM].texture = base;
                shape
            }
            DecorKind::Carpet => Self::boxes(&base, &[CARPET]),
            DecorKind::FlowerPot => Self::boxes(&own, &[FLOWER_POT]),
            DecorKind::ItemFrame => Self::boxes(&own, &[ITEM_FRAME]),
            DecorKind::Painting { .. } => Self::boxes(&own, &[PAINTING]),
            DecorKind::Banner => {
                let mut shape = Self::boxes(&own, &[of([2., 0., 1.], [14., 14., 2.])]);
                shape
                    .faces
                    .extend(Self::boxes("OakPlanks", &[of([1., 14., 0.], [15., 15., 2.])]).faces);
                shape
            }
            DecorKind::Lantern { hanging } => {
                let lantern = format!("{:?}", decor.item);
                Self::boxes(&lantern, &[if hanging { HANGING_LANTERN } else { LANTERN }])
            }
        }
    }

    /// A block of the signal, in the state its `level` holds (`signal::state`): a wire flat on
    /// the floor, a lever, a button and a plate, a sensor and the diodes as slabs, the rams and
    /// the ejector facing their way. `None` for a lamp, a whole block of its own texture.
    fn of_signal(block: &BlockData, kind: SignalKind) -> Option<VoxelShape> {
        let own = format!("{:?}", block.id);
        let level = block.level;
        let on = level & state::ON != 0;
        let of = |a: [f32; 3], b: [f32; 3]| Aabb3d {
            min: (Vec3::from(a) / 16.).to_vec3a(),
            max: (Vec3::from(b) / 16.).to_vec3a(),
        };
        let with = |texture: &str, boxes: &[Aabb3d]| Self::boxes(texture, boxes).faces;
        let vertical = level & state::VERTICAL;
        Some(match kind {
            SignalKind::Wire => {
                // brighter as it carries more
                let texture = match level.div_ceil(5) {
                    0 => "CopperWire".to_string(),
                    stage => format!("CopperWire{}", stage.min(3)),
                };
                let mut parts = vec![of([6., 0., 6.], [10., 1., 10.])];
                // the arms, toward -Z, +Z, -X and +X, as `arm_side` reads them
                parts.extend([
                    of([7., 0., 0.], [9., 1., 6.]),
                    of([7., 0., 10.], [9., 1., 16.]),
                    of([0., 0., 7.], [6., 1., 9.]),
                    of([10., 0., 7.], [16., 1., 9.]),
                ]);
                Self::boxes(&texture, &parts)
            }
            SignalKind::Lever => {
                let wall = level & state::ON_WALL != 0;
                let (base, handle) = match (wall, on) {
                    (false, false) => (
                        of([5., 0., 4.], [11., 2., 12.]),
                        of([7., 2., 4.], [9., 10., 6.]),
                    ),
                    (false, true) => (
                        of([5., 0., 4.], [11., 2., 12.]),
                        of([7., 2., 10.], [9., 10., 12.]),
                    ),
                    (true, false) => (
                        of([5., 4., 0.], [11., 12., 2.]),
                        of([7., 4., 2.], [9., 6., 10.]),
                    ),
                    (true, true) => (
                        of([5., 4., 0.], [11., 12., 2.]),
                        of([7., 10., 2.], [9., 12., 10.]),
                    ),
                };
                let mut faces = with("Cobblestone", &[base]);
                faces.extend(with("Lever", &[handle]));
                VoxelShape { faces }
            }
            SignalKind::Button { wooden } => {
                let depth = if on { 1. } else { 2. };
                let button = if level & state::ON_WALL != 0 {
                    of([5., 6., 0.], [11., 10., depth])
                } else {
                    of([5., 0., 6.], [11., depth, 10.])
                };
                Self::boxes(if wooden { "OakPlanks" } else { "Stone" }, &[button])
            }
            SignalKind::PressurePlate => {
                let height = if on { 0.5 } else { 1. };
                Self::boxes("Stone", &[of([1., 0., 1.], [15., height, 15.])])
            }
            SignalKind::LightSensor { .. } => {
                let mut shape = Self::boxes("LightSensorSide", &[SENSOR]);
                shape.faces[TOP].texture = own;
                shape
            }
            SignalKind::Relay | SignalKind::Inverter | SignalKind::Gauge => {
                let lit = match kind {
                    SignalKind::Gauge => level & state::GAUGE_POWER != 0,
                    _ => level & state::OUTPUT != 0,
                };
                let mut shape = Self::boxes("Stone", &[DIODE]);
                shape.faces[TOP].texture = if lit { own + "On" } else { own };
                let pins = match kind {
                    SignalKind::Relay => {
                        let z = 6. + 2. * f32::from(level & state::DELAY);
                        vec![
                            of([7., 2., 2.], [9., 5., 4.]),
                            of([7., 2., z], [9., 5., z + 2.]),
                        ]
                    }
                    SignalKind::Inverter => vec![of([7., 2., 7.], [9., 6., 9.])],
                    _ => {
                        let high = if level & state::SUBTRACT != 0 { 6. } else { 4. };
                        vec![of([7., 2., 2.], [9., high, 4.])]
                    }
                };
                shape.faces.extend(with("CopperBlock", &pins));
                shape
            }
            SignalKind::Lamp { .. } => return None,
            SignalKind::Ram { grappling } => {
                let mut shape = Self::full_cube(block);
                let front = if level & state::EXTENDED != 0 {
                    "RamInner".to_string()
                } else if grappling {
                    "GrapplingRam".to_string()
                } else {
                    "Ram".to_string()
                };
                // top, bottom, front, back, left, right
                let textures: [&str; 6] = match vertical {
                    state::UP => [
                        &front, "RamBack", "RamSide", "RamSide", "RamSide", "RamSide",
                    ],
                    state::DOWN => [
                        "RamBack", &front, "RamSide", "RamSide", "RamSide", "RamSide",
                    ],
                    _ => [
                        "RamSide", "RamSide", &front, "RamBack", "RamSide", "RamSide",
                    ],
                };
                for (face, texture) in shape.faces.iter_mut().zip(textures) {
                    face.texture = texture.into();
                }
                // the head of the side texture toward the front
                for (index, face) in shape.faces.iter_mut().enumerate() {
                    let turn: Option<fn([f32; 2]) -> [f32; 2]> = match (vertical, index) {
                        (state::DOWN, 2..) => Some(|[u, v]| [u, 1. - v]),
                        (state::UP | state::DOWN, _) => None,
                        (_, TOP) => Some(|[u, v]| [1. - u, 1. - v]),
                        (_, 4) => Some(|[u, v]| [1. - v, u]),
                        (_, 5) => Some(|[u, v]| [v, 1. - u]),
                        _ => None,
                    };
                    if let Some(turn) = turn {
                        face.uvs.iter_mut().for_each(|uv| *uv = turn(*uv));
                    }
                }
                shape
            }
            SignalKind::RamHead { grappling } => {
                let front = if grappling { "GrapplingRam" } else { "Ram" };
                let (plate, rod, face) = match vertical {
                    state::UP => (
                        of([0., 12., 0.], [16., 16., 16.]),
                        of([6., 0., 6.], [10., 12., 10.]),
                        TOP,
                    ),
                    state::DOWN => (
                        of([0., 0., 0.], [16., 4., 16.]),
                        of([6., 4., 6.], [10., 16., 10.]),
                        BOTTOM,
                    ),
                    _ => (
                        of([0., 0., 0.], [16., 16., 4.]),
                        of([6., 6., 4.], [10., 10., 16.]),
                        2,
                    ),
                };
                let mut faces = with("RamSide", &[plate]);
                faces[face].texture = front.into();
                faces.extend(with("RamSide", &[rod]));
                VoxelShape { faces }
            }
            SignalKind::Ejector => {
                let mut shape = Self::full_cube(block);
                let textures: [&str; 6] = match vertical {
                    state::UP => [
                        "EjectorVertical",
                        "FurnaceTop",
                        "FurnaceSide",
                        "FurnaceSide",
                        "FurnaceSide",
                        "FurnaceSide",
                    ],
                    state::DOWN => [
                        "FurnaceTop",
                        "EjectorVertical",
                        "FurnaceSide",
                        "FurnaceSide",
                        "FurnaceSide",
                        "FurnaceSide",
                    ],
                    _ => [
                        "FurnaceTop",
                        "FurnaceTop",
                        "Ejector",
                        "FurnaceSide",
                        "FurnaceSide",
                        "FurnaceSide",
                    ],
                };
                for (face, texture) in shape.faces.iter_mut().zip(textures) {
                    face.texture = texture.into();
                }
                shape
            }
            SignalKind::Rail { powered } => Self::rail(level, powered),
            // A bowl over a narrower body, and a spout down or toward the front
            SignalKind::Funnel => {
                let mut faces = with("FunnelOutside", &[of([0., 10., 0.], [16., 16., 16.])]);
                faces[TOP].texture = "FunnelTop".into();
                faces.extend(with("FunnelInside", &[of([2., 10., 2.], [14., 11., 14.])]));
                let spout = if vertical == state::DOWN {
                    of([6., 0., 6.], [10., 4., 10.])
                } else {
                    of([6., 4., 0.], [10., 8., 4.])
                };
                faces.extend(with(
                    "FunnelOutside",
                    &[of([4., 4., 4.], [12., 10., 12.]), spout],
                ));
                VoxelShape { faces }
            }
            // A belt two pixels high whose ribs run toward the front, still once stopped
            SignalKind::Conveyor => {
                let mut shape = Self::boxes("ConveyorSide", &[of([0., 0., 0.], [16., 2., 16.])]);
                shape.faces[TOP].texture = if level & state::LOCKED != 0 {
                    "ConveyorStill".into()
                } else {
                    "Conveyor".into()
                };
                shape.faces[BOTTOM].texture = "OakPlanks".into();
                shape
            }
            // a whole block with its blades in front, as its faces say
            SignalKind::Harvester => return None,
            // A slate socket on the block holding it, toward the front or down or up. The gem of
            // a lit crystal floats over it, drawn apart (`world::crystals`); the gem of one put
            // out rests on it, of its own dull texture
            SignalKind::GravityCrystal { lit } => {
                // `across` twice, then `depth` away from the block holding it
                let part = |a: [f32; 2], b: [f32; 2], depth: [f32; 2]| match vertical {
                    state::DOWN => of([a[0], depth[0], b[0]], [a[1], depth[1], b[1]]),
                    state::UP => of([a[0], 16. - depth[1], b[0]], [a[1], 16. - depth[0], b[1]]),
                    _ => of([a[0], b[0], depth[0]], [a[1], b[1], depth[1]]),
                };
                let mut faces = with("PolishedSlate", &[part([3., 13.], [3., 13.], [0., 1.])]);
                if !lit {
                    faces.extend(with(
                        &own,
                        &[
                            part([6., 10.], [6., 10.], [1., 9.]),
                            part([5., 11.], [5., 11.], [3., 7.]),
                        ],
                    ));
                }
                VoxelShape { faces }
            }
        })
    }

    /// A block of electricity in the state its `level` holds (`power::state`): the cable a knot
    /// with an arm to each of its six sides, live or not; the pole a post under a crossarm
    /// with its insulators; the breaker closed or open; the battery with its bars; the solar
    /// panel a slab; the rod a thin stem under a ball; the Tesla coil a base, a coil and a
    /// toroid; the ship plug and the shore socket their connector, lit or not. `None` for the
    /// whole blocks whose content faces suffice.
    fn of_power(block: &BlockData, kind: PowerKind) -> Option<VoxelShape> {
        use shared::world::power::{is_open, state};
        let level = block.level;
        let of = |a: [f32; 3], b: [f32; 3]| Aabb3d {
            min: (Vec3::from(a) / 16.).to_vec3a(),
            max: (Vec3::from(b) / 16.).to_vec3a(),
        };
        let with = |texture: &str, boxes: &[Aabb3d]| Self::boxes(texture, boxes).faces;
        // a whole block of the faces of its content, the front changed
        let cube_with_front = |front: String| {
            let mut shape = Self::full_cube(block);
            for (face, texture) in shape.faces.iter_mut().zip(&block.id.look().faces) {
                face.texture.clone_from(texture);
            }
            shape.faces[FRONT].texture = front;
            shape.fronted(block)
        };
        Some(match kind {
            PowerKind::Cable => {
                let texture = if level & state::LIVE != 0 {
                    "PowerCableLive"
                } else {
                    "PowerCable"
                };
                // the knot, then the arms toward -Z, +Z, -X, +X, +Y and -Y, as `arm_side`
                // reads them
                Self::boxes(
                    texture,
                    &[
                        of([6., 6., 6.], [10., 10., 10.]),
                        of([6., 6., 0.], [10., 10., 6.]),
                        of([6., 6., 10.], [10., 10., 16.]),
                        of([0., 6., 6.], [6., 10., 10.]),
                        of([10., 6., 6.], [16., 10., 10.]),
                        of([6., 10., 6.], [10., 16., 10.]),
                        of([6., 0., 6.], [10., 6., 10.]),
                    ],
                )
            }
            // the insulators hang under the ends of the crossarm, where the lines hold
            PowerKind::Pole => {
                let mut faces = with(
                    "PowerPole",
                    &[
                        of([6., 0., 6.], [10., 16., 10.]),
                        of([0., 13., 7.], [16., 15., 9.]),
                    ],
                );
                faces.extend(with(
                    "PowerPoleInsulator",
                    &[
                        of([1., 10., 7.], [3., 13., 9.]),
                        of([13., 10., 7.], [15., 13., 9.]),
                    ],
                ));
                VoxelShape { faces }
            }
            PowerKind::Breaker => cube_with_front(
                if is_open(level) {
                    "BreakerFrontOpen"
                } else {
                    "BreakerFront"
                }
                .to_string(),
            ),
            PowerKind::Battery => {
                cube_with_front(format!("BatteryFront{}", (level & state::BARS).min(4)))
            }
            PowerKind::Solar => {
                let mut shape = Self::boxes("SolarPanelSide", &[of([0., 0., 0.], [16., 8., 16.])]);
                shape.faces[TOP].texture = "SolarPanel".into();
                shape
            }
            PowerKind::Rod => Self::boxes(
                &format!("{:?}", block.id),
                &[
                    of([7., 0., 7.], [9., 12., 9.]),
                    of([6., 12., 6.], [10., 16., 10.]),
                ],
            ),
            PowerKind::Tesla => {
                let mut faces = with("TeslaCoilBase", &[of([0., 0., 0.], [16., 3., 16.])]);
                faces.extend(with("TeslaCoil", &[of([5., 3., 5.], [11., 12., 11.])]));
                faces.extend(with("TeslaCoilTop", &[of([2., 12., 2.], [14., 16., 14.])]));
                VoxelShape { faces }
            }
            // their connector lit while energy flows
            PowerKind::Plug | PowerKind::Socket => {
                let front = format!("{:?}Front", block.id);
                cube_with_front(if level & state::LIVE != 0 {
                    front + "Live"
                } else {
                    front
                })
            }
            PowerKind::Generator
            | PowerKind::Wind
            | PowerKind::WaterWheel
            | PowerKind::Induction
            | PowerKind::Drill
            | PowerKind::Regenerator
            | PowerKind::Motor
            | PowerKind::IonThruster => return None,
        })
    }

    /// A rail of the shape its `level` holds (`rails::RailShape`): a plate a pixel above the
    /// floor, seen from both sides, raised a block at the high end of a slope. The texture runs
    /// north to south, as Minecraft's (its top toward -Z); a curve joins south and east, and
    /// is mirrored for the others.
    fn rail(level: u8, powered: bool) -> VoxelShape {
        use shared::world::rails::{RailShape, POWERED};
        const LIFT: f32 = 1. / 16.;
        let shape = RailShape::of_level(level);
        let texture = match (powered, level & POWERED != 0) {
            (true, true) => "PoweredRailOn",
            (true, false) => "PoweredRail",
            _ if shape.is_curve() => "RailCorner",
            _ => "Rail",
        };
        // the part of the texture at the corner (x, z) of the cell
        let uv = |x: f32, z: f32| -> [f32; 2] {
            match shape {
                RailShape::EastWest | RailShape::AscendingEast | RailShape::AscendingWest => [z, x],
                RailShape::SouthWest => [1. - x, z],
                RailShape::NorthWest => [1. - x, 1. - z],
                RailShape::NorthEast => [x, 1. - z],
                _ => [x, z],
            }
        };
        let rise = shape.rises_toward();
        let height = |x: f32, z: f32| {
            let up = match rise {
                Some(side) if side.x > 0 => x,
                Some(side) if side.x < 0 => 1. - x,
                Some(side) if side.z > 0 => z,
                Some(_) => 1. - z,
                None => 0.,
            };
            up + LIFT
        };
        // south-west, south-east, north-east, north-west, as the top of a whole block
        let corners = [(0., 1.), (1., 1.), (1., 0.), (0., 0.)];
        let vertices = corners.map(|(x, z)| [x, height(x, z), z]);
        let uvs = corners.map(|(x, z)| uv(x, z));
        let normal = {
            let [a, b, c, _] = vertices.map(Vec3::from);
            (b - a).cross(c - a).normalize_or_zero()
        };
        let up = if normal.y < 0. { -normal } else { normal };
        let face = |indices, normal: Vec3| {
            Face::quad(
                texture,
                FaceDirection::Inset,
                vertices,
                indices,
                normal.to_array(),
                uvs,
            )
        };
        VoxelShape {
            faces: vec![face([0, 1, 2, 2, 3, 0], up), face([0, 3, 2, 2, 1, 0], -up)],
        }
    }

    /// Brings each top corner of the shape down to its height above the bottom, in blocks: the
    /// corner at `x` and `z` (each 0 or 1) at index `x + 2 * z`. A sloping top gets the normal
    /// of its mean slope.
    pub fn with_top_corners(mut self, heights: [f32; 4]) -> Self {
        for face in self.faces.iter_mut() {
            for vertex in face.vertices.iter_mut() {
                if vertex[1] == 1.0 {
                    vertex[1] = heights[vertex[0] as usize + 2 * vertex[2] as usize];
                }
            }
            if let FaceDirection::Top = face.direction {
                let [low_x_low_z, high_x_low_z, low_x_high_z, high_x_high_z] = heights;
                let slope_x = (high_x_low_z - low_x_low_z + high_x_high_z - low_x_high_z) / 2.;
                let slope_z = (low_x_high_z - low_x_low_z + high_x_high_z - high_x_low_z) / 2.;
                let normal = Vec3::new(-slope_x, 1., -slope_z).normalize();
                face.normals.fill(normal.into());
            }
        }
        self
    }

    /// The shape, and the faces of a cell of water around it, which come after its own.
    /// The water comes first, as the faces of a whole block do: the mesher merges the faces of
    /// a cube by their index in `full_cube`.
    fn in_water(mut self) -> Self {
        let water = BlockData::new(BlockId::Water, BlockDirection::Front);
        let mut faces = Self::full_cube(&water).tinted(FaceColor::Water).faces;
        faces.append(&mut self.faces);
        self.faces = faces;
        self
    }

    /// Whether `face` of the shape of a block of `id` is of the water around
    /// a plant of the sea: drawn with the liquids, while the plant is drawn with the blocks.
    pub fn is_water_face(id: BlockId, face: &Face) -> bool {
        id.is_submerged() && !matches!(face.direction, FaceDirection::Inset)
    }

    fn tinted(mut self, color: FaceColor) -> Self {
        for face in self.faces.iter_mut() {
            face.color = color;
        }
        self
    }

    fn swaying(mut self, sway: Sway) -> Self {
        for face in self.faces.iter_mut() {
            face.sway = sway;
        }
        self
    }

    /// The six faces of a unit cube, each with the texture named after the block, in the
    /// order top, bottom, front, back, left, right.
    pub fn full_cube(block: &BlockData) -> Self {
        // The texture as seen from outside the face, and mirrored
        const UVS: [[f32; 2]; 4] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        const MIRRORED_UVS: [[f32; 2]; 4] = [[1., 0.], [0., 0.], [0., 1.], [1., 1.]];
        const CLOCKWISE: [u32; 6] = [0, 1, 2, 2, 3, 0];

        let texture = &format!("{:?}", block.id);
        use FaceDirection::*;
        VoxelShape {
            faces: vec![
                Face::quad(
                    texture,
                    Top,
                    [[0., 1., 1.], [1., 1., 1.], [1., 1., 0.], [0., 1., 0.]],
                    CLOCKWISE,
                    [0., 1., 0.],
                    UVS,
                ),
                Face::quad(
                    texture,
                    Bottom,
                    [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
                    CLOCKWISE,
                    [0., -1., 0.],
                    MIRRORED_UVS,
                ),
                Face::quad(
                    texture,
                    Front,
                    [[1., 1., 0.], [0., 1., 0.], [0., 0., 0.], [1., 0., 0.]],
                    [0, 3, 2, 2, 1, 0],
                    [0., 0., -1.],
                    UVS,
                ),
                Face::quad(
                    texture,
                    Back,
                    [[1., 1., 1.], [0., 1., 1.], [0., 0., 1.], [1., 0., 1.]],
                    CLOCKWISE,
                    [0., 0., 1.],
                    MIRRORED_UVS,
                ),
                Face::quad(
                    texture,
                    Left,
                    [[0., 1., 1.], [0., 1., 0.], [0., 0., 0.], [0., 0., 1.]],
                    [3, 0, 1, 1, 2, 3],
                    [-1., 0., 0.],
                    MIRRORED_UVS,
                ),
                Face::quad(
                    texture,
                    Right,
                    [[1., 1., 0.], [1., 1., 1.], [1., 0., 1.], [1., 0., 0.]],
                    CLOCKWISE,
                    [1., 0., 0.],
                    MIRRORED_UVS,
                ),
            ],
        }
    }

    /// A stick standing in the middle of the block, as Minecraft's model of the torch: the
    /// texture on four planes two pixels apart, which show the stick and the flame from every
    /// side, under a cap and over a bottom cut from the texture.
    pub fn torch(block: &BlockData) -> VoxelShape {
        const NEAR: f32 = 7. / 16.;
        const FAR: f32 = 9. / 16.;
        const TOP: f32 = 10. / 16.;
        let mut shape = Self::full_cube(block);
        for face in shape.faces.iter_mut() {
            let across = Vec3::from(face.normals[0]).abs().max_position();
            for (vertex, uv) in face.vertices.iter_mut().zip(face.uvs.iter_mut()) {
                if across == 1 {
                    // The cap and the bottom: the middle of the stick
                    vertex[0] = NEAR + vertex[0] * (FAR - NEAR);
                    vertex[2] = NEAR + vertex[2] * (FAR - NEAR);
                    let first_row = if vertex[1] == 1. { 6. } else { 13. };
                    *uv = [(7. + uv[0] * 2.) / 16., (first_row + uv[1] * 2.) / 16.];
                    vertex[1] = vertex[1].min(TOP);
                } else {
                    vertex[across] = if vertex[across] == 0. { NEAR } else { FAR };
                }
            }
            face.direction = FaceDirection::Inset;
        }
        shape
    }

    /// The torch held on the front of its cell, toward -Z, as Minecraft's model of the wall
    /// torch: its foot in the block that holds it, 3.5 sixteenths up, the stick leaning out of
    /// it by 22.5°.
    pub fn wall_torch(block: &BlockData) -> VoxelShape {
        const FOOT: f32 = 3.5 / 16.;
        let (sin, cos) = 22.5_f32.to_radians().sin_cos();
        // about the X axis, the top toward +Z
        let lean = |y: f32, z: f32| [y * cos - z * sin, z * cos + y * sin];
        let mut shape = Self::torch(block);
        for face in shape.faces.iter_mut() {
            for vertex in face.vertices.iter_mut() {
                let [y, z] = lean(vertex[1], vertex[2] - 0.5);
                vertex[1] = y + FOOT;
                vertex[2] = z;
            }
            for normal in face.normals.iter_mut() {
                [normal[1], normal[2]] = lean(normal[1], normal[2]);
            }
        }
        shape
    }

    /// A plate across the cell, `VINE_GAP` off its front face, toward -Z, where the block that
    /// holds it lies: two squares back to back, one seen from each side.
    pub fn plate(block: &BlockData) -> VoxelShape {
        let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]].map(|[x, y]| [x, y, VINE_GAP]);
        let mut vertices = corners.to_vec();
        vertices.extend(corners);
        // the left of the texture toward -X on the first square, toward +X on the second:
        // each is seen from the side of its normal
        let mut uvs = vec![[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
        uvs.extend([[1., 1.], [0., 1.], [0., 0.], [1., 0.]]);
        let mut normals = vec![[0., 0., 1.]; 4];
        normals.extend([[0., 0., -1.]; 4]);
        VoxelShape {
            faces: vec![Face {
                direction: FaceDirection::Inset,
                vertices,
                // counter-clockwise seen from the side of the normal
                indices: vec![0, 1, 2, 2, 3, 0, 4, 7, 6, 6, 5, 4],
                normals,
                uvs,
                texture: format!("{:?}", block.id),
                color: FaceColor::White,
                biome_tint: BiomeTint::None,
                overlay: None,
                sway: Sway::None,
            }],
        }
    }

    /// The cocoa pod of the pack's model `cocoa_stage2`, each face cut from the sheet where
    /// the model says: a box 8 sixteenths wide, 9 high and 8 deep, and the stem that ties it to
    /// the block holding it, a square across the top of the cell. The model holds it on its
    /// south side (+Z); turned half a turn, as Minecraft draws it facing north, it is held on
    /// its front, toward -Z, the box 1/16 off that face.
    pub fn pod(block: &BlockData) -> VoxelShape {
        const SIDE: [f32; 4] = [8., 4., 15., 13.];
        const END: [f32; 4] = [0., 0., 7., 7.];
        // the elements of the model, in sixteenths: their corners, and the UVs of their faces
        // by normal
        let elements = [
            (
                [4., 3., 7.],
                [12., 12., 15.],
                vec![
                    (Vec3::NEG_Z, SIDE),
                    (Vec3::Z, SIDE),
                    (Vec3::NEG_X, SIDE),
                    (Vec3::X, SIDE),
                    (Vec3::Y, END),
                    (Vec3::NEG_Y, END),
                ],
            ),
            (
                [8., 12., 12.],
                [8., 16., 16.],
                vec![
                    (Vec3::X, [16., 0., 12., 4.]),
                    (Vec3::NEG_X, [12., 0., 16., 4.]),
                ],
            ),
        ];
        let texture = format!("{:?}", block.id);
        let mut faces = Vec::new();
        for (from, to, sides) in elements {
            let (from, to) = (Vec3::from(from) / 16., Vec3::from(to) / 16.);
            for (normal, uvs) in sides {
                let mut face = Face::of_model(&texture, from, to, normal, uvs.map(|c| c / 16.));
                for vertex in face.vertices.iter_mut() {
                    *vertex = [1. - vertex[0], vertex[1], 1. - vertex[2]];
                }
                for normal in face.normals.iter_mut() {
                    *normal = [-normal[0], normal[1], -normal[2]];
                }
                faces.push(face);
            }
        }
        VoxelShape { faces }
    }

    /// A post from `from` to `to` sixteenths across the middle of the cell, then for each side
    /// of `ARM_SIDES` the `arms` that reach to it, each from a side to another and from a height
    /// to another: `ARM_FACES` faces a box.
    pub fn arms(texture: &str, from: f32, to: f32, arms: &[(f32, f32, f32, f32)]) -> VoxelShape {
        let of = |a: [f32; 3], b: [f32; 3]| Aabb3d {
            min: (Vec3::from(a) / 16.).to_vec3a(),
            max: (Vec3::from(b) / 16.).to_vec3a(),
        };
        let mut hitboxes = vec![of([from, 0., from], [to, 16., to])];
        for side in 0..4 {
            for &(near, far, low, high) in arms {
                hitboxes.push(match side {
                    0 => of([near, low, 0.], [far, high, from]),
                    1 => of([near, low, to], [far, high, 16.]),
                    2 => of([0., low, near], [from, high, far]),
                    _ => of([to, low, near], [16., high, far]),
                });
            }
        }
        Self::boxes(texture, &hitboxes)
    }

    /// The side the face `face_index` of `arms` reaches to, `None` for a face of the post.
    pub fn arm_side(id: BlockId, face_index: usize) -> Option<IVec3> {
        let per_side = match (id, id.form()) {
            (BlockId::Fence, _) => 12,
            (BlockId::CopperWire | BlockId::PowerCable, _) => 6,
            (_, Some(Form::Pane | Form::LowWall)) => 6,
            _ => return None,
        };
        // a power cable also reaches up and down (`of_power`)
        let sides = [
            IVec3::NEG_Z,
            IVec3::Z,
            IVec3::NEG_X,
            IVec3::X,
            IVec3::Y,
            IVec3::NEG_Y,
        ];
        sides.get(face_index.checked_sub(6)? / per_side).copied()
    }

    /// The faces of each of `hitboxes`, as `boxed`, showing `texture`.
    pub fn boxes(texture: &str, hitboxes: &[Aabb3d]) -> VoxelShape {
        let faces = hitboxes
            .iter()
            .flat_map(|hitbox| Self::box_faces(texture, *hitbox))
            .collect();
        VoxelShape { faces }
    }

    fn box_faces(texture: &str, hitbox: Aabb3d) -> Vec<Face> {
        let (from, to) = (Vec3::from(hitbox.min), Vec3::from(hitbox.max));
        let side = |from: f32, to: f32| [from, 1. - hitbox.max.y, to, 1. - hitbox.min.y];
        [
            (Vec3::Y, [from.x, from.z, to.x, to.z]),
            (Vec3::NEG_Y, [from.x, from.z, to.x, to.z]),
            (Vec3::NEG_Z, side(from.x, to.x)),
            (Vec3::Z, side(from.x, to.x)),
            (Vec3::NEG_X, side(from.z, to.z)),
            (Vec3::X, side(from.z, to.z)),
        ]
        .into_iter()
        .map(|(normal, uvs)| Face::of_model(texture, from, to, normal, uvs))
        .collect()
    }

    pub fn flora(block: &BlockData) -> VoxelShape {
        VoxelShape {
            faces: vec![Face {
                direction: FaceDirection::Inset,
                vertices: vec![
                    [0., 0., 0.], // 0
                    [0., 0., 1.], // 1
                    [0., 1., 0.], // 2
                    [0., 1., 1.], // 3
                    [1., 0., 0.], // 4
                    [1., 0., 1.], // 5
                    [1., 1., 0.], // 6
                    [1., 1., 1.], // 7
                ],
                indices: vec![
                    0, 5, 7, // A1
                    7, 5, 0, // B1
                    0, 2, 7, // A2
                    7, 2, 0, // B2
                    1, 4, 6, // C1
                    6, 4, 1, // C2
                    1, 3, 6, // D1
                    6, 3, 1, // D2
                ],
                normals: vec![
                    [0.5, 1., 0.5],
                    [0.5, 1., -0.5],
                    [0.5, 0., 0.5],
                    [0.5, 0., -0.5],
                    [-0.5, 1., 0.5],
                    [-0.5, 1., -0.5],
                    [-0.5, 0., 0.5],
                    [-0.5, 0., -0.5],
                ],
                uvs: vec![
                    [0., 1.],
                    [0., 1.],
                    [0., 0.],
                    [0., 0.],
                    [1., 1.],
                    [1., 1.],
                    [1., 0.],
                    [1., 0.],
                ],
                texture: format!("{:?}", block.id),
                color: FaceColor::White,
                biome_tint: BiomeTint::None,
                overlay: None,
                sway: Sway::None,
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockDirection, VINE_GAP};

    /// The faces of a half of a bed turned to `direction`, as the chunk meshes turn them
    /// (`meshing::rotate_vertices`): each with its texture, its normal and the middle of its
    /// vertices in the cell.
    fn turned_bed(id: BlockId, direction: BlockDirection, head: bool) -> Vec<(String, Vec3, Vec3)> {
        let block = BlockData {
            level: if head {
                shared::world::decor::BED_HEAD
            } else {
                0
            },
            ..BlockData::new(id, direction)
        };
        VoxelShape::create_from_block(&block)
            .faces
            .into_iter()
            .map(|face| {
                let turn = |v: [f32; 3]| {
                    let [x, z] = direction.turn([v[0] - 0.5, v[2] - 0.5]);
                    Vec3::new(x + 0.5, v[1], z + 0.5)
                };
                let middle = face.vertices.iter().map(|&v| turn(v)).sum::<Vec3>() / 4.;
                let n = face.normals[0];
                let [x, z] = direction.turn([n[0], n[2]]);
                (face.texture, Vec3::new(x, n[1], z), middle)
            })
            .collect()
    }

    #[test]
    fn a_bed_is_a_mattress_on_legs_its_halves_meeting_without_a_face_in_every_direction() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            // the head is a step from the foot, away from where the bed is turned
            let toward_head = shared::world::decor::bed_head_step(direction).as_vec3();
            let foot = turned_bed(BlockId::GreenBedroll, direction, false);
            let head = turned_bed(BlockId::GreenBedroll, direction, true);
            // the end of each half away from the other: -1 toward the foot, 1 toward the head
            for (faces, name, half) in [(foot, "Foot", -1.), (head, "Head", 1.)] {
                let top = faces.iter().find(|(_, n, _)| *n == Vec3::Y).unwrap();
                assert_eq!(top.0, format!("GreenBedroll{name}Top"));
                assert!((top.2.y - shared::world::decor::BED_HEIGHT).abs() < 1e-5);
                // one end, the outer one: no face where the halves meet
                let ends: Vec<_> = faces
                    .iter()
                    .filter(|(texture, n, _)| {
                        texture.ends_with("Sides") && n.dot(toward_head) != 0.
                    })
                    .collect();
                assert_eq!(ends.len(), 1, "{direction:?} {name}");
                assert_eq!(ends[0].1, toward_head * half, "{direction:?} {name}");
                // two legs, at that end
                let legs: Vec<_> = faces
                    .iter()
                    .filter(|(texture, n, _)| texture == "BedLeg" && *n == Vec3::NEG_Y)
                    .collect();
                assert_eq!(legs.len(), 2);
                for (_, _, middle) in legs {
                    let along = (*middle - Vec3::splat(0.5)).dot(toward_head) * half;
                    assert!(along > 0.3, "{direction:?} {name} {middle}");
                }
            }
        }
    }

    fn shape_of(id: BlockId) -> VoxelShape {
        VoxelShape::create_from_block(&BlockData::new(id, BlockDirection::Front))
    }

    #[test]
    fn a_cube_has_six_square_faces_whose_normal_points_out_of_the_cube() {
        let cube = shape_of(BlockId::Stone);
        assert_eq!(cube.faces.len(), 6);
        for face in &cube.faces {
            assert_eq!(face.vertices.len(), 4);
            assert_eq!(face.texture, "Stone");
            assert!(face.indices.iter().all(|index| *index < 4));
            // From the centre of the cube to the centre of the face, along the normal
            let normal = face.normals[0];
            let offset: f32 = (0..3)
                .map(|axis| {
                    let centre = face.vertices.iter().map(|v| v[axis]).sum::<f32>() / 4.;
                    (centre - 0.5) * normal[axis]
                })
                .sum();
            assert_eq!(offset, 0.5);
        }
    }

    #[test]
    fn grass_and_logs_have_their_own_top_texture() {
        let grass = shape_of(BlockId::Grass);
        assert_eq!(grass.faces[TOP].texture, "GrassTop");
        assert_eq!(grass.faces[TOP].color, FaceColor::Grass);
        assert_eq!(grass.faces[BOTTOM].texture, "Dirt");
        assert_eq!(grass.faces[BOTTOM].color, FaceColor::White);
        assert_eq!(grass.faces[BOTTOM].overlay, None);
        // The sides: dirt under the tinted overlay, as the model of the texture pack
        for side in &grass.faces[BOTTOM + 1..] {
            assert_eq!(side.texture, "Grass");
            assert_eq!(side.overlay.as_deref(), Some("GrassSideOverlay"));
            assert_eq!(side.biome_tint, BiomeTint::Grass);
            assert_eq!(side.color, FaceColor::Grass);
        }

        let log = shape_of(BlockId::OakLog);
        assert_eq!(log.faces[TOP].texture, "OakLogTop");
        assert_eq!(log.faces[BOTTOM].texture, "OakLogTop");
        assert_eq!(log.faces[2].texture, "OakLog");
    }

    #[test]
    fn the_crafting_table_has_a_texture_per_face() {
        let textures: Vec<_> = shape_of(BlockId::CraftingTable)
            .faces
            .into_iter()
            .map(|face| face.texture)
            .collect();
        assert_eq!(
            textures,
            [
                "CraftingTableTop",
                "CraftingTableBottom",
                "CraftingTable",
                "CraftingTableSide2",
                "CraftingTableSide1",
                "CraftingTableSide",
            ]
        );
    }

    #[test]
    fn the_chest_has_its_own_top_texture() {
        let shape = shape_of(BlockId::Chest);
        assert_eq!(shape.faces[TOP].texture, "ChestTop");
        assert_eq!(shape.faces[BOTTOM].texture, "ChestTop");
        // the latch on its front only, the other sides plain
        assert_eq!(shape.faces[2].texture, "Chest");
        for side in &shape.faces[3..6] {
            assert_eq!(side.texture, "ChestSide");
        }
    }

    /// Two chests joined side by side are drawn as one chest two blocks wide, whatever way they
    /// face and on whichever side of the first the second stands: seen from the front, the
    /// left half shows `ChestLeft` and the right half `ChestRight`, the latch astride the two;
    /// the back is a wide back without a latch, the ends sides without a latch, and the tops
    /// lose their rim between the halves. Checked on the faces turned as the meshes turn them.
    #[test]
    fn two_joined_chests_are_drawn_as_one_large_chest_whatever_way_they_face() {
        use crate::world::meshing::rotate_vertices;
        use shared::world::{join_placed_chest, ChunkMap};
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        let directions = [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ];
        for direction in directions {
            let front = direction.offset();
            let along = IVec3::new(-front.z, 0, front.x);
            for side in [along, -along] {
                let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
                let first = IVec3::new(5, 1, 5);
                for pos in [first, first + side] {
                    world.set_block(pos, BlockData::new(BlockId::Chest, direction));
                    join_placed_chest(&mut world, pos);
                }
                for (pos, step) in [(first, side), (first + side, -side)] {
                    let block = world.get_block(pos).unwrap();
                    let shape = VoxelShape::create_from_block(block);
                    let case = format!("{direction:?}, other half {step}");
                    let mut seen = Vec::new();
                    for face in &shape.faces {
                        let path = textures.join(format!("blocks/{}.png", face.texture));
                        assert!(path.is_file(), "{}", path.display());
                        // turned as the meshes turn it, about the centre of its cell
                        let world_normal = {
                            let n = face.normals[0];
                            let [x, z] = direction.turn([n[0], n[2]]);
                            Vec3::new(x, n[1], z).round().as_ivec3()
                        };
                        // whether the corners at the edge `u` of the texture lie toward the
                        // other half
                        let toward = |u: f32| {
                            face.vertices
                                .iter()
                                .zip(&face.uvs)
                                .filter(|(_, uv)| uv[0] == u)
                                .all(|(v, _)| {
                                    let v = Vec3::from(rotate_vertices(v, &direction));
                                    (v - 0.5).dot(step.as_vec3()) > 0.25
                                })
                        };
                        let texture = face.texture.as_str();
                        if world_normal == step {
                            continue;
                        }
                        seen.push(texture.to_string());
                        if world_normal == -step {
                            assert_eq!(texture, "ChestSide", "{case}: the end");
                        } else if world_normal == front {
                            // seen from the front, the viewer's right
                            let right = (-world_normal.as_vec3()).cross(Vec3::Y);
                            let left_half = step.as_vec3().dot(right) > 0.;
                            let (expected, latch) = if left_half {
                                ("ChestLeft", 1.)
                            } else {
                                ("ChestRight", 0.)
                            };
                            assert_eq!(texture, expected, "{case}: the front");
                            assert!(toward(latch), "{case}: the latch in the middle");
                        } else if world_normal == -front {
                            let latch = match texture {
                                "ChestBackLeft" => 1.,
                                "ChestBackRight" => 0.,
                                _ => panic!("{case}: the back is {texture}"),
                            };
                            assert!(toward(latch), "{case}: the back's halves");
                        } else {
                            // the top and the bottom, without their rim toward the other half
                            let rimless = match texture {
                                "ChestTopOpenRight" => 1.,
                                "ChestTopOpenLeft" => 0.,
                                _ => panic!("{case}: a top is {texture}"),
                            };
                            assert!(toward(rimless), "{case}: the rim of the top");
                        }
                    }
                    assert_eq!(seen.len(), 5, "{case}");
                }
            }
        }
    }

    #[test]
    fn the_furnace_lit_or_out_has_its_front_sides_top_and_bottom() {
        for (id, front) in [
            (BlockId::Furnace, "Furnace"),
            (BlockId::LitFurnace, "LitFurnace"),
        ] {
            let textures: Vec<_> = shape_of(id)
                .faces
                .into_iter()
                .map(|face| face.texture)
                .collect();
            assert_eq!(
                textures,
                [
                    "FurnaceTop",
                    "FurnaceBottom",
                    front,
                    "FurnaceSide",
                    "FurnaceSide",
                    "FurnaceSide",
                ],
                "{id:?}"
            );
        }
    }

    #[test]
    fn leaves_and_tall_grass_are_tinted_on_every_face() {
        for (id, biome_tint) in [
            (BlockId::OakLeaves, BiomeTint::Foliage),
            (BlockId::TallGrass, BiomeTint::Grass),
            (BlockId::SpruceLeaves, BiomeTint::None),
        ] {
            for face in shape_of(id).faces {
                assert_eq!(face.color, FaceColor::Grass, "{id:?}");
                assert_eq!(face.biome_tint, biome_tint, "{id:?}");
            }
        }
    }

    #[test]
    fn a_torch_is_a_stick_in_the_middle_of_its_block_drawn_from_every_side() {
        let torch = shape_of(BlockId::Torch);
        assert_eq!(torch.faces.len(), 6);
        for face in &torch.faces {
            assert!(matches!(face.direction, FaceDirection::Inset));
            assert_eq!(face.texture, "Torch");
            // Each face lies within the stick, across its normal
            let across = Vec3::from(face.normals[0]).abs().max_position();
            for vertex in &face.vertices {
                let middle = if across == 1 { 0 } else { across };
                assert!(
                    (7. / 16. ..=9. / 16.).contains(&vertex[middle]),
                    "{vertex:?}"
                );
            }
        }
        // The planes span the height of the texture, the cap stops at the top of the stick
        assert!(torch.faces[2].vertices.iter().any(|v| v[1] == 1.));
        assert!(torch.faces[TOP].vertices.iter().all(|v| v[1] == 10. / 16.));
        assert!(torch.faces[TOP]
            .uvs
            .iter()
            .all(|uv| (7. / 16. ..=9. / 16.).contains(&uv[0])));
    }

    #[test]
    fn a_wall_torch_leans_out_of_the_block_holding_it_on_its_front() {
        let torch = shape_of(BlockId::WallTorch);
        assert!(torch.faces.iter().all(|face| face.texture == "Torch"));
        let middle = |face: &Face| {
            face.vertices.iter().map(|v| Vec3::from(*v)).sum::<Vec3>() / face.vertices.len() as f32
        };
        // the bottom of the stick is in the face of the block that holds it, toward -Z
        let foot = middle(&torch.faces[BOTTOM]);
        assert!(
            foot.z.abs() < 1e-5 && (foot.y - 3.5 / 16.).abs() < 1e-5,
            "{foot}"
        );
        // its top stands out of it, in the cell, leaning toward +Z
        let top = middle(&torch.faces[TOP]);
        assert!(
            (0.2..0.3).contains(&top.z) && (0.75..0.85).contains(&top.y),
            "{top}"
        );
        assert_eq!(foot.x, 0.5);
        let cap = torch.faces[TOP].normals[0];
        assert!(cap[1] > 0.9 && cap[2] > 0.3, "{cap:?}");
    }

    #[test]
    fn water_is_tinted_blue_and_lava_keeps_the_colours_of_its_texture() {
        for face in shape_of(BlockId::Water).faces {
            assert_eq!(face.color, FaceColor::Water);
        }
        let lava = shape_of(BlockId::Lava);
        assert_eq!(lava.faces.len(), 6);
        for face in lava.faces {
            assert_eq!(face.color, FaceColor::White);
            assert_eq!(face.sway, Sway::None);
        }
    }

    #[test]
    fn leaves_sway_whole_and_plants_by_their_top_and_the_rest_stands_still() {
        for (id, sway) in [
            (BlockId::OakLeaves, Sway::Whole),
            (BlockId::SpruceLeaves, Sway::Whole),
            (BlockId::TallGrass, Sway::Top),
            (BlockId::Poppy, Sway::Top),
            (BlockId::Grass, Sway::None),
            (BlockId::Water, Sway::None),
        ] {
            for face in shape_of(id).faces {
                assert_eq!(face.sway, sway, "{id:?}");
            }
        }
    }

    #[test]
    fn all_but_the_bottom_of_a_grass_block_take_the_colour_of_the_climate() {
        let tints: Vec<_> = shape_of(BlockId::Grass)
            .faces
            .iter()
            .map(|face| face.biome_tint)
            .collect();
        assert_eq!(tints[BOTTOM], BiomeTint::None);
        assert!(tints
            .iter()
            .enumerate()
            .all(|(index, tint)| index == BOTTOM || *tint == BiomeTint::Grass));
        assert!(shape_of(BlockId::Stone)
            .faces
            .iter()
            .all(|face| face.biome_tint == BiomeTint::None));
    }

    #[test]
    fn the_jungle_log_has_its_own_top_texture() {
        let log = shape_of(BlockId::JungleLog);
        assert_eq!(log.faces[TOP].texture, "JungleLogTop");
        assert_eq!(log.faces[BOTTOM].texture, "JungleLogTop");
        assert_eq!(log.faces[2].texture, "JungleLog");
    }

    #[test]
    fn jungle_leaves_are_tinted_and_sway_like_oak_leaves() {
        let (leaves, oak) = (
            shape_of(BlockId::JungleLeaves),
            shape_of(BlockId::OakLeaves),
        );
        assert_eq!(leaves.faces.len(), oak.faces.len());
        for (face, oak_face) in leaves.faces.iter().zip(&oak.faces) {
            assert_eq!(face.texture, "JungleLeaves");
            assert_eq!(face.biome_tint, BiomeTint::Foliage);
            assert_eq!(face.color, oak_face.color);
            assert_eq!(face.sway, oak_face.sway);
        }
    }

    #[test]
    fn every_face_of_the_furniture_and_every_icon_of_it_has_its_texture() {
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        for id in BlockId::ENGINE
            .into_iter()
            .filter(|id| id.decor().is_some())
        {
            for face in shape_of(id).faces {
                let path = textures.join(format!("blocks/{}.png", face.texture));
                assert!(path.is_file(), "{id:?}: {}", path.display());
            }
            let item = id.decor().unwrap().item;
            let icon = |folder: &str| textures.join(format!("{folder}/{item:?}.png")).is_file();
            assert!(icon("items") || icon("blocks"), "{item:?}");
        }
        // a chair's back is on the back of its cell, away from where its sitter looks
        let chair = shape_of(BlockId::OakChair);
        let back = chair
            .faces
            .iter()
            .flat_map(|f| f.vertices.iter())
            .filter(|v| v[1] > 0.6);
        assert!(back.clone().count() > 0 && back.clone().all(|v| v[2] >= 0.74));
    }

    #[test]
    fn every_face_of_the_signal_in_every_state_and_every_icon_of_it_has_its_texture() {
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        for id in BlockId::ENGINE
            .into_iter()
            .filter(|id| id.signal().is_some())
        {
            for level in 0..32 {
                let block = BlockData {
                    level,
                    ..BlockData::new(id, BlockDirection::Front)
                };
                for face in VoxelShape::create_from_block(&block).faces {
                    let path = textures.join(format!("blocks/{}.png", face.texture));
                    assert!(path.is_file(), "{id:?} {level}: {}", path.display());
                }
            }
            let Some(item) = id.signal().unwrap().item else {
                continue;
            };
            let icon = |folder: &str| textures.join(format!("{folder}/{item:?}.png")).is_file();
            assert!(icon("items") || icon("blocks"), "{item:?}");
        }
    }

    #[test]
    fn every_face_of_a_power_block_in_every_state_has_its_texture() {
        use shared::world::power::state;
        use shared::world::ItemId;
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        let power_blocks = BlockId::ENGINE
            .into_iter()
            .filter(|id| id.power().is_some());
        for id in power_blocks {
            for level in 0..state::LEVELS {
                let block = BlockData {
                    level,
                    ..BlockData::new(id, BlockDirection::Front)
                };
                for face in VoxelShape::create_from_block(&block).faces {
                    let path = textures.join(format!("blocks/{}.png", face.texture));
                    assert!(path.is_file(), "{id:?} {level}: {}", path.display());
                }
            }
            let Some(item) = id.name().and_then(ItemId::from_name) else {
                continue;
            };
            let icon = |folder: &str| textures.join(format!("{folder}/{item:?}.png")).is_file();
            assert!(icon("items") || icon("blocks"), "{item:?}");
        }
    }

    /// The bug caught: a part of a vehicle facing up or down (a thruster, a ship plug) drawn with
    /// its front on the side its direction turns it to, rather than on its top or its bottom,
    /// in any of its states.
    #[test]
    fn a_part_facing_up_or_down_shows_its_front_on_its_top_or_its_bottom() {
        use shared::vehicles::parts::facing_block;
        use shared::world::power::state::LEVELS;
        let textures = |block: &BlockData| -> Vec<String> {
            let shape = VoxelShape::create_from_block(block);
            shape
                .faces
                .iter()
                .map(|face| face.texture.clone())
                .collect()
        };
        let mut fronted = 0;
        for id in BlockId::ENGINE {
            if !PartKind::of(id).is_some_and(PartKind::faces_six_ways) {
                continue;
            }
            let states = if id.power().is_some() { LEVELS } else { 1 };
            for state in 0..states {
                let ahead = textures(&BlockData {
                    level: state,
                    ..BlockData::new(id, BlockDirection::Front)
                });
                if ahead.len() != 6 || ahead[FRONT] == ahead[TOP] {
                    continue;
                }
                fronted += 1;
                for (toward, end) in [(IVec3::Y, TOP), (IVec3::NEG_Y, BOTTOM)] {
                    let mut block = facing_block(id, toward);
                    block.level |= state;
                    let faced = textures(&block);
                    let case = format!("{id:?} in state {state} facing {toward}");
                    assert_eq!(faced[end], ahead[FRONT], "{case}: its front");
                    assert_eq!(faced[FRONT], ahead[end], "{case}: where it was");
                    for side in (0..6).filter(|side| *side != end && *side != FRONT) {
                        assert_eq!(faced[side], ahead[side], "{case}: the side {side}");
                    }
                }
            }
        }
        assert!(fronted > 0, "a part with a front of its own");
    }

    #[test]
    fn a_cable_has_an_arm_toward_each_of_its_six_sides() {
        let faces = shape_of(BlockId::PowerCable).faces.len();
        let mut sides: Vec<IVec3> = (0..faces)
            .filter_map(|index| VoxelShape::arm_side(BlockId::PowerCable, index))
            .collect();
        sides.dedup();
        let mut all = vec![
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ];
        all.sort_by_key(|side| side.to_array());
        let mut unique = sides.clone();
        unique.sort_by_key(|side| side.to_array());
        // each side once, its faces in a row
        assert_eq!(unique, all, "{sides:?}");
        // and the knot reaches to none
        assert!(VoxelShape::arm_side(BlockId::PowerCable, 0).is_none());
        // each arm lies on the side it is tied to, so that the mesher hides the right ones
        let shape = shape_of(BlockId::PowerCable);
        for (index, face) in shape.faces.iter().enumerate() {
            let Some(side) = VoxelShape::arm_side(BlockId::PowerCable, index) else {
                continue;
            };
            let centre = face
                .vertices
                .iter()
                .fold(Vec3::ZERO, |sum, vertex| sum + Vec3::from(*vertex))
                / face.vertices.len() as f32;
            assert!(
                (centre - Vec3::splat(0.5)).dot(side.as_vec3()) > 0.0,
                "face {index} of the arm toward {side} lies at {centre}"
            );
        }
    }

    #[test]
    fn a_battery_shows_more_bars_as_its_level_rises() {
        use shared::world::power::state;
        let front = |bars: u8| {
            let block = BlockData {
                level: bars,
                ..BlockData::new(BlockId::Battery, BlockDirection::Front)
            };
            // the front of the unturned shape is its face toward -Z
            let shape = VoxelShape::create_from_block(&block);
            let front = shape
                .faces
                .iter()
                .find(|face| face.normals[0] == [0., 0., -1.]);
            front.unwrap().texture.clone()
        };
        let fronts = (0..=state::BARS).map(front).collect::<Vec<_>>();
        // the front changes at each bar up to the most it draws, then stays
        let most = (fronts.windows(2))
            .position(|pair| pair[0] == pair[1])
            .unwrap_or(fronts.len() - 1);
        let distinct = fronts[..=most]
            .iter()
            .collect::<std::collections::HashSet<_>>();
        assert!(most >= 1 && distinct.len() == most + 1, "{fronts:?}");
        assert!(
            fronts[most..].iter().all(|f| *f == fronts[most]),
            "{fronts:?}"
        );
    }

    #[test]
    fn a_gravity_crystal_has_its_socket_on_the_block_holding_it_and_its_gem_out_rests_on_it() {
        // the front (-Z) of the unturned shape is the side its direction names
        for (level, axis, low) in [(state::DOWN, 1, true), (state::UP, 1, false), (0, 2, true)] {
            for id in [BlockId::GravityCrystal, BlockId::GravityCrystalOut] {
                let block = BlockData {
                    level,
                    ..BlockData::new(id, BlockDirection::Front)
                };
                let shape = VoxelShape::create_from_block(&block);
                let along = |texture: &str| {
                    shape
                        .faces
                        .iter()
                        .filter(|face| face.texture == texture)
                        .flat_map(|face| face.vertices.iter().map(|v| v[axis]))
                        .collect::<Vec<f32>>()
                };
                let (socket, gem) = (along("PolishedSlate"), along(&format!("{id:?}")));
                assert!(!socket.is_empty(), "{id:?} {level}");
                let touches = |v: &f32| if low { *v <= 1. / 16. } else { *v >= 15. / 16. };
                assert!(socket.iter().all(touches), "{id:?} {level}");
                if id == BlockId::GravityCrystal {
                    // floating apart, an entity of its own
                    assert!(gem.is_empty(), "{id:?} {level}");
                } else {
                    // on the socket: its nearest faces on the socket's top
                    let top = if low { 1. / 16. } else { 15. / 16. };
                    assert!(gem.iter().any(|v| (v - top).abs() < 1e-5), "{id:?} {level}");
                    assert!(
                        !gem.iter().any(|v| touches(v) && *v != top),
                        "{id:?} {level}"
                    );
                }
            }
        }
    }

    /// An item with no texture of its own shows its block texture untinted, as the oak leaves
    /// and the tall grass do. Checks that the item of `id` shows its block texture as that of
    /// `sibling` does: neither has a texture of its own.
    fn assert_the_icon_is_the_block_texture_as_for(id: BlockId, sibling: BlockId) {
        let textures = shared::paths::source_assets().join("graphics/base_textures");
        for block in [id, sibling] {
            assert!(textures.join(format!("blocks/{block:?}.png")).is_file());
            assert!(
                !textures.join(format!("items/{block:?}.png")).exists(),
                "{block:?} has an icon of its own"
            );
        }
    }

    #[test]
    fn the_jungle_leaves_icon_is_its_block_texture_as_for_the_oak_leaves() {
        assert_the_icon_is_the_block_texture_as_for(BlockId::JungleLeaves, BlockId::OakLeaves);
    }

    #[test]
    fn the_fern_is_flora_tinted_like_the_grass() {
        let fern = shape_of(BlockId::Fern);
        let tall_grass = shape_of(BlockId::TallGrass);
        assert_eq!(fern.faces.len(), tall_grass.faces.len());
        for (face, grass_face) in fern.faces.iter().zip(&tall_grass.faces) {
            assert_eq!(face.texture, "Fern");
            assert_eq!(face.vertices, grass_face.vertices);
            assert_eq!(face.biome_tint, BiomeTint::Grass);
            assert_eq!(face.color, grass_face.color);
            assert_eq!(face.sway, grass_face.sway);
        }
    }

    #[test]
    fn a_block_drawn_as_a_box_stays_within_what_is_aimed_at() {
        for id in BlockId::all().filter(|id| id.look().shape == Shape::Box) {
            let BlockHitbox::Aabb(aimed) = id.get_ray_hitbox() else {
                continue;
            };
            for vertex in shape_of(id).faces.iter().flat_map(|face| &face.vertices) {
                let inside = (0..3).all(|axis| {
                    (aimed.min[axis] - 1e-4..=aimed.max[axis] + 1e-4).contains(&vertex[axis])
                });
                assert!(inside, "{id:?}: {vertex:?} out of {aimed:?}");
            }
        }
    }

    #[test]
    fn the_fern_icon_is_its_block_texture_as_for_the_tall_grass() {
        assert_the_icon_is_the_block_texture_as_for(BlockId::Fern, BlockId::TallGrass);
    }

    #[test]
    fn the_vine_is_a_plate_one_sixteenth_off_its_support_seen_from_both_sides() {
        let vine = shape_of(BlockId::Vine);
        assert_eq!(vine.faces.len(), 1);
        let face = &vine.faces[0];
        assert!(matches!(face.direction, FaceDirection::Inset));
        assert_eq!(face.texture, "Vine");
        // coloured as the leaves, but still: it hangs on the side of a block
        let leaves = &shape_of(BlockId::OakLeaves).faces[0];
        assert_eq!(face.biome_tint, BiomeTint::Foliage);
        assert_eq!(face.color, leaves.color);
        assert_eq!(face.sway, Sway::None);
        // held on its front, toward -Z, across the whole cell
        assert!(face.vertices.iter().all(|vertex| vertex[2] == VINE_GAP));
        for axis in [0, 1] {
            let values = || face.vertices.iter().map(|vertex| vertex[axis]);
            assert_eq!(values().fold(f32::MAX, f32::min), 0.);
            assert_eq!(values().fold(f32::MIN, f32::max), 1.);
        }
        // each triangle wound counter-clockwise seen from where its normal points, one side
        // toward the support and the other away from it
        let mut sides = Vec::new();
        for triangle in face.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(face.vertices[triangle[i] as usize]));
            let facing = (b - a).cross(c - a).normalize();
            for index in triangle {
                assert_eq!(Vec3::from(face.normals[*index as usize]), facing);
            }
            sides.push(facing.z);
        }
        sides.sort_by(f32::total_cmp);
        assert_eq!(sides, [-1., -1., 1., 1.]);
    }

    /// Whether the coordinate `axis` (0 for u, 1 for v) of the UVs of `face` grows along
    /// `direction`, and only along it.
    fn uv_grows_along(face: &Face, axis: usize, direction: Vec3) -> bool {
        let vertices = || face.vertices.iter().map(|v| Vec3::from(*v)).zip(&face.uvs);
        vertices().all(|(a, uv_a)| {
            vertices().all(|(b, uv_b)| {
                let along = (b - a).dot(direction);
                let grows = uv_b[axis] - uv_a[axis];
                if along.abs() < 1e-6 {
                    grows == 0.
                } else {
                    grows * along > 0.
                }
            })
        })
    }

    #[test]
    fn the_cocoa_is_the_pod_of_its_model_one_sixteenth_off_its_support() {
        let cocoa = shape_of(BlockId::Cocoa);
        assert_eq!(cocoa.faces.len(), 8);
        let sixteenths = |value: f32| (value * 16. * 1000.).round() / 1000.;
        // held on its front, toward -Z
        let toward_support = Vec3::NEG_Z;
        let (mut pod_min, mut pod_max) = (Vec3::MAX, Vec3::MIN);
        let mut stem_faces = 0;
        for face in &cocoa.faces {
            assert!(matches!(face.direction, FaceDirection::Inset));
            assert_eq!(face.texture, "Cocoa");
            // neither coloured nor swaying: a pod hangs on a log
            assert_eq!(face.color, FaceColor::White);
            assert_eq!(face.biome_tint, BiomeTint::None);
            assert_eq!(face.sway, Sway::None);
            let normal = Vec3::from(face.normals[0]);
            // wound counter-clockwise seen from where its normal points
            for triangle in face.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(face.vertices[triangle[i] as usize]));
                assert_eq!((b - a).cross(c - a).normalize(), normal);
            }
            let vertices: Vec<Vec3> = face.vertices.iter().map(|v| Vec3::from(*v)).collect();
            let stem = vertices.iter().all(|v| v.x == 0.5);
            if stem {
                // a square across the top of the cell, from the support out to 4/16
                stem_faces += 1;
                for v in &vertices {
                    assert!((0.0..=0.25).contains(&v.z) && (0.75..=1.0).contains(&v.y));
                }
            } else {
                for v in &vertices {
                    (pod_min, pod_max) = (pod_min.min(*v), pod_max.max(*v));
                }
            }
            // the part of the sheet the model gives the face, the right way up and round
            let (u, v, rect) = if normal.y > 0.5 {
                (Vec3::NEG_X, toward_support, [0., 0., 7., 7.])
            } else if normal.y < -0.5 {
                (Vec3::NEG_X, -toward_support, [0., 0., 7., 7.])
            } else if stem {
                (toward_support, Vec3::NEG_Y, [12., 0., 16., 4.])
            } else {
                // from the left of the face to its right, seen from outside
                (
                    Vec3::new(normal.z, 0., -normal.x),
                    Vec3::NEG_Y,
                    [8., 4., 15., 13.],
                )
            };
            let uvs = || face.uvs.iter().map(|uv| uv.map(sixteenths));
            let low = uvs().fold([f32::MAX; 2], |low, uv| {
                [low[0].min(uv[0]), low[1].min(uv[1])]
            });
            let high = uvs().fold([f32::MIN; 2], |high, uv| {
                [high[0].max(uv[0]), high[1].max(uv[1])]
            });
            assert_eq!([low[0], low[1], high[0], high[1]], rect, "facing {normal}");
            assert!(uv_grows_along(face, 0, u), "facing {normal}: u");
            assert!(uv_grows_along(face, 1, v), "facing {normal}: v");
        }
        assert_eq!(stem_faces, 2);
        // 8 wide, 9 high and 8 deep, 1/16 off the support
        assert_eq!(pod_min.to_array().map(sixteenths), [4., 3., 1.]);
        assert_eq!(pod_max.to_array().map(sixteenths), [12., 12., 9.]);
    }

    #[test]
    fn the_vine_icon_is_its_block_texture_as_for_the_oak_leaves() {
        assert_the_icon_is_the_block_texture_as_for(BlockId::Vine, BlockId::OakLeaves);
    }

    #[test]
    fn each_top_corner_goes_to_its_own_height_and_a_sloping_top_leans_to_the_low_side() {
        let heights = [0.25, 0.5, 0.75, 1.0];
        let shape = shape_of(BlockId::Water).with_top_corners(heights);
        for face in &shape.faces {
            for vertex in &face.vertices {
                let corner = heights[vertex[0] as usize + 2 * vertex[2] as usize];
                assert!(vertex[1] == 0. || vertex[1] == corner, "{vertex:?}");
            }
        }
        let top = Vec3::from(shape.faces[TOP].normals[0]);
        assert!(top.y > 0. && top.x < 0. && top.z < 0., "{top}");
        assert!((top.length() - 1.).abs() < 1e-6);

        let level = shape_of(BlockId::Water).with_top_corners([0.5; 4]);
        assert_eq!(level.faces[TOP].normals[0], [0., 1., 0.]);
    }
}
