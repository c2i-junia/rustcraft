//! The shaders, a look like the shader packs of Minecraft, made of Bevy's own effects and of the
//! chunk shader, as much of them as the video setting `ShaderQuality` asks for, changed in game
//! as soon as it is set:
//!
//! - a physical sky lit by the sun, in a 16-bit float target tonemapped once at the end, which
//!   also lights the world from every direction (an environment map made from it again as the
//!   sky changes, `SkyMapPacer`) and into which the chunks fade far off; with it, an exposure
//!   that follows the height of the sun, as the eye adapts, and a bloom of what is brighter
//!   than white;
//! - SMAA, or temporal anti-aliasing, instead of MSAA;
//! - water that reflects what is on screen and refracts and absorbs what lies under it;
//! - rays of light through a haze over the ground, thicker at dawn and dusk;
//! - ambient occlusion in screen space, over the voxel ambient occlusion;
//! - longer and sharper shadows.
//!
//! `ShaderQuality::Off` draws the world as it was before them.

use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::asset::{embedded_path, RenderAssetUsages};
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::prepass::{
    BackgroundMotionVectorsBindGroup, BackgroundMotionVectorsPipelineId, DepthPrepass,
    MotionVectorPrepass, NormalPrepass,
};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{
    Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfig, CascadeShadowConfigBuilder,
    DirectionalLightShadowMap, EnvironmentMapLight, FogVolume, GeneratedEnvironmentMapLight,
    ShadowFilteringMethod, SunDisk, VolumetricFog, VolumetricLight,
};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{
    AtmosphereSettings, MaterialPipeline, MaterialPipelineKey, ScreenSpaceAmbientOcclusion,
    ScreenSpaceAmbientOcclusionQualityLevel,
};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureId,
};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::storage::ShaderBuffer;
use bevy::render::view::{ColorGrading, ColorGradingGlobal};
use bevy::shader::ShaderRef;
use wgpu::DeviceType;

use super::volumetric_fog::{drawn_in, one_camera_offset, HazePerCamera};
use crate::camera::{is_liquid_fog, underwater_fog_system, CameraController};
use crate::portal::PortalCamera;
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::world::celestial::{celestial_light_system, smoothstep, CelestialRoot, SkyLight};
use crate::world::lightning::{flash_ambient, flash_exposure, Lightning};
use crate::world::overcast::Overcast;
use crate::world::vault_look::globe::GlobeReach;
use crate::world::vault_look::solar::sky::SolarSky;
use crate::world::vault_look::{ambient_gain, haze_presence, VaultRise, VaultSky};
use crate::world::weather::ClientWeather;
use crate::world::{
    daylight_ambient_system, granted_render_distance, ChunkMaterial, GlobalMaterial,
    GraphicsSettings, MaterialResource, RenderDistance, ServerRenderDistanceLimit, ShaderQuality,
};
use shared::world::terrain::SEA_LEVEL;
use shared::CHUNK_SIZE;

/// How the edges of the faces are smoothed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Antialiasing {
    /// Four samples a pixel, as before the shaders, unless the player turned them off
    /// (`GraphicsSettings::msaa`).
    Msaa,
    /// Edges found in the picture and smoothed.
    Smaa,
    /// Jittered frames blended over time: smooth edges and stable leaves, at the cost of some
    /// blur in motion.
    Taa,
}

/// What a `ShaderQuality` draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderFeatures {
    /// The physical sky, the exposure that follows the sun, the 16-bit float target, the
    /// bloom and the grading of the colours.
    pub sky: bool,
    pub antialiasing: Antialiasing,
    /// Whether SMAA, when it smooths the edges, takes the medium preset rather than the high one.
    pub light_smaa: bool,
    /// Whether the water reflects the screen and refracts what lies under it.
    pub water: bool,
    /// How many steps the rays of light are marched in, if they are drawn.
    pub god_rays: Option<u32>,
    pub ambient_occlusion: Option<ScreenSpaceAmbientOcclusionQualityLevel>,
    /// The width of the shadow map, and how far its cascades reach and the first one ends.
    pub shadow_map: usize,
    pub shadow_distance: f32,
    pub first_shadow_cascade: f32,
    /// How many cascades the sun's shadows have.
    pub shadow_cascades: usize,
    /// How the shadows are filtered without TAA (with it, `ShadowFilteringMethod::Temporal`).
    pub shadow_filtering: ShadowFilteringMethod,
    /// Whether the rain wets the world: darker, glossy ground and puddles (`chunk.wgsl`).
    pub wet: bool,
    /// The largest mip of the bloom, in texels (`Bloom::max_mip_dimension`).
    pub bloom_mip: u32,
    /// The side of a face of the environment map Bevy makes of the physical sky, in texels.
    pub sky_map: u32,
    /// The environment map of the sky is made again at least every this many frames
    /// (`SkyMapPacer`), and sooner when the light of the sky changes.
    pub sky_map_period: u32,
    /// Whether the tables of the atmosphere are computed with fewer samples (`atmosphere`).
    pub lean_atmosphere: bool,
    /// Whether the tables of the atmosphere are smaller, on an integrated GPU: they are the same
    /// at every quality, so that a change of quality never hands the sky's map other textures
    /// (`give_portal_cameras_the_sky`).
    pub small_atmosphere: bool,
}

impl ShaderFeatures {
    /// What `quality` draws on a discrete GPU.
    pub fn of(quality: ShaderQuality) -> Self {
        let off = Self {
            sky: false,
            antialiasing: Antialiasing::Msaa,
            light_smaa: false,
            water: false,
            god_rays: None,
            ambient_occlusion: None,
            shadow_map: 2048,
            // Bevy's own cascades
            shadow_distance: 150.,
            first_shadow_cascade: 10.,
            shadow_cascades: 4,
            shadow_filtering: ShadowFilteringMethod::Gaussian,
            wet: false,
            bloom_mip: 512,
            sky_map: 128,
            sky_map_period: 12,
            lean_atmosphere: true,
            small_atmosphere: false,
        };
        match quality {
            ShaderQuality::Off => off,
            ShaderQuality::Low => Self {
                sky: true,
                antialiasing: Antialiasing::Smaa,
                // Half the passes of the bloom, its glow as warm
                bloom_mip: 256,
                ..off
            },
            ShaderQuality::Medium => Self {
                sky: true,
                antialiasing: Antialiasing::Taa,
                water: true,
                shadow_distance: 160.,
                first_shadow_cascade: 12.,
                ..off
            },
            ShaderQuality::High => Self {
                sky: true,
                antialiasing: Antialiasing::Taa,
                water: true,
                // Each step starts somewhere else in it from frame to frame (`GOD_RAY_JITTER`),
                // which TAA blends: as smooth as 24 steps unjittered, at half the cost
                god_rays: Some(12),
                ambient_occlusion: Some(ScreenSpaceAmbientOcclusionQualityLevel::Medium),
                shadow_map: 2048,
                shadow_distance: 192.,
                first_shadow_cascade: 12.,
                wet: true,
                sky_map: 256,
                sky_map_period: 6,
                lean_atmosphere: false,
                ..off
            },
            ShaderQuality::Ultra => Self {
                sky: true,
                antialiasing: Antialiasing::Taa,
                water: true,
                god_rays: Some(32),
                ambient_occlusion: Some(ScreenSpaceAmbientOcclusionQualityLevel::High),
                shadow_map: 4096,
                shadow_distance: 192.,
                first_shadow_cascade: 12.,
                wet: true,
                sky_map: 512,
                sky_map_period: 6,
                lean_atmosphere: false,
                ..off
            },
        }
    }

    /// What `quality` draws, on an integrated GPU if `integrated`: its memory is the system's,
    /// slow to read and write, so the effects that read or write the most of it are lighter.
    pub fn on(quality: ShaderQuality, integrated: bool) -> Self {
        let features = Self::of(quality);
        if !integrated {
            return features;
        }
        let lighter_occlusion = |level| match level {
            ScreenSpaceAmbientOcclusionQualityLevel::Ultra
            | ScreenSpaceAmbientOcclusionQualityLevel::High => {
                ScreenSpaceAmbientOcclusionQualityLevel::Medium
            }
            _ => ScreenSpaceAmbientOcclusionQualityLevel::Low,
        };
        let cheap_shadows = matches!(quality, ShaderQuality::Off | ShaderQuality::Low);
        let high = matches!(quality, ShaderQuality::High | ShaderQuality::Ultra);
        Self {
            light_smaa: true,
            god_rays: features.god_rays.map(|steps| match quality {
                ShaderQuality::Ultra => steps.min(16),
                _ => steps.min(8),
            }),
            ambient_occlusion: features.ambient_occlusion.map(lighter_occlusion),
            shadow_map: if high { 2048 } else { 1024 },
            shadow_cascades: 3,
            // One tap of the hardware's 2×2 filter rather than 13 without TAA to blend them
            shadow_filtering: if cheap_shadows {
                ShadowFilteringMethod::Hardware2x2
            } else {
                features.shadow_filtering
            },
            bloom_mip: if high { features.bloom_mip } else { 256 },
            sky_map: features.sky_map.min(256),
            sky_map_period: 12,
            lean_atmosphere: true,
            small_atmosphere: true,
            ..features
        }
    }

    /// Whether the depth of the opaque faces is drawn before them: the water, TAA and the
    /// ambient occlusion read it, and every quality with the physical sky uses it with
    /// `OcclusionCulling` to avoid shading hidden chunks with the sky and environment map.
    fn depth_prepass(&self) -> bool {
        self.sky
            || self.water
            || self.antialiasing == Antialiasing::Taa
            || self.ambient_occlusion.is_some()
    }

    /// The tables of the atmosphere of the player's camera: Bevy's, or lighter
    /// (`lean_atmosphere`, `small_atmosphere`). A portal camera's are one texel wider
    /// (`portal_atmosphere`).
    fn atmosphere(&self) -> AtmosphereSettings {
        let mut settings = AtmosphereSettings::default();
        if self.small_atmosphere {
            settings.sky_view_lut_size = UVec2::new(256, 128);
            settings.aerial_view_lut_size = UVec3::new(32, 32, 16);
        }
        if self.lean_atmosphere {
            settings.transmittance_lut_samples = 20;
            settings.multiscattering_lut_samples = 10;
            settings.sky_view_lut_samples = 10;
            settings.aerial_view_lut_samples = 6;
        }
        settings
    }
}

/// How far the start of the rays of light is scattered along them from frame to frame, with
/// TAA, in steps (`volumetric_fog.rs` makes Bevy's jitter a part of a step): a whole step, so
/// that the frames TAA blends sample the whole ray, not the same few points.
const GOD_RAY_JITTER: f32 = 1.;

/// Whether the GPU is integrated, as the adapter says (false while it is not known). A browser
/// tells no type (`DeviceType::Other`): in a page it counts as integrated, as the page shares
/// the GPU with the browser, and most of the GPUs of the players of the web game are.
pub(super) fn integrated_gpu(adapter: Option<&RenderAdapterInfo>) -> bool {
    adapter.is_some_and(|adapter| match adapter.device_type {
        DeviceType::IntegratedGpu => true,
        DeviceType::Other => cfg!(target_arch = "wasm32"),
        _ => false,
    })
}

/// The exposure of the camera without the shaders, `Exposure::BLENDER`, for which the lights of
/// the game were made.
const BASE_EV100: f32 = 9.7;
/// The exposure with the physical sky by day, in the golden hour and by night, as the eye
/// adapts: keyframed on the height of the sun as Vibrant Visuals does.
const DAY_EV100: f32 = 13.;
const GOLDEN_EV100: f32 = 11.8;
const NIGHT_EV100: f32 = 9.4;
/// The light of the sun before the atmosphere filters it, as the physical sky expects.
const RAW_SUNLIGHT: f32 = 130_000.;
/// How far under the horizon the sun still lights the sky, as the sine of its height (6°, the
/// civil twilight), and how high above it its light then comes from.
const TWILIGHT: f32 = 0.1;
const TWILIGHT_LIGHT_HEIGHT: f32 = 0.035;
/// How much brighter the clouds are drawn than their tint, which was made for a sky of at
/// most white: the physical sky is brighter.
const CLOUD_BRIGHTNESS: f32 = 2.2;
/// The ambient light with the physical sky, which lights the world itself by day, and the cool
/// light of the night, a bit brighter: the eye sees in the dark.
const SKY_AMBIENT: f32 = 60.;
const NIGHT_AMBIENT_BOOST: f32 = 1.6;
const NIGHT_AMBIENT_COLOR: Color = Color::srgb(0.62, 0.72, 1.);
/// A touch more vivid, as the packs grade their pictures.
const SATURATION: f32 = 1.12;

/// The bit of `ChunkShading::effects` by which the water reflects the screen and refracts what
/// lies under it (`chunk.wgsl`).
pub const EFFECT_SSR: u32 = 4;

/// The exposure of the camera with the physical sky and the sun at `sun_height`, as the sine
/// of its height.
fn sky_ev100(sun_height: f32) -> f32 {
    if sun_height >= 0. {
        GOLDEN_EV100.lerp(DAY_EV100, (sun_height / 0.3).clamp(0., 1.))
    } else {
        // The sky darkens fast once the sun is down
        GOLDEN_EV100.lerp(NIGHT_EV100, (-sun_height / 0.1).clamp(0., 1.))
    }
}

/// How much brighter the lights must be for the scene to look as bright at `ev100`.
fn light_scale(ev100: f32) -> f32 {
    2f32.powf(ev100 - BASE_EV100)
}

