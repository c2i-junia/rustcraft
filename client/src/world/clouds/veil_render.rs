//! The pass that draws the seas of clouds of the veils (`veil.wgsl`): one triangle over the
//! screen per sea, which marches the rays of the eye through the clouds up to the depth of the
//! opaque world and blends their colour over it.
//!
//! It runs in Bevy's `Core3d` schedule after the opaque pass and the physical sky, which paints
//! the sky and hazes the world where the depth says (so the clouds must come after it, or the
//! sky would paint over them), and before the transmissive and transparent passes. It reads the
//! depth of the view from a copy, and writes in the view's the depth of where the clouds hide
//! most of what is behind: what those passes draw behind the sea stays under it, the water of
//! the depths and the horizon skirt, which would paint the sky over the sea wherever the chunks
//! under it are not there yet. The pass of the sky is private to Bevy, so it is found in the
//! schedule by its name (`order_after_the_sky`).

use bevy::asset::load_embedded_asset;
use bevy::core_pipeline::core_3d::{
    main_opaque_pass_3d, main_transparent_pass_3d, CORE_3D_DEPTH_FORMAT,
};
use bevy::core_pipeline::schedule::{camera_driver, Core3d};
use bevy::ecs::schedule::{InternedSystemSet, Schedules};
use bevy::pbr::main_transmissive_pass_3d;
use bevy::prelude::*;
use bevy::render::{
    camera::ExtractedCamera,
    diagnostic::RecordDiagnostics,
    extract_component::{ExtractComponent, ExtractComponentPlugin},
    extract_resource::ExtractResourcePlugin,
    globals::GlobalsBuffer,
    render_asset::RenderAssets,
    render_resource::{
        binding_types::{
            sampler, texture_2d, texture_3d, texture_depth_2d, texture_depth_2d_multisampled,
            uniform_buffer,
        },
        BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendState,
        CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction, DepthStencilState,
        Extent3d, FragmentState, LoadOp, MultisampleState, Operations, PipelineCache,
        PrimitiveState, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor,
        SamplerBindingType, ShaderStages, SpecializedRenderPipeline, SpecializedRenderPipelines,
        StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType,
        TextureUsages, TextureView, UniformBuffer, VertexState,
    },
    renderer::{
        RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue, ViewQuery,
    },
    texture::{CachedTexture, GpuImage, TextureCache},
    view::{ExtractedView, Msaa, ViewDepthTexture, ViewTarget, ViewUniformOffset, ViewUniforms},
    GpuResourceAppExt, Render, RenderApp, RenderSystems,
};
use bevy::shader::Shader;

use super::veil::{VeilDraw, VeilParams};
use crate::shader_assets::embed_shader;

/// Marks the cameras the seas are drawn for: the camera of the player and the cameras of the
/// portals, whose depth textures are readable and copied.
#[derive(Component, Clone, Copy, Default, ExtractComponent)]
pub struct VeilView;

/// The pass of the seas, in the render world.
pub struct VeilRenderPlugin;

