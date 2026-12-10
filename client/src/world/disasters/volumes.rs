//! The volumes of the disasters, drawn by a pass of their own after the TAA (`volumes.wgsl`): the
//! funnel of a tornado, the dust it raises at its foot, the wall cloud it hangs from and the rain
//! behind it; the column of an eruption, its glowing root and its umbrella, and the burning
//! clouds that roll down its slopes. Each is a shape the shader marches through, lit by the sun
//! and the sky of the hour as the seas of cloud are (`clouds::veil::sea_light`), and by the
//! flashes of lightning, faded into the haze with its distance, and hidden by the world in front
//! of it. They are drawn at every quality, with fewer steps the lower it is.
//!
//! As the rain's and the bolts', the pass runs after the TAA, into the main texture of the
//! camera of the player and of the portals (`PrecipitationView`), and not under water.

use bevy::anti_alias::taa::temporal_anti_alias;
use bevy::asset::load_embedded_asset;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::{
    camera::ExtractedCamera,
    extract_resource::{ExtractResource, ExtractResourcePlugin},
    render_resource::{
        binding_types::{
            storage_buffer_read_only, texture_depth_2d, texture_depth_2d_multisampled,
            uniform_buffer,
        },
        BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendState,
        CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, PipelineCache,
        PrimitiveState, RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages, ShaderType,
        SpecializedRenderPipeline, SpecializedRenderPipelines, StorageBuffer, TextureFormat,
        UniformBuffer, VertexState,
    },
    renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery},
    view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget, ViewUniformOffset, ViewUniforms},
    GpuResourceAppExt, Render, RenderApp, RenderSystems,
};
use bevy::shader::Shader;
use shared::world::disasters::{
    eruption, ground_height, tornado, DisasterId, DisasterKind, DisasterSpec, Phase,
};

use super::{smoothstep, storm_build, ClientDisasters};
use crate::portal::PortalCamera;
use crate::shader_assets::embed_shader;
use crate::state::GameState;
use crate::world::celestial::sun_height;
use crate::world::clouds::veil::sea_light;
use crate::world::clouds::{cloud_tint, overcast_cloud_color};
use crate::world::lightning::render::draw_lightning;
use crate::world::lightning::Lightning;
use crate::world::overcast::Overcast;
use crate::world::precipitation::render::{
    draw_precipitation, forget_views_no_longer_drawn, PrecipitationView, UnderWaterView,
};
use crate::world::shaders::{cloud_brightness, ShaderFeatures};
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::weather::ClientWeather;
use crate::world::{ClientWorldMap, GraphicsSettings, ShaderQuality};

/// The kinds of volume (`Volume::kind`), as `volumes.wgsl` shapes them.
pub const FUNNEL: u32 = 0;
pub const SKIRT: u32 = 1;
pub const WALL_CLOUD: u32 = 2;
pub const RAIN_SHAFT: u32 = 3;
pub const COLUMN: u32 = 4;
pub const BILLOW: u32 = 5;

/// The most volumes drawn, for every disaster together.
pub const MOST_VOLUMES: usize = 32;

/// How bright the glow of an eruption is drawn: far brighter than white with the shaders, for
/// the bloom, and as bright as white without.
const HDR_EMISSION: f32 = 4.0;
const LDR_EMISSION: f32 = 1.0;

/// A volume as the pass reads it (`Volume` in `volumes.wgsl`).
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume {
    /// The middle of its foot.
    pub base: Vec3,
    pub kind: u32,
    /// Its colour, lit white.
    pub color: Vec3,
    /// How much of the light it stops per block, at its thickest.
    pub density: f32,
    /// The light it gives at its root, before the brightness of the shaders.
    pub emission: Vec3,
    /// How tall it is from its foot.
    pub height: f32,
    /// Its radius at the foot and at the top, how fast it turns in radians a second, and a seed.
    pub radii: Vec4,
    /// Where its top lies from its foot along x and z, how fast its matter rises in blocks a
    /// second, and nothing.
    pub extra: Vec4,
    /// The upright cylinder it lies in, from its foot to its top: its middle along x and z, its
    /// radius, and nothing.
    pub bound: Vec4,
}

