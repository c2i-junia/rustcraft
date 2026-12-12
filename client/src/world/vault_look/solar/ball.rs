//! The balls of the solar system (`docs/rfcs/solar-system.md`): the Earth seen from space and
//! from the planets, and every planet, seen from anywhere, at its true place and size
//! (`Sight::earth`, `Sight::planet`).
//!
//! One mesh serves them all, a cube pushed onto the ball, raised by the heights of each one's
//! ground (`bake`) in `ball.wgsl`. From the Earth the planets are drawn as far as it takes for
//! the physical sky to lay the whole of its air before them (`FARTHER`): pale by day, red on the
//! horizon, as the moon is. At home, where its chunks are shown, a ball sinks under them
//! (`INSET`), and carries its ground on past them.

use std::sync::Arc;

use bevy::asset::{embedded_path, RenderAssetUsages};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Face, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::{block_on, futures_lite::future};
use shared::world::solar::{sky_axis, Frame, Planet, Solar};
use shared::world::{vertical_render_distance, TerrainNoises};
use shared::{CHUNK_SIZE, DAY_DURATION_IN_TICKS};

use super::super::globe::{gives_way_to_the_ball, GlobeReach};
use super::bake::{self, BallMaps, Clouds, EarthLand, Ground, PlanetGround};
use super::sky::{Sky, SolarSky};
use crate::frame_work::{self, Work};
use crate::portal::PortalCamera;
use crate::shader_assets::embedded_shader;
use crate::state::GameState;
use crate::ui::hud::minimap::colors::MinimapColors;
use crate::world::celestial::smoothstep;
use crate::world::lighting::TerrainSurfaces;
use crate::world::overcast::Overcast;
use crate::world::rendering::shaders::ShaderFeatures;
use crate::world::solar::{Sight, SolarSight};
use crate::world::weather::ClientWeather;
use crate::world::{
    granted_render_distance, GraphicsSettings, MaterialResource, RenderDistance,
    ServerRenderDistanceLimit, WorldBiomes, WorldSkyWells,
};

/// How many squares a face of the mesh of a ball has along each side.
const CELLS: usize = 96;
/// How far a planet's ball sinks under the chunks shown, in blocks: under its canyons and its
/// craters. And within how many blocks of the camera none of it is drawn: a shaft dug deeper
/// shows its bottom.
const INSET: f32 = 34.;
const NEAR: f32 = 24.;
/// How many times farther than they are the planets are drawn from the Earth, for 32 km of the
/// air of the physical sky, as much as it lays before anything, to lie before the nearest.
const FARTHER: f32 = 9.;
/// How bright on screen white ground turned to the sun is with the physical sky, as the chunks
/// under the sun of the day are, and without it.
const SUNLIT: f32 = 4.2;
const PLAIN_SUNLIT: f32 = 1.5;
/// How much brighter the planets are in the night of the Earth, to eyes opened to the dark.
const NIGHT_GAIN: f32 = 2.4;
/// How bright what no sun lights is, against the sun: the light of the stars.
const STARLIGHT: f32 = 0.004;
/// How bright the light of the other balls is on the night side of one, against the sun.
const BALL_SHINE: f32 = 0.015;
/// How much the air hides of a planet without the physical sky, by day.
const PLAIN_HAZE: f32 = 0.8;
/// The sides of the maps, in texels: those of the Earth made first, then for good, those of the
/// planets, and those of the clouds. A page bakes on its only thread.
const COARSE: usize = 64;
#[cfg(not(target_arch = "wasm32"))]
const EARTH_SIDE: usize = 512;
#[cfg(target_arch = "wasm32")]
const EARTH_SIDE: usize = 256;
pub const PLANET_SIDE: usize = 256;
const CLOUD_SIDE: usize = 256;
/// How many days the clouds of the Earth take to go around it.
const CLOUD_DAYS: f64 = 5.;
/// The colours of the air of the Earth and of the dust of a planet, lit by the sun.
const EARTH_AIR: Vec3 = Vec3::new(0.16, 0.4, 1.0);
pub const DUST: Vec3 = Vec3::new(0.86, 0.46, 0.27);

/// `Ball` in `surface.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct BallParams {
    pub centre: Vec4,
    pub sun: Vec4,
    pub turn: Vec4,
    pub clouds: Vec4,
    pub air: Vec4,
    pub haze: Vec4,
    pub chunks: Vec2,
    pub inset: f32,
    pub near: f32,
    pub ambient: f32,
    pub cloudy: f32,
    pub hidden: f32,
    pub farther: f32,
    pub shine: Vec4,
    pub blend: f32,
    pub texel: f32,
    pub dust: f32,
    pub raised: f32,
}

