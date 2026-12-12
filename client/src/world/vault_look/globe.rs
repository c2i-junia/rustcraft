//! The globe: up the vault, far above the chunks the client has, the ground under the player
//! painted from the seed (`docs/rfcs/space-rising.md`, section 3). Each column takes its
//! biome's map colour, or the sea's under the sea level, at the height of its surface as the
//! seed and the sky wells give it (`TerrainSurfaces::column`): the relief is lit as the world,
//! and the Abyss shows as a pit. The players' builds are not on it.
//!
//! One mesh of rings around the camera, finer near it (`globe_mesh`), its vertices at their
//! place in the world, so that the ground slides under the player block for block; built on
//! the async compute pool, again only once the camera is far from where it was built or much
//! higher or lower (`GlobeShape::fits`). `globe.wgsl` bends it down away from the camera that
//! draws it onto a sphere that shrinks as the camera climbs (`curvature`), flat at the fade
//! and the top of a globe above the Void, and fades it into the sky at its far edge, and
//! wholly at the fade, where it comes in. Nothing of it is built nor drawn under the fade, nor
//! without a vault.
//!
//! In a solar system, it is bent onto the ball of the Earth (`curvature_in`), and turns into it
//! as the camera nears the ceiling: its ground that of the ball (`solar::ball`), lit as it, until
//! the ball itself takes over, from `BALL_FROM` up and in space.

use bevy::asset::embedded_path;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::{block_on, futures_lite::future};
use shared::world::solar::Frame;
use shared::world::terrain::SEA_LEVEL;
use std::f32::consts::TAU;
use std::sync::Arc;

use super::solar::ball::{earth_params, BallBakes, BallParams, Lighting};
use super::solar::sky::SolarSky;
use super::{curvature_in, VaultRise, VaultSky};
use crate::frame_work::{self, Work};
use crate::portal::PortalCamera;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::{GameSet, GameState};
use crate::world::celestial::smoothstep;
use crate::world::lighting::TerrainSurfaces;
use crate::world::rendering::graphics::daylight;
use crate::world::solar::{Sight, SolarSight};
use crate::world::time::ClientTime;
use crate::world::{GraphicsSettings, MaterialResource};
use crate::world::{WorldBiomes, WorldSkyWells};

/// The radius of the globe seen from the Void, in blocks: from `void_bottom`, the ground bends
/// away a few thousand blocks off, under a horizon well under the camera's horizontal.
const VOID_RADIUS: f32 = 4000.;
/// The farthest the globe reaches from the camera, in blocks: as long as its sphere is wide,
/// it ends there, faded into the sky.
const FARTHEST: f32 = 8192.;
/// Where its far edge starts to fade into the sky, as a part of `FARTHEST`.
const FADE_START: f32 = 0.55;
/// How many blocks under the surface the globe is drawn: what of the ground is loaded covers it.
const INSET: f32 = 2.;
/// How many vertices each ring has: the cells of the mesh are about square from the first rings
/// on.
const SIDES: usize = 160;
/// The colours of the sea, at its shore and where it is deep, and of the walls of a sky well.
const SHALLOW_SEA: [u8; 3] = [52, 96, 150];
const DEEP_SEA: [u8; 3] = [24, 46, 96];
const WELL_DEPTHS: [u8; 3] = [30, 30, 34];

/// The height from which the ball of the Earth is drawn rather than the globe, and those over
/// which the globe turns into it: painted as it, finer than its own vertices are, then under its
/// clouds, then at its heights.
const BALL_FROM: f32 = 1500.;
const PAINTED: [f32; 2] = [450., 800.];
const CLOUDED: [f32; 2] = [500., 950.];
const RAISED: [f32; 2] = [600., 1300.];

/// `GlobeParams` in `globe.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct GlobeParams {
    pub curvature: f32,
    pub datum: f32,
    pub presence: f32,
    pub fade_start: f32,
    pub fade_end: f32,
    pub dip: f32,
    pub daylight: f32,
}