/// The uniforms of `volumes.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct VolumeParams {
    /// The direction toward the sun or the moon, and in `w` how much it shapes the volumes.
    pub light: Vec4,
    /// The colour of a white cloud of the sky now, as the clouds are drawn (`clouds::clouds`),
    /// and in `w` how overcast the sky is: the volumes are lit as the clouds around them.
    pub white: Vec4,
    /// The fog of the camera, as the seas read it (`veil_uniforms_system`).
    pub fog_color: Vec4,
    pub fog: Vec4,
    /// The seconds of the clock, the flash of lightning, the brightness of the glows, nothing.
    pub misc: Vec4,
    /// How many volumes, the steps through each, the steps toward the light, the octaves of
    /// their noise.
    pub counts: UVec4,
}

/// The volumes the pass draws, kept up to date in the main world and handed to the render
/// world. `None` while none is seen: the pass then draws nothing.
#[derive(Resource, Clone, Default, ExtractResource)]
pub struct VolumesDraw(pub Option<(Vec<Volume>, VolumeParams)>);

/// The steps of the quality `quality`: through each volume, toward the light (none: the light
/// is guessed from the height in the volume), and the octaves of the noise.
pub fn volume_steps(quality: ShaderQuality) -> (u32, u32, u32) {
    match quality {
        ShaderQuality::Off => (10, 0, 2),
        ShaderQuality::Low => (14, 0, 2),
        ShaderQuality::Medium => (20, 0, 3),
        ShaderQuality::High => (32, 2, 3),
        ShaderQuality::Ultra => (48, 4, 4),
    }
}

/// How far down a tornado's funnel reaches `seconds` after it began, from the cloud (0) to the
/// ground (1): it lowers through the rise, touches as the wind starts tearing
/// (`tornado::touching`), and lifts once it is over.
pub fn funnel_reach(spec: &DisasterSpec, seconds: f32) -> f32 {
    match spec.phase_at(seconds) {
        Some((Phase::Omen, progress)) => 0.12 * smoothstep(0.5, 1.0, progress),
        Some((Phase::Rise, progress)) => 0.12 + 0.88 * smoothstep(0.0, 0.7, progress),
        Some((Phase::Peak | Phase::Wane, _)) => 1.0,
        Some((Phase::Scar, progress)) => 1.0 - smoothstep(0.0, 0.25, progress),
        None => 0.0,
    }
}