impl Plugin for VeilRenderPlugin {
    fn build(&self, app: &mut App) {
        embed_shader!(app, "veil.wgsl");
        app.add_plugins((
            ExtractResourcePlugin::<VeilDraw>::default(),
            ExtractComponentPlugin::<VeilView>::default(),
        ));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_gpu_resource::<SpecializedRenderPipelines<VeilPipeline>>()
            .init_gpu_resource::<VeilPipeline>()
            .init_gpu_resource::<VeilShadePipeline>()
            .init_resource::<VeilUniforms>()
            .init_resource::<VeilShadeBindGroup>()
            .add_systems(
                Render,
                (
                    prepare_veil_pipelines.in_set(RenderSystems::Prepare),
                    prepare_veil_bind_groups.in_set(RenderSystems::PrepareBindGroups),
                    forget_views_no_longer_veiled.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            // once a frame, before the cameras draw the chunks that read it
            .add_systems(
                RenderGraph,
                draw_shade_map
                    .in_set(RenderGraphSystems::Render)
                    .before(camera_driver),
            );
    }

    /// The pass goes in once every plugin has put its passes in, the sky's among them.
    fn finish(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        let sky = render_app
            .world()
            .get_resource::<Schedules>()
            .and_then(|schedules| schedules.get(Core3d))
            .and_then(sky_pass_set);
        let draw = draw_veil
            .after(main_opaque_pass_3d)
            .before(main_transmissive_pass_3d)
            .before(main_transparent_pass_3d);
        match sky {
            Some(sky) => render_app.add_systems(Core3d, draw.after(sky)),
            None => {
                warn!("The pass of the sky was not found: the veils may be drawn under the sky");
                render_app.add_systems(Core3d, draw)
            }
        };
    }
}

/// The set of the pass of Bevy's physical sky in the schedule `schedule`, found by the name of
/// its system, `bevy_pbr::atmosphere::node::render_sky` in Bevy 0.19.1.
pub fn sky_pass_set(schedule: &bevy::ecs::schedule::Schedule) -> Option<InternedSystemSet> {
    schedule
        .graph()
        .systems
        .iter()
        .find(|(_, system, _)| {
            let name = system.name().as_string();
            name.contains("atmosphere") && name.ends_with("::render_sky")
        })
        .and_then(|(_, system, _)| system.default_system_sets().into_iter().next())
}

/// The layouts of the bind group of the pass, with the depth of a view drawn without MSAA and
/// with it, and the pipelines made from them.
#[derive(Resource)]
pub struct VeilPipeline {
    layout: BindGroupLayoutDescriptor,
    multisampled_layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
}

impl FromWorld for VeilPipeline {
    fn from_world(world: &mut World) -> Self {
        let layout = |multisampled: bool| {
            let depth = if multisampled {
                texture_depth_2d_multisampled()
            } else {
                texture_depth_2d()
            };
            let filtered = TextureSampleType::Float { filterable: true };
            BindGroupLayoutDescriptor::new(
                "veil_bind_group_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        uniform_buffer::<bevy::render::view::ViewUniform>(true),
                        uniform_buffer::<bevy::render::globals::GlobalsUniform>(false),
                        uniform_buffer::<VeilParams>(false),
                        texture_2d(filtered),
                        sampler(SamplerBindingType::Filtering),
                        texture_3d(filtered),
                        sampler(SamplerBindingType::Filtering),
                        texture_2d(filtered),
                        sampler(SamplerBindingType::Filtering),
                        depth,
                        texture_2d(filtered),
                    ),
                ),
            )
        };
        Self {
            layout: layout(false),
            multisampled_layout: layout(true),
            shader: load_embedded_asset!(world, "veil.wgsl"),
        }
    }
}

/// What makes two pipelines of the pass differ.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct VeilKey {
    format: TextureFormat,
    samples: u32,
}

impl SpecializedRenderPipeline for VeilPipeline {
    type Key = VeilKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let (layout, shader_defs) = if key.samples > 1 {
            (
                self.multisampled_layout.clone(),
                vec!["MULTISAMPLED".into()],
            )
        } else {
            (self.layout.clone(), vec![])
        };
        RenderPipelineDescriptor {
            label: Some("veil_pipeline".into()),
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
                    // The colour of the clouds comes premultiplied by how much they hide
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::COLOR,
                })],
            }),
            primitive: PrimitiveState::default(),
            // The depth of the sea, where it is in front (`veil.wgsl`)
            depth_stencil: Some(DepthStencilState {
                format: CORE_3D_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: default(),
            }),
            multisample: MultisampleState {
                count: key.samples,
                ..default()
            },
            ..default()
        }
    }
}

#[derive(Component)]
pub struct VeilPipelineId(CachedRenderPipelineId);

/// The pipeline of the shade map of the sea around the camera (`shade_map` in `veil.wgsl`):
/// the uniforms, the noise and the field of the sea, no view.
#[derive(Resource)]
pub struct VeilShadePipeline {
    layout: BindGroupLayoutDescriptor,
    id: CachedRenderPipelineId,
}

impl FromWorld for VeilShadePipeline {
    fn from_world(world: &mut World) -> Self {
        let filtered = TextureSampleType::Float { filterable: true };
        let layout = BindGroupLayoutDescriptor::new(
            "veil_shade_bind_group_layout",
            &BindGroupLayoutEntries::with_indices(
                ShaderStages::FRAGMENT,
                (
                    (2, uniform_buffer::<VeilParams>(false)),
                    (3, texture_2d(filtered)),
                    (4, sampler(SamplerBindingType::Filtering)),
                    (7, texture_2d(filtered)),
                    (8, sampler(SamplerBindingType::Filtering)),
                ),
            ),
        );
        let shader = load_embedded_asset!(world, "veil.wgsl");
        let shader_defs = vec!["SHADE_MAP".into()];
        let id =
            world
                .resource::<PipelineCache>()
                .queue_render_pipeline(RenderPipelineDescriptor {
                    label: Some("veil_shade_pipeline".into()),
                    layout: vec![layout.clone()],
                    vertex: VertexState {
                        shader: shader.clone(),
                        shader_defs: shader_defs.clone(),
                        entry_point: Some("vertex".into()),
                        buffers: vec![],
                    },
                    fragment: Some(FragmentState {
                        shader,
                        shader_defs,
                        entry_point: Some("shade_map".into()),
                        targets: vec![Some(ColorTargetState {
                            format: TextureFormat::Rgba16Float,
                            blend: None,
                            write_mask: ColorWrites::ALL,
                        })],
                    }),
                    ..default()
                });
        Self { layout, id }
    }
}