pub fn shaders_plugin(app: &mut App) {
    embed_shader!(app, "horizon.wgsl");
    // The rays of light of the portal cameras, through their oblique near plane
    app.add_plugins(super::volumetric_fog::VolumetricFogPatchPlugin);
    app.add_plugins(MaterialPlugin::<HorizonMaterial>::default())
        .init_resource::<DirectionalLightShadowMap>();
    // The time each pass takes on the GPU, for `bench_shaders`
    if std::env::var_os("RUSTCRAFT_GPU_TIMINGS").is_some() {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }
    app.init_resource::<SkyShown>()
        .add_systems(
            Update,
            (
                (
                    apply_camera_features,
                    give_portal_cameras_the_sky.after(apply_camera_features),
                    share_the_environment_map,
                    apply_atmosphere,
                    drop_the_sky_once_its_atmosphere_is_gone.before(apply_atmosphere),
                    put_the_sky_map_aside_while_off,
                )
                    .after(settle_the_sky),
                settle_the_sky,
                apply_light_features,
                follow_camera_with_horizon.after(crate::state::GameSet::Camera),
                apply_water_features,
                sky_fog.after(underwater_fog_system),
                scale_sky_light
                    .after(celestial_light_system)
                    .after(daylight_ambient_system),
                grade_colors.after(apply_camera_features),
            ),
        )
        .add_systems(
            PostUpdate,
            follow_cameras_with_haze.after(bevy::transform::TransformSystems::Propagate),
        );
    app.init_resource::<SkyMapPace>()
        .add_plugins(ExtractResourcePlugin::<SkyMapPace>::default())
        .add_systems(Update, pace_the_sky_map.after(settle_the_sky));
    if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
        render_app.add_systems(
            bevy::render::Render,
            (
                (
                    forget_the_sky_tables_while_off,
                    forget_the_sky_while_off,
                    drop_stale_background_motion_vectors,
                )
                    .in_set(bevy::render::RenderSystems::PrepareAssets),
                // Once Bevy made the bind groups of the frame, before it filters the map
                pace_the_sky_map_render
                    .after(bevy::render::RenderSystems::PrepareBindGroups)
                    .before(bevy::pbr::generate::downsampling_system)
                    .before(bevy::render::RenderSystems::Render),
            ),
        );
    }
}

fn features(graphics: &GraphicsSettings) -> ShaderFeatures {
    ShaderFeatures::of(graphics.shaders)
}

/// Gives the cameras of the world the effects of the quality chosen, when it changes and when
/// they are made.
///
/// A portal camera draws what the player's camera would see through the portal, into an image
/// that the player's camera shows as it is (`portal.wgsl`): it gets what makes the picture,
/// the physical sky (its light shared, `share_the_environment_map`) and the rays of light, but
/// not the ambient occlusion (below), and leaves to the
/// player's camera what it does to the whole screen, the portals included: the tonemapping
/// (`place_portal_cameras`), the grading of the colours, the bloom and the smoothing of the
/// edges. With the physical sky, its image holds the colours before the tonemapping, in 16-bit
/// floats, as the screen of the player's camera does.
fn apply_camera_features(
    graphics: Res<GraphicsSettings>,
    per_camera: Res<HazePerCamera>,
    all: Query<(Entity, Option<&PortalCamera>), With<Camera3d>>,
    added: Query<(Entity, Option<&PortalCamera>), Added<Camera3d>>,
    shown: Res<SkyShown>,
    adapter: Option<Res<RenderAdapterInfo>>,
    mut applied: Local<Option<(ShaderQuality, bool, bool, bool)>>,
    mut commands: Commands,
) {
    let integrated = integrated_gpu(adapter.as_deref());
    let msaa = graphics.msaa.enabled(integrated);
    // Each camera, and the level of a portal camera
    let now = Some((graphics.shaders, shown.0, msaa, integrated));
    let cameras: Vec<(Entity, Option<usize>)> = if *applied != now {
        all.iter()
            .map(|(camera, portal)| (camera, portal.map(|portal| portal.level)))
            .collect()
    } else {
        added
            .iter()
            .map(|(camera, portal)| (camera, portal.map(|portal| portal.level)))
            .collect()
    };
    *applied = now;
    let mut features = ShaderFeatures::on(graphics.shaders, integrated);
    features.sky = shown.0;
    for (camera, level) in cameras {
        let portal = level.is_some();
        let mut entity = commands.entity(camera);
        if features.sky && portal {
            // Its physical sky comes after the player's (`give_portal_cameras_the_sky`)
            entity.insert(Hdr);
        } else if features.sky {
            entity.insert((
                Hdr,
                Bloom {
                    max_mip_dimension: features.bloom_mip,
                    ..Bloom::NATURAL
                },
                ColorGrading {
                    global: ColorGradingGlobal {
                        post_saturation: SATURATION,
                        ..default()
                    },
                    ..default()
                },
                features.atmosphere(),
                // Bevy 0.19.1 makes the map once, at the size it has then
                // (`prepare_atmosphere_probe_components`), and keeps it across the qualities
                // and the sky switched off and on (`put_the_sky_map_aside_while_off`): the
                // quality the camera of the world first draws the sky at sets its size
                AtmosphereEnvironmentMapLight {
                    size: UVec2::splat(features.sky_map),
                    ..default()
                },
            ));
        } else {
            // Its `AtmosphereSettings` go a frame after the atmosphere
            // (`drop_the_sky_once_its_atmosphere_is_gone`)
            entity
                .remove::<(AtmosphereEnvironmentMapLight, Bloom, Hdr)>()
                .insert((ColorGrading::default(), Exposure::BLENDER));
        }
        // The prepasses go before the effects that need them, and with them
        entity.remove::<(
            TemporalAntiAliasing,
            TemporalJitter,
            MipBias,
            Smaa,
            ScreenSpaceAmbientOcclusion,
            VolumetricFog,
            DepthPrepass,
            NormalPrepass,
            MotionVectorPrepass,
            OcclusionCulling,
        )>();
        let filtering = features.shadow_filtering;
        match features.antialiasing {
            Antialiasing::Msaa => {
                let samples = if msaa { Msaa::Sample4 } else { Msaa::Off };
                entity.insert((samples, filtering));
            }
            // The player's camera smooths the edges seen through the portals with the rest
            _ if portal => {
                entity.insert((Msaa::Off, filtering));
            }
            Antialiasing::Smaa => {
                let smaa = Smaa {
                    preset: if features.light_smaa {
                        SmaaPreset::Medium
                    } else {
                        SmaaPreset::High
                    },
                };
                entity.insert((Msaa::Off, smaa, filtering));
            }
            Antialiasing::Taa => {
                entity.insert((
                    Msaa::Off,
                    TemporalAntiAliasing::default(),
                    ShadowFilteringMethod::Temporal,
                ));
            }
        }
        let use_msaa = features.antialiasing == Antialiasing::Msaa && msaa;
        if features.depth_prepass() || (!portal && !use_msaa) {
            entity.insert(DepthPrepass);
            // The GPU tests the box of each mesh against the depth of the meshes drawn in front
            // of it in the frame before (then the rest against this frame's, so a turn drops
            // nothing), and draws only those it cannot prove hidden: on the rim at a render
            // distance of 64 the prepass shades 40 % fewer vertices, facing a wall 80 % fewer.
            // Not for the portal cameras, whose views move with the portals. The sun's cascades
            // would cull too, but their own test cost more than it saved (lot T4 bench)
            if !portal {
                entity.insert(OcclusionCulling);
            }
        }
        // Bevy's ambient occlusion is noisy from frame to frame and left to TAA to smooth: a
        // portal camera has no TAA, and its occlusion through the portal was noisier and darker
        // than the player's straight on. Without it, the view through a close portal measures
        // as the player's (lot 10 report)
        if let Some(quality_level) = features.ambient_occlusion.filter(|_| !portal) {
            entity.insert(ScreenSpaceAmbientOcclusion {
                quality_level,
                ..default()
            });
        }
        // A portal camera draws the rays of light too, through its oblique near plane
        // (`volumetric_fog.rs`), the view through the portal hazed as the world is. Its rays
        // start where they start, unjittered: TAA, which smooths the jitter, is the player's
        // Not without the shader changed for it (`HazePerCamera`): Bevy's would draw the haze of
        // every portal camera in the player's view too
        if let Some(mut step_count) = features.god_rays.filter(|_| !portal || per_camera.0) {
            // A view through a portal in a portal, small and far, marches no more steps than
            // High: at Ultra, 0.9–1.1 ms of 17 saved with recursion 3 (lot 12 report)
            if level.is_some_and(|level| level >= 2) {
                let high = ShaderFeatures::on(ShaderQuality::High, integrated).god_rays;
                step_count = step_count.min(high.unwrap_or(step_count));
            }
            entity.insert(VolumetricFog {
                ambient_intensity: 0.,
                step_count,
                jitter: if features.antialiasing == Antialiasing::Taa && !portal {
                    GOD_RAY_JITTER
                } else {
                    0.
                },
                ..default()
            });
        }
    }
}

/// Gives the portal cameras the physical sky of the player's camera, a frame after Bevy made the
/// environment map of the player's camera's sky. Bevy 0.19 fills the buffer of the atmosphere
/// only while a single camera has one, and the cameras with one draw with it; never filled, it is
/// missing and nothing is drawn: the player's camera must draw a frame with it alone first. The
/// buffer, filled then, holds the atmosphere of every camera, which is the same one.
///
/// Bevy 0.19.1: the environment map of the sky, which lights the world and which the chunks fade
/// into (`share_the_environment_map`), rests on two private internals of `bevy_pbr`:
///
/// - `prepare_probe_textures` (`atmosphere/environment.rs`) gives the camera of an
///   `AtmosphereEnvironmentMapLight` an `AtmosphereProbeTextures` once, made of the tables of
///   the atmosphere (its LUTs) of the first camera with an atmosphere it finds,
///   `view_textures.iter().next()`, and draws the map with them from then on;
/// - `TextureCache::get` (`bevy_render`, `texture/texture_cache.rs`) hands the textures of a
///   descriptor out each frame to the cameras in the order they ask.
///
/// A portal camera found first had the player's sky drawn with its tables, made from where it
/// looks out: past the chunks, the ground of the planet showed over the horizon, dark, by the
/// order the systems happened to run in. So the portal cameras get the sky once the map is made,
/// while the player's camera was alone, and tables of other sizes (`portal_atmosphere`), which
/// never are the player's camera's. `forget_the_sky_tables_while_off`,
/// `put_the_sky_map_aside_while_off` and `settle_the_sky` keep it so across the sky switched off
/// and on;
/// `the_sky_rests_on_the_internals_of_bevy_0_19_1` fails once Bevy is another version.
///
/// The player's camera's tables change only in their samples with the quality, never in size
/// (`ShaderFeatures::small_atmosphere`): the portal cameras that have the sky take the new
/// samples, their tables still one texel wider.
fn give_portal_cameras_the_sky(
    main: Query<
        (Ref<AtmosphereSettings>, Option<Ref<EnvironmentMapLight>>),
        With<CameraController>,
    >,
    portal_cameras: Query<(Entity, Has<AtmosphereSettings>), With<PortalCamera>>,
    shown: Res<SkyShown>,
    mut commands: Commands,
) {
    let Ok((settings, map)) = main.single() else {
        return;
    };
    let main_sky = !settings.is_added() && map.is_some_and(|map| !map.is_added());
    if !shown.0 || !main_sky {
        return;
    }
    for (camera, has_sky) in &portal_cameras {
        if !has_sky || settings.is_changed() {
            commands.entity(camera).insert(portal_atmosphere(&settings));
        }
    }
}

/// The atmosphere of a portal camera: the player's camera's, `player`, with tables one texel
/// wider, so that no texture of the player's camera's sky is ever handed to a portal camera
/// (`give_portal_cameras_the_sky`).
fn portal_atmosphere(player: &AtmosphereSettings) -> AtmosphereSettings {
    AtmosphereSettings {
        transmittance_lut_size: player.transmittance_lut_size + UVec2::X,
        multiscattering_lut_size: player.multiscattering_lut_size + UVec2::X,
        sky_view_lut_size: player.sky_view_lut_size + UVec2::X,
        aerial_view_lut_size: player.aerial_view_lut_size + UVec3::X,
        ..player.clone()
    }
}

/// Gives the portal cameras the environment map Bevy makes of the physical sky for the player's
/// camera. Each camera with an `AtmosphereEnvironmentMapLight` gets a map of its own, about 30 MB,
/// filtered again on every frame, its camera drawing or not: a pair of portals has six cameras.
/// The sky is the same seen from them, near enough.
fn share_the_environment_map(
    shown: Res<SkyShown>,
    main: Query<&EnvironmentMapLight, (With<CameraController>, Without<PortalCamera>)>,
    portal_cameras: Query<(Entity, Option<&EnvironmentMapLight>), With<PortalCamera>>,
    mut commands: Commands,
) {
    let shared = main.single().ok().filter(|_| shown.0);
    for (camera, map) in &portal_cameras {
        match (shared, map) {
            (Some(shared), Some(map))
                if map.diffuse_map == shared.diffuse_map
                    && map.specular_map == shared.specular_map => {}
            (Some(shared), _) => {
                commands.entity(camera).insert(shared.clone());
            }
            (None, Some(_)) => {
                commands.entity(camera).remove::<EnvironmentMapLight>();
            }
            (None, None) => {}
        }
    }
}

/// How far the shadows of the sun reach with `features` when the chunks shown reach
/// `render_distance` chunks, if known: never past them, where nothing casts any, but never so
/// short that the first cascade has no room.
fn shadow_reach(features: &ShaderFeatures, render_distance: Option<u32>) -> f32 {
    let shown = render_distance.map_or(f32::MAX, |chunks| (chunks * CHUNK_SIZE as u32) as f32);
    features
        .shadow_distance
        .min(shown)
        .max(features.first_shadow_cascade * 4.)
}