/// The volumes of a tornado `seconds` after it began, its ground at `ground`, as present as
/// `presence`.
pub fn tornado_volumes(
    spec: &DisasterSpec,
    path: &tornado::TornadoPath,
    seconds: f32,
    ground: f32,
    presence: f32,
    out: &mut Vec<Volume>,
) {
    let build = storm_build(spec, seconds) * presence;
    if build <= 0.001 {
        return;
    }
    let power = f32::from(spec.power);
    let core = tornado::core_radius(spec);
    let (strength, width) = tornado::strength(spec, seconds);
    let seed = spec.unit(11) * 100.0;
    let centre = path.centre(seconds);
    let velocity = path.velocity(seconds);
    let heading = velocity.try_normalize().unwrap_or(spec.heading);
    let cloud_base = ground + 75.0 + 5.0 * power;
    let spin = (tornado::peak_speed(spec) / core * 0.35).min(1.6);
    // The cloud runs ahead of the funnel's foot, which the ground holds back, and wavers
    let waver = Vec2::new(
        (seconds * 0.23 + seed).sin(),
        (seconds * 0.17 + seed * 1.3).cos(),
    );
    let lean = velocity * 1.5 + waver * core * 0.8;
    let top = centre + lean;

    // The wall cloud the funnel hangs from, slowly turning
    let wall = 70.0 + 10.0 * power;
    out.push(Volume {
        base: Vec3::new(top.x, cloud_base - 6.0, top.y),
        kind: WALL_CLOUD,
        color: Vec3::splat(0.36),
        density: 0.05 * build,
        emission: Vec3::ZERO,
        height: 26.0,
        radii: Vec4::new(wall, 0.0, 0.05, seed),
        extra: Vec4::ZERO,
        bound: Vec4::new(top.x, top.y, wall, 0.0),
    });

    // The rain that falls behind it
    let rain = 45.0;
    let behind = centre - heading * (rain + core);
    // the rain slants with the inflow, its top ahead of its foot
    let slant = heading * 25.0;
    out.push(Volume {
        base: Vec3::new(behind.x, ground - 4.0, behind.y),
        kind: RAIN_SHAFT,
        color: Vec3::new(0.5, 0.53, 0.58),
        density: 0.016 * build,
        emission: Vec3::ZERO,
        height: cloud_base - ground + 24.0,
        radii: Vec4::new(rain, rain, 0.0, seed),
        extra: Vec4::new(slant.x, slant.y, 22.0, 0.0),
        bound: Vec4::new(
            behind.x + slant.x * 0.5,
            behind.y + slant.y * 0.5,
            rain + slant.length() * 0.5,
            0.0,
        ),
    });

    // The funnel, from its foot up into the wall cloud
    let reach = funnel_reach(spec, seconds);
    if reach > 0.01 {
        let foot = cloud_base - 4.0 + (ground - 2.0 - (cloud_base - 4.0)) * reach;
        let bottom = (core * width.max(0.15) * 0.55).max(1.5);
        let top_radius = core * 2.6;
        let height = cloud_base + 8.0 - foot;
        let middle = centre + lean * 0.5;
        out.push(Volume {
            base: Vec3::new(centre.x, foot, centre.y),
            kind: FUNNEL,
            color: Vec3::new(0.6, 0.6, 0.62),
            density: 0.45 * presence * (0.4 + 0.6 * reach),
            emission: Vec3::ZERO,
            height,
            radii: Vec4::new(bottom, top_radius, spin, seed),
            extra: Vec4::new(lean.x, lean.y, 0.0, 0.0),
            bound: Vec4::new(
                middle.x,
                middle.y,
                top_radius * 1.4 + lean.length() * 0.5 + 2.0,
                0.0,
            ),
        });
    }

    // The dust and the wreckage whirling at its foot while it tears the ground
    if tornado::touching(spec, seconds) && strength > 0.05 {
        let skirt = core * 2.6 * width.max(0.4);
        out.push(Volume {
            base: Vec3::new(centre.x, ground - 2.0, centre.y),
            kind: SKIRT,
            color: Vec3::new(0.46, 0.38, 0.29),
            density: 0.26 * strength * presence,
            emission: Vec3::ZERO,
            height: 14.0 + 4.0 * power,
            radii: Vec4::new(core * 0.5, skirt, spin * 1.3, seed),
            extra: Vec4::new(0.0, 0.0, 5.0, 0.0),
            bound: Vec4::new(centre.x, centre.y, skirt * 1.1, 0.0),
        });
    }
}