/// What `ball.wgsl` draws a ball with.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct BallMaterial {
    #[uniform(100)]
    pub params: BallParams,
    #[texture(101, dimension = "cube")]
    #[sampler(104, visibility(vertex, fragment))]
    pub surface: Handle<Image>,
    #[texture(102, dimension = "cube", visibility(vertex, fragment))]
    pub height: Handle<Image>,
    #[texture(103, dimension = "cube")]
    pub clouds: Option<Handle<Image>>,
    #[storage(107, read_only)]
    pub weather: Handle<ShaderBuffer>,
}

impl Material for BallMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("ball.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("ball.wgsl"))
    }

    // Raised in its vertex shader only, and drawn farther than it is
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout
            .0
            .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?];
        Ok(())
    }
}

/// `Halo` in `halo.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct HaloParams {
    pub centre: Vec4,
    pub sun: Vec4,
    pub air: Vec4,
    pub thin: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct HaloMaterial {
    #[uniform(100)]
    pub params: HaloParams,
}

impl Material for HaloMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("halo.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("halo.wgsl"))
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout
            .0
            .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?];
        // Its far side alone, which the ball hides but past its limb
        descriptor.primitive.cull_mode = Some(Face::Front);
        Ok(())
    }
}

/// Which ball an entity draws.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolarBall {
    Earth,
    /// The planet of that rank.
    Planet(usize),
}

/// The air of a ball, drawn around it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Halo(pub SolarBall);

/// A cube of `cells` × `cells` squares a face pushed onto the ball of radius 1, facing out.
pub fn unit_ball(cells: usize) -> Mesh {
    let side = cells + 1;
    let mut positions = Vec::with_capacity(6 * side * side);
    let mut indices = Vec::with_capacity(6 * cells * cells * 6);
    for face in 0..6 {
        let first = positions.len() as u32;
        for j in 0..side {
            for i in 0..side {
                let across = |at: usize| at as f32 / cells as f32 * 2. - 1.;
                // squares about as large in the corners of the cube as in the middle of a face
                let even = |at: f32| (at * std::f32::consts::FRAC_PI_4).tan();
                positions.push(bake::face_way(face, even(across(i)), even(across(j))).to_array());
            }
        }
        let at = |i: usize, j: usize| first + (j * side + i) as u32;
        for j in 0..cells {
            for i in 0..cells {
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                // `face_way` counts `v` down: the faces turn the other way
                indices.extend([a, c, b, a, d, c]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
}

/// The maps of a ball, on the GPU.
#[derive(Clone, Debug, PartialEq)]
pub struct Maps {
    pub surface: Handle<Image>,
    pub height: Handle<Image>,
    /// The angle a texel spans.
    pub texel: f32,
}

impl Maps {
    fn new(maps: BallMaps, side: usize, images: &mut Assets<Image>) -> Self {
        Self {
            surface: images.add(maps.surface),
            height: images.add(maps.height),
            texel: std::f32::consts::FRAC_PI_2 / side as f32,
        }
    }
}

/// What the ground of the Earth was baked from.
#[derive(Clone)]
struct EarthKey {
    noises: Arc<TerrainNoises>,
    solar: Arc<Solar>,
    anchor: IVec2,
}

impl PartialEq for EarthKey {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.noises, &other.noises)
            && Arc::ptr_eq(&self.solar, &other.solar)
            && self.anchor == other.anchor
    }
}

/// A ground to bake: the clouds of the Earth, a planet of that rank, or the Earth in maps of that
/// side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bake {
    Earth(usize),
    Planet(usize),
    Clouds,
}

/// The maps of the balls of the world, baked one after the other: the meshes of the chunks wait
/// on the same threads.
#[derive(Resource, Default)]
pub struct BallBakes {
    /// The Earth wrapped from the anchor of the camera, all of sea then coarse first, and the side
    /// of its maps, 0 until it is painted.
    pub earth: Option<Maps>,
    earth_side: usize,
    earth_key: Option<EarthKey>,
    pub clouds: Option<Handle<Image>>,
    planets: Vec<Option<Maps>>,
    /// What the maps of each planet are painted from.
    grounds: Vec<Arc<Vec<Ground>>>,
    /// The system the planets were baked of.
    baked_of: Option<Arc<Solar>>,
    baking: Option<(Bake, Work<BallMaps>)>,
}

impl BallBakes {
    /// What to bake next, the Earth if it may be seen (`earth`).
    fn next(&self, earth: bool) -> Option<Bake> {
        let planet = self.planets.iter().position(Option::is_none);
        if earth && self.earth_key.is_some() && self.earth_side == 0 {
            Some(Bake::Earth(COARSE))
        } else if earth && self.clouds.is_none() {
            Some(Bake::Clouds)
        } else if let Some(rank) = planet {
            Some(Bake::Planet(rank))
        } else if earth && self.earth_key.is_some() && self.earth_side == COARSE {
            Some(Bake::Earth(EARTH_SIDE))
        } else {
            None
        }
    }

    /// Whether the Earth is painted, if coarsely.
    pub fn earth_is_painted(&self) -> bool {
        self.earth_side > 0
    }

    /// Whether the Earth is painted for good.
    pub fn earth_is_fine(&self) -> bool {
        self.earth.is_some() && self.earth_side == EARTH_SIDE
    }

    /// What the planet of rank `rank` is painted from, once it is.
    pub fn ground(&self, rank: usize) -> Option<&Arc<Vec<Ground>>> {
        self.planets.get(rank)?.as_ref()?;
        self.grounds.get(rank)
    }

    /// Paints `seen` over the planet of rank `rank`, unless a ground is being painted.
    pub fn paint_seen(&mut self, rank: usize, seen: &mut Vec<(u32, Ground)>) {
        if let (None, Some(ground)) = (&self.baking, self.ground(rank)) {
            let seen = std::mem::take(seen);
            let work = frame_work::spawn(bake::bake_seen(PLANET_SIDE, ground.clone(), seen));
            self.baking = Some((Bake::Planet(rank), work));
        }
    }

    /// Whether a ground is being painted.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.baking.is_some()
    }
}