/// The bind group the shade map is drawn with this frame, and the map, if a sea has one.
#[derive(Resource, Default)]
pub struct VeilShadeBindGroup(Option<(BindGroup, TextureView)>);

/// Draws the shade map of the sea around the camera, once a frame, before any view.
fn draw_shade_map(
    shade: Res<VeilShadeBindGroup>,
    pipeline: Res<VeilShadePipeline>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let Some((group, map)) = shade.0.as_ref() else {
        return;
    };
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline.id) else {
        return;
    };
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("veil_shade"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: map,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(default()),
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    // timed on the GPU with `RUSTCRAFT_GPU_TIMINGS`, as `render/veil_shade/elapsed_gpu`
    let span = diagnostics.pass_span(&mut pass, "veil_shade");
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
    span.end(&mut pass);
}

fn prepare_veil_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<VeilPipeline>>,
    pipeline: Res<VeilPipeline>,
    views: Query<(Entity, &ExtractedView, &Msaa), With<VeilView>>,
) {
    for (entity, view, msaa) in &views {
        let id = pipelines.specialize(
            &pipeline_cache,
            &pipeline,
            VeilKey {
                format: view.target_format,
                samples: msaa.samples(),
            },
        );
        commands.entity(entity).insert(VeilPipelineId(id));
    }
}

/// How far past its box a sea is still taken as seen, in blocks: the jitter of TAA, and the
/// rounding of the test.
const SEEN_MARGIN: f32 = 2.;

/// Whether the view of the camera at `eye`, which projects the world with `clip_from_world`,
/// may see anything of the sea of `params` (`veil.wgsl`): its clouds, in the box from the veil's
/// bottom to the ceiling of its volume over its field, if any of it is within the four sides of
/// the view; or the rays of light under it, which `shafts` draws around the eye wherever it
/// looks, while the eye is under the veil's bottom and the sea shades what lies under it. A
/// sea seen from afar is not hidden by the distance: its haze shows it farther than the chunks.
/// Conservative: a sea taken as seen may draw nothing, never the other way.
pub fn sea_seen(params: &VeilParams, clip_from_world: &Mat4, eye: Vec3) -> bool {
    let shafts = params.rays.x > 0.
        && params.shade.y > 0.
        && params.shade.w > 0.
        && params.light.y >= 0.05
        && eye.y < params.heights.y;
    if shafts {
        return true;
    }
    let lo = Vec3::new(params.area.x, params.heights.y, params.area.y) - SEEN_MARGIN;
    let hi = Vec3::new(
        params.area.x + params.area.z,
        params.heights.z,
        params.area.y + params.area.w,
    ) + SEEN_MARGIN;
    box_in_view(lo, hi, clip_from_world)
}

/// Whether some of the box from `lo` to `hi` is within the four sides of the view projected
/// by `clip_from_world`, which meet at the eye, and in front of the plane of the eye: a large
/// box behind the eye has a corner within each side. Neither the near plane, oblique for a
/// portal camera, nor the far one, at infinity, is tested.
fn box_in_view(lo: Vec3, hi: Vec3, clip_from_world: &Mat4) -> bool {
    let rows = [0, 1, 2, 3].map(|i| clip_from_world.row(i));
    // Inside where `plane · (p, 1) >= 0`: -w <= x <= w, -w <= y <= w and 0 <= w
    let sides = [
        rows[3] + rows[0],
        rows[3] - rows[0],
        rows[3] + rows[1],
        rows[3] - rows[1],
        rows[3],
    ];
    sides.iter().all(|plane| {
        // The corner of the box farthest along the plane's normal
        let normal = plane.truncate();
        let corner = Vec3::select(normal.cmpge(Vec3::ZERO), hi, lo);
        normal.dot(corner) + plane.w >= 0.
    })
}

