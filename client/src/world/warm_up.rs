//! The pipelines of the world made while the player is in the menus. Bevy makes a pipeline the
//! first time something is drawn with it, a shader module at a time: the first world entered
//! waited about a second under the loading card for those of the terrain, its water and its sky
//! at Ultra (`arrival`), the second one none. In the menus, a camera of the world, as the
//! player's is, draws a little of each in front of it, under the menus, until the renderer made
//! them all, then goes; again whenever a setting the pipelines depend on changes.

use std::f32::consts::FRAC_PI_2;
use web_time::Instant;

use bevy::camera::visibility::{NoAutoAabb, NoFrustumCulling, RenderLayers};
use bevy::camera::RenderTarget;
use bevy::ecs::system::SystemParam;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;

use crate::camera::{world_camera, ViewSettings};
use crate::portal::{BODY_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER};
use crate::state::GameState;
use crate::world::arrival::RenderReadiness;
use crate::world::celestial::{CelestialMaterial, SkyLight};
use crate::world::clouds::material::CloudMaterial;
use crate::world::clouds::mesh::{quads_mesh, Quad};
use crate::world::meshing::{liquid_mesh, packed_square, LiquidFaces};
use crate::world::overcast::SkyTintMaterial;
use crate::world::render_scale::view_image;
use crate::world::{
    GlobalMaterial, GraphicsSettings, MaterialResource, Multisampling, ShaderQuality,
};

/// How many frames the renderer draws the warm-up at least, before it may find that it made
/// every pipeline: those of the sky's light (its environment map) come a few frames after the
/// camera, once the sky was drawn.
const LEAST_FRAMES: u64 = 24;

/// What the warm-up spawned: its camera, its light and what it draws.
#[derive(Component)]
pub struct WarmUp;

/// The settings the pipelines of the world depend on: the effects of the shaders, the
/// shadows, the edges smoothed by MSAA, whether the world is drawn into an image of the
/// render scale, and the effects, without which the water is blended (`apply_water_features`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct PipelineSettings {
    shaders: ShaderQuality,
    shadows: bool,
    msaa: Multisampling,
    scaled: bool,
    effects: bool,
}

impl PipelineSettings {
    fn of(graphics: &GraphicsSettings) -> Self {
        Self {
            shaders: graphics.shaders,
            shadows: graphics.shadows,
            msaa: graphics.msaa,
            scaled: graphics.render_scale < 100,
            effects: graphics.effects,
        }
    }
}

/// Turns the warm-up off: the end-to-end tests make every pipeline in the frame that first
/// draws with it, on the processor.
#[derive(Resource)]
pub struct NoWarmUp;

/// Where the warm-up stands.
#[derive(Resource, Default)]
struct PipelinesWarmed {
    /// The settings the pipelines were last made for.
    made_for: Option<PipelineSettings>,
    /// The warm-up being drawn: its settings, the frame of the renderer it started at, and when.
    drawing: Option<(PipelineSettings, u64, Instant)>,
}

pub fn warm_up_plugin(app: &mut App) {
    app.init_resource::<PipelinesWarmed>()
        // Last, after the systems that give the cameras the effects of the settings
        // (`apply_camera_features`): the camera is never taken away while they give it some
        .add_systems(
            Last,
            warm_up_pipelines
                .run_if(in_state(GameState::Menu))
                .run_if(not(resource_exists::<NoWarmUp>)),
        )
        // Cut short by a world entered: the renderer goes on making the pipelines it started
        .add_systems(
            OnExit(GameState::Menu),
            |mut warmed: ResMut<PipelinesWarmed>| {
                warmed.drawing = None;
            },
        );
}

/// The assets the warm-up is made of.
#[derive(SystemParam)]
struct WarmUpAssets<'w> {
    materials: Res<'w, MaterialResource>,
    meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    celestial: ResMut<'w, Assets<CelestialMaterial>>,
    clouds: ResMut<'w, Assets<CloudMaterial>>,
    sky_tints: ResMut<'w, Assets<SkyTintMaterial>>,
}