/// Bakes the grounds of the balls the camera may see, each once: the planets' as soon as the
/// world is entered, the Earth's once the camera climbs toward the height where its globe shows,
/// and again only when it left from another land.
pub fn bake_system(
    sight: Res<SolarSight>,
    colours: Option<Res<MinimapColors>>,
    (biomes, wells): (Option<Res<WorldBiomes>>, Option<Res<WorldSkyWells>>),
    mut bakes: ResMut<BallBakes>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Some(sight), Some(colours)) = (&sight.0, colours) else {
        return;
    };
    let solar = &sight.solar;
    let same = bakes
        .baked_of
        .as_ref()
        .is_some_and(|baked| Arc::ptr_eq(baked, solar));
    if !same || colours.is_changed() {
        *bakes = BallBakes {
            planets: vec![None; solar.planets.len()],
            grounds: vec![default(); solar.planets.len()],
            baked_of: Some(solar.clone()),
            earth: Some(Maps::new(bake::sea(), 1, &mut images)),
            ..default()
        };
    }
    let noises = biomes
        .map(|biomes| biomes.0.clone())
        .filter(|noises| !noises.is_void());
    let seen = sight.frame != Frame::Earth || sight.eye.y > solar.sky as f32 * 0.5;
    if let Some(noises) = noises.filter(|_| seen) {
        let key = EarthKey {
            noises,
            solar: solar.clone(),
            anchor: sight.anchor,
        };
        if bakes.earth_key.as_ref() != Some(&key) {
            bakes.earth_key = Some(key);
            bakes.earth_side = 0;
            if matches!(bakes.baking, Some((Bake::Earth(_), _))) {
                bakes.baking = None;
            }
        }
    }
    let made = bakes
        .baking
        .as_mut()
        .and_then(|(bake, work)| Some((*bake, block_on(future::poll_once(work))?)));
    if let Some((bake, maps)) = made {
        bakes.baking = None;
        match bake {
            Bake::Earth(side) => {
                bakes.earth = Some(Maps::new(maps, side, &mut images));
                bakes.earth_side = side;
            }
            Bake::Planet(rank) => {
                bakes.grounds[rank] = maps.ground.clone();
                bakes.planets[rank] = Some(Maps::new(maps, PLANET_SIDE, &mut images));
            }
            Bake::Clouds => bakes.clouds = Some(images.add(maps.surface)),
        }
    }
    if bakes.baking.is_some() {
        return;
    }
    let Some(next) = bakes.next(seen) else {
        return;
    };
    let work = match (next, &bakes.earth_key) {
        (Bake::Earth(side), Some(key)) => {
            let wells = wells.map_or_else(|| Arc::from([]), |wells| wells.0.clone());
            let land = EarthLand {
                surfaces: TerrainSurfaces::new(key.noises.clone(), wells),
                solar: key.solar.clone(),
                anchor: key.anchor,
            };
            frame_work::spawn(bake::bake(side, land))
        }
        (Bake::Planet(rank), _) => {
            let ground = PlanetGround::new(&solar.planets[rank], &colours);
            frame_work::spawn(bake::bake(PLANET_SIDE, ground))
        }
        _ => frame_work::spawn(bake::bake(CLOUD_SIDE, Clouds)),
    };
    bakes.baking = Some((next, work));
}