/// The uniforms of each sea, on the GPU.
#[derive(Resource, Default)]
pub struct VeilUniforms(Vec<UniformBuffer<VeilParams>>);

/// The bind groups a view draws its seas with, one per sea.
#[derive(Component)]
pub struct VeilBindGroups(Vec<BindGroup>);

/// The copy of the depth of a view its seas read, while they write theirs in the view's.
#[derive(Component)]
pub struct VeilDepthCopy(CachedTexture);

fn prepare_veil_bind_groups(
    mut commands: Commands,
    draw: Option<Res<VeilDraw>>,
    pipeline: Res<VeilPipeline>,
    pipeline_cache: Res<PipelineCache>,
    mut uniforms: ResMut<VeilUniforms>,
    view_uniforms: Res<ViewUniforms>,
    globals: Res<GlobalsBuffer>,
    images: Res<RenderAssets<GpuImage>>,
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
    mut textures_cache: ResMut<TextureCache>,
    views: Query<(Entity, &ViewDepthTexture, &Msaa, &ExtractedView), With<VeilView>>,
    shade_pipeline: Res<VeilShadePipeline>,
    mut shade: ResMut<VeilShadeBindGroup>,
) {
    let seas = draw
        .as_ref()
        .filter(|draw| !draw.hidden)
        .map_or(&[][..], |draw| &draw.seas[..]);
    // (never Bevy's white image, the handle's default, which no pass can draw into)
    let shade_map = draw
        .as_ref()
        .and_then(|draw| images.get(&draw.shade_map))
        .filter(|map| {
            map.texture
                .usage()
                .contains(TextureUsages::RENDER_ATTACHMENT)
        });
    let textures = draw.as_ref().and_then(|draw| {
        Some((
            images.get(&draw.noise)?,
            images.get(&draw.cube)?,
            view_uniforms.uniforms.binding()?,
            globals.buffer.binding()?,
        ))
    });
    let Some((noise, cube, view, globals)) = textures.filter(|_| !seas.is_empty()) else {
        for (entity, ..) in &views {
            commands
                .entity(entity)
                .remove::<(VeilBindGroups, VeilDepthCopy)>();
        }
        shade.0 = None;
        return;
    };
    uniforms.0.resize_with(seas.len(), UniformBuffer::default);
    for ((_, params), buffer) in seas.iter().zip(&mut uniforms.0) {
        buffer.set(*params);
        buffer.write_buffer(&render_device, &render_queue);
    }
    // The shade map of the sea around the camera, drawn before the views
    shade.0 = draw
        .as_ref()
        .and_then(|draw| draw.shaded)
        .zip(shade_map)
        .and_then(|(sea, map)| {
            let field = images.get(&seas.get(sea)?.0)?;
            let group = render_device.create_bind_group(
                "veil_shade_bind_group",
                &pipeline_cache.get_bind_group_layout(&shade_pipeline.layout),
                &BindGroupEntries::with_indices((
                    (2, uniforms.0[sea].binding()?),
                    (3, &noise.texture_view),
                    (4, &noise.sampler),
                    (7, &field.texture_view),
                    (8, &field.sampler),
                )),
            );
            Some((group, map.texture_view.clone()))
        });
    for (entity, depth, msaa, extracted) in &views {
        // The seas this view may see: none, and neither the copy of its depth nor the pass
        let world_from_view = extracted.world_from_view.to_matrix();
        let clip_from_world = extracted.clip_from_view * world_from_view.inverse();
        let eye = extracted.world_from_view.translation();
        let seen: Vec<usize> = (0..seas.len())
            .filter(|&sea| sea_seen(&seas[sea].1, &clip_from_world, eye))
            .collect();
        if seen.is_empty() {
            commands
                .entity(entity)
                .remove::<(VeilBindGroups, VeilDepthCopy)>();
            continue;
        }
        let layout = if msaa.samples() > 1 {
            &pipeline.multisampled_layout
        } else {
            &pipeline.layout
        };
        let layout = pipeline_cache.get_bind_group_layout(layout);
        let copy = textures_cache.get(
            &render_device,
            TextureDescriptor {
                label: Some("veil_depth_copy"),
                size: depth.texture.size(),
                mip_level_count: 1,
                sample_count: depth.texture.sample_count(),
                dimension: TextureDimension::D2,
                format: depth.texture.format(),
                // (a multisampled texture must be one a pass can draw into)
                usage: TextureUsages::COPY_DST
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            },
        );
        let groups: Option<Vec<BindGroup>> = seen
            .iter()
            .map(|&sea| {
                let (field, params) = (&seas[sea].0, &uniforms.0[sea]);
                let field = images.get(field)?;
                Some(render_device.create_bind_group(
                    "veil_bind_group",
                    &layout,
                    &BindGroupEntries::sequential((
                        view.clone(),
                        globals.clone(),
                        params.binding()?,
                        &noise.texture_view,
                        &noise.sampler,
                        &cube.texture_view,
                        &cube.sampler,
                        &field.texture_view,
                        &field.sampler,
                        &copy.default_view,
                        // (read only by the sea it is drawn for)
                        shade_map.map_or(&field.texture_view, |map| &map.texture_view),
                    )),
                ))
            })
            .collect();
        match groups {
            Some(groups) => commands
                .entity(entity)
                .insert((VeilBindGroups(groups), VeilDepthCopy(copy))),
            // a field not on the GPU yet: no sea this frame
            None => commands.entity(entity).remove::<VeilBindGroups>(),
        };
    }
}