/// The volumes of an eruption `seconds` after it began, as present as `presence`.
pub fn eruption_volumes(spec: &DisasterSpec, seconds: f32, presence: f32, out: &mut Vec<Volume>) {
    let (column, strength) = eruption::column(spec, seconds);
    let strength = strength * presence;
    if strength <= 0.001 {
        return;
    }
    let power = f32::from(spec.power);
    let cone = eruption::Cone::of(spec);
    let growth = eruption::growth(spec, seconds);
    let seed = spec.unit(13) * 100.0;
    let origin = spec.origin.as_vec3();
    let rim = origin.y + cone.height * growth;
    let floor = rim - cone.crater_depth * growth;
    // Steam through the omen, ash once it erupts
    let steam = matches!(spec.phase_at(seconds), Some((Phase::Omen, _)));
    let bottom = (cone.crater_radius * 0.9).max(3.0);
    let top = (column * 0.22).max(bottom * 1.5);
    // The umbrella drifts with the wind of the heights
    let drift = spec.heading.perp() * column * 0.12;
    let middle = origin.xz() + drift * 0.5;
    out.push(Volume {
        base: Vec3::new(origin.x, floor, origin.z),
        kind: COLUMN,
        color: if steam {
            Vec3::splat(0.78)
        } else {
            Vec3::new(0.25, 0.23, 0.22)
        },
        density: if steam { 0.05 } else { 0.12 } * strength,
        emission: if steam {
            Vec3::ZERO
        } else {
            Vec3::new(1.0, 0.32, 0.06) * strength
        },
        height: rim - floor + column,
        radii: Vec4::new(bottom, top, 0.05, seed),
        extra: Vec4::new(drift.x, drift.y, 8.0 + 3.0 * power, 0.0),
        bound: Vec4::new(
            middle.x,
            middle.y,
            top * 2.5 + drift.length() * 0.5 + 4.0,
            0.0,
        ),
    });

    // The burning clouds rolling down the slopes: a head at the front, two rolls behind it
    for (index, surge) in eruption::surges(spec).iter().enumerate() {
        let Some(front) = surge.front(seconds) else {
            continue;
        };
        let settling = 1.0 - smoothstep(0.85, 1.0, front / surge.reach);
        let lingering =
            1.0 - smoothstep(0.0, 6.0, seconds - surge.start - surge.reach / surge.speed);
        let fade = presence * settling.max(0.3) * lingering;
        if fade <= 0.01 {
            continue;
        }
        for (roll, back) in [1.0, 0.62, 0.3].into_iter().enumerate() {
            if out.len() >= MOST_VOLUMES {
                return;
            }
            let along = front * back;
            let at = origin.xz() + surge.direction * along;
            let ground = origin.y + cone.height_at(along, growth);
            let radius = (along * surge.spread * 0.9).max(8.0);
            let height = 10.0 + 3.0 * power + along * 0.08;
            out.push(Volume {
                base: Vec3::new(at.x, ground - 3.0, at.y),
                kind: BILLOW,
                color: Vec3::new(0.34, 0.31, 0.29),
                density: 0.2 * fade * (1.0 - 0.25 * roll as f32),
                emission: Vec3::new(0.9, 0.28, 0.05) * fade * 0.6,
                height,
                radii: Vec4::new(radius, radius, 0.0, seed + (index * 3 + roll) as f32),
                extra: Vec4::new(0.0, 0.0, 3.0, 0.0),
                bound: Vec4::new(at.x, at.y, radius * 1.1, 0.0),
            });
        }
    }
}

/// The volumes the pass draws, in the render world too.
pub fn volumes_plugin(app: &mut App) {
    embed_shader!(app, "volumes.wgsl");
    app.init_resource::<VolumesDraw>()
        .add_plugins(ExtractResourcePlugin::<VolumesDraw>::default())
        .add_systems(OnExit(GameState::Game), stop_drawing_volumes)
        .add_systems(
            PostUpdate,
            volumes_draw_system.run_if(in_state(GameState::Game)),
        );
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_gpu_resource::<SpecializedRenderPipelines<VolumesPipeline>>()
        .init_gpu_resource::<VolumesPipeline>()
        .init_resource::<VolumesBuffers>()
        .add_systems(
            Render,
            (
                prepare_volumes_pipelines.in_set(RenderSystems::Prepare),
                prepare_volumes_bind_groups.in_set(RenderSystems::PrepareBindGroups),
                forget_views_no_longer_drawn::<VolumesBindGroup>
                    .in_set(RenderSystems::PrepareBindGroups),
            ),
        )
        .add_systems(
            Core3d,
            draw_volumes
                .after(temporal_anti_alias)
                .before(draw_precipitation)
                .before(draw_lightning)
                .in_set(Core3dSystems::EarlyPostProcess),
        );
}

fn stop_drawing_volumes(mut draw: ResMut<VolumesDraw>) {
    draw.0 = None;
}