/// What `globe.wgsl` adds to the standard material: the bend, and the sky it fades into
/// (`WeatherShading`, which `rustcraft::sky` reads).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct GlobeLook {
    #[uniform(100)]
    pub params: GlobeParams,
    #[storage(107, read_only)]
    pub weather: Handle<ShaderBuffer>,
    /// The ball of the Earth, which the ground turns into by its `blend`, and its maps.
    #[uniform(101)]
    pub ball: BallParams,
    #[texture(102, dimension = "cube")]
    #[sampler(106, visibility(vertex, fragment))]
    pub surface: Option<Handle<Image>>,
    #[texture(103, dimension = "cube", visibility(vertex, fragment))]
    pub height: Option<Handle<Image>>,
    #[texture(104, dimension = "cube")]
    pub clouds: Option<Handle<Image>>,
}

impl MaterialExtension for GlobeLook {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("globe.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("globe.wgsl"))
    }

    // Bent in its vertex shader only: neither the depth prepass nor the shadows would see it
    // where it is drawn
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

pub type GlobeMaterial = ExtendedMaterial<StandardMaterial, GlobeLook>;

/// How far from the camera the globe reaches while it is shown, for the horizon skirt to stand
/// past it (`shaders::follow_camera_with_horizon`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct GlobeReach(pub Option<f32>);

impl GlobeReach {
    /// The radius of the horizon skirt around the camera that leaves the globe within it: 0
    /// without a globe.
    pub fn skirt_radius(&self) -> f32 {
        self.0.map_or(0., |reach| reach * 1.15)
    }
}

/// 1 / the radius of the sphere the ground is bent onto at `rise`: 0, flat, at the fade, and
/// `1 / VOID_RADIUS` from the Void up.
pub fn curvature(rise: f32) -> f32 {
    let rise = rise.clamp(0., 1.);
    rise * rise / VOID_RADIUS
}

/// How much of the globe is drawn at `rise`, from 0, the colour of the sky at the horizon, as
/// the horizon skirt was drawn there before the vault: it comes in as the camera climbs.
pub fn presence(rise: f32) -> f32 {
    smoothstep(0., 0.2, rise)
}

/// `presence` in a solar system, where the ground bends at once.
pub fn presence_on_the_ball(rise: f32) -> f32 {
    smoothstep(0., 0.07, rise)
}

/// Whether the ball of the Earth is drawn rather than the globe: out of the world, from
/// `BALL_FROM` up, and while the globe is not built yet (`built`) for one who comes down.
pub fn gives_way_to_the_ball(sight: &Sight, bakes: &BallBakes, built: bool) -> bool {
    let y = sight.eye.y;
    sight.frame != Frame::Earth
        || y >= BALL_FROM
        || !built && bakes.earth_is_painted() && y >= RAISED[0]
}

/// How far under the camera's horizontal the far edge of the globe lies, as a sine, for a
/// camera `height` blocks above the sea, the ground bent by `curvature`: its limb, where the sphere it is
/// bent onto turns away, or, while that lies farther, where it ends (`FARTHEST`). The physical
/// sky puts its horizon there (`VaultSky`).
pub fn edge_dip(height: f32, curvature: f32) -> f32 {
    let height = height.max(1.);
    let k = curvature;
    let (down, across) = if k > 0. {
        let radius = 1. / k;
        let limb = radius * (radius / (radius + height)).acos();
        let angle = limb.min(FARTHEST) * k;
        // r (1 - cos) without the loss of a large radius
        let half = (angle * 0.5).sin();
        (height + 2. * radius * half * half, radius * angle.sin())
    } else {
        (height, FARTHEST)
    };
    down / down.hypot(across)
}

/// How wholly the limb of the globe is its edge, from `height` blocks above the sea: 0 while it
/// ends before, faded into the sky.
pub fn limb_shown(height: f32, curvature: f32) -> f32 {
    if curvature <= 0. {
        return 0.;
    }
    let radius = 1. / curvature;
    let limb = radius * (radius / (radius + height.max(1.))).acos();
    1. - smoothstep(0.4 * FARTHEST, FADE_START * FARTHEST, limb)
}

/// What a mesh of the globe holds: the column it is built around, the size of its cells near
/// it, and how far it reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobeShape {
    pub centre: IVec2,
    pub cell: f32,
    pub extent: f32,
}