/// What lights the balls on screen: the sun of the graphics, and the air of the Earth between.
#[derive(Clone, Copy, Debug)]
pub struct Lighting {
    /// Whether the physical sky is drawn.
    pub physical: bool,
    /// How much of the planets the clouds of the rain hide.
    pub overcast: f32,
    /// The colour behind the world, without the physical sky.
    pub behind: Vec3,
    /// How far the chunks are shown, aside and up and down, in blocks.
    pub chunks: Vec2,
}

impl Lighting {
    /// That of the graphics, nothing between the camera and the balls.
    pub fn of(graphics: Option<&GraphicsSettings>) -> Self {
        Self {
            physical: graphics.is_some_and(|graphics| ShaderFeatures::of(graphics.shaders).sky),
            overcast: 0.,
            behind: Vec3::ZERO,
            chunks: Vec2::ONE,
        }
    }

    fn sunlit(&self) -> f32 {
        if self.physical {
            SUNLIT
        } else {
            PLAIN_SUNLIT
        }
    }
}

/// How the Earth is drawn: a ball of its radius around `Sight::earth`, its ground turned as the
/// land the camera flies over is on it. The same over the ceiling and under it.
pub fn earth_params(sight: &Sight, sky: &Sky, light: Lighting, texel: f32) -> BallParams {
    let solar = &sight.solar;
    let turn = match sight.frame {
        // wholly wrapped, as the sky is from the ceiling
        Frame::Earth => {
            let up = sight.eye.with_y(solar.ceiling as f32);
            solar.view(up, sight.time, sight.anchor).turn
        }
        _ => sight.view.turn,
    };
    let turns = (sight.time / (CLOUD_DAYS * DAY_DURATION_IN_TICKS as f64)).rem_euclid(1.);
    let drift = Quat::from_axis_angle(sky_axis(), -turns as f32 * std::f32::consts::TAU);
    let sun = light.sunlit();
    BallParams {
        centre: sight.earth().extend(solar.earth),
        sun: sky.sun.extend(sun),
        turn: turn.into(),
        clouds: drift.into(),
        air: EARTH_AIR.extend(1.),
        ambient: 0.5 * STARLIGHT * sun,
        cloudy: 1.,
        farther: 1.,
        blend: 1.,
        raised: 1.,
        texel,
        shine: Vec4::Y.truncate().extend(0.),
        ..default()
    }
}

/// How much of the light of the sun a planet gets, as the camera sees it: the Earth's shadow
/// falls on one near the camera, as on all that is around it; from afar the moon keeps its
/// light through it, which else would go out each time it is full.
fn unshadowed(sight: &Sight, planet: &Planet, sun: Vec3) -> f32 {
    let at = sight.planet(planet);
    let from = at - sight.earth();
    let behind = -from.dot(sun);
    let aside = (from + sun * behind).length();
    let radius = sight.solar.earth;
    let lit = if behind > 0. {
        smoothstep(radius - planet.body.half, radius + planet.body.half, aside)
    } else {
        1.
    };
    let far = at.distance(sight.eye) - planet.domain();
    lit.lerp(1., smoothstep(0., 1500., far))
}