/// Draws the warm-up once the materials of the world are made, until the renderer made every
/// pipeline it draws with, and draws it again when the settings change.
fn warm_up_pipelines(
    graphics: Res<GraphicsSettings>,
    view: Res<ViewSettings>,
    readiness: Res<RenderReadiness>,
    mut warmed: ResMut<PipelinesWarmed>,
    spawned: Query<Entity, With<WarmUp>>,
    mut assets: WarmUpAssets,
    mut commands: Commands,
) {
    // Without a renderer, nothing to make: none in the tests, nor before its first frame
    if !readiness.running() {
        return;
    }
    let wanted = PipelineSettings::of(&graphics);
    if let Some((settings, since, started)) = warmed.drawing {
        let done = settings == wanted && readiness.settled_since(since + LEAST_FRAMES);
        if settings != wanted || done {
            for entity in &spawned {
                commands.entity(entity).despawn();
            }
            warmed.drawing = None;
        }
        if done {
            info!(
                "The pipelines of the world made in the menus in {} ms",
                started.elapsed().as_millis()
            );
            warmed.made_for = Some(settings);
        }
        return;
    }
    if warmed.made_for == Some(wanted) {
        return;
    }
    if spawn_warm_up(&graphics, &view, &mut assets, &mut commands) {
        warmed.drawing = Some((wanted, readiness.frame(), Instant::now()));
    }
}