impl GlobeShape {
    /// The shape the globe needs for a camera at `eye`, the ground bent by `curvature`: cells
    /// larger the higher it is, and reaching past the horizon seen from there, or `FARTHEST`.
    pub fn needed(eye: Vec3, curvature: f32) -> Self {
        let height = (eye.y - SEA_LEVEL as f32).max(1.);
        let cell = (height / 40.).clamp(4., 128.);
        let k = curvature;
        let horizon = if k > 0. {
            let radius = 1. / k;
            radius * (radius / (radius + height)).acos()
        } else {
            f32::INFINITY
        };
        let extent = (horizon * 1.1 + 4. * cell).min(FARTHEST);
        Self {
            centre: (eye.xz() / cell).round().as_ivec2() * cell as i32,
            cell,
            extent,
        }
    }

    /// Whether a mesh built as `self` serves where `needed` is wanted: built near enough, its
    /// cells neither much coarser nor much finer, and reaching far enough.
    pub fn fits(&self, needed: &GlobeShape) -> bool {
        let moved = (self.centre - needed.centre).as_vec2().length();
        moved <= 4. * needed.cell
            && (0.8..=1.25).contains(&(self.cell / needed.cell))
            && self.extent >= needed.extent
            && self.extent <= needed.extent * 1.5
    }

    /// The shape to build for `needed`: a little farther, so that a climb does not need it
    /// again at once.
    fn to_build(needed: GlobeShape) -> Self {
        Self {
            extent: (needed.extent * 1.2).min(FARTHEST),
            ..needed
        }
    }
}

/// The radii of the rings of a mesh of `shape`, from its centre: the first a cell apart, then
/// as far apart as the vertices of a ring, until past its extent.
fn ring_radii(shape: GlobeShape) -> Vec<f32> {
    let mut radii = vec![0.];
    let mut radius = 0.;
    while radius < shape.extent {
        radius += shape.cell.max(radius * TAU / SIDES as f32);
        radii.push(radius);
    }
    radii
}

/// The colour of a column, linear, and the height it is drawn at, from its surface `height`,
/// its biome's map colour `map`, and whether a sky well lowered it.
pub(super) fn paint(height: i32, map: [u8; 3], in_well: bool) -> (f32, Vec3) {
    let linear = |srgb: [u8; 3]| {
        let color = Color::srgb_u8(srgb[0], srgb[1], srgb[2]).to_linear();
        Vec3::new(color.red, color.green, color.blue)
    };
    if in_well && height < SEA_LEVEL {
        // the walls and the floor of the pit darken the deeper they are
        let depth = ((SEA_LEVEL - height) as f32 / 120.).clamp(0., 1.);
        (height as f32, linear(map).lerp(linear(WELL_DEPTHS), depth))
    } else if height < SEA_LEVEL {
        let depth = ((SEA_LEVEL - height) as f32 / 40.).clamp(0., 1.);
        (
            SEA_LEVEL as f32,
            linear(SHALLOW_SEA).lerp(linear(DEEP_SEA), depth),
        )
    } else {
        (height as f32, linear(map))
    }
}