/// Tells the pass the volumes of the disasters seen now, and the light they are seen in.
#[allow(clippy::too_many_arguments)]
fn volumes_draw_system(
    disasters: Res<ClientDisasters>,
    world_map: Res<ClientWorldMap>,
    time: Res<Time<Real>>,
    clock: Res<ClientTime>,
    under_veil: Option<Res<UnderVeil>>,
    weather: Option<Res<ClientWeather>>,
    graphics: Option<Res<GraphicsSettings>>,
    lightning: Option<Res<Lightning>>,
    cameras: Query<&DistanceFog, (With<Camera3d>, Without<PortalCamera>)>,
    mut grounds: Local<HashMap<DisasterId, f32>>,
    mut draw: ResMut<VolumesDraw>,
) {
    grounds.retain(|id, _| disasters.shown.iter().any(|s| s.spec().id == *id));
    let mut volumes = Vec::new();
    for shown in &disasters.shown {
        let Some(seconds) = disasters.seconds(shown.spec()) else {
            continue;
        };
        let spec = shown.spec();
        match (spec.kind, &shown.disaster.path) {
            (DisasterKind::Tornado, Some(path)) => {
                // The ground under the funnel, eased so that it glides over the steps
                let centre = path.centre(seconds);
                let ground = grounds.entry(spec.id).or_insert(spec.origin.y as f32);
                let found = ground_height(
                    &world_map.blocks,
                    centre.x.floor() as i32,
                    centre.y.floor() as i32,
                    ground.round() as i32,
                );
                if let Some(found) = found {
                    let ease = 1.0 - (-time.delta_secs() * 2.0).exp();
                    *ground += (found as f32 + 1.0 - *ground) * ease;
                }
                tornado_volumes(spec, path, seconds, *ground, shown.presence, &mut volumes);
            }
            (DisasterKind::Eruption, _) => {
                eruption_volumes(spec, seconds, shown.presence, &mut volumes);
            }
            _ => {}
        }
    }
    volumes.truncate(MOST_VOLUMES);
    if volumes.is_empty() {
        if draw.0.is_some() {
            draw.0 = None;
        }
        return;
    }
    let overcast = Overcast::current(weather.as_deref());
    let tick = sky_tick(clock.0, under_veil.as_deref());
    let (light, ..) = sea_light(tick, overcast, graphics.as_deref());
    // The colour of the clouds of the sky, as `clouds::cloud_params_system` makes it
    let physical_sky = graphics
        .as_deref()
        .is_some_and(|graphics| ShaderFeatures::of(graphics.shaders).sky);
    let grey = overcast_cloud_color(overcast, sun_height(tick), physical_sky);
    let tint = cloud_tint(tick).to_linear().to_vec3() * cloud_brightness(graphics.as_deref());
    let white = tint.lerp(grey, overcast.level).extend(overcast.level);
    let (fog_color, fog) = match cameras.iter().next().map(|fog| (fog, fog.falloff.clone())) {
        Some((fog, FogFalloff::Linear { start, end })) => (
            fog.color
                .to_linear()
                .to_vec3()
                .extend(if fog.color.alpha() == 0. { 2. } else { 1. }),
            Vec4::new(start, end, 0., 0.),
        ),
        _ => (Vec4::ZERO, Vec4::ZERO),
    };
    let quality = graphics
        .as_deref()
        .map_or(ShaderQuality::Off, |graphics| graphics.shaders);
    let emission = if ShaderFeatures::of(quality).sky {
        HDR_EMISSION
    } else {
        LDR_EMISSION
    };
    let flash = lightning.map_or(0., |lightning| lightning.flash());
    let (steps, light_steps, octaves) = volume_steps(quality);
    let params = VolumeParams {
        light,
        white,
        fog_color,
        fog,
        misc: Vec4::new(
            (time.elapsed_secs_f64() % 3600.0) as f32,
            flash,
            emission,
            0.,
        ),
        counts: UVec4::new(volumes.len() as u32, steps, light_steps, octaves),
    };
    draw.0 = Some((volumes, params));
}