/// How the planet of rank `rank` is drawn.
pub fn planet_params(
    sight: &Sight,
    sky: &Sky,
    light: Lighting,
    rank: usize,
    texel: f32,
) -> BallParams {
    let solar = &sight.solar;
    let planet = &solar.planets[rank];
    let middle = sight.planet(planet);
    let home = sight.frame == Frame::Planet(rank);
    // in the dark of the ground's night the eye opens, as the exposure does for the world
    let eye = NIGHT_GAIN.lerp(1., sky.open.max(sky.day()));
    let sun = light.sunlit() * eye;
    let earth = sight.earth() - middle;
    let wide = solar.earth / earth.length();
    let full = 0.5 - 0.5 * earth.normalize_or(Vec3::Y).dot(sky.sun);
    // what no sun lights is as the chunks are there, over its crossing too, and darker from afar
    let near = 1.
        - smoothstep(
            planet.domain(),
            2. * planet.domain(),
            middle.distance(sight.eye),
        );
    BallParams {
        centre: middle.extend(planet.body.half),
        sun: sky.sun.extend(sun * unshadowed(sight, planet, sky.sun)),
        turn: sight.view.turn.into(),
        clouds: Quat::IDENTITY.into(),
        air: DUST.extend(planet.air),
        haze: light.behind.extend(
            // (with the physical sky, its air is drawn before the ball)
            PLAIN_HAZE * sky.day() * (1. - sky.open),
        ),
        chunks: light.chunks,
        inset: if home { INSET } else { 0. },
        near: if home { NEAR } else { 0. },
        ambient: STARLIGHT * sun + HOME_AMBIENT * sky.ambient() * near * sky.open,
        cloudy: 0.,
        hidden: light.overcast * (1. - sky.open),
        farther: FARTHER.lerp(1., sky.open),
        shine: earth
            .normalize_or(Vec3::Y)
            .extend(BALL_SHINE * sun * full * (wide / 0.3).min(1.)),
        blend: 1.,
        texel,
        dust: if home { planet.air } else { 0. },
        raised: 1.,
    }
}

/// How bright the ambient light of the chunks is at a planet's home by day, for its ball to go
/// on as they are.
const HOME_AMBIENT: f32 = 0.1;

/// How the air of `ball`, the Earth's or a planet's, is drawn around it, `amount` of it.
fn halo_params(ball: &BallParams, earth: bool, amount: f32) -> HaloParams {
    // the air of a planet, small, is thicker against it
    let (thin, far) = if earth { (0.011, 1.07) } else { (0.035, 1.22) };
    HaloParams {
        centre: ball.centre,
        sun: ball.sun,
        air: ball.air.truncate().extend(ball.air.w * amount),
        thin: Vec4::new(ball.centre.w * thin, far, ball.farther, 0.),
    }
}

/// How much of the halo of the Earth is drawn from its own frame: the more, the thinner the air
/// of the physical sky is drawn (`VaultSky::of`).
fn earth_halo(sight: &Sight) -> f32 {
    match sight.frame {
        Frame::Earth => smoothstep(0.3, 0.95, sight.solar.wrapping(sight.eye.y)),
        _ => 1.,
    }
}

type BallQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static SolarBall,
        &'static MeshMaterial3d<BallMaterial>,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    Without<Halo>,
>;
type HaloQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Halo,
        &'static MeshMaterial3d<HaloMaterial>,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    Without<SolarBall>,
>;