/// Gives the light of the sky the shadows of the quality chosen, and the rays of light; the
/// physical sky would draw a disk of the sun of its own, but `celestial.rs` draws it.
#[allow(clippy::too_many_arguments)]
fn apply_light_features(
    graphics: Res<GraphicsSettings>,
    adapter: Option<Res<RenderAdapterInfo>>,
    render_distance: Option<Res<RenderDistance>>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    all: Query<Entity, With<SkyLight>>,
    added: Query<Entity, Added<SkyLight>>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut applied: Local<Option<(ShaderQuality, bool, Option<u32>)>>,
    mut commands: Commands,
) {
    let integrated = integrated_gpu(adapter.as_deref());
    let distance = render_distance
        .as_deref()
        .map(|distance| granted_render_distance(Some(distance), server_limit.as_deref()));
    let now = Some((graphics.shaders, integrated, distance));
    let lights: Vec<Entity> = if *applied != now {
        all.iter().collect()
    } else {
        added.iter().collect()
    };
    *applied = now;
    let features = ShaderFeatures::on(graphics.shaders, integrated);
    if shadow_map.size != features.shadow_map {
        shadow_map.size = features.shadow_map;
    }
    for light in lights {
        let mut entity = commands.entity(light);
        let cascades: CascadeShadowConfig = CascadeShadowConfigBuilder {
            num_cascades: features.shadow_cascades,
            maximum_distance: shadow_reach(&features, distance),
            first_cascade_far_bound: features.first_shadow_cascade,
            ..default()
        }
        .build();
        entity.insert((cascades, SunDisk::OFF));
        if features.god_rays.is_some() {
            entity.insert(VolumetricLight);
        } else {
            entity.remove::<VolumetricLight>();
        }
    }
}

/// The planet under the world, with the physical sky only: its ground is at y = 0.
fn apply_atmosphere(
    shown: Res<SkyShown>,
    atmospheres: Query<Entity, With<Atmosphere>>,
    mut media: ResMut<Assets<ScatteringMedium>>,
    mut commands: Commands,
) {
    let sky = shown.0;
    if sky && atmospheres.is_empty() {
        // The ground of the planet shows under the horizon past the horizon skirt: dark and
        // green, it reads as land far off in the haze
        commands.spawn((
            Atmosphere {
                ground_albedo: Vec3::new(0.05, 0.08, 0.045),
                ..Atmosphere::earth(media.add(ScatteringMedium::earth(256, 256)))
            },
            DespawnOnExit(crate::state::GameState::Game),
        ));
    } else if !sky {
        for atmosphere in &atmospheres {
            commands.entity(atmosphere).despawn();
        }
    }
}

/// Whether the physical sky is shown: as the settings say (`ShaderFeatures::sky`), but once off,
/// on again only after every camera lost its atmosphere (`settle_the_sky`).
#[derive(Resource, Default)]
pub struct SkyShown(pub bool);

/// Shows the physical sky as the settings say, but, once it went off, shows it again only once
/// the atmosphere is gone and no camera has `AtmosphereSettings` left
/// (`drop_the_sky_once_its_atmosphere_is_gone`, a frame after). Switched off for a single frame,
/// the portal cameras kept theirs: Bevy, taking the tables of the player's sky anew
/// (`forget_the_sky_tables_while_off`), could take a portal camera's, and the ground of the
/// planet showed over the horizon until the next switch.
fn settle_the_sky(
    graphics: Res<GraphicsSettings>,
    atmospheres: Query<(), With<Atmosphere>>,
    cameras: Query<(), With<AtmosphereSettings>>,
    mut shown: ResMut<SkyShown>,
) {
    let wanted = features(&graphics).sky;
    let settled = shown.0 || (atmospheres.is_empty() && cameras.is_empty());
    let next = wanted && settled;
    if shown.0 != next {
        shown.0 = next;
    }
}

/// Takes the physical sky from the cameras once its atmosphere is gone, switched off
/// (`apply_atmosphere`), a frame after. Bevy 0.19.1's `extract_atmosphere` takes the atmosphere
/// it extracted (`ExtractedAtmosphere`) only from the cameras that still have
/// `AtmosphereSettings` when there is none; a camera that lost both at once kept it on its
/// render entity, the atmosphere's `ScatteringMedium` dropped, and
/// `prepare_atmosphere_bind_groups` panicked on the next frame.
fn drop_the_sky_once_its_atmosphere_is_gone(
    shown: Res<SkyShown>,
    atmospheres: Query<(), With<Atmosphere>>,
    cameras: Query<Entity, With<AtmosphereSettings>>,
    mut commands: Commands,
) {
    if shown.0 || !atmospheres.is_empty() {
        return;
    }
    for camera in &cameras {
        commands.entity(camera).remove::<AtmosphereSettings>();
    }
}

/// The map of the sky Bevy made for the player's camera (`AtmosphereEnvironmentMapLight`), put
/// aside while the physical sky is off (`put_the_sky_map_aside_while_off`).
#[derive(Component)]
struct SkyMapAside(GeneratedEnvironmentMapLight);

/// Puts aside the map of the sky of the player's camera while the physical sky is off, and gives
/// it back once it is on again, for Bevy to make anew. Bevy 0.19.1 makes the map once
/// (`prepare_atmosphere_probe_components`, which leaves a camera that has its private
/// `AtmosphereEnvironmentMap`), and keeps it, and its `EnvironmentMapLight`, once the
/// atmosphere goes: off, the world was still lit by the sky of the moment it went off. And it
/// draws the map with the tables of the atmosphere it took once, on the camera's render entity
/// (`prepare_probe_textures`, `AtmosphereProbeTextures`): on again, the camera's tables were
/// new textures (`TextureCache::get` drops those unused for 3 frames), the map was drawn with
/// the old ones, as they were when the sky went off, and the chunks faded into a sky of dusk at
/// noon: `forget_the_sky_tables_while_off` takes them from the same render entity while the sky
/// is off, and Bevy takes them anew once it is on, the player's camera alone with an atmosphere
/// then (`settle_the_sky`, `give_portal_cameras_the_sky`).
fn put_the_sky_map_aside_while_off(
    shown: Res<SkyShown>,
    cameras: Query<
        (
            Entity,
            Option<&GeneratedEnvironmentMapLight>,
            Option<&SkyMapAside>,
        ),
        (With<Camera3d>, Without<PortalCamera>),
    >,
    mut was_on: Local<Option<bool>>,
    mut commands: Commands,
) {
    let on = shown.0;
    if was_on.replace(on).is_none_or(|was_on| was_on == on) {
        return;
    }
    for (camera, generated, aside) in &cameras {
        let mut entity = commands.entity(camera);
        match (on, generated, aside) {
            (false, Some(generated), _) => {
                entity
                    .insert(SkyMapAside(generated.clone()))
                    .remove::<(GeneratedEnvironmentMapLight, EnvironmentMapLight)>();
            }
            (true, _, Some(aside)) => {
                entity.insert(aside.0.clone()).remove::<SkyMapAside>();
            }
            _ => {}
        }
    }
}

/// Drops Bevy's cached background motion-vector pass from cameras that no longer have
/// `MotionVectorPrepass`. Bevy 0.19 leaves those components on the render entity when TAA turns
/// off while `DepthPrepass` stays on (e.g. Medium -> Low), which fails wgpu validation against
/// the depth-only prepass.
fn drop_stale_background_motion_vectors(
    cameras: Query<
        Entity,
        (
            Without<MotionVectorPrepass>,
            Or<(
                With<BackgroundMotionVectorsPipelineId>,
                With<BackgroundMotionVectorsBindGroup>,
            )>,
        ),
    >,
    mut commands: Commands,
) {
    for camera in &cameras {
        commands.entity(camera).remove::<(
            BackgroundMotionVectorsPipelineId,
            BackgroundMotionVectorsBindGroup,
        )>();
    }
}

/// The name Bevy 0.19.1 gives the tables of the atmosphere it draws the map of the sky with,
/// taken once on the camera's render entity (`bevy_pbr::atmosphere::environment`, private).
const PROBE_TEXTURES: &str = "bevy_pbr::atmosphere::environment::AtmosphereProbeTextures";

/// Bevy 0.19.1: in the render world, takes from the cameras whose atmosphere is gone, the sky
/// off, the tables of the atmosphere Bevy drew their map of the sky with
/// (`AtmosphereProbeTextures`, private, found by its name, which Bevy's `debug` feature keeps),
/// so that Bevy takes them anew from
/// the camera once the sky is on again (`prepare_probe_textures`). It kept them: the camera's
/// own tables were new textures by then (`TextureCache::get` drops those unused for 3 frames)
/// and the map was drawn with the old ones, as they were when the sky went off: the chunks
/// faded into a sky of dusk at noon. It takes them anew while the player's camera is alone with
/// an atmosphere (`settle_the_sky`, `give_portal_cameras_the_sky`). The name needs Bevy's
/// `debug` feature, which `client/Cargo.toml` asks of `bevy_utils`. Only the player's camera has
/// an `AtmosphereEnvironmentMapLight` here; on a `LightProbe` entity, which never has an
/// `ExtractedAtmosphere`, Bevy would make the tables again every frame.
fn forget_the_sky_tables_while_off(
    world: &mut World,
    mut probe_textures: Local<Option<bevy::ecs::component::ComponentId>>,
    mut frames_without: Local<u32>,
    mut looked_among: Local<usize>,
) {
    // Looked for again only once more components are known
    let known = world.components().len();
    if probe_textures.is_none() && known != *looked_among {
        *looked_among = known;
        *probe_textures = world
            .components()
            .iter_registered()
            .find(|info| info.name().to_string() == PROBE_TEXTURES)
            .map(|info| info.id());
    }
    // Not yet made, as long as the sky was never on; still not a second after it is, Bevy
    // changed
    let Some(probe_textures) = *probe_textures else {
        let sky = world
            .query_filtered::<(), With<bevy::pbr::ExtractedAtmosphere>>()
            .iter(world)
            .next()
            .is_some();
        if sky {
            *frames_without += 1;
            if *frames_without == 60 {
                error!(
                    "No {PROBE_TEXTURES} in the render world: switched off and on, the sky's map \
                     will keep the tables of the moment it went off"
                );
            }
        }
        return;
    };
    let mut query = QueryBuilder::<Entity, Without<bevy::pbr::ExtractedAtmosphere>>::new(world)
        .with_id(probe_textures)
        .build();
    let stale: Vec<Entity> = query.iter(world).collect();
    for entity in stale {
        world.entity_mut(entity).remove_by_id(probe_textures);
    }
}

/// Bevy 0.19.1: in the render world, takes from the cameras whose atmosphere is gone, the sky
/// off, the offset of their atmosphere's transforms (`AtmosphereTransformsOffset`), which Bevy
/// puts again every frame on those that have one (`prepare_atmosphere_transforms`). It kept
/// it, with the rest of what its passes of the sky draw with (`render_sky`,
/// `atmosphere_luts`), so the sky was still drawn, its pipeline made for a screen of 16-bit
/// floats (`Hdr`), into the 8-bit screen of the camera without shaders: wgpu refused the frame
/// and the game quit. Both passes need this offset, so without it neither draws.
fn forget_the_sky_while_off(
    cameras: Query<
        Entity,
        (
            With<bevy::pbr::resources::AtmosphereTransformsOffset>,
            Without<bevy::pbr::ExtractedAtmosphere>,
        ),
    >,
    mut commands: Commands,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .remove::<bevy::pbr::resources::AtmosphereTransformsOffset>();
    }
}

/// How often the environment map of the sky is made again, handed to the render world
/// (`pace_the_sky_map`, `SkyMapPacer`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, ExtractResource)]
pub struct SkyMapPace {
    /// At least every this many frames (`ShaderFeatures::sky_map_period`).
    pub period: u32,
    /// Changed with the quality, the sky shown and the GPU known: the map is then made on every
    /// frame for a while, as when it is new.
    pub epoch: u32,
}

/// Sets the pace of the environment map of the sky from the quality and the GPU.
fn pace_the_sky_map(
    graphics: Res<GraphicsSettings>,
    shown: Res<SkyShown>,
    adapter: Option<Res<RenderAdapterInfo>>,
    mut pace: ResMut<SkyMapPace>,
    mut last: Local<Option<(ShaderQuality, bool, bool)>>,
) {
    let integrated = integrated_gpu(adapter.as_deref());
    let now = (graphics.shaders, shown.0, integrated);
    let mut next = *pace;
    next.period = ShaderFeatures::on(graphics.shaders, integrated).sky_map_period;
    if last.replace(now) != Some(now) {
        next.epoch = next.epoch.wrapping_add(1);
    }
    pace.set_if_neq(next);
}

/// For how many frames the environment map of the sky is made on every frame once it is new, or
/// the quality or the sky changed: the map Bevy makes is black until it is drawn, and it is
/// drawn only once its pipelines are ready.
const SKY_MAP_WARM_FRAMES: u32 = 8;

/// How far the light of the sky may turn before its map is made again: half a degree.
const SKY_MAP_TURN_COS: f32 = 0.999_961_9;

/// How much the light of the sky may brighten or dim before its map is made again, as a part
/// of it: the overcast and the twilight dim the sun.
const SKY_MAP_DIMMING: f32 = 0.03;

/// How far the camera of the sky's map may climb or sink before the map is made again, in
/// blocks: the sky seen from higher is another.
const SKY_MAP_CLIMB: f32 = 8.;

/// What the sky's map was last made with: the direction and the colour times the illuminance of
/// each directional light, and the height of the camera.
#[derive(Clone, Debug, Default, PartialEq)]
struct SkyLightKey {
    lights: Vec<(Vec3, Vec3)>,
    altitude: f32,
}

impl SkyLightKey {
    /// Whether the sky lit as `self` looks other than lit as `made`, its map made then.
    fn moved_from(&self, made: &SkyLightKey) -> bool {
        (self.altitude - made.altitude).abs() > SKY_MAP_CLIMB
            || self.lights.len() != made.lights.len()
            || self.lights.iter().zip(&made.lights).any(
                |((direction, light), (made_direction, made_light))| {
                    let scale = light.max_element().max(made_light.max_element());
                    direction.dot(*made_direction) < SKY_MAP_TURN_COS
                        || (*light - *made_light).abs().max_element() > SKY_MAP_DIMMING * scale
                },
            )
    }
}