/// The layouts of the bind group of the pass, with the depth of a view drawn without MSAA and
/// with it.
#[derive(Resource)]
pub struct VolumesPipeline {
    layout: BindGroupLayoutDescriptor,
    multisampled_layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

impl FromWorld for VolumesPipeline {
    fn from_world(world: &mut World) -> Self {
        let layout = |multisampled: bool| {
            let depth = if multisampled {
                texture_depth_2d_multisampled()
            } else {
                texture_depth_2d()
            };
            BindGroupLayoutDescriptor::new(
                "disaster_volumes_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        uniform_buffer::<bevy::render::view::ViewUniform>(true),
                        uniform_buffer::<VolumeParams>(false),
                        storage_buffer_read_only::<Volume>(false),
                        depth,
                    ),
                ),
            )
        };
        Self {
            layout: layout(false),
            multisampled_layout: layout(true),
            shader: load_embedded_asset!(world, "volumes.wgsl"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct VolumesKey {
    format: TextureFormat,
    multisampled: bool,
}

impl SpecializedRenderPipeline for VolumesPipeline {
    type Key = VolumesKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let (layout, shader_defs) = if key.multisampled {
            (
                self.multisampled_layout.clone(),
                vec!["MULTISAMPLED".into()],
            )
        } else {
            (self.layout.clone(), vec![])
        };
        RenderPipelineDescriptor {
            label: Some("disaster_volumes_pipeline".into()),
            layout: vec![layout],
            vertex: VertexState {
                shader: self.shader.clone(),
                shader_defs: shader_defs.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![],
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                shader_defs,
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState {
                    format: key.format,
                    // What lies behind shows through as much as the volumes let it
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::COLOR,
                })],
            }),
            primitive: PrimitiveState {
                cull_mode: None,
                ..default()
            },
            ..default()
        }
    }
}

#[derive(Component)]
pub struct VolumesPipelineId(CachedRenderPipelineId);

fn prepare_volumes_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<VolumesPipeline>>,
    pipeline: Res<VolumesPipeline>,
    views: Query<(Entity, &ExtractedView, &Msaa), With<PrecipitationView>>,
) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(
            &pipeline_cache,
            &pipeline,
            VolumesKey {
                format: view.target_format,
                multisampled: msaa.samples() > 1,
            },
        );
        commands.entity(entity).insert(VolumesPipelineId(id));
    }
}

/// The uniforms and the volumes of the pass, on the GPU.
#[derive(Resource, Default)]
pub struct VolumesBuffers {
    params: UniformBuffer<VolumeParams>,
    volumes: StorageBuffer<Vec<Volume>>,
}

#[derive(Component)]
pub struct VolumesBindGroup {
    bind_group: BindGroup,
}

#[allow(clippy::too_many_arguments)]
fn prepare_volumes_bind_groups(
    mut commands: Commands,
    draw: Option<Res<VolumesDraw>>,
    pipeline: Res<VolumesPipeline>,
    pipeline_cache: Res<PipelineCache>,
    mut buffers: ResMut<VolumesBuffers>,
    view_uniforms: Res<ViewUniforms>,
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
    views: Query<(Entity, &ViewDepthTexture, &Msaa, Has<UnderWaterView>), With<PrecipitationView>>,
) {
    let drawn = draw.as_ref().and_then(|draw| draw.0.as_ref());
    let Some((volumes, params)) = drawn else {
        for (entity, ..) in &views {
            commands.entity(entity).remove::<VolumesBindGroup>();
        }
        return;
    };
    buffers.params.set(*params);
    buffers.params.write_buffer(&render_device, &render_queue);
    buffers.volumes.set(volumes.clone());
    buffers.volumes.write_buffer(&render_device, &render_queue);
    let (Some(view), Some(params), Some(volumes)) = (
        view_uniforms.uniforms.binding(),
        buffers.params.binding(),
        buffers.volumes.binding(),
    ) else {
        for (entity, ..) in &views {
            commands.entity(entity).remove::<VolumesBindGroup>();
        }
        return;
    };
    for (entity, depth, msaa, under_water) in &views {
        // Under water the water's own fog hides them
        if under_water {
            commands.entity(entity).remove::<VolumesBindGroup>();
            continue;
        }
        let layout = if msaa.samples() > 1 {
            &pipeline.multisampled_layout
        } else {
            &pipeline.layout
        };
        let bind_group = render_device.create_bind_group(
            "disaster_volumes_bind_group",
            &pipeline_cache.get_bind_group_layout(layout),
            &BindGroupEntries::sequential((
                view.clone(),
                params.clone(),
                volumes.clone(),
                depth.view(),
            )),
        );
        commands
            .entity(entity)
            .insert(VolumesBindGroup { bind_group });
    }
}