/// Spawns the camera of the world, under the menus, the light of the sky and, in front of the
/// camera, a face of each material the world is drawn with on entering it: the terrain, the
/// liquids, the sun, the moon and the stars, the tint of the sky of the biomes, and the clouds;
/// the sky, the horizon, the haze, the rain and the veils come with the camera. `false` while the
/// materials of the terrain are not made yet.
fn spawn_warm_up(
    graphics: &GraphicsSettings,
    view: &ViewSettings,
    assets: &mut WarmUpAssets,
    commands: &mut Commands,
) -> bool {
    let chunks = &assets.materials.chunk_materials;
    let (Some(opaque), Some(blocks), Some(liquids)) = (
        chunks.get(&GlobalMaterial::OpaqueBlocks),
        chunks.get(&GlobalMaterial::Blocks),
        chunks.get(&GlobalMaterial::Liquids),
    ) else {
        return false;
    };
    let (Some((solid, aabb)), Some(liquid)) = (
        packed_square(),
        liquid_mesh([(&LiquidFaces::square(), Vec3::new(-0.5, 0.0, -0.5))]),
    ) else {
        return false;
    };
    let warm_up = || (WarmUp, DespawnOnExit(GameState::Menu));
    // Under the menus, whose camera draws after it: into the window as the player's camera, or
    // into an image when the render scale draws the world into one (`render_scale.rs`)
    let camera = commands
        .spawn((warm_up(), world_camera(view, -1), Transform::default()))
        .id();
    if graphics.render_scale < 100 {
        let image = assets.images.add(view_image(UVec2::new(320, 180)));
        commands
            .entity(camera)
            .insert(RenderTarget::Image(image.into()));
    }
    // As the light of the sun (`setup_main_lighting`), whose effects it gets
    // (`apply_light_features`): the shadows are drawn with pipelines of their own
    commands.spawn((
        warm_up(),
        SkyLight,
        DirectionalLight {
            shadow_maps_enabled: graphics.shadows,
            ..default()
        },
        RenderLayers::from_layers(&[0, BODY_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER]),
        Transform::from_rotation(Quat::from_rotation_x(-1.)),
    ));
    // Flat, turned up to face the camera, before it
    let before =
        |x: f32| Transform::from_xyz(x, -0.5, -3.0).with_rotation(Quat::from_rotation_x(FRAC_PI_2));
    let solid = assets.meshes.add(solid);
    for (material, x) in [(opaque, -1.5), (blocks, 0.0)] {
        commands.spawn((
            warm_up(),
            Mesh3d(solid.clone()),
            MeshMaterial3d(material.clone()),
            aabb,
            NoAutoAabb,
            before(x),
        ));
    }
    commands.spawn((
        warm_up(),
        Mesh3d(assets.meshes.add(liquid)),
        MeshMaterial3d(liquids.clone()),
        NotShadowCaster,
        before(1.5),
    ));
    let quad = assets.meshes.add(Rectangle::new(1.0, 1.0));
    commands.spawn((
        warm_up(),
        Mesh3d(quad.clone()),
        MeshMaterial3d(
            assets
                .celestial
                .add(CelestialMaterial { params: default() }),
        ),
        NotShadowCaster,
        NotShadowReceiver,
        NoFrustumCulling,
        Transform::from_xyz(0.0, 1.0, -4.0),
    ));
    // Drawn the first time a biome tints the sky, its dome has the attributes of any mesh of
    // Bevy's, as this face
    commands.spawn((
        warm_up(),
        Mesh3d(quad),
        MeshMaterial3d(assets.sky_tints.add(SkyTintMaterial {
            weather: assets.materials.weather.clone(),
        })),
        NotShadowCaster,
        NotShadowReceiver,
        NoFrustumCulling,
        Transform::from_xyz(1.0, 1.0, -4.0),
    ));
    let cloud = assets.meshes.add(quads_mesh(&[Quad {
        min: Vec3::ZERO,
        max: Vec3::new(1.0, 1.0, 0.0),
        normal: IVec3::Z,
        high: 1.0,
        low: 0.0,
    }]));
    for depth_only in [false, true] {
        commands.spawn((
            warm_up(),
            Mesh3d(cloud.clone()),
            MeshMaterial3d(assets.clouds.add(CloudMaterial {
                weather: assets.materials.weather.clone(),
                depth_only,
                ..default()
            })),
            NotShadowCaster,
            NotShadowReceiver,
            Transform::from_xyz(-1.0, 1.0, -5.0),
        ));
    }
    true
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::world::arrival::QUIET_FRAMES as QUIET;

    /// A client in the menus, with a renderer that drew no frame.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<CelestialMaterial>()
            .init_asset::<CloudMaterial>()
            .init_asset::<SkyTintMaterial>()
            .insert_state(GameState::Menu)
            .init_resource::<GraphicsSettings>()
            .init_resource::<ViewSettings>()
            .init_resource::<RenderReadiness>()
            .init_resource::<MaterialResource>()
            .add_plugins(warm_up_plugin);
        app.world().resource::<RenderReadiness>().pretend(0, 0);
        app
    }

    /// The renderer drew `frames` frames more, with no pipeline being made.
    fn draw_quietly(app: &mut App, frames: u64) {
        let readiness = app.world().resource::<RenderReadiness>();
        let frame = readiness.frame() + frames;
        readiness.pretend(frame, frames);
        app.update();
    }

    fn make_the_materials(app: &mut App) {
        let mut materials = app.world_mut().resource_mut::<MaterialResource>();
        for material in [
            GlobalMaterial::OpaqueBlocks,
            GlobalMaterial::Blocks,
            GlobalMaterial::Liquids,
        ] {
            materials
                .chunk_materials
                .insert(material, Handle::default());
        }
    }

    fn drawn(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<WarmUp>>()
            .iter(app.world())
            .count()
    }

    fn cameras(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), (With<WarmUp>, With<Camera3d>)>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn the_warm_up_is_drawn_once_the_materials_are_made_until_the_pipelines_are() {
        let mut app = app();
        app.update();
        assert_eq!(drawn(&mut app), 0);

        make_the_materials(&mut app);
        app.update();
        assert_eq!(cameras(&mut app), 1);
        // The pipelines it asks for are made over a few frames
        draw_quietly(&mut app, LEAST_FRAMES);
        assert_eq!(cameras(&mut app), 1);
        draw_quietly(&mut app, QUIET);
        assert_eq!(drawn(&mut app), 0);
        // Made, and not drawn again
        draw_quietly(&mut app, QUIET);
        assert_eq!(drawn(&mut app), 0);
    }

    #[test]
    fn a_setting_the_pipelines_depend_on_draws_the_warm_up_again() {
        let mut app = app();
        make_the_materials(&mut app);
        app.update();
        draw_quietly(&mut app, LEAST_FRAMES + QUIET);
        assert_eq!(drawn(&mut app), 0);

        // The brightness changes no pipeline
        app.world_mut()
            .resource_mut::<GraphicsSettings>()
            .brightness = 0.9;
        app.update();
        assert_eq!(drawn(&mut app), 0);

        app.world_mut().resource_mut::<GraphicsSettings>().shaders = ShaderQuality::Off;
        app.update();
        assert_eq!(cameras(&mut app), 1);
        // Changed again while it is drawn: drawn anew with the new settings
        app.world_mut().resource_mut::<GraphicsSettings>().shadows = false;
        app.update();
        assert_eq!(drawn(&mut app), 0);
        app.update();
        assert_eq!(cameras(&mut app), 1);
    }

    #[test]
    fn a_world_entered_takes_the_warm_up_away() {
        let mut app = app();
        make_the_materials(&mut app);
        app.update();
        assert_eq!(cameras(&mut app), 1);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::PreGameLoading);
        app.update();
        assert_eq!(drawn(&mut app), 0);
    }

    #[test]
    fn nothing_is_drawn_without_a_renderer() {
        let mut app = app();
        app.insert_resource(RenderReadiness::default());
        make_the_materials(&mut app);
        app.update();
        app.update();
        assert_eq!(drawn(&mut app), 0);
    }
}