/// Draws a ball for each planet whose ground is baked, and the Earth out of its own frame, where
/// the globe is it (`vault_look::globe`), each lit and placed as the camera sees it now.
#[allow(clippy::too_many_arguments)]
pub fn balls_system(
    (sight, sky, bakes, globe): (
        Res<SolarSight>,
        Res<SolarSky>,
        Res<BallBakes>,
        Res<GlobeReach>,
    ),
    graphics: Option<Res<GraphicsSettings>>,
    weather: Option<Res<ClientWeather>>,
    cameras: Query<&Camera, (With<Camera3d>, Without<PortalCamera>)>,
    (distance, limit): (
        Option<Res<RenderDistance>>,
        Option<Res<ServerRenderDistanceLimit>>,
    ),
    resources: Option<Res<MaterialResource>>,
    mut shape: Local<Option<Handle<Mesh>>>,
    mut balls: BallQuery,
    mut halos: HaloQuery,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BallMaterial>>,
    mut halo_materials: ResMut<Assets<HaloMaterial>>,
    mut commands: Commands,
) {
    let (Some(sight), Some(sky), Some(resources)) = (&sight.0, &sky.0, resources) else {
        for entity in balls
            .iter()
            .map(|(entity, ..)| entity)
            .chain(halos.iter().map(|(entity, ..)| entity))
        {
            commands.entity(entity).despawn();
        }
        return;
    };
    let chunks = granted_render_distance(distance.as_deref(), limit.as_deref()) as i32;
    let behind = match cameras.iter().next().map(|camera| &camera.clear_color) {
        Some(ClearColorConfig::Custom(color)) => color.to_linear(),
        _ => LinearRgba::BLACK,
    };
    let light = Lighting {
        overcast: 1. - Overcast::current(weather.as_deref()).celestial_visibility(),
        behind: Vec3::new(behind.red, behind.green, behind.blue),
        chunks: Vec2::new(chunks as f32, vertical_render_distance(chunks) as f32)
            * CHUNK_SIZE as f32,
        ..Lighting::of(graphics.as_deref())
    };
    let params = |ball: SolarBall, texel: f32| match ball {
        SolarBall::Earth => BallParams {
            cloudy: if bakes.clouds.is_some() { 1. } else { 0. },
            ..earth_params(sight, sky, light, texel)
        },
        SolarBall::Planet(rank) => planet_params(sight, sky, light, rank, texel),
    };
    let maps = |ball: SolarBall| match ball {
        SolarBall::Earth => bakes.earth.as_ref(),
        SolarBall::Planet(rank) => bakes.planets.get(rank)?.as_ref(),
    };
    let wanted = std::iter::once(SolarBall::Earth)
        .chain((0..sight.solar.planets.len()).map(SolarBall::Planet));
    let never_culled = || {
        (
            NotShadowCaster,
            NotShadowReceiver,
            // Thousands of blocks off, past the far plane of the culling
            NoFrustumCulling,
            DespawnOnExit(GameState::Game),
        )
    };
    let shape = shape
        .get_or_insert_with(|| meshes.add(unit_ball(CELLS)))
        .clone();
    for ball in wanted {
        let Some(maps) = maps(ball) else {
            continue;
        };
        let now = params(ball, maps.texel);
        let at = Transform::from_translation(now.centre.truncate());
        // from the world, the globe is the Earth up to a little under the ceiling
        let given_way = gives_way_to_the_ball(sight, &bakes, globe.0.is_some());
        let shown = if ball == SolarBall::Earth && !given_way {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        match balls.iter_mut().find(|(_, drawn, ..)| **drawn == ball) {
            Some((_, _, handle, mut transform, mut visibility)) => {
                transform.set_if_neq(at);
                visibility.set_if_neq(shown);
                let stale = materials.get(handle).is_some_and(|material| {
                    material.params != now
                        || material.surface != maps.surface
                        || material.clouds != bakes.clouds
                });
                if let Some(mut material) = stale.then(|| materials.get_mut(handle)).flatten() {
                    material.params = now;
                    material.surface = maps.surface.clone();
                    material.height = maps.height.clone();
                    material.clouds = bakes.clouds.clone();
                }
            }
            None => {
                commands.spawn((
                    ball,
                    Mesh3d(shape.clone()),
                    MeshMaterial3d(materials.add(BallMaterial {
                        params: now,
                        surface: maps.surface.clone(),
                        height: maps.height.clone(),
                        clouds: bakes.clouds.clone(),
                        weather: resources.weather.clone(),
                    })),
                    at,
                    shown,
                    never_culled(),
                ));
            }
        }
        if now.air.w <= 0. {
            continue;
        }
        let amount = match ball {
            SolarBall::Earth => earth_halo(sight),
            // in its air, the dust of the sky takes over
            SolarBall::Planet(_) if now.dust > 0. => 1. - sky.dust,
            // through the air of the Earth, it does not show
            SolarBall::Planet(_) => sky.open,
        };
        let now = halo_params(&now, ball == SolarBall::Earth, amount);
        let shown = if amount > 0. {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        match halos.iter_mut().find(|(_, drawn, ..)| drawn.0 == ball) {
            Some((_, _, handle, mut transform, mut visibility)) => {
                transform.set_if_neq(at);
                visibility.set_if_neq(shown);
                let stale = halo_materials
                    .get(handle)
                    .is_some_and(|material| material.params != now);
                if let Some(mut material) = stale.then(|| halo_materials.get_mut(handle)).flatten()
                {
                    material.params = now;
                }
            }
            None => {
                commands.spawn((
                    Halo(ball),
                    Mesh3d(shape.clone()),
                    MeshMaterial3d(halo_materials.add(HaloMaterial { params: now })),
                    at,
                    shown,
                    never_culled(),
                ));
            }
        }
    }
}