/// What a frame of the render world tells the pace of the sky's map.
#[derive(Clone, Debug, PartialEq)]
struct SkyMapFrame {
    pace: SkyMapPace,
    /// The cameras with a map of the sky, and the texture of each map.
    maps: Vec<(Entity, TextureId)>,
    light: SkyLightKey,
}

/// Decides, frame after frame, whether Bevy draws the environment map of the sky
/// (`atmosphere_environment`, in the frame's render graph) and filters it into the light of
/// the sky (`downsampling_system` and `filtering_system`, before the graph). Bevy 0.19.1 does
/// both on every frame: on an Iris Xe, 21 ms of a frame at 512 texels a side. The sky changes
/// slowly: the map is drawn again on every frame for a while once it is new or the quality
/// changed (`SKY_MAP_WARM_FRAMES`), when the light of the sky turns, dims or brightens, when its
/// camera climbs or sinks (`SkyLightKey`), and at least every `SkyMapPace::period` frames.
///
/// The filtering reads the map the frame before drew, its graph running after the filtering:
/// the map is filtered only on the frame after it was drawn, and never filtered while it was
/// not (as filtering the same map again changes nothing).
#[derive(Default)]
struct SkyMapPacer {
    pace_epoch: Option<u32>,
    maps: Vec<(Entity, TextureId)>,
    warm: u32,
    /// The frames since the map was last drawn.
    since: u32,
    made_with: Option<SkyLightKey>,
    drawn_last_frame: bool,
}

impl SkyMapPacer {
    /// Whether the map is drawn and whether it is filtered on `frame`.
    fn frame(&mut self, frame: SkyMapFrame) -> (bool, bool) {
        if self.pace_epoch != Some(frame.pace.epoch) || self.maps != frame.maps {
            self.pace_epoch = Some(frame.pace.epoch);
            self.maps = frame.maps;
            self.warm = SKY_MAP_WARM_FRAMES;
        }
        let moved = self
            .made_with
            .as_ref()
            .is_none_or(|made| frame.light.moved_from(made));
        let due = self.since + 1 >= frame.pace.period.max(1);
        let draw = self.warm > 0 || moved || due;
        let filter = self.warm > 0 || self.drawn_last_frame;
        self.warm = self.warm.saturating_sub(1);
        self.drawn_last_frame = draw;
        if draw {
            self.since = 0;
            self.made_with = Some(frame.light);
        } else {
            self.since += 1;
        }
        (draw, filter)
    }

    /// No map of the sky this frame: the next one is new.
    fn forget(&mut self) {
        *self = Self {
            pace_epoch: self.pace_epoch,
            ..default()
        };
    }
}

/// The name Bevy 0.19.1 gives the bind group it draws the map of the sky with, made again on
/// every frame (`bevy_pbr::atmosphere::environment`, private).
const PROBE_BIND_GROUPS: &str = "bevy_pbr::atmosphere::environment::AtmosphereProbeBindGroups";

/// Bevy 0.19.1: in the render world, once the bind groups of the frame are made and before the
/// map of the sky is filtered, takes from the cameras of the sky's map the bind groups of what
/// `SkyMapPacer` skips this frame: the map's (`AtmosphereProbeBindGroups`, private, found by
/// its name, which Bevy's `debug` feature keeps), which `atmosphere_environment` draws it with
/// in the render graph of each camera with an atmosphere, and the filtering's
/// (`GeneratorBindGroups`). Bevy makes both again on the next frame. Without the first, found
/// no more, the map is drawn on every frame and only its filtering is paced.
#[allow(clippy::type_complexity)]
fn pace_the_sky_map_render(
    world: &mut World,
    maps: &mut QueryState<(
        Entity,
        &bevy::pbr::generate::RenderEnvironmentMap,
        Option<&bevy::render::view::ExtractedView>,
    )>,
    lights: &mut QueryState<&bevy::pbr::ExtractedDirectionalLight>,
    mut pacer: Local<SkyMapPacer>,
    mut probe_groups: Local<Option<bevy::ecs::component::ComponentId>>,
    mut looked_among: Local<usize>,
    mut frames_without: Local<u32>,
) {
    let found: Vec<(Entity, TextureId, f32)> = maps
        .iter(world)
        .map(|(entity, map, view)| {
            let altitude = view.map_or(0., |view| view.world_from_view.translation().y);
            (entity, map.environment_map.texture.id(), altitude)
        })
        .collect();
    if found.is_empty() {
        pacer.forget();
        return;
    }
    let known = world.components().len();
    if probe_groups.is_none() && known != *looked_among {
        *looked_among = known;
        *probe_groups = world
            .components()
            .iter_registered()
            .find(|info| info.name().to_string() == PROBE_BIND_GROUPS)
            .map(|info| info.id());
    }
    if probe_groups.is_none() {
        *frames_without += 1;
        if *frames_without == 60 {
            error!(
                "No {PROBE_BIND_GROUPS} in the render world: the map of the sky is drawn on every \
                 frame"
            );
        }
    }
    let sky_lights: Vec<(Vec3, Vec3)> = lights
        .iter(world)
        .map(|light| {
            let direction = light.transform.back().as_vec3();
            (direction, light.color.to_vec3() * light.illuminance)
        })
        .collect();
    let frame = SkyMapFrame {
        pace: world
            .get_resource::<SkyMapPace>()
            .copied()
            .unwrap_or_default(),
        maps: found
            .iter()
            .map(|(entity, texture, _)| (*entity, *texture))
            .collect(),
        light: SkyLightKey {
            lights: sky_lights,
            altitude: found[0].2,
        },
    };
    let (draw, filter) = pacer.frame(frame);
    for (entity, ..) in found {
        let mut camera = world.entity_mut(entity);
        if let Some(groups) = probe_groups.filter(|_| !draw) {
            camera.remove_by_id(groups);
        }
        if !filter {
            camera.remove::<bevy::pbr::generate::GeneratorBindGroups>();
        }
    }
}

/// The haze lit by the sun, a layer over the ground around a camera, which only that camera
/// draws (`one_camera_offset`): one for the camera of the world, the player's (or the bench's),
/// and one for each portal camera that draws, so that a portal camera far from the player sees
/// the haze the player will see after crossing, and the player's own view never changes with
/// the portals.
#[derive(Component)]
struct GodRayVolume {
    camera: Entity,
}

/// The size of the layer of haze around a camera, in blocks.
const HAZE_SIZE: Vec3 = Vec3::new(640., 140., 640.);
/// The heights between which the layer of haze lies: over the ground, its top not seen against
/// the sky.
pub(crate) const HAZE_BOTTOM: f32 = SEA_LEVEL as f32 + 30. - HAZE_SIZE.y / 2.;
pub(crate) const HAZE_TOP: f32 = SEA_LEVEL as f32 + 30. + HAZE_SIZE.y / 2.;

/// The volume of the layer of haze of a camera at `camera`, `portal` if it is a portal camera:
/// the layer, under the camera. A portal camera above the layer or under it stands 2 blocks
/// within its volume, stretched to hold it, which Bevy then draws from inside: from outside, it
/// draws the faces of the volume, which the portal camera's oblique near plane, on the twin,
/// clips when the twin is in the layer and the camera out of it, and the view through the
/// portal had no haze (lot 12 report). The shader marches only the layer
/// (`one_camera_offset`).
fn haze_transform(camera: Vec3, portal: bool) -> Transform {
    let (mut bottom, mut top) = (HAZE_BOTTOM, HAZE_TOP);
    if portal {
        bottom = bottom.min(camera.y - 2.);
        top = top.max(camera.y + 2.);
    }
    Transform::from_xyz(camera.x, (bottom + top) / 2., camera.z).with_scale(Vec3::new(
        HAZE_SIZE.x,
        top - bottom,
        HAZE_SIZE.z,
    ))
}

/// Keeps a layer of haze under the camera of the world and each portal camera that draws, once
/// the transforms are propagated, so that each stands where its camera is in the frame drawn:
/// a camera draws only the haze that says where it stands and where it looks
/// (`one_camera_offset`). Without the shader changed for that (`HazePerCamera`), only the camera
/// of the world has its layer, untagged, as before the portal cameras drew the haze.
#[allow(clippy::too_many_arguments)]
fn follow_cameras_with_haze(
    graphics: Res<GraphicsSettings>,
    per_camera: Res<HazePerCamera>,
    weather: Option<Res<ClientWeather>>,
    world_cameras: Query<
        (Entity, &GlobalTransform),
        (With<Camera3d>, Without<PortalCamera>, Without<GodRayVolume>),
    >,
    portal_cameras: Query<
        (Entity, &GlobalTransform, &Camera),
        (With<PortalCamera>, Without<GodRayVolume>),
    >,
    roots: Query<&Transform, (With<CelestialRoot>, Without<GodRayVolume>)>,
    rise: Option<Res<VaultRise>>,
    mut volumes: Query<(
        Entity,
        &GodRayVolume,
        &mut Transform,
        &mut GlobalTransform,
        &mut FogVolume,
    )>,
    mut commands: Commands,
) {
    let mut cameras: Vec<(Entity, GlobalTransform, bool)> = Vec::new();
    if features(&graphics).god_rays.is_some() {
        if let Some((camera, transform)) = world_cameras.iter().next() {
            cameras.push((camera, *transform, false));
            if per_camera.0 {
                cameras.extend(
                    portal_cameras
                        .iter()
                        .filter(|(_, _, camera)| camera.is_active)
                        .map(|(camera, transform, _)| (camera, *transform, true)),
                );
            }
        }
    }
    let offset = |camera: &GlobalTransform, portal: bool| {
        if per_camera.0 {
            one_camera_offset(camera, portal)
        } else {
            Vec3::ZERO
        }
    };
    // A camera that would draw the volume of one before it, standing in the same place and
    // looking the same way, as the portal cameras of pairs side by side whose twins are as far
    // apart do, shares it: with one of its own, it would draw both, the haze twice as thick
    let mut owners: Vec<(Entity, GlobalTransform, bool)> = Vec::new();
    for (camera, at, portal) in cameras {
        let shares = owners.iter().any(|(_, owner, owner_portal)| {
            drawn_in(&at, owner.translation().xz(), offset(owner, *owner_portal))
        });
        if !shares {
            owners.push((camera, at, portal));
        }
    }
    let cameras = owners;
    // The haze thickens as the sun goes down, as in the shader packs: rays of light at dawn and
    // dusk, a clear sky at noon
    let sun_height = roots
        .iter()
        .next()
        .map_or(0., |root| (root.rotation * Vec3::Z).y);
    let density = 0.008 * 1f32.lerp(0.12, ((sun_height - 0.1) / 0.4).clamp(0., 1.));
    // No rays of light under an overcast sky: unlit, the haze would only darken the sky
    let density = density * Overcast::current(weather.as_deref()).celestial_visibility();
    // Seen from high up the vault, the layer's box would show over the ground
    let density = density * haze_presence(rise.map_or(0., |rise| rise.0));
    // Without rays, no layer: Bevy would still march the haze over the whole screen, for nothing.
    // The layers come back when the sky clears.
    let cameras = if density > 0. { cameras } else { Vec::new() };
    let mut followed = Vec::new();
    for (volume, haze, mut transform, mut global, mut fog) in &mut volumes {
        let Some((_, at, portal)) = cameras.iter().find(|(camera, ..)| *camera == haze.camera)
        else {
            commands.entity(volume).despawn();
            continue;
        };
        followed.push(haze.camera);
        *transform = haze_transform(at.translation(), *portal);
        *global = GlobalTransform::from(*transform);
        let offset = offset(at, *portal);
        if fog.density_factor != density || fog.density_texture_offset != offset {
            fog.density_factor = density;
            fog.density_texture_offset = offset;
        }
    }
    for (camera, at, portal) in cameras {
        if followed.contains(&camera) {
            continue;
        }
        let transform = haze_transform(at.translation(), portal);
        commands.spawn((
            GodRayVolume { camera },
            FogVolume {
                density_factor: density,
                scattering: 0.6,
                absorption: 0.1,
                scattering_asymmetry: 0.7,
                // Only a portal camera's volume, stretched to hold it, is cut to the layer
                density_texture_offset: offset(&at, portal),
                ..default()
            },
            transform,
            GlobalTransform::from(transform),
            DespawnOnExit(crate::state::GameState::Game),
        ));
    }
}

/// The water reflects the screen and refracts what lies under it, or is blended over it as
/// before the shaders. It does only with the effects on: `chunk.wgsl` draws what lies under it
/// with the water's own shading (`EFFECT_WATER`), and opaque without it, the water would be a
/// slab of its texture.
fn apply_water_features(
    graphics: Res<GraphicsSettings>,
    materials: Res<MaterialResource>,
    mut chunk_materials: ResMut<Assets<ChunkMaterial>>,
) {
    let water = features(&graphics).water && graphics.effects;
    let Some(handle) = materials.chunk_materials.get(&GlobalMaterial::Liquids) else {
        return;
    };
    let Some(material) = chunk_materials.get(handle) else {
        return;
    };
    let effects = if water {
        material.extension.shading.effects | EFFECT_SSR
    } else {
        material.extension.shading.effects & !EFFECT_SSR
    };
    let alpha_mode = if water {
        AlphaMode::Opaque
    } else {
        AlphaMode::Blend
    };
    // (the settings shade the material anew without `EFFECT_SSR`, before or after this)
    if material.extension.shading.effects == effects && material.base.alpha_mode == alpha_mode {
        return;
    }
    let mut material = chunk_materials.get_mut(handle).unwrap();
    material.extension.shading.effects = effects;
    // Opaque, the water is drawn after the other opaque faces, with a copy of them
    // (`specular_transmission > 0`), and stays out of the depth prepass
    material.base.alpha_mode = alpha_mode;
    material.base.specular_transmission = if water { 1. } else { 0. };
}