/// Takes the bind groups from the views that are no longer `VeilView`s: Bevy keeps a view's
/// render entity from frame to frame, and the pass would go on drawing with the last ones.
fn forget_views_no_longer_veiled(
    stale: Query<Entity, (With<VeilBindGroups>, Without<VeilView>)>,
    mut commands: Commands,
) {
    for view in &stale {
        commands
            .entity(view)
            .remove::<(VeilBindGroups, VeilDepthCopy)>();
    }
}

/// Draws the seas over the opaque world and the sky, those the view may see
/// (`prepare_veil_bind_groups`): a view that sees none has no `VeilBindGroups` this frame, and
/// neither copies its depth nor draws.
fn draw_veil(
    view: ViewQuery<(
        &ExtractedCamera,
        &ViewTarget,
        &ViewDepthTexture,
        &ViewUniformOffset,
        &VeilPipelineId,
        &VeilBindGroups,
        &VeilDepthCopy,
    )>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (camera, target, depth, offset, pipeline, groups, copy) = view.into_inner();
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline.0) else {
        return;
    };
    if groups.0.is_empty() {
        return;
    }
    let size: Extent3d = depth.texture.size();
    ctx.command_encoder().copy_texture_to_texture(
        depth.texture.as_image_copy(),
        copy.0.texture.as_image_copy(),
        size,
    );
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("veil"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    // timed on the GPU with `RUSTCRAFT_GPU_TIMINGS`, as `render/veil/elapsed_gpu`
    let span = diagnostics.pass_span(&mut pass, "veil");
    pass.set_render_pipeline(pipeline);
    if let Some(viewport) = camera.viewport.as_ref() {
        pass.set_camera_viewport(viewport);
    }
    for group in &groups.0 {
        pass.set_bind_group(0, group, &[offset.offset]);
        pass.draw(0..3, 0..1);
    }
    span.end(&mut pass);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::schedule::{Schedule, ScheduleLabel};

    /// A system of the same name as Bevy's pass of the sky.
    mod atmosphere {
        pub mod node {
            pub fn render_sky() {}
        }
    }

    fn other_pass() {}

    #[derive(ScheduleLabel, Debug, Clone, PartialEq, Eq, Hash)]
    struct Passes;

    /// The projection of a camera at `eye` looking toward `toward`, as Bevy's: perspective,
    /// its far plane at infinity, its depth reversed.
    fn clip_from_world(eye: Vec3, toward: Vec3) -> Mat4 {
        let projection = Mat4::perspective_infinite_reverse_rh(70f32.to_radians(), 16. / 9., 0.1);
        let up = if toward.y.abs() > 0.9 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        projection * Mat4::look_to_rh(eye, toward, up)
    }

    /// A sea over the field from `(0, 0)` 200 blocks wide, between the heights 40 and 100.
    fn sea() -> VeilParams {
        VeilParams {
            area: Vec4::new(0., 0., 200., 200.),
            heights: Vec4::new(60., 40., 100., 63.),
            light: Vec4::new(0., 0.8, 0.6, 1.),
            ..default()
        }
    }

    /// A view sees a sea before it, far off too, or around it, and none behind it or beside
    /// its four sides: it then neither copies its depth nor draws the pass.
    #[test]
    fn a_view_sees_only_the_seas_within_its_sides() {
        let sea = sea();
        let seen = |eye: Vec3, toward: Vec3| sea_seen(&sea, &clip_from_world(eye, toward), eye);
        // In it, over it, under it looking up
        assert!(seen(Vec3::new(100., 70., 100.), Vec3::X));
        assert!(seen(Vec3::new(100., 150., 100.), Vec3::NEG_Y));
        assert!(seen(Vec3::new(100., 10., 100.), Vec3::Y));
        // Before it, and far before it: its haze never hides it
        assert!(seen(Vec3::new(-50., 70., 100.), Vec3::X));
        assert!(seen(Vec3::new(-5000., 70., 100.), Vec3::X));
        // Behind, and beside the sides of the view
        assert!(!seen(Vec3::new(-50., 70., 100.), Vec3::NEG_X));
        assert!(!seen(Vec3::new(-1000., 70., 100.), Vec3::Z));
        assert!(!seen(Vec3::new(-1000., 70., 100.), Vec3::NEG_Z));
        // Over it, looking up; under it, looking down
        assert!(!seen(Vec3::new(100., 300., 100.), Vec3::Y));
        assert!(!seen(Vec3::new(100., 10., 100.), Vec3::NEG_Y));
        // A corner within the side of the view, 43° off its middle; past it, 86°
        assert!(seen(Vec3::new(-10., 70., 400.), Vec3::X));
        assert!(!seen(Vec3::new(190., 70., 400.), Vec3::X));
    }

    /// Under the sea that shades what lies under it, its rays of light are drawn around the eye,
    /// whichever way it looks: the sea is always seen then. Over its bottom, or at night, or
    /// without rays, it is seen only as its box is.
    #[test]
    fn under_its_rays_of_light_a_sea_is_always_seen() {
        let mut sea = sea();
        sea.rays = Vec4::new(12., 1., 0., 0.);
        sea.shade = Vec4::new(4., 30., 0.3, 1.);
        let eye = Vec3::new(-50., 20., 100.);
        let behind = clip_from_world(eye, Vec3::NEG_X);
        assert!(sea_seen(&sea, &behind, eye));
        let over = Vec3::new(-50., 70., 100.);
        assert!(!sea_seen(&sea, &clip_from_world(over, Vec3::NEG_X), over));
        let mut night = sea;
        night.shade.w = 0.;
        assert!(!sea_seen(&night, &behind, eye));
        let mut without = sea;
        without.rays.x = 0.;
        assert!(!sea_seen(&without, &behind, eye));
    }

    /// A portal camera's projection has an oblique near plane, its sides as a plain one's: the
    /// seas it sees are found the same way.
    #[test]
    fn a_portal_cameras_oblique_near_plane_changes_nothing_of_its_sides() {
        let sea = sea();
        // Another third row: the depth, which the near plane changes
        let oblique = |eye: Vec3| {
            let plain = clip_from_world(eye, Vec3::X);
            let row = plain.row(2) + Vec4::new(0.3, -0.2, 0.1, 5.);
            Mat4::from_cols(
                Vec4::new(plain.row(0).x, plain.row(1).x, row.x, plain.row(3).x),
                Vec4::new(plain.row(0).y, plain.row(1).y, row.y, plain.row(3).y),
                Vec4::new(plain.row(0).z, plain.row(1).z, row.z, plain.row(3).z),
                Vec4::new(plain.row(0).w, plain.row(1).w, row.w, plain.row(3).w),
            )
        };
        let before = Vec3::new(-50., 70., 100.);
        assert!(sea_seen(&sea, &oblique(before), before));
        let past = Vec3::new(300., 70., 100.);
        assert!(!sea_seen(&sea, &oblique(past), past));
    }

    /// The pass of the sky is found by its name, and the seas can be ordered after it.
    #[test]
    fn the_pass_of_the_sky_is_found_by_its_name() {
        let lock = include_str!("../../../../Cargo.lock");
        assert!(
            lock.contains("name = \"bevy_pbr\"\nversion = \"0.19.1\""),
            "Bevy is no longer 0.19.1: check that its pass of the sky is still \
             `bevy_pbr::atmosphere::node::render_sky`, then update this test"
        );
        let mut schedule = Schedule::new(Passes);
        schedule.add_systems((other_pass, atmosphere::node::render_sky));
        let set = sky_pass_set(&schedule).expect("the pass of the sky");
        assert_eq!(set, atmosphere::node::render_sky.into_system_set().intern());
        let mut alone = Schedule::new(Passes);
        alone.add_systems(other_pass);
        assert!(sky_pass_set(&alone).is_none());
    }
}