/// How many views the pass of the volumes drew the last frame with its pipeline made, for the
/// tests (`count_volume_views_drawn`).
#[cfg(test)]
pub static VOLUME_VIEWS_DRAWN: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Counts the views the pass of the volumes draws, into `VOLUME_VIEWS_DRAWN`: those bound whose
/// pipeline is made, its shader compiled.
#[cfg(test)]
pub fn count_volume_views_drawn(
    views: Query<&VolumesPipelineId, With<VolumesBindGroup>>,
    pipeline_cache: Res<PipelineCache>,
) {
    let drawn = views
        .iter()
        .filter(|id| pipeline_cache.get_render_pipeline(id.0).is_some())
        .count();
    VOLUME_VIEWS_DRAWN.store(drawn, std::sync::atomic::Ordering::Relaxed);
}

/// Draws the volumes over the frame, after the TAA: one triangle over the whole screen.
pub(crate) fn draw_volumes(
    view: ViewQuery<(
        &ExtractedCamera,
        &ViewTarget,
        &ViewUniformOffset,
        &VolumesPipelineId,
        &VolumesBindGroup,
    )>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (camera, target, offset, pipeline, bind_group) = view.into_inner();
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline.0) else {
        return;
    };
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("disaster_volumes"),
        color_attachments: &[Some(target.get_unsampled_color_attachment())],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group.bind_group, &[offset.offset]);
    if let Some(viewport) = camera.viewport.as_ref() {
        pass.set_camera_viewport(viewport);
    }
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::test_spec;
    use shared::world::disasters::ActiveDisaster;

    fn at(spec: &DisasterSpec, phase: Phase, progress: f32) -> f32 {
        let start = spec.phase_start(phase);
        start + spec.durations()[phase as usize] * progress
    }

    fn tornado_at(power: u8, phase: Phase, progress: f32) -> (DisasterSpec, f32, Vec<Volume>) {
        let spec = test_spec(DisasterKind::Tornado, power);
        let disaster = ActiveDisaster::new(spec);
        let path = disaster.path.as_ref().unwrap();
        let seconds = at(&spec, phase, progress);
        let mut volumes = Vec::new();
        tornado_volumes(&spec, path, seconds, 64.0, 1.0, &mut volumes);
        (spec, seconds, volumes)
    }

    fn of_kind(volumes: &[Volume], kind: u32) -> Option<&Volume> {
        volumes.iter().find(|volume| volume.kind == kind)
    }

    /// Whether the cylinder `volume.bound` holds the point (x, z) `point`.
    fn bound_holds(volume: &Volume, point: Vec2) -> bool {
        point.distance(volume.bound.xy()) <= volume.bound.z
    }

    #[test]
    fn a_funnel_comes_down_to_the_ground_as_the_tornado_starts_tearing() {
        let (_, _, omen) = tornado_at(3, Phase::Omen, 0.3);
        // the storm gathers first, with no funnel on the ground
        assert!(of_kind(&omen, WALL_CLOUD).is_some());
        assert!(omen
            .iter()
            .all(|volume| volume.kind != FUNNEL || volume.base.y > 64.0 + 20.0));
        assert!(of_kind(&omen, SKIRT).is_none());

        let (spec, seconds, peak) = tornado_at(3, Phase::Peak, 0.5);
        assert!(tornado::touching(&spec, seconds));
        let funnel = of_kind(&peak, FUNNEL).expect("a funnel at the peak");
        assert!(funnel.base.y <= 64.0);
        // it reaches up into the cloud it hangs from
        let wall = of_kind(&peak, WALL_CLOUD).unwrap();
        assert!(funnel.base.y + funnel.height > wall.base.y);
        // its foot is where the wind is, and its bounds hold it, foot and top
        let centre = ActiveDisaster::new(spec).centre(seconds);
        assert!(funnel.base.xz().distance(centre) < 0.01);
        assert!(bound_holds(funnel, centre));
        assert!(bound_holds(funnel, centre + funnel.extra.xy()));
        assert!(funnel.radii.x < funnel.radii.y);
        assert!(of_kind(&peak, SKIRT).is_some());
    }

    #[test]
    fn a_stronger_tornado_has_a_wider_funnel() {
        let (_, _, weak) = tornado_at(1, Phase::Peak, 0.5);
        let (_, _, strong) = tornado_at(5, Phase::Peak, 0.5);
        let weak = of_kind(&weak, FUNNEL).unwrap();
        let strong = of_kind(&strong, FUNNEL).unwrap();
        assert!(strong.radii.x > weak.radii.x && strong.radii.y > weak.radii.y);
    }

    #[test]
    fn nothing_is_drawn_of_a_faded_disaster() {
        let spec = test_spec(DisasterKind::Tornado, 3);
        let disaster = ActiveDisaster::new(spec);
        let mut volumes = Vec::new();
        let peak = at(&spec, Phase::Peak, 0.5);
        tornado_volumes(
            &spec,
            disaster.path.as_ref().unwrap(),
            peak,
            64.0,
            0.0,
            &mut volumes,
        );
        assert!(volumes.iter().all(|volume| volume.density == 0.0));
        let spec = test_spec(DisasterKind::Eruption, 3);
        eruption_volumes(&spec, at(&spec, Phase::Peak, 0.5), 0.0, &mut volumes);
        assert!(volumes.iter().all(|volume| volume.kind != COLUMN));
    }

    #[test]
    fn an_eruption_column_rises_from_its_crater_glowing_and_grows_to_the_peak() {
        let spec = test_spec(DisasterKind::Eruption, 3);
        let column_at = |seconds: f32| {
            let mut volumes = Vec::new();
            eruption_volumes(&spec, seconds, 1.0, &mut volumes);
            volumes.into_iter().find(|volume| volume.kind == COLUMN)
        };
        let omen = column_at(at(&spec, Phase::Omen, 0.8)).expect("steam in the omen");
        let peak = column_at(at(&spec, Phase::Peak, 0.5)).expect("a column at the peak");
        assert!(peak.base.y + peak.height > omen.base.y + omen.height);
        // the omen steams, the eruption glows from its root
        assert_eq!(omen.emission, Vec3::ZERO);
        assert!(peak.emission.max_element() > 0.0);
        // its root is in the crater, under the rim of the grown cone
        let cone = eruption::Cone::of(&spec);
        let rim = spec.origin.y as f32 + cone.height;
        assert!(peak.base.y < rim && peak.base.y + peak.height > rim);
        assert!(bound_holds(&peak, spec.origin.as_vec3().xz()));
    }

    #[test]
    fn the_burning_clouds_roll_down_the_slopes_of_their_sector() {
        let spec = test_spec(DisasterKind::Eruption, 5);
        let surges = eruption::surges(&spec);
        let surge = surges[0];
        let seconds = surge.start + surge.reach / surge.speed * 0.5;
        let mut volumes = Vec::new();
        eruption_volumes(&spec, seconds, 1.0, &mut volumes);
        let billows: Vec<_> = volumes.iter().filter(|v| v.kind == BILLOW).collect();
        assert!(!billows.is_empty());
        let vent = spec.origin.as_vec3().xz();
        assert!(billows
            .iter()
            .any(|billow| surge.covers(billow.base.xz() - vent)));
        assert!(volumes.len() <= MOST_VOLUMES);
    }

    #[test]
    fn more_quality_marches_more_steps() {
        let steps: Vec<u32> = ShaderQuality::ALL
            .iter()
            .map(|&quality| volume_steps(quality).0)
            .collect();
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(steps.iter().all(|&steps| steps > 0));
    }
}