/// With the physical sky, above the water, the chunks fade into the sky itself, which
/// `chunk.wgsl` reads from the environment map of the atmosphere where the fog is transparent;
/// the atmosphere draws the sky over a black background. `underwater_fog_system` gives them
/// back their colours without it, and so does a zone of the worldgen mods (`zone_look`), whose
/// fog is its own.
fn sky_fog(
    graphics: Res<GraphicsSettings>,
    zone: Option<Res<crate::world::zone_look::ZoneAmbience>>,
    air: Option<Res<crate::world::biome_look::BiomeAir>>,
    mut cameras: Query<(&mut Camera, &mut DistanceFog)>,
) {
    let air = air.as_deref().map(|air| air.shown);
    if !features(&graphics).sky || zone.is_some_and(|zone| zone.shows_fog()) {
        return;
    }
    for (mut camera, mut fog) in &mut cameras {
        if is_liquid_fog(&fog, air.as_ref()) {
            continue;
        }
        if fog.color.alpha() != 0. {
            fog.color.set_alpha(0.);
        }
        if !matches!(camera.clear_color, ClearColorConfig::Custom(c) if c == Color::BLACK) {
            camera.clear_color = ClearColorConfig::Custom(Color::BLACK);
        }
    }
}

/// With the physical sky, the sun is as bright as it is above the atmosphere, which filters
/// it, and the moon and the ambient light as bright on screen as without it; the exposure
/// follows the height of the sun. The sun still lights the sky a while after it has set, from
/// just above the horizon, so that the sky glows at dusk and dawn; the moon takes over after.
///
/// Under the clouds of the rain, the sun and the moon dim (`celestial_light_system` dims the
/// moon), and the even light of the grey sky, an ambient light, takes over from the blue light
/// of the atmosphere, so that the shadows fade out. A flash of lightning lights the ambient
/// light up, and the eye opens to it.
fn scale_sky_light(
    graphics: Res<GraphicsSettings>,
    weather: Option<Res<ClientWeather>>,
    lightning: Option<Res<Lightning>>,
    roots: Query<&Transform, With<CelestialRoot>>,
    mut lights: Query<
        (&mut Transform, &mut DirectionalLight),
        (With<SkyLight>, Without<CelestialRoot>),
    >,
    mut cameras: Query<(&mut Exposure, Option<&mut EnvironmentMapLight>), With<Camera3d>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    (rise, solar): (Option<Res<VaultRise>>, Option<Res<SolarSky>>),
) {
    let overcast = Overcast::current(weather.as_deref());
    if !features(&graphics).sky {
        let color = overcast.ambient_color(Color::WHITE);
        if ambient.color != color {
            ambient.color = color;
        }
        return;
    }
    let Some(root) = roots.iter().next() else {
        return;
    };
    let sun = root.rotation * Vec3::Z;
    // In a solar system, over the limb of the ball that hides it, its light free to come from
    // under the camera in space
    let solar = solar.and_then(|solar| solar.0);
    let height = solar.map_or(sun.y, |sky| sky.height);
    let lowest = solar.map_or(TWILIGHT_LIGHT_HEIGHT, |sky| {
        sky.lowest_light(TWILIGHT_LIGHT_HEIGHT)
    });
    let ev100 = sky_ev100(height);
    let environment = overcast.environment_light();
    let flash = lightning.map_or(0., |lightning| lightning.flash());
    let opened = ev100 - flash_exposure(flash);
    for (mut exposure, light) in &mut cameras {
        if exposure.ev100 != opened {
            exposure.ev100 = opened;
        }
        if let Some(mut light) = light.filter(|light| light.intensity != environment) {
            light.intensity = environment;
        }
    }
    for (mut transform, mut light) in &mut lights {
        if height > -TWILIGHT {
            // From where the sun is, but never from under the ground
            let from = sun.with_y(sun.y.max(lowest)).normalize();
            transform.rotation = Quat::from_rotation_arc(Vec3::Z, root.rotation.inverse() * from);
            light.illuminance = RAW_SUNLIGHT * smoothstep(-TWILIGHT, 0.1, height) * overcast.sun();
            light.color = Color::WHITE;
        } else {
            light.illuminance *= light_scale(ev100) * smoothstep(TWILIGHT, 2. * TWILIGHT, -height);
        }
    }
    // up the vault, the black sky lights nothing: the ambient light makes up for it
    ambient.brightness = SKY_AMBIENT
        * light_scale(ev100)
        * ambient_gain(rise.map_or(0., |rise| rise.0))
        * solar.map_or(1., |sky| sky.ambient());
    if height >= 0. {
        ambient.color = overcast.ambient_color(Color::WHITE);
    } else {
        ambient.brightness *= NIGHT_AMBIENT_BOOST;
        ambient.color = overcast.ambient_color(NIGHT_AMBIENT_COLOR);
    }
    ambient.brightness += overcast.sky_light(height, true, ev100) + flash_ambient(flash, ev100);
}

/// The colours lose some of their saturation under the clouds of the rain: a touch more vivid
/// than the picture with the physical sky, as the packs grade theirs.
fn grade_colors(
    graphics: Res<GraphicsSettings>,
    weather: Option<Res<ClientWeather>>,
    mut cameras: Query<&mut ColorGrading, With<Camera3d>>,
) {
    let clear = if features(&graphics).sky {
        SATURATION
    } else {
        1.
    };
    let saturation = Overcast::current(weather.as_deref()).saturation(clear);
    for mut grading in &mut cameras {
        if grading.global.post_saturation != saturation {
            grading.global.post_saturation = saturation;
        }
    }
}

/// How much brighter the clouds are drawn than their tint with `graphics`: `CLOUD_BRIGHTNESS`
/// with the physical sky, as bright as the sky around them, else as their tint.
pub(crate) fn cloud_brightness(graphics: Option<&GraphicsSettings>) -> f32 {
    if graphics.is_some_and(|graphics| features(graphics).sky) {
        CLOUD_BRIGHTNESS
    } else {
        1.
    }
}

/// The ring around the camera, under the horizon and past the chunks, of the colour of the sky
/// at the horizon (`horizon.wgsl`): without it, the ground of the planet of the atmosphere
/// would show there.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct HorizonMaterial {
    /// `WeatherShading`: the sky at the horizon is as overcast as the rest.
    #[storage(107, read_only)]
    weather: Handle<ShaderBuffer>,
    /// In `x`, how far under the camera's horizontal the ground of the planet of the
    /// atmosphere starts, as a sine: lower as the sky is lifted up the vault
    /// (`vault_look::VaultSky`), the skirt with it, which would else paint a band over the sky.
    #[uniform(100)]
    lowered: Vec4,
}

impl Material for HorizonMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("horizon.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("horizon.wgsl"))
    }

    // Its top fades into the sky drawn by the atmosphere, which is a bit different
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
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
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Component)]
struct HorizonSkirt;