/// The mesh of the globe of `shape`, in blocks from its centre: rings of `SIDES` vertices, each
/// a column of `surfaces` painted as `paint` says, inset under it, and normals across them. A
/// vertex reads the column at the node of a grid as fine as its ring, so that the far rings,
/// coarse, read the same columns from one build to the next.
pub fn globe_mesh(surfaces: &TerrainSurfaces, shape: GlobeShape) -> Mesh {
    let radii = ring_radii(shape);
    let biomes = surfaces.noises.biomes().clone();
    let centre = shape.centre.as_vec2();
    let mut positions = Vec::with_capacity(1 + (radii.len() - 1) * SIDES);
    let mut colors = Vec::with_capacity(positions.capacity());
    let mut vertex = |offset: Vec2, spacing: f32| {
        // the node of the grid of the ring's spacing nearest the point
        let step = 2f32.powi(spacing.max(1.).log2().floor() as i32);
        let node = ((centre + offset) / step).round() * step;
        let (height, biome, in_well) = surfaces.column(node.x as i32, node.y as i32);
        let (y, color) = paint(height, biomes.get(biome).look.map_colour, in_well);
        positions.push([offset.x, y - INSET, offset.y]);
        colors.push([color.x, color.y, color.z, 1.]);
    };
    vertex(Vec2::ZERO, shape.cell);
    for ring in 1..radii.len() {
        let spacing = radii[ring] - radii[ring - 1];
        for side in 0..SIDES {
            let angle = side as f32 / SIDES as f32 * TAU;
            vertex(Vec2::from_angle(angle) * radii[ring], spacing);
        }
    }
    // Facing up: from above, the vertices of a ring turn clockwise
    let at = |ring: usize, side: usize| (1 + (ring - 1) * SIDES + side % SIDES) as u32;
    let mut indices = Vec::with_capacity(radii.len() * SIDES * 6);
    for side in 0..SIDES {
        indices.extend([0, at(1, side + 1), at(1, side)]);
    }
    for ring in 1..radii.len() - 1 {
        for side in 0..SIDES {
            let (a, b) = (at(ring, side), at(ring, side + 1));
            let (c, d) = (at(ring + 1, side), at(ring + 1, side + 1));
            indices.extend([a, b, c, b, d, c]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

/// The globe being shown: the shape of its mesh, and the mesh being built.
#[derive(Component, Default)]
pub(super) struct Globe {
    shape: Option<GlobeShape>,
    building: Option<(GlobeShape, Work<Mesh>)>,
    /// How much of the paint of the ball of the Earth it has taken since it was baked.
    painted: f32,
}

/// Shows the globe up the vault and none under it: builds its mesh again when the camera of the
/// world needs another (`GlobeShape::fits`), and gives its material the bend and the presence of
/// the camera's height.
#[allow(clippy::too_many_arguments)]
pub(super) fn globe_system(
    (rise, sky, sight, solar_sky, bakes): (
        Res<VaultRise>,
        Res<VaultSky>,
        Res<SolarSight>,
        Res<SolarSky>,
        Res<BallBakes>,
    ),
    (time, frame): (Option<Res<ClientTime>>, Option<Res<Time>>),
    (biomes, wells): (Option<Res<WorldBiomes>>, Option<Res<WorldSkyWells>>),
    mut surfaces: Local<Option<Arc<TerrainSurfaces>>>,
    (resources, graphics): (Option<Res<MaterialResource>>, Option<Res<GraphicsSettings>>),
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut globes: Query<(
        Entity,
        &mut Globe,
        &MeshMaterial3d<GlobeMaterial>,
        &mut Visibility,
    )>,
    mut reach: ResMut<GlobeReach>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GlobeMaterial>>,
    mut commands: Commands,
) {
    // The world's terrain, as the meshing reads it, which only knows it once it meshes a chunk
    let noises = biomes
        .map(|biomes| biomes.0.clone())
        .filter(|noises| !noises.is_void());
    let wells = wells.map_or_else(|| Arc::from([]), |wells| wells.0.clone());
    let same = match (surfaces.as_ref(), noises.as_ref()) {
        (Some(kept), Some(noises)) => {
            Arc::ptr_eq(&kept.noises, noises)
                && (Arc::ptr_eq(&kept.wells, &wells) || kept.wells.is_empty() && wells.is_empty())
        }
        (kept, noises) => kept.is_none() && noises.is_none(),
    };
    if !same {
        *surfaces = noises.map(|noises| TerrainSurfaces::new(noises, wells));
    }
    let surfaces = surfaces.clone();
    let sight = sight.0.as_ref();
    // (where it was just put, over a crossing)
    let eye = match sight {
        Some(sight) => Some(sight.eye),
        None => cameras.iter().next().map(GlobalTransform::translation),
    };
    let over_the_world = rise.0 > 0. && sight.is_none_or(|sight| sight.frame == Frame::Earth);
    let (Some(eye), Some(surfaces), Some(resources), true) =
        (eye, surfaces, resources, over_the_world)
    else {
        for (globe, ..) in &globes {
            commands.entity(globe).despawn();
        }
        reach.set_if_neq(GlobeReach(None));
        return;
    };
    let Ok((entity, mut globe, material, mut shown)) = globes.single_mut() else {
        commands.spawn((
            Globe::default(),
            Transform::default(),
            Visibility::Hidden,
            MeshMaterial3d(materials.add(GlobeMaterial {
                base: StandardMaterial {
                    base_color: Color::WHITE,
                    perceptual_roughness: 0.95,
                    reflectance: 0.2,
                    fog_enabled: false,
                    ..default()
                },
                extension: GlobeLook {
                    params: GlobeParams::default(),
                    weather: resources.weather.clone(),
                    ball: BallParams::default(),
                    surface: None,
                    height: None,
                    clouds: None,
                },
            })),
            NotShadowCaster,
            NotShadowReceiver,
            // Bent in its shader, and thousands of blocks off, past the far plane of the culling
            NoFrustumCulling,
            DespawnOnExit(GameState::Game),
        ));
        return;
    };
    let bend = sight.map_or(curvature(rise.0), |sight| curvature_in(&sight.solar, eye.y));
    let needed = GlobeShape::needed(eye, bend);
    let fits = |shape: &GlobeShape| shape.fits(&needed);
    if !globe.shape.as_ref().is_some_and(fits)
        && !globe
            .building
            .as_ref()
            .is_some_and(|(shape, _)| fits(shape))
    {
        let shape = GlobeShape::to_build(needed);
        let surfaces: Arc<TerrainSurfaces> = surfaces.clone();
        let task = frame_work::spawn(async move { globe_mesh(&surfaces, shape) });
        globe.building = Some((shape, task));
    }
    if let Some((shape, mesh)) = globe
        .building
        .as_mut()
        .and_then(|(shape, task)| Some((*shape, block_on(future::poll_once(task))?)))
    {
        globe.building = None;
        globe.shape = Some(shape);
        commands.entity(entity).insert((
            Mesh3d(meshes.add(mesh)),
            Transform::from_xyz(shape.centre.x as f32, 0., shape.centre.y as f32),
        ));
    }
    let built = globe.shape.is_some();
    let hidden = !built || sight.is_some_and(|sight| gives_way_to_the_ball(sight, &bakes, built));
    shown.set_if_neq(if hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    reach.set_if_neq(GlobeReach(globe.shape.map(|shape| shape.extent)));
    let params = GlobeParams {
        curvature: bend,
        datum: SEA_LEVEL as f32,
        presence: sight.map_or(presence(rise.0), |_| presence_on_the_ball(rise.0)),
        fade_start: FADE_START * FARTHEST,
        fade_end: FARTHEST,
        dip: sky.dip,
        daylight: time.map_or(1., |time| daylight(time.0)),
    };
    let maps = bakes.earth.as_ref();
    if bakes.earth_is_fine() || bakes.earth_is_painted() && eye.y >= RAISED[0] {
        let seconds = frame.map_or(0., |frame| frame.delta_secs());
        globe.painted = (globe.painted + seconds).min(1.);
    }
    let over = |[from, to]: [f32; 2]| smoothstep(from, to, eye.y);
    let ball = match (sight, solar_sky.0.as_ref(), maps) {
        (Some(sight), Some(sky), Some(maps)) => BallParams {
            blend: over(PAINTED) * globe.painted,
            raised: over(RAISED) * globe.painted,
            cloudy: if bakes.clouds.is_some() {
                over(CLOUDED)
            } else {
                0.
            },
            ..earth_params(sight, sky, Lighting::of(graphics.as_deref()), maps.texel)
        },
        _ => BallParams::default(),
    };
    let surface = maps.map(|maps| maps.surface.clone());
    if materials.get(material).is_some_and(|material| {
        let look = &material.extension;
        look.params != params
            || look.ball != ball
            || look.surface != surface
            || look.clouds != bakes.clouds
    }) {
        if let Some(mut material) = materials.get_mut(material) {
            let look = &mut material.extension;
            look.params = params;
            look.ball = ball;
            look.surface = surface;
            look.height = maps.map(|maps| maps.height.clone());
            look.clouds = bakes.clouds.clone();
        }
    }
}

/// Draws the globe up the vault.
pub fn globe_plugin(app: &mut App) {
    embed_shader!(app, "globe.wgsl");
    app.add_plugins(MaterialPlugin::<GlobeMaterial>::default())
        .init_resource::<GlobeReach>()
        .add_systems(
            Update,
            globe_system
                .after(super::solar_vault_sky)
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), |mut reach: ResMut<GlobeReach>| {
            *reach = GlobeReach::default();
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::vault_look::rise_at;
    use shared::world::{TerrainNoises, Vault};

    const VAULT: Vault = Vault {
        fade_bottom: 400,
        void_bottom: 1500,
    };

    #[test]
    fn the_ground_is_flat_at_the_fade_and_bends_more_as_one_climbs() {
        assert_eq!(curvature(0.), 0.);
        assert_eq!(presence(0.), 0.);
        let mut last = (0., 0.);
        for y in (400..=6000).step_by(100) {
            let rise = rise_at(Some(VAULT), y as f32);
            let now = (curvature(rise), presence(rise));
            assert!(now.0 >= last.0 && now.1 >= last.1, "{y}: {now:?} {last:?}");
            last = now;
        }
        assert_eq!(presence(1.), 1.);
        // its edge sinks under the camera's horizontal as one climbs
        let mut last = 0.;
        for y in (400..=6000).step_by(100) {
            let height = y as f32 - SEA_LEVEL as f32;
            let dip = edge_dip(height, curvature(rise_at(Some(VAULT), y as f32)));
            assert!(dip > last && dip < 1., "{y}: {dip} after {last}");
            last = dip;
        }
        // from the Void, the horizon lies well under the camera's horizontal
        let shape = GlobeShape::needed(Vec3::new(0., 1500., 0.), curvature(1.));
        assert!(shape.extent < FARTHEST, "{shape:?}");
    }

    #[test]
    fn a_globe_built_serves_until_the_camera_moves_far_or_climbs_much() {
        let rise = |y: f32| rise_at(Some(VAULT), y);
        let at = |x: f32, y: f32| GlobeShape::needed(Vec3::new(x, y, 30.), curvature(rise(y)));
        let built = GlobeShape::to_build(at(0., 900.));
        assert!(built.fits(&at(0., 900.)));
        assert!(built.fits(&at(built.cell, 900.)));
        assert!(!built.fits(&at(20. * built.cell, 900.)), "moved far");
        assert!(!built.fits(&at(0., 1800.)), "climbed much");
        assert!(!built.fits(&at(0., 500.)), "sank much");
    }

    /// The faces of the mesh, as triangles of positions.
    fn triangles(mesh: &Mesh) -> Vec<[Vec3; 3]> {
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("no indices");
        };
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| Vec3::from_array(positions[i as usize])))
            .collect()
    }

    #[test]
    fn the_globe_faces_up_reaches_its_extent_and_lies_under_the_ground() {
        let noises = Arc::new(TerrainNoises::new(7));
        let surfaces = TerrainSurfaces::new(noises, Arc::from([]));
        let shape = GlobeShape {
            centre: IVec2::new(320, -128),
            cell: 16.,
            extent: 1200.,
        };
        let mesh = globe_mesh(&surfaces, shape);
        let triangles = triangles(&mesh);
        for [a, b, c] in &triangles {
            let normal = (b - a).cross(c - a);
            assert!(normal.y > 0., "a face turned down: {a} {b} {c}");
        }
        let farthest = triangles
            .iter()
            .flatten()
            .map(|p| p.xz().length())
            .fold(0., f32::max);
        assert!(farthest >= shape.extent, "{farthest}");
        // under the surface of the column under the camera, or under the sea
        let middle = triangles[0][0];
        assert_eq!(middle.xz(), Vec2::ZERO);
        let (height, ..) = surfaces.column(shape.centre.x, shape.centre.y);
        assert!(
            middle.y < height.max(SEA_LEVEL) as f32,
            "{middle} over {height}"
        );
    }

    #[test]
    fn the_sea_is_flat_and_a_sky_well_is_a_pit() {
        let grass = [90, 160, 70];
        let (sea, sea_color) = paint(SEA_LEVEL - 30, grass, false);
        assert_eq!(sea, SEA_LEVEL as f32);
        assert!(sea_color.z > sea_color.y, "{sea_color}");
        let (pit, pit_color) = paint(-200, grass, true);
        assert!(pit < SEA_LEVEL as f32 - 100.);
        let (land, land_color) = paint(SEA_LEVEL + 10, grass, false);
        assert_eq!(land, (SEA_LEVEL + 10) as f32);
        assert!(pit_color.length() < land_color.length());
    }
}