/// A ring of radius 1 from y = -3 up to y = 0.15, closed at the bottom, seen from inside: every
/// way under the horizon meets it, the steepest too, which a portal camera looking down past the
/// chunks held around a far twin can take.
fn horizon_ring() -> Mesh {
    const SIDES: u32 = 96;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    for i in 0..=SIDES {
        let angle = i as f32 / SIDES as f32 * std::f32::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        positions.push([cos, 0.15, sin]);
        positions.push([cos, -3., sin]);
        normals.extend([[-cos, 0., -sin]; 2]);
    }
    for i in 0..SIDES {
        let a = i * 2;
        indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
    }
    // The bottom, a fan from its middle to the bottom of the ring
    let middle = positions.len() as u32;
    positions.push([0., -3., 0.]);
    normals.push([0., 1., 0.]);
    for i in 0..SIDES {
        indices.extend([middle, i * 2 + 1, i * 2 + 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// Keeps the horizon skirt around the camera of the world, the player's (or the bench's), past
/// the corners of the chunks shown, and past the globe painted under the vault (`globe`), with
/// the physical sky only. A portal camera draws it around itself (`horizon.wgsl`).
fn follow_camera_with_horizon(
    graphics: Res<GraphicsSettings>,
    render_distance: Res<RenderDistance>,
    globe: Option<Res<GlobeReach>>,
    sky: Option<Res<VaultSky>>,
    resources: Res<MaterialResource>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut skirts: Query<
        (Entity, &mut Transform, &MeshMaterial3d<HorizonMaterial>),
        With<HorizonSkirt>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<HorizonMaterial>>,
    mut commands: Commands,
) {
    let camera = cameras.iter().next();
    let (Some(camera), true) = (camera, features(&graphics).sky) else {
        for (skirt, ..) in &skirts {
            commands.entity(skirt).despawn();
        }
        return;
    };
    let lowered = Vec4::new(sky.map_or(0., |sky| sky.dip), 0., 0., 0.);
    let radius = render_distance.distance as f32 * 16. * 1.5;
    let radius = radius.max(globe.map_or(0., |globe| globe.skirt_radius()));
    let transform =
        Transform::from_translation(camera.translation()).with_scale(Vec3::splat(radius));
    match skirts.single_mut() {
        Ok((_, mut skirt, material)) => {
            *skirt = transform;
            if materials
                .get(material)
                .is_some_and(|material| material.lowered != lowered)
            {
                if let Some(mut material) = materials.get_mut(material) {
                    material.lowered = lowered;
                }
            }
        }
        Err(_) => {
            commands.spawn((
                HorizonSkirt,
                Mesh3d(meshes.add(horizon_ring())),
                MeshMaterial3d(materials.add(HorizonMaterial {
                    weather: resources.weather.clone(),
                    lowered,
                })),
                transform,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
                bevy::camera::visibility::NoFrustumCulling,
                DespawnOnExit(crate::state::GameState::Game),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::celestial::sky_rotation;
    use crate::world::overcast::Overcast;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::WeatherKind;
    use shared::NOON_IN_DAY;

    /// The liquids' material is opaque only while `chunk.wgsl` draws what lies under the water
    /// (`water_surface`), which takes the water's own shading (`EFFECT_WATER`, on with the
    /// effects) and the screen's (`EFFECT_SSR`): with either off, an opaque material showed the
    /// water as a slab of its texture. The target frame rate turns the effects off before the
    /// shaders, and the two systems run in either order.
    #[test]
    fn the_water_is_opaque_only_while_its_shader_draws_what_lies_under_it() {
        use crate::world::rendering::{
            apply_graphics_settings_system, BlockLayers, ChunkShading, EFFECT_WATER, MAX_TILES,
        };
        use crate::world::{ClientWorldMap, WorldRenderRequestUpdateEvent};

        let water_systems_first = [true, false];
        for water_first in water_systems_first {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .init_resource::<Assets<ChunkMaterial>>()
                .init_resource::<ClientWorldMap>()
                .add_message::<WorldRenderRequestUpdateEvent>()
                .insert_resource(GraphicsSettings::default());
            if water_first {
                app.add_systems(
                    Update,
                    (apply_water_features, apply_graphics_settings_system).chain(),
                );
            } else {
                app.add_systems(
                    Update,
                    (apply_graphics_settings_system, apply_water_features).chain(),
                );
            }
            let liquids =
                app.world_mut()
                    .resource_mut::<Assets<ChunkMaterial>>()
                    .add(ChunkMaterial {
                        base: StandardMaterial {
                            alpha_mode: AlphaMode::Blend,
                            ..default()
                        },
                        extension: BlockLayers {
                            table: [UVec4::ZERO; MAX_TILES],
                            layers: default(),
                            climate: default(),
                            grass_colors: default(),
                            foliage_colors: default(),
                            shading: ChunkShading::new(&GraphicsSettings::default(), true),
                            weather: default(),
                            occlusion: default(),
                            held_lights: default(),
                            veil_shading: default(),
                            veil_shade_map: default(),
                            water: default(),
                        },
                    });
            let mut materials = MaterialResource::default();
            materials
                .chunk_materials
                .insert(GlobalMaterial::Liquids, liquids.clone());
            app.insert_resource(materials);

            for shaders in ShaderQuality::ALL {
                for effects in [true, false, true, false] {
                    app.insert_resource(GraphicsSettings {
                        shaders,
                        effects,
                        ..default()
                    });
                    app.update();
                    app.update();
                    let material = app
                        .world()
                        .resource::<Assets<ChunkMaterial>>()
                        .get(&liquids)
                        .unwrap()
                        .clone();
                    let drawn = EFFECT_WATER | EFFECT_SSR;
                    let shader_draws_under = material.extension.shading.effects & drawn == drawn;
                    let opaque = material.base.alpha_mode == AlphaMode::Opaque;
                    let case = format!("{shaders:?}, effects {effects}, water first {water_first}");
                    assert_eq!(opaque, shader_draws_under, "{case}");
                    // the water still reflects the screen where the shaders and the effects
                    // both draw it
                    if ShaderFeatures::of(shaders).water && effects {
                        assert!(opaque, "{case}");
                    }
                }
            }
        }
    }

    /// With the physical sky, the sky's fog turns transparent so that the chunks fade into the
    /// sky itself, but the fog of the water the eyes are in, which no sky shows through, stays
    /// the water's, as far as it reaches.
    #[test]
    fn with_the_physical_sky_the_fog_of_the_water_stays_the_waters() {
        use crate::world::time::ClientTime;
        use crate::world::ClientWorldMap;
        use shared::world::{BlockId, ChunkMap};

        let quality = ShaderQuality::ALL
            .into_iter()
            .find(|quality| ShaderFeatures::of(*quality).sky)
            .unwrap();
        let mut blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        blocks.fill_box(IVec3::ZERO, IVec3::new(15, 3, 15), BlockId::Water);
        let mut app = App::new();
        app.insert_resource(GraphicsSettings {
            shaders: quality,
            ..default()
        })
        .insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .insert_resource(ClientTime(NOON_IN_DAY))
        .insert_resource(RenderDistance { distance: 16 })
        .add_systems(
            Update,
            (underwater_fog_system, sky_fog.after(underwater_fog_system)),
        );
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                Transform::from_xyz(5.5, 2.5, 5.5),
                CameraController::default(),
            ))
            .id();
        let fog_and_clear = |app: &mut App, y: f32| {
            app.world_mut()
                .get_mut::<Transform>(camera)
                .unwrap()
                .translation
                .y = y;
            app.update();
            app.update();
            let fog = app.world().get::<DistanceFog>(camera).unwrap().color;
            let ClearColorConfig::Custom(clear) =
                app.world().get::<Camera>(camera).unwrap().clear_color
            else {
                panic!("a custom clear colour");
            };
            (fog, clear)
        };

        let (fog, clear) = fog_and_clear(&mut app, 2.5);
        assert_eq!(fog.alpha(), 1.0, "{fog:?}");
        assert_eq!(clear, fog);
        // above the water, the sky's
        let (fog, clear) = fog_and_clear(&mut app, 10.5);
        assert_eq!(fog.alpha(), 0.0, "{fog:?}");
        assert_eq!(clear, Color::BLACK);
    }

    const RAIN_OVERCAST: Overcast = Overcast {
        level: 1.,
        storm: 0.,
    };
    const STORM_OVERCAST: Overcast = Overcast {
        level: 1.,
        storm: 1.,
    };

    /// A portal camera gets what makes the picture, the physical sky a frame after the player's
    /// camera, and not what the player's camera does to the whole screen.
    #[test]
    fn a_portal_camera_draws_the_picture_and_the_players_camera_finishes_it() {
        let mut app = App::new();
        app.init_resource::<HazePerCamera>();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::Ultra,
            ..default()
        })
        .init_resource::<SkyShown>()
        .add_systems(
            Update,
            (
                (
                    apply_camera_features,
                    give_portal_cameras_the_sky.after(apply_camera_features),
                    share_the_environment_map,
                    drop_the_sky_once_its_atmosphere_is_gone,
                )
                    .after(settle_the_sky),
                settle_the_sky,
            ),
        );
        let main = app
            .world_mut()
            .spawn((Camera3d::default(), CameraController::default()))
            .id();
        let portal = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                PortalCamera {
                    owner: 1,
                    color: shared::world::PortalColor::Blue,
                    level: 1,
                },
            ))
            .id();
        app.update();
        let has = |app: &App, entity: Entity| {
            let entity = app.world().entity(entity);
            (
                entity.contains::<Hdr>(),
                entity.contains::<Bloom>(),
                entity.contains::<TemporalAntiAliasing>(),
                entity.contains::<VolumetricFog>(),
                entity.contains::<ScreenSpaceAmbientOcclusion>(),
                entity.contains::<AtmosphereSettings>(),
            )
        };
        let shares_the_map =
            |app: &App| app.world().entity(portal).contains::<EnvironmentMapLight>();
        assert_eq!(has(&app, main), (true, true, true, true, true, true));
        // The sky comes a frame later
        assert_eq!(has(&app, portal), (true, false, false, true, false, false));
        assert_eq!(app.world().get::<Msaa>(portal), Some(&Msaa::Off));
        // The rays of light as many steps as the player's, unjittered: no TAA smooths them
        let rays = |camera: Entity| {
            let fog = app.world().get::<VolumetricFog>(camera).unwrap();
            (fog.step_count, fog.jitter)
        };
        let ultra = ShaderFeatures::of(ShaderQuality::Ultra).god_rays.unwrap();
        assert_eq!(rays(main), (ultra, GOD_RAY_JITTER));
        assert_eq!(rays(portal), (ultra, 0.));
        // Nor before Bevy made the environment map of the player's camera's sky
        app.update();
        assert_eq!(has(&app, portal), (true, false, false, true, false, false));
        let images = Assets::<Image>::default();
        let map = EnvironmentMapLight {
            diffuse_map: images.reserve_handle(),
            specular_map: images.reserve_handle(),
            ..default()
        };
        app.world_mut().entity_mut(main).insert(map.clone());
        app.update();
        assert!(!app.world().entity(portal).contains::<AtmosphereSettings>());
        // A frame after: with tables of its own, none of the player's camera's
        app.update();
        assert_eq!(has(&app, portal), (true, false, false, true, false, true));
        let tables = |settings: &AtmosphereSettings| {
            (
                settings.transmittance_lut_size,
                settings.multiscattering_lut_size,
                settings.sky_view_lut_size,
                settings.aerial_view_lut_size.xy(),
            )
        };
        let (own, players) = (
            tables(app.world().get::<AtmosphereSettings>(portal).unwrap()),
            tables(app.world().get::<AtmosphereSettings>(main).unwrap()),
        );
        assert!(
            own.0 != players.0 && own.1 != players.1 && own.2 != players.2 && own.3 != players.3
        );
        // The environment map of the sky is the player's camera's, not one of its own
        assert!(!app
            .world()
            .entity(portal)
            .contains::<AtmosphereEnvironmentMapLight>());
        let shared = app.world().get::<EnvironmentMapLight>(portal).unwrap();
        assert_eq!(
            (&shared.diffuse_map, &shared.specular_map),
            (&map.diffuse_map, &map.specular_map)
        );

        // Without the shaders, neither has any of it
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Off;
        app.update();
        for camera in [main, portal] {
            assert_eq!(
                has(&app, camera),
                (false, false, false, false, false, false)
            );
        }
        assert!(!shares_the_map(&app));
    }

    /// Switched off, the physical sky goes in two frames: the atmosphere first, while the
    /// cameras still have theirs, so that Bevy 0.19.1 (`extract_atmosphere`) takes what it
    /// extracted from them, then their settings. Both at once, it kept the atmosphere extracted
    /// on the cameras, its scattering medium gone, and panicked drawing the next frame.
    #[test]
    fn switched_off_the_sky_leaves_the_cameras_a_frame_after_its_atmosphere() {
        let mut app = App::new();
        app.init_resource::<HazePerCamera>();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::High,
            ..default()
        })
        .init_resource::<Assets<ScatteringMedium>>()
        .init_resource::<SkyShown>()
        .add_systems(
            Update,
            (
                (
                    apply_camera_features,
                    apply_atmosphere,
                    drop_the_sky_once_its_atmosphere_is_gone.before(apply_atmosphere),
                )
                    .after(settle_the_sky),
                settle_the_sky,
            ),
        );
        let main = app
            .world_mut()
            .spawn((Camera3d::default(), CameraController::default()))
            .id();
        app.update();
        let state = |app: &mut App| {
            let atmospheres = app
                .world_mut()
                .query_filtered::<(), With<Atmosphere>>()
                .iter(app.world())
                .count();
            (
                atmospheres,
                app.world().entity(main).contains::<AtmosphereSettings>(),
            )
        };
        assert_eq!(state(&mut app), (1, true));
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Off;
        app.update();
        assert_eq!(state(&mut app), (0, true));
        app.update();
        assert_eq!(state(&mut app), (0, false));
        // And back
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::High;
        app.update();
        assert_eq!(state(&mut app), (1, true));
    }

    /// Switched off for a single frame, the sky comes back only once every camera lost its
    /// atmosphere: the portal cameras kept theirs, and Bevy, taking the tables of the player's
    /// sky anew, could take a portal camera's.
    #[test]
    fn a_sky_off_for_a_frame_comes_back_without_the_portal_cameras_atmosphere() {
        let mut app = App::new();
        app.init_resource::<HazePerCamera>();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::High,
            ..default()
        })
        .init_resource::<Assets<ScatteringMedium>>()
        .init_resource::<SkyShown>()
        .add_systems(
            Update,
            (
                settle_the_sky,
                apply_camera_features.after(settle_the_sky),
                give_portal_cameras_the_sky
                    .after(apply_camera_features)
                    .after(settle_the_sky),
                apply_atmosphere.after(settle_the_sky),
                drop_the_sky_once_its_atmosphere_is_gone
                    .before(apply_atmosphere)
                    .after(settle_the_sky),
                put_the_sky_map_aside_while_off.after(settle_the_sky),
            ),
        );
        let images = Assets::<Image>::default();
        let main = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                CameraController::default(),
                EnvironmentMapLight {
                    diffuse_map: images.reserve_handle(),
                    specular_map: images.reserve_handle(),
                    ..default()
                },
            ))
            .id();
        let portal = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                PortalCamera {
                    owner: 1,
                    color: shared::world::PortalColor::Blue,
                    level: 1,
                },
            ))
            .id();
        let sky =
            |app: &App, camera: Entity| app.world().entity(camera).contains::<AtmosphereSettings>();
        for _ in 0..3 {
            app.update();
        }
        assert!(sky(&app, main) && sky(&app, portal));
        // Off for one frame, then on: the player's camera never has its sky back while a
        // portal camera still has one
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Off;
        app.update();
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::High;
        let mut back = false;
        for _ in 0..4 {
            let had = sky(&app, main);
            app.update();
            if !had && sky(&app, main) {
                back = true;
                assert!(!sky(&app, portal), "the portal camera kept its atmosphere");
            }
        }
        // Taken from every camera, then given back
        assert!(
            back,
            "the sky was never taken from the player's camera, or never came back"
        );
    }

    /// Switched off, the player's camera puts the map Bevy made of the sky aside, and no longer
    /// lights the world with it; switched on again, it gets it back, made anew, and a new render
    /// entity, on which Bevy takes the tables of the sky afresh.
    #[test]
    fn switched_off_and_on_the_sky_map_is_put_aside_then_made_anew() {
        use bevy::light::GeneratedEnvironmentMapLight;
        let mut app = App::new();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::High,
            ..default()
        })
        .init_resource::<SkyShown>()
        .add_systems(
            Update,
            (
                settle_the_sky,
                put_the_sky_map_aside_while_off.after(settle_the_sky),
            ),
        );
        let images = Assets::<Image>::default();
        let generated = GeneratedEnvironmentMapLight {
            environment_map: images.reserve_handle(),
            ..default()
        };
        let main = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                CameraController::default(),
                generated.clone(),
                EnvironmentMapLight::default(),
            ))
            .id();
        app.update();
        let state = |app: &App| {
            let entity = app.world().entity(main);
            (
                entity.contains::<GeneratedEnvironmentMapLight>(),
                entity.contains::<EnvironmentMapLight>(),
                entity.contains::<SkyMapAside>(),
            )
        };
        assert_eq!(state(&app), (true, true, false));
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Off;
        app.update();
        assert_eq!(state(&app), (false, false, true));
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::High;
        app.update();
        assert_eq!(state(&app), (true, false, false));
        let back = app
            .world()
            .get::<GeneratedEnvironmentMapLight>(main)
            .unwrap();
        assert_eq!(back.environment_map, generated.environment_map);
    }

    /// The sky of the player's camera, with portal cameras, and switched off and on, rests on
    /// private internals of Bevy 0.19.1 (`give_portal_cameras_the_sky`,
    /// `forget_the_sky_tables_while_off`): another version needs them looked at again.
    #[test]
    fn the_sky_rests_on_the_internals_of_bevy_0_19_1() {
        let lock = include_str!("../../../../Cargo.lock");
        assert!(
            lock.contains("name = \"bevy_pbr\"\nversion = \"0.19.1\"")
                && lock.contains("name = \"bevy_render\"\nversion = \"0.19.1\""),
            "Bevy is no longer 0.19.1: check that `prepare_probe_textures` still takes the \
             tables of the first camera once, that `TextureCache::get` still hands them out in \
             order, and that `{PROBE_TEXTURES}` is still the name of what it takes; that \
             `atmosphere_environment` still draws the sky's map with `{PROBE_BIND_GROUPS}`, \
             made again each frame, and that `downsampling_system` and `filtering_system` still \
             filter it before the render graph with `GeneratorBindGroups` \
             (`pace_the_sky_map_render`), then update this test"
        );
        // Its name is found only with Bevy's `debug` feature, which names the components
        let mut world = World::new();
        let id = world.register_component::<Camera3d>();
        let name = world.components().get_info(id).unwrap().name().to_string();
        assert_eq!(name, std::any::type_name::<Camera3d>());
    }

    /// The horizon skirt follows the camera of the world, the player's or the bench's, never a
    /// portal camera; each of them has its own layer of haze, which only it draws, a portal
    /// camera while it draws.
    #[test]
    fn the_skirt_follows_the_camera_of_the_world_and_each_camera_has_its_haze() {
        let mut app = App::new();
        app.init_resource::<HazePerCamera>();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::Ultra,
            ..default()
        })
        .insert_resource(RenderDistance { distance: 4 })
        .init_resource::<Assets<Mesh>>()
        .init_resource::<MaterialResource>()
        .init_resource::<Assets<HorizonMaterial>>()
        .add_systems(
            Update,
            (follow_camera_with_horizon, follow_cameras_with_haze),
        );
        let portal_camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                GlobalTransform::from_xyz(1000., 70., 0.),
                PortalCamera {
                    owner: 1,
                    color: shared::world::PortalColor::Blue,
                    level: 1,
                },
            ))
            .id();
        // As `bench_shaders` makes it: no `CameraController`
        let world_camera = app
            .world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_xyz(5., 70., 0.)))
            .id();
        app.update();
        app.update();
        let world = app.world_mut();
        let skirt = world
            .query_filtered::<&Transform, With<HorizonSkirt>>()
            .single(world)
            .unwrap()
            .translation;
        assert_eq!(skirt.x, 5.);
        let hazes = |app: &mut App| {
            let world = app.world_mut();
            let mut hazes: Vec<(Entity, f32, Vec3)> = world
                .query::<(&GodRayVolume, &GlobalTransform, &FogVolume)>()
                .iter(world)
                .map(|(haze, at, fog)| {
                    (haze.camera, at.translation().x, fog.density_texture_offset)
                })
                .collect();
            hazes.sort_by(|a, b| a.1.total_cmp(&b.1));
            hazes
        };
        let (uncut, cut) = (
            one_camera_offset(&GlobalTransform::from_xyz(5., 70., 0.), false),
            one_camera_offset(&GlobalTransform::from_xyz(1000., 70., 0.), true),
        );
        assert_eq!(
            hazes(&mut app),
            vec![(world_camera, 5., uncut), (portal_camera, 1000., cut)]
        );
        // The portal camera moves with the player: its haze too, in the same frame
        app.world_mut()
            .entity_mut(portal_camera)
            .insert(GlobalTransform::from_xyz(1020., 70., 0.));
        app.update();
        assert_eq!(hazes(&mut app)[1].1, 1020.);
        // Turned, its volume says so
        let turned =
            GlobalTransform::from(Transform::from_xyz(1020., 70., 0.).looking_to(Vec3::X, Vec3::Y));
        app.world_mut().entity_mut(portal_camera).insert(turned);
        app.update();
        assert_eq!(hazes(&mut app)[1].2, one_camera_offset(&turned, true));
        // Off, it has none
        app.world_mut()
            .get_mut::<Camera>(portal_camera)
            .unwrap()
            .is_active = false;
        app.update();
        assert_eq!(hazes(&mut app), vec![(world_camera, 5., uncut)]);
    }

    /// Portal cameras that stand in the same place and look the same way, as those of pairs
    /// side by side whose twins are as far apart do, would each draw the volume of every other:
    /// the haze as thick as there are cameras, and as costly. They share one; the camera that
    /// looks another way has its own.
    #[test]
    fn the_portal_cameras_that_stand_and_look_alike_share_a_layer_of_haze() {
        let mut app = App::new();
        app.init_resource::<HazePerCamera>();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::Ultra,
            ..default()
        })
        .add_systems(Update, follow_cameras_with_haze);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_xyz(5., 70., 0.)));
        let portal_camera = |app: &mut App, at: Transform, owner| {
            app.world_mut()
                .spawn((
                    Camera3d::default(),
                    GlobalTransform::from(at),
                    PortalCamera {
                        owner,
                        color: shared::world::PortalColor::Blue,
                        level: 1,
                    },
                ))
                .id()
        };
        let at = Transform::from_xyz(5., 70., 15.);
        let first = portal_camera(&mut app, at, 1);
        let alike = portal_camera(&mut app, at.with_translation(Vec3::new(5.2, 70., 15.)), 2);
        let other = portal_camera(&mut app, at.looking_to(Vec3::X, Vec3::Y), 3);
        app.update();
        app.update();
        let owners = |app: &mut App| {
            let world = app.world_mut();
            world
                .query::<&GodRayVolume>()
                .iter(world)
                .map(|haze| haze.camera)
                .collect::<Vec<_>>()
        };
        let volumes = owners(&mut app);
        assert_eq!(volumes.len(), 3, "{volumes:?}");
        assert!(volumes.contains(&other));
        assert!(volumes.contains(&first) != volumes.contains(&alike));
        // The one whose volume they shared turned off: the other gets one
        let sharing = if volumes.contains(&first) {
            first
        } else {
            alike
        };
        app.world_mut()
            .get_mut::<Camera>(sharing)
            .unwrap()
            .is_active = false;
        app.update();
        app.update();
        let volumes = owners(&mut app);
        assert_eq!(volumes.len(), 3, "{volumes:?}");
        assert!(!volumes.contains(&sharing));
    }

    /// Without Bevy's shader changed (`HazePerCamera`), which would draw every camera's volume in
    /// every view, only the camera of the world draws haze, with one volume, untagged: the
    /// portal cameras draw none, as before lot 10.
    #[test]
    fn without_the_shader_changed_only_the_camera_of_the_world_draws_haze() {
        let mut app = App::new();
        app.insert_resource(HazePerCamera(false))
            .insert_resource(GraphicsSettings {
                shaders: ShaderQuality::Ultra,
                ..default()
            })
            .insert_resource(SkyShown(true))
            .add_systems(Update, (apply_camera_features, follow_cameras_with_haze));
        let main = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                CameraController::default(),
                GlobalTransform::from_xyz(5., 70., 0.),
            ))
            .id();
        let portal = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                GlobalTransform::from_xyz(1000., 70., 0.),
                PortalCamera {
                    owner: 1,
                    color: shared::world::PortalColor::Blue,
                    level: 1,
                },
            ))
            .id();
        app.update();
        app.update();
        assert!(app.world().entity(main).contains::<VolumetricFog>());
        assert!(!app.world().entity(portal).contains::<VolumetricFog>());
        let world = app.world_mut();
        let hazes: Vec<(Entity, Vec3)> = world
            .query::<(&GodRayVolume, &FogVolume)>()
            .iter(world)
            .map(|(haze, fog)| (haze.camera, fog.density_texture_offset))
            .collect();
        assert_eq!(hazes, vec![(main, Vec3::ZERO)]);
    }

    /// The views through a portal seen through another, level 2 and deeper, march the haze in
    /// no more steps than High does: at Ultra, with recursion 3, half the steps there saved
    /// 0.9–1.1 ms of 17 on the GPU, the views small and far (lot 12 report). The player's view
    /// and the views through the portals it sees keep the steps of the quality.
    #[test]
    fn the_views_through_a_portal_in_a_portal_march_the_haze_of_high_at_most() {
        let high = ShaderFeatures::of(ShaderQuality::High).god_rays.unwrap();
        for quality in [ShaderQuality::High, ShaderQuality::Ultra] {
            let full = ShaderFeatures::of(quality).god_rays.unwrap();
            let mut app = App::new();
            app.init_resource::<HazePerCamera>();
            app.insert_resource(GraphicsSettings {
                shaders: quality,
                ..default()
            })
            .insert_resource(SkyShown(ShaderFeatures::of(quality).sky))
            .add_systems(Update, apply_camera_features);
            let main = app
                .world_mut()
                .spawn((Camera3d::default(), CameraController::default()))
                .id();
            let levels: Vec<Entity> = (1..=3)
                .map(|level| {
                    app.world_mut()
                        .spawn((
                            Camera3d::default(),
                            PortalCamera {
                                owner: 1,
                                color: shared::world::PortalColor::Blue,
                                level,
                            },
                        ))
                        .id()
                })
                .collect();
            app.update();
            let steps =
                |camera: Entity| app.world().get::<VolumetricFog>(camera).unwrap().step_count;
            assert_eq!(steps(main), full, "{quality:?}");
            assert_eq!(steps(levels[0]), full, "{quality:?}");
            assert_eq!(steps(levels[1]), full.min(high), "{quality:?}");
            assert_eq!(steps(levels[2]), full.min(high), "{quality:?}");
        }
        assert!(ShaderFeatures::of(ShaderQuality::Ultra).god_rays.unwrap() > high);
    }

    /// A camera's layer of haze holds the camera when it is a portal camera, above the layer or
    /// under it: its oblique near plane, on the twin, would otherwise clip the faces of the layer
    /// Bevy draws from outside, and the view through the portal would have no haze. The layer
    /// itself stays where it is, its heights in the volume's offset; the player's camera keeps
    /// the layer as it is, which Bevy draws from outside right.
    #[test]
    fn a_portal_camera_out_of_the_layer_of_haze_stands_in_its_volume() {
        for (camera, portal, (bottom, top)) in [
            (Vec3::new(0., 70., 0.), true, (HAZE_BOTTOM, HAZE_TOP)),
            (Vec3::new(0., 170., 0.), true, (HAZE_BOTTOM, 172.)),
            (Vec3::new(0., 10., 0.), true, (8., HAZE_TOP)),
            (Vec3::new(0., 170., 0.), false, (HAZE_BOTTOM, HAZE_TOP)),
        ] {
            let transform = haze_transform(camera, portal);
            let (min, max) = (
                transform.translation.y - transform.scale.y / 2.,
                transform.translation.y + transform.scale.y / 2.,
            );
            assert_eq!((min, max), (bottom, top), "{camera} {portal}");
            assert_eq!(transform.translation.xz(), camera.xz());
            assert_eq!(transform.scale.xz(), HAZE_SIZE.xz());
        }
        assert_eq!(HAZE_TOP - HAZE_BOTTOM, HAZE_SIZE.y);
    }

    /// Whether the ray from the origin along `direction` meets a triangle of `mesh`
    /// (Möller–Trumbore).
    fn meets(mesh: &Mesh, direction: Vec3) -> bool {
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|positions| positions.as_float3())
            .unwrap();
        let indices: Vec<usize> = mesh.indices().unwrap().iter().collect();
        indices.chunks(3).any(|triangle| {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(positions[triangle[i]]));
            let (ab, ac) = (b - a, c - a);
            let p = direction.cross(ac);
            let det = ab.dot(p);
            if det.abs() < 1e-9 {
                return false;
            }
            let t = -a;
            let u = t.dot(p) / det;
            let q = t.cross(ab);
            let v = direction.dot(q) / det;
            u >= 0. && v >= 0. && u + v <= 1. && ac.dot(q) / det > 0.
        })
    }

    #[test]
    fn every_way_under_the_horizon_meets_the_skirt() {
        let ring = horizon_ring();
        for elevation in [-1f32, -30., -70., -75., -85., -90.] {
            for azimuth in (0..8).map(|i| i as f32 * 45. + 10.) {
                let (elevation, azimuth) = (elevation.to_radians(), azimuth.to_radians());
                let direction = Vec3::new(
                    elevation.cos() * azimuth.cos(),
                    elevation.sin(),
                    elevation.cos() * azimuth.sin(),
                );
                assert!(meets(&ring, direction), "{direction}");
            }
        }
        // Over its top, the sky
        assert!(!meets(&ring, Vec3::new(1., 0.2, 0.).normalize()));
    }

    #[test]
    fn each_quality_draws_more_than_the_one_below() {
        let features = ShaderQuality::ALL.map(ShaderFeatures::of);
        let off = features[0];
        assert!(!off.sky && !off.water && off.god_rays.is_none());
        assert_eq!(off.antialiasing, Antialiasing::Msaa);
        assert!(!off.depth_prepass());
        for pair in features.windows(2) {
            let (lower, higher) = (pair[0], pair[1]);
            assert!(higher.sky >= lower.sky);
            assert!(higher.water >= lower.water);
            assert!(higher.god_rays.unwrap_or(0) >= lower.god_rays.unwrap_or(0));
            assert!(higher.shadow_map >= lower.shadow_map);
            assert!(higher.shadow_distance >= lower.shadow_distance);
        }
        let ultra = features[4];
        assert!(ultra.sky && ultra.water && ultra.ambient_occlusion.is_some());
        assert_eq!(ultra.antialiasing, Antialiasing::Taa);
    }

    /// On an integrated GPU, whose memory is the system's, each quality draws the same things
    /// as on a discrete one, lighter: never more, and never less than the quality below.
    #[test]
    fn an_integrated_gpu_draws_each_quality_lighter() {
        for quality in ShaderQuality::ALL {
            let (discrete, integrated) = (
                ShaderFeatures::on(quality, false),
                ShaderFeatures::on(quality, true),
            );
            assert_eq!(discrete, ShaderFeatures::of(quality));
            assert_eq!(
                (integrated.sky, integrated.antialiasing, integrated.water),
                (discrete.sky, discrete.antialiasing, discrete.water),
                "{quality:?}"
            );
            assert_eq!(integrated.god_rays.is_some(), discrete.god_rays.is_some());
            assert!(integrated.god_rays <= discrete.god_rays, "{quality:?}");
            assert!(integrated.shadow_map <= discrete.shadow_map, "{quality:?}");
            assert!(integrated.shadow_cascades < discrete.shadow_cascades);
            assert!(integrated.bloom_mip <= discrete.bloom_mip, "{quality:?}");
            assert!(integrated.sky_map <= discrete.sky_map, "{quality:?}");
            assert!(integrated.sky_map_period >= discrete.sky_map_period);
            assert!(integrated.small_atmosphere && integrated.lean_atmosphere);
            assert_eq!(
                integrated.ambient_occlusion.is_some(),
                discrete.ambient_occlusion.is_some()
            );
        }
        let pair = |quality| {
            (
                ShaderFeatures::on(quality, false),
                ShaderFeatures::on(quality, true),
            )
        };
        let (high, high_integrated) = pair(ShaderQuality::High);
        assert_eq!(
            (high.god_rays, high_integrated.god_rays),
            (Some(12), Some(8))
        );
        assert_eq!(
            high_integrated.ambient_occlusion,
            Some(ScreenSpaceAmbientOcclusionQualityLevel::Low)
        );
        let (ultra, ultra_integrated) = pair(ShaderQuality::Ultra);
        assert_eq!(
            (ultra.god_rays, ultra_integrated.god_rays),
            (Some(32), Some(16))
        );
        assert_eq!(
            ultra_integrated.ambient_occlusion,
            Some(ScreenSpaceAmbientOcclusionQualityLevel::Medium)
        );
        assert_eq!((ultra.sky_map, ultra_integrated.sky_map), (512, 256));
        // The cheapest shadows without TAA to blend the taps of the softer ones
        for quality in [ShaderQuality::Off, ShaderQuality::Low] {
            let (discrete, integrated) = pair(quality);
            assert_eq!(discrete.shadow_filtering, ShadowFilteringMethod::Gaussian);
            assert_eq!(
                integrated.shadow_filtering,
                ShadowFilteringMethod::Hardware2x2
            );
            assert_eq!(integrated.shadow_map, 1024);
        }
        let (low, low_integrated) = pair(ShaderQuality::Low);
        assert_eq!((low.light_smaa, low_integrated.light_smaa), (false, true));
        assert_eq!((low.bloom_mip, low_integrated.bloom_mip), (256, 256));
        assert_eq!(pair(ShaderQuality::Medium).1.bloom_mip, 256);
        // The lower qualities, and an integrated GPU, make the sky's map smaller and less often
        assert_eq!((low.sky_map, low.sky_map_period), (128, 12));
        assert_eq!((high.sky_map, high.sky_map_period), (256, 6));
        assert_eq!(high_integrated.sky_map_period, 12);
    }

    /// The tables of the atmosphere are as big at every quality on a GPU, so that a change of
    /// quality never hands the sky's map other textures; only their samples change. A portal
    /// camera's are one texel wider than the player's camera's, whichever.
    #[test]
    fn the_tables_of_the_atmosphere_keep_their_size_from_quality_to_quality() {
        let sizes = |settings: &AtmosphereSettings| {
            (
                settings.transmittance_lut_size,
                settings.multiscattering_lut_size,
                settings.sky_view_lut_size,
                settings.aerial_view_lut_size,
            )
        };
        for integrated in [false, true] {
            let all: Vec<AtmosphereSettings> = ShaderQuality::ALL
                .into_iter()
                .filter(|&quality| ShaderFeatures::of(quality).sky)
                .map(|quality| ShaderFeatures::on(quality, integrated).atmosphere())
                .collect();
            for settings in &all {
                assert_eq!(sizes(settings), sizes(&all[0]), "{integrated}");
                let portal = portal_atmosphere(settings);
                let (own, players) = (sizes(&portal), sizes(settings));
                assert!(
                    own.0 != players.0
                        && own.1 != players.1
                        && own.2 != players.2
                        && own.3 != players.3
                );
                // Every size of the portal camera's differs from every one of the player's
                for other in &all {
                    assert_ne!(sizes(&portal), sizes(other));
                }
                assert_eq!(portal.sky_view_lut_samples, settings.sky_view_lut_samples);
            }
        }
        // Bevy's at High and Ultra on a discrete GPU, fewer samples below
        let high = ShaderFeatures::of(ShaderQuality::High).atmosphere();
        let low = ShaderFeatures::of(ShaderQuality::Low).atmosphere();
        let bevy = AtmosphereSettings::default();
        assert_eq!(sizes(&high), sizes(&bevy));
        assert_eq!(high.sky_view_lut_samples, bevy.sky_view_lut_samples);
        assert!(low.sky_view_lut_samples < bevy.sky_view_lut_samples);
        assert!(low.transmittance_lut_samples < bevy.transmittance_lut_samples);
        // Smaller on an integrated GPU
        let small = ShaderFeatures::on(ShaderQuality::High, true).atmosphere();
        assert!(
            small.sky_view_lut_size.element_product() < bevy.sky_view_lut_size.element_product()
        );
    }

    /// A quality changed in game gives the portal cameras that have the sky the new samples of
    /// the player's camera's tables, still one texel wider.
    #[test]
    fn the_portal_cameras_follow_the_samples_of_the_players_sky() {
        let mut app = App::new();
        app.insert_resource(SkyShown(true))
            .add_systems(Update, give_portal_cameras_the_sky);
        let images = Assets::<Image>::default();
        let high = ShaderFeatures::of(ShaderQuality::High).atmosphere();
        let main = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                CameraController::default(),
                high.clone(),
                EnvironmentMapLight {
                    diffuse_map: images.reserve_handle(),
                    specular_map: images.reserve_handle(),
                    ..default()
                },
            ))
            .id();
        let portal = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                PortalCamera {
                    owner: 1,
                    color: shared::world::PortalColor::Blue,
                    level: 1,
                },
            ))
            .id();
        app.update();
        app.update();
        let samples = |app: &App| {
            let settings = app.world().get::<AtmosphereSettings>(portal).unwrap();
            (settings.sky_view_lut_samples, settings.sky_view_lut_size)
        };
        assert_eq!(
            samples(&app),
            (high.sky_view_lut_samples, high.sky_view_lut_size + UVec2::X)
        );
        let low = ShaderFeatures::of(ShaderQuality::Low).atmosphere();
        app.world_mut().entity_mut(main).insert(low.clone());
        app.update();
        assert_eq!(
            samples(&app),
            (low.sky_view_lut_samples, low.sky_view_lut_size + UVec2::X)
        );
    }

    /// The shadows of the sun never reach past the chunks shown, where nothing casts any, but
    /// always past the first cascade.
    #[test]
    fn the_shadows_reach_no_farther_than_the_chunks_shown() {
        let high = ShaderFeatures::of(ShaderQuality::High);
        assert_eq!(shadow_reach(&high, None), high.shadow_distance);
        assert_eq!(shadow_reach(&high, Some(32)), high.shadow_distance);
        assert_eq!(shadow_reach(&high, Some(8)), 128.);
        assert_eq!(shadow_reach(&high, Some(1)), high.first_shadow_cascade * 4.);
        assert_eq!(shadow_reach(&high, Some(0)), high.first_shadow_cascade * 4.);
    }

    fn texture_id(id: u32) -> TextureId {
        TextureId::from(std::num::NonZero::new(id).unwrap())
    }

    /// A frame of the render world for `SkyMapPacer`, with the sun toward `sun`.
    fn sky_frame(epoch: u32, period: u32, sun: Vec3) -> SkyMapFrame {
        SkyMapFrame {
            pace: SkyMapPace { period, epoch },
            maps: vec![(Entity::from_raw_u32(7).unwrap(), texture_id(1))],
            light: SkyLightKey {
                lights: vec![(sun.normalize(), Vec3::splat(100.))],
                altitude: 80.,
            },
        }
    }

    /// The map of the sky is drawn on every frame for a while once new, then once every period
    /// while the sky stays as it is, and filtered on the frame after each drawing only.
    #[test]
    fn the_sky_map_is_drawn_once_a_period_and_filtered_the_frame_after() {
        let mut pacer = SkyMapPacer::default();
        let sun = Vec3::new(0.3, 0.8, 0.1);
        let frames: Vec<(bool, bool)> = (0..SKY_MAP_WARM_FRAMES + 25)
            .map(|_| pacer.frame(sky_frame(1, 6, sun)))
            .collect();
        let warm = SKY_MAP_WARM_FRAMES as usize;
        assert!(frames[..warm].iter().all(|&frame| frame == (true, true)));
        let drawn: Vec<usize> = (warm..frames.len()).filter(|&i| frames[i].0).collect();
        assert!(drawn.len() >= 3, "{frames:?}");
        for pair in drawn.windows(2) {
            assert_eq!(pair[1] - pair[0], 6, "{frames:?}");
        }
        // Filtered on the frame after each drawing, and never twice the same drawing
        for i in warm + 1..frames.len() {
            assert_eq!(frames[i].1, frames[i - 1].0, "{i}: {frames:?}");
        }
    }

    /// The map of the sky is drawn again at once when the light of the sky turns by more than
    /// half a degree, dims, or the quality changes; a turn of a tenth of a degree waits.
    #[test]
    fn the_sky_map_follows_the_light_and_the_quality_at_once() {
        let mut pacer = SkyMapPacer::default();
        let sun = Vec3::new(0., 0.6, 0.8);
        for _ in 0..SKY_MAP_WARM_FRAMES + 2 {
            pacer.frame(sky_frame(1, 60, sun));
        }
        assert_eq!(pacer.frame(sky_frame(1, 60, sun)), (false, false));
        let turned = |degrees: f32| Quat::from_rotation_x(degrees.to_radians()) * sun;
        assert!(!pacer.frame(sky_frame(1, 60, turned(0.1))).0);
        assert_eq!(pacer.frame(sky_frame(1, 60, turned(0.8))), (true, false));
        assert_eq!(pacer.frame(sky_frame(1, 60, turned(0.8))), (false, true));
        // Dimmed by the overcast
        let mut dimmed = sky_frame(1, 60, turned(0.8));
        dimmed.light.lights[0].1 *= 0.9;
        assert!(pacer.frame(dimmed).0);
        // A new quality: on every frame for a while
        for _ in 0..SKY_MAP_WARM_FRAMES {
            assert_eq!(pacer.frame(sky_frame(2, 60, turned(0.8))), (true, true));
        }
        assert_eq!(pacer.frame(sky_frame(2, 60, turned(0.8))), (false, true));
        assert_eq!(pacer.frame(sky_frame(2, 60, turned(0.8))), (false, false));
        // A new map, its texture another: on every frame for a while too
        let mut new_map = sky_frame(2, 60, turned(0.8));
        new_map.maps[0].1 = texture_id(2);
        assert_eq!(pacer.frame(new_map), (true, true));
        // The camera of the map climbing
        let mut pacer = SkyMapPacer::default();
        for _ in 0..SKY_MAP_WARM_FRAMES + 2 {
            pacer.frame(sky_frame(1, 60, sun));
        }
        let mut climbed = sky_frame(1, 60, sun);
        climbed.light.altitude += SKY_MAP_CLIMB + 1.;
        assert!(pacer.frame(climbed).0);
    }

    /// The pace of the sky's map follows the quality and the GPU, its epoch changing with
    /// either or with the sky shown.
    #[test]
    fn the_pace_of_the_sky_map_follows_the_quality() {
        let mut app = App::new();
        app.insert_resource(GraphicsSettings {
            shaders: ShaderQuality::High,
            ..default()
        })
        .insert_resource(SkyShown(true))
        .init_resource::<SkyMapPace>()
        .add_systems(Update, pace_the_sky_map);
        app.update();
        let pace = *app.world().resource::<SkyMapPace>();
        assert_eq!(
            pace.period,
            ShaderFeatures::of(ShaderQuality::High).sky_map_period
        );
        app.update();
        assert_eq!(*app.world().resource::<SkyMapPace>(), pace);
        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Low;
        app.update();
        let low = *app.world().resource::<SkyMapPace>();
        assert_eq!(
            low.period,
            ShaderFeatures::of(ShaderQuality::Low).sky_map_period
        );
        assert_ne!(low.epoch, pace.epoch);
        app.world_mut().resource_mut::<SkyShown>().0 = false;
        app.update();
        assert_ne!(app.world().resource::<SkyMapPace>().epoch, low.epoch);
    }

    #[test]
    fn the_world_gets_wet_in_high_and_ultra_only() {
        let wet = ShaderQuality::ALL.map(|quality| ShaderFeatures::of(quality).wet);
        assert_eq!(wet, [false, false, false, true, true]);
    }

    #[test]
    fn the_exposure_follows_the_sun_without_jumps() {
        assert_eq!(sky_ev100(1.), DAY_EV100);
        assert_eq!(sky_ev100(0.), GOLDEN_EV100);
        assert_eq!(sky_ev100(-1.), NIGHT_EV100);
        let mut before = sky_ev100(-1.);
        for step in -99..=100 {
            let ev100 = sky_ev100(step as f32 / 100.);
            assert!(
                (ev100 - before).abs() < 0.25,
                "{step}: {before} then {ev100}"
            );
            before = ev100;
        }
    }

    /// The light of the sun, the exposure, the ambient light, the light of the atmosphere
    /// and the saturation at noon under `kind`, with the physical sky.
    fn daylight_under(kind: WeatherKind) -> [f32; 5] {
        daylight_under_flash(kind, None)
    }

    /// As `daylight_under`, with the strikes of `lightning` flashing.
    fn daylight_under_flash(kind: WeatherKind, lightning: Option<Lightning>) -> [f32; 5] {
        let mut world = World::new();
        if let Some(lightning) = lightning {
            world.insert_resource(lightning);
        }
        world.init_resource::<GraphicsSettings>();
        world.insert_resource(ClientWeather::settled(kind));
        world.init_resource::<GlobalAmbientLight>();
        world.spawn((
            CelestialRoot,
            Transform::from_rotation(sky_rotation(NOON_IN_DAY)),
        ));
        let light = world
            .spawn((SkyLight, DirectionalLight::default(), Transform::IDENTITY))
            .id();
        let camera = world
            .spawn((
                Camera3d::default(),
                Exposure::default(),
                EnvironmentMapLight {
                    intensity: 1.,
                    ..default()
                },
                ColorGrading::default(),
            ))
            .id();
        world.run_system_once(scale_sky_light).unwrap();
        world.run_system_once(grade_colors).unwrap();
        let camera = world.entity(camera);
        [
            world.get::<DirectionalLight>(light).unwrap().illuminance,
            camera.get::<Exposure>().unwrap().ev100,
            world.resource::<GlobalAmbientLight>().brightness,
            camera.get::<EnvironmentMapLight>().unwrap().intensity,
            camera.get::<ColorGrading>().unwrap().global.post_saturation,
        ]
    }

    #[test]
    fn a_flash_of_lightning_opens_the_eye_and_lights_up_the_ambient_light() {
        use crate::world::lightning::{LiveStrike, Strike};
        let [_, ev100, ambient, ..] = daylight_under(WeatherKind::Thunder);
        let mut lightning = Lightning::default();
        let strike = Strike {
            at: IVec3::new(20, 64, 0),
            seed: 1,
        };
        lightning
            .strikes
            .push(LiveStrike::new(strike, Vec3::ZERO, 128.));
        lightning.advance(0.012);
        let flash = lightning.flash();
        let [_, flashed_ev100, flashed_ambient, ..] =
            daylight_under_flash(WeatherKind::Thunder, Some(lightning));
        assert_eq!(flashed_ev100, ev100 - flash_exposure(flash));
        assert!((flashed_ambient - ambient - flash_ambient(flash, ev100)).abs() < 1e-2 * ambient);
    }

    #[test]
    fn under_the_overcast_the_light_of_the_grey_sky_takes_over_from_the_sun() {
        let [sun, ev100, ambient, environment, saturation] = daylight_under(WeatherKind::Clear);
        assert_eq!((environment, saturation), (1., SATURATION));
        let close = |a: f32, b: f32| (a - b).abs() <= 1e-3 * b.abs().max(1.);
        for (kind, overcast) in [
            (WeatherKind::Rain, RAIN_OVERCAST),
            (WeatherKind::Thunder, STORM_OVERCAST),
        ] {
            let [wet_sun, wet_ev100, wet_ambient, wet_environment, wet_saturation] =
                daylight_under(kind);
            assert!(close(wet_sun, sun * overcast.sun()), "{kind:?}");
            assert_eq!(wet_ev100, ev100);
            let sun_height = (sky_rotation(NOON_IN_DAY) * Vec3::Z).y;
            assert!(close(
                wet_ambient,
                ambient + overcast.sky_light(sun_height, true, ev100)
            ));
            assert!(close(wet_environment, overcast.environment_light()));
            assert!(close(wet_saturation, overcast.saturation(SATURATION)));
        }
    }
}
