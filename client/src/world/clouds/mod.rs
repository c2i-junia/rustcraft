//! Block clouds drifting east high above the terrain, the same for every player: a periodic
//! pattern of full and empty cells, slid along +X by the world clock.

use bevy::{
    light::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
    tasks::{block_on, futures_lite::future},
};
use shared::{CHUNK_SIZE, TICKS_PER_SECOND};

use crate::camera::CameraController;
use crate::frame_work::{self, Work};
use crate::portal::approach::Approach;
use crate::state::{GameSet, GameState};
use crate::world::celestial::{smoothstep, sun_height};
use crate::world::overcast::Overcast;
use crate::world::shaders::{cloud_brightness, ShaderFeatures};
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::vault_look::{cloud_presence, VaultRise};
use crate::world::weather::ClientWeather;
use crate::world::{GraphicsSettings, MaterialResource, RenderDistance, ServerRenderDistanceLimit};
use field::{drift, threshold};
use material::{cloud_material_plugin, CloudMaterial, CloudParams};
use mesh::{cloud_mesh_around, CloudStyle};
use veil::veil_sea_plugin;

pub mod field;
pub mod material;
pub mod mesh;
pub mod veil;
pub mod veil_noise;
pub mod veil_render;

/// The width of a cell of the pattern along X and Z, in blocks.
pub const CELL: i32 = 12;

/// The height of the clouds, in blocks.
pub const THICKNESS: i32 = 4;

/// The height of the bottom of the clouds: the highest ridges stay under ~180.
pub const ALTITUDE: i32 = 192;
// the sky islets are placed above the clouds' top
const _: () = assert!(ALTITUDE + THICKNESS <= shared::world::bodies::CLOUDS_TOP);

/// The pattern repeats every `PERIOD` cells along X and along Z.
pub const PERIOD: i32 = 256;

/// How fast the clouds drift towards +X, in blocks per second.
pub const SPEED: f32 = 0.5;

/// The share of the cells that are full under a clear sky, in rain and in a thunderstorm: the
/// thresholds of `field` are measured for them.
#[cfg(test)]
pub const COVERAGE: f64 = 0.45;
#[cfg(test)]
pub const RAIN_COVERAGE: f64 = 0.8;
#[cfg(test)]
pub const STORM_COVERAGE: f64 = 0.92;

/// The seed of the pattern: fixed, so that every world has the same sky.
pub const SEED: u64 = 0x00C1_0D5E_ED00_2026;

/// How bright each face of a cloud is, a fraction of the tint.
pub const SHADE_TOP: f32 = 1.0;
pub const SHADE_NORTH_SOUTH: f32 = 0.9;
pub const SHADE_EAST_WEST: f32 = 0.8;
pub const SHADE_BOTTOM: f32 = 0.7;

/// How opaque the clouds are, where they are not faded out, under a clear sky and in rain.
pub const OPACITY: f32 = 0.8;
const RAIN_OPACITY: f32 = 0.95;

/// The farthest the clouds are drawn, in blocks.
const MAX_REACH: f32 = 1024.;

/// Where the clouds start to fade out, as a part of their reach.
const FADE_START: f32 = 0.6;

/// The tint of the clouds by day, at night, and when the sun is near the horizon, in sRGB.
const DAY_TINT: Vec3 = Vec3::ONE;
const NIGHT_TINT: Vec3 = Vec3::new(0.17, 0.2, 0.29);
const WARM_TINT: Vec3 = Vec3::new(1.0, 0.7, 0.5);

/// The colour of the clouds under a full overcast in rain and in a thunderstorm, as a part of
/// the overcast at the zenith: a darker blue grey, as rain clouds hang under a lighter sky.
const RAIN_SHADE: Vec3 = Vec3::new(0.85, 0.89, 0.96);
const STORM_SHADE: Vec3 = Vec3::new(0.7, 0.74, 0.82);

/// The clouds of the sky: one mesh of the cells within reach of the camera, slid along +X by
/// the drift.
#[derive(Component, Default)]
pub struct Clouds {
    /// The style, the centre cells and the radius, in cells, of the window the mesh holds, and
    /// whether it holds the cells of every weather (`cloud_mesh_around`).
    window: Option<CloudWindow>,
    /// The mesh of the window to show next, being built on the async compute pool: a mesh of
    /// a large reach took up to 6.6 ms, which held back the frame each time the camera changed
    /// cell. The mesh shown stays until it is done, a frame or two later, which the window's
    /// margin of a cell covers.
    building: Option<(CloudWindow, Work<Option<Mesh>>)>,
}

/// The style, the centre cells and the radius, in cells, of a window of the clouds, and whether
/// it holds the cells of every weather (`cloud_mesh_around`).
type CloudWindow = (CloudStyle, Vec<IVec2>, i32, bool);

/// The clouds, drawn while in game.
pub fn clouds_plugin(app: &mut App) {
    app.add_plugins((cloud_material_plugin, veil_sea_plugin))
        .add_systems(OnEnter(GameState::Game), spawn_clouds)
        .add_systems(
            Update,
            (
                drift_clouds_system,
                rebuild_clouds_system,
                cloud_uniforms_system,
            )
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        );
}

/// How far the clouds are drawn, in blocks: twice the render distance the server grants,
/// within `MAX_REACH`.
pub fn reach(render_distance: u32, server_limit: Option<u32>) -> f32 {
    let chunks = render_distance.min(server_limit.unwrap_or(u32::MAX));
    (2. * chunks as f32 * CHUNK_SIZE as f32).min(MAX_REACH)
}

fn current_reach(
    render_distance: &RenderDistance,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
) -> f32 {
    reach(render_distance.distance, server_limit.map(|limit| limit.0))
}

/// The cell of the pattern under `camera` when the clouds have drifted by `drift`.
pub fn camera_cell(camera: Vec3, drift: f32) -> IVec2 {
    let cell = CELL as f32;
    IVec2::new(
        ((camera.x - drift) / cell).floor() as i32,
        (camera.z / cell).floor() as i32,
    )
}

/// How far the clouds have drifted at the world clock `tick`, a part `fraction` of the way to
/// the next tick.
pub fn smooth_drift(tick: u64, fraction: f32) -> f32 {
    drift(tick) + fraction * SPEED / TICKS_PER_SECOND as f32
}

/// The colour of the clouds at the world clock `tick`, after the height of the sun.
pub fn cloud_tint(tick: u64) -> Color {
    let height = sun_height(tick);
    let day = smoothstep(-0.2, 0.3, height);
    // the most warmth at the horizon, none once the sun is a third of the way up or down
    let warmth = 0.7 * (1. - height.abs() / 0.35).max(0.);
    let tint = NIGHT_TINT.lerp(DAY_TINT, day).lerp(WARM_TINT, warmth);
    Color::srgb(tint.x, tint.y, tint.z)
}

/// The colour of the clouds under the full overcast of `overcast`, with the sun at
/// `sun_height`, in linear RGB as on screen: as bright as the overcast at that hour, which the
/// tint of a clear sky is not.
pub fn overcast_cloud_color(overcast: Overcast, sun_height: f32, physical_sky: bool) -> Vec3 {
    let (_, zenith) = overcast.colors(sun_height, physical_sky);
    zenith * RAIN_SHADE.lerp(STORM_SHADE, overcast.storm)
}

/// Spawns the clouds, drawn in colour, with a child that draws their depth first (see
/// `CloudMaterial`).
fn spawn_clouds(
    mut commands: Commands,
    resources: Option<Res<MaterialResource>>,
    mut materials: ResMut<Assets<CloudMaterial>>,
) {
    let weather = resources.map(|resources| resources.weather.clone());
    let weather = weather.unwrap_or_default();
    commands
        .spawn((
            Name::new("Clouds"),
            Clouds::default(),
            MeshMaterial3d(materials.add(CloudMaterial {
                weather: weather.clone(),
                ..default()
            })),
            Transform::default(),
            Visibility::default(),
            NotShadowCaster,
            NotShadowReceiver,
            DespawnOnExit(GameState::Game),
        ))
        .with_child((
            Name::new("Cloud depth"),
            MeshMaterial3d(materials.add(CloudMaterial {
                depth_only: true,
                weather,
                ..default()
            })),
            NotShadowCaster,
            NotShadowReceiver,
        ));
}

/// Slides the clouds to the drift of the clock, moving on between two ticks.
fn drift_clouds_system(
    time: Res<ClientTime>,
    fixed: Option<Res<Time<Fixed>>>,
    mut clouds: Query<&mut Transform, With<Clouds>>,
) {
    let x = smooth_drift(time.0, fixed.map_or(0., |fixed| fixed.overstep_fraction()));
    for mut transform in &mut clouds {
        transform.translation.x = x;
    }
}

/// Builds the mesh of the cells within reach of the camera again when the camera has moved to
/// another cell of the pattern, or the reach or the style has changed, or the sky has started
/// or stopped to be overcast: under a clear sky the mesh holds only the clouds of a clear sky,
/// and as soon as it clouds over those of every weather. Only the Fancy clouds draw their depth
/// first: the quads of the Fast ones never overlap. The camera is the player's: the portal cameras
/// see the clouds around it, and around the twin of each portal the player approaches
/// (`Approach::twins`), which a portal camera shows as the player will see them after crossing.
#[allow(clippy::too_many_arguments)]
fn rebuild_clouds_system(
    cameras: Query<&Transform, (With<CameraController>, Without<Clouds>)>,
    approach: Option<Res<Approach>>,
    style: Res<CloudStyle>,
    weather: Option<Res<ClientWeather>>,
    render_distance: Res<RenderDistance>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    mut clouds: Query<(Entity, &mut Clouds, &Transform, &Children)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut commands: Commands,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let reach = current_reach(&render_distance, server_limit);
    // so that the window covers the reach from anywhere in the cell of the camera
    let radius = (reach / CELL as f32).ceil() as i32 + 1;
    let banded = threshold(Overcast::current(weather.as_deref())) < field::CLEAR_THRESHOLD;
    let twins = approach.map_or_else(Vec::new, |approach| approach.twin_middles());
    for (entity, mut clouds, transform, children) in &mut clouds {
        let drift = transform.translation.x;
        let mut centres = vec![camera_cell(camera.translation, drift)];
        for &middle in &twins {
            let cell = camera_cell(middle, drift);
            if !centres.contains(&cell) {
                centres.push(cell);
            }
        }
        let window = (*style, centres, radius, banded);
        if clouds.window.as_ref() == Some(&window) {
            // back in the window shown before the one being built was done
            clouds.building = None;
            continue;
        }
        if clouds
            .building
            .as_ref()
            .is_none_or(|(building, _)| *building != window)
        {
            let (style, centres, radius, banded) = window.clone();
            let task =
                frame_work::spawn(
                    async move { cloud_mesh_around(style, &centres, radius, banded) },
                );
            clouds.building = Some((window.clone(), task));
        }
        let Some(built) = clouds
            .building
            .as_mut()
            .and_then(|(_, task)| block_on(future::poll_once(task)))
        else {
            continue;
        };
        clouds.building = None;
        let mesh = built.map(|m| meshes.add(m));
        clouds.window = Some(window);
        // the depth is drawn with the same mesh
        let depth = children.iter().filter(|_| *style == CloudStyle::Fancy);
        for drawing in children.iter().filter(|_| *style != CloudStyle::Fancy) {
            commands.entity(drawing).remove::<Mesh3d>();
        }
        for drawing in depth.chain([entity]) {
            match &mesh {
                Some(mesh) => commands.entity(drawing).insert(Mesh3d(mesh.clone())),
                None => commands.entity(drawing).remove::<Mesh3d>(),
            };
        }
    }
}

/// Gives the materials of the clouds the tint of the hour and the weather, the fade of the
/// reach, which closes in with the fog in rain, and the threshold of the weather. Up the vault,
/// they fade out under the camera (`vault_look::cloud_presence`): seen from high above, the
/// edge of the disc they are drawn in would show.
#[allow(clippy::too_many_arguments)]
pub(crate) fn cloud_uniforms_system(
    time: Res<ClientTime>,
    under_veil: Option<Res<UnderVeil>>,
    rise: Option<Res<VaultRise>>,
    weather: Option<Res<ClientWeather>>,
    graphics: Option<Res<GraphicsSettings>>,
    render_distance: Res<RenderDistance>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    clouds: Query<&MeshMaterial3d<CloudMaterial>>,
    mut materials: ResMut<Assets<CloudMaterial>>,
) {
    let tick = sky_tick(time.0, under_veil.as_deref());
    let overcast = Overcast::current(weather.as_deref());
    let reach = current_reach(&render_distance, server_limit) * overcast.fog_end();
    let physical_sky = graphics
        .as_deref()
        .is_some_and(|graphics| ShaderFeatures::of(graphics.shaders).sky);
    let grey = overcast_cloud_color(overcast, sun_height(tick), physical_sky);
    // With the physical sky, the clouds are as bright as the sky around them
    let tint = cloud_tint(tick).to_linear().to_vec4();
    let brightness = cloud_brightness(graphics.as_deref());
    let params = CloudParams {
        tint: (tint.truncate() * brightness).extend(tint.w),
        opacity: OPACITY.lerp(RAIN_OPACITY, overcast.level)
            * cloud_presence(rise.map_or(0., |rise| rise.0)),
        fade_start: FADE_START * reach,
        fade_end: reach,
        threshold: threshold(overcast),
        overcast: grey.extend(overcast.level),
    };
    for material in &clouds {
        // Only a changed material is sent to the GPU again
        if materials.get(material).is_some_and(|m| m.params != params) {
            if let Some(mut material) = materials.get_mut(material) {
                material.params = params;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::weather::ClientWeather;
    use bevy::state::app::StatesPlugin;
    use field::{CLEAR_THRESHOLD, STORM_THRESHOLD};
    use shared::world::WeatherKind;

    const RAIN: Overcast = Overcast {
        level: 1.,
        storm: 0.,
    };
    const STORM: Overcast = Overcast {
        level: 1.,
        storm: 1.,
    };
    use shared::{DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY, NOON_IN_DAY};

    fn srgb(color: Color) -> Vec3 {
        let color = color.to_srgba();
        Vec3::new(color.red, color.green, color.blue)
    }

    #[test]
    fn the_clouds_are_white_at_noon() {
        let noon = srgb(cloud_tint(3 * DAY_DURATION_IN_TICKS + NOON_IN_DAY));
        assert!(noon.abs_diff_eq(DAY_TINT, 1e-4), "{noon}");
    }

    #[test]
    fn the_clouds_are_grey_blue_at_midnight() {
        let midnight = srgb(cloud_tint(3 * DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY));
        assert!(midnight.abs_diff_eq(NIGHT_TINT, 1e-4), "{midnight}");
    }

    #[test]
    fn the_clouds_are_warm_at_sunrise_and_sunset() {
        // a cycle starts at sunset; the sun rises half a cycle later
        for tick in [0, DAY_DURATION_IN_TICKS / 2] {
            let tint = srgb(cloud_tint(tick));
            assert!(tint.x > tint.z + 0.2, "{tick}: {tint}");
            assert!(
                tint.x > NIGHT_TINT.x && tint.z < DAY_TINT.z,
                "{tick}: {tint}"
            );
        }
    }

    #[test]
    fn the_clouds_of_the_rain_are_a_blue_grey_darker_than_the_sky_and_in_a_storm_darker_still() {
        for physical in [true, false] {
            let (_, zenith) = RAIN.colors(0.9, physical);
            let rain = overcast_cloud_color(RAIN, 0.9, physical);
            let storm = overcast_cloud_color(STORM, 0.9, physical);
            assert!(rain.z > rain.x && storm.z > storm.x, "{rain} {storm}");
            // seen from under, darker than the sky
            let brightness = |color: Vec3| color.element_sum() / 3.;
            let under = rain * SHADE_BOTTOM;
            assert!(brightness(under) < 0.7 * brightness(zenith), "{rain}");
            assert!(brightness(storm) < 0.6 * brightness(rain), "{storm}");
            // and dark at night
            let night = overcast_cloud_color(RAIN, -0.9, physical);
            assert!(night.max_element() < 0.1 * rain.min_element(), "{night}");
        }
    }

    #[test]
    fn the_clouds_thicken_and_close_in_with_the_weather() {
        let mut app = app();
        app.insert_resource(ClientWeather::settled(WeatherKind::Thunder));
        update(&mut app);
        let params = params(&mut app);
        assert_eq!(params.overcast.w, 1.);
        assert_eq!(params.threshold, STORM_THRESHOLD);
        assert_eq!(params.opacity, RAIN_OPACITY);
        let reach = reach(4, None);
        assert!(
            (params.fade_end - 0.6 * reach).abs() < 1e-3,
            "{}",
            params.fade_end
        );
        assert!((params.fade_start - FADE_START * 0.6 * reach).abs() < 1e-3);
    }

    #[test]
    fn the_reach_is_twice_the_render_distance() {
        assert_eq!(reach(12, None), 2. * 12. * CHUNK_SIZE as f32);
    }

    #[test]
    fn the_reach_follows_the_server_limit() {
        assert_eq!(reach(12, Some(8)), 2. * 8. * CHUNK_SIZE as f32);
        assert_eq!(reach(6, Some(8)), 2. * 6. * CHUNK_SIZE as f32);
    }

    #[test]
    fn the_reach_is_capped() {
        assert_eq!(reach(64, None), MAX_REACH);
    }

    #[test]
    fn the_cell_of_the_camera_is_taken_in_the_drifted_pattern() {
        let cell = CELL as f32;
        assert_eq!(camera_cell(Vec3::new(1., 300., -1.), 0.), IVec2::new(0, -1));
        assert_eq!(camera_cell(Vec3::new(cell, 0., cell), 0.), IVec2::new(1, 1));
        // the pattern has moved east under the camera
        assert_eq!(camera_cell(Vec3::new(1., 0., 0.), 2.), IVec2::new(-1, 0));
        assert_eq!(
            camera_cell(Vec3::new(1., 0., 0.), 2. * cell),
            IVec2::new(-2, 0)
        );
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<CloudMaterial>()
            .insert_state(GameState::Game)
            .insert_resource(ClientTime(0))
            .insert_resource(RenderDistance { distance: 4 })
            .init_resource::<CloudStyle>()
            .add_systems(OnEnter(GameState::Game), spawn_clouds)
            .add_systems(
                Update,
                (
                    drift_clouds_system,
                    rebuild_clouds_system,
                    cloud_uniforms_system,
                )
                    .chain()
                    .run_if(in_state(GameState::Game)),
            );
        app.world_mut().spawn((
            Camera3d::default(),
            CameraController::default(),
            Transform::from_xyz(1., 70., 1.),
        ));
        update(&mut app);
        app
    }

    /// Runs the app's systems, again until the mesh of the clouds being built is shown: for
    /// 10 s, as the other tests share the async pool of the process and may keep it busy.
    fn update(app: &mut App) {
        app.update();
        for _ in 0..10_000 {
            let world = app.world_mut();
            let building = world
                .query::<&Clouds>()
                .iter(world)
                .any(|clouds| clouds.building.is_some());
            if !building {
                return;
            }
            std::thread::sleep(web_time::Duration::from_millis(1));
            app.update();
        }
        panic!("the mesh of the clouds was never built");
    }

    fn clouds(app: &mut App) -> Option<Entity> {
        app.world_mut()
            .query_filtered::<Entity, With<Clouds>>()
            .iter(app.world())
            .next()
    }

    fn mesh(app: &mut App) -> Handle<Mesh> {
        let clouds = clouds(app).unwrap();
        app.world().get::<Mesh3d>(clouds).unwrap().0.clone()
    }

    fn move_camera(app: &mut App, to: Vec3) {
        let world = app.world_mut();
        let mut camera = world
            .query_filtered::<&mut Transform, With<CameraController>>()
            .single_mut(world)
            .unwrap();
        camera.translation = to;
        update(app);
    }

    #[test]
    fn the_clouds_appear_on_entering_the_game_and_leave_with_it() {
        let mut app = app();
        assert!(clouds(&mut app).is_some());
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        update(&mut app);
        assert!(clouds(&mut app).is_none());
    }

    #[test]
    fn the_mesh_is_kept_while_the_camera_stays_in_its_cell() {
        let mut app = app();
        let first = mesh(&mut app);
        for x in [2., 5., 11.9] {
            move_camera(&mut app, Vec3::new(x, 90., 11.));
            assert_eq!(mesh(&mut app), first, "{x}");
        }
    }

    #[test]
    fn the_mesh_is_rebuilt_when_the_camera_changes_cell() {
        let mut app = app();
        let first = mesh(&mut app);
        move_camera(&mut app, Vec3::new(CELL as f32 + 1., 70., 1.));
        let second = mesh(&mut app);
        assert_ne!(second, first);
        // and when the reach changes
        app.insert_resource(ServerRenderDistanceLimit(2));
        update(&mut app);
        assert_ne!(mesh(&mut app), second);
    }

    fn quads_of_the_mesh(app: &mut App) -> usize {
        let handle = mesh(app);
        let meshes = app.world().resource::<Assets<Mesh>>();
        meshes.get(&handle).unwrap().count_vertices() / 4
    }

    #[test]
    fn the_mesh_holds_the_cells_of_every_weather_only_while_the_sky_is_overcast() {
        let mut app = app();
        let clear = quads_of_the_mesh(&mut app);
        let mut weather = ClientWeather::settled(WeatherKind::Clear);
        app.insert_resource(weather.clone());
        update(&mut app);
        assert_eq!(quads_of_the_mesh(&mut app), clear);
        // the first wisp of overcast brings the cells of every weather in
        weather.rain = 0.01;
        app.insert_resource(weather.clone());
        update(&mut app);
        let overcast = quads_of_the_mesh(&mut app);
        assert!(overcast > 3 * clear, "{overcast} {clear}");
        app.insert_resource(ClientWeather::settled(WeatherKind::Thunder));
        update(&mut app);
        assert_eq!(quads_of_the_mesh(&mut app), overcast);
        app.insert_resource(ClientWeather::settled(WeatherKind::Clear));
        update(&mut app);
        assert_eq!(quads_of_the_mesh(&mut app), clear);
    }

    #[test]
    fn the_mesh_follows_the_players_camera_beside_a_portal_camera() {
        let mut app = app();
        // A portal camera, far away
        app.world_mut()
            .spawn((Camera3d::default(), Transform::from_xyz(5000., 70., 1.)));
        let first = mesh(&mut app);
        move_camera(&mut app, Vec3::new(CELL as f32 + 1., 70., 1.));
        assert_ne!(mesh(&mut app), first);
    }

    #[test]
    fn the_mesh_also_holds_the_clouds_around_the_twin_of_a_portal_approached() {
        let mut app = app();
        app.init_resource::<Approach>();
        update(&mut app);
        let window = |app: &mut App| {
            let clouds = clouds(app).unwrap();
            app.world()
                .get::<Clouds>(clouds)
                .unwrap()
                .window
                .clone()
                .unwrap()
                .1
        };
        assert_eq!(window(&mut app).len(), 1);
        // The player approaches a portal whose twin is 30 chunks east
        let first = mesh(&mut app);
        app.world_mut().resource_mut::<Approach>().twins = vec![IVec3::new(30, 4, 0)];
        update(&mut app);
        let centres = window(&mut app);
        assert_eq!(centres.len(), 2);
        assert_eq!(centres[1].x, (30 * CHUNK_SIZE + CHUNK_SIZE / 2) / CELL);
        assert_ne!(mesh(&mut app), first);
        // Left, the twin's clouds go
        app.world_mut().resource_mut::<Approach>().twins.clear();
        update(&mut app);
        assert_eq!(window(&mut app).len(), 1);
    }

    #[test]
    fn the_clouds_slide_with_the_clock() {
        let mut app = app();
        let first = mesh(&mut app);
        app.insert_resource(ClientTime(10 * TICKS_PER_SECOND));
        update(&mut app);
        let clouds = clouds(&mut app).unwrap();
        let x = app.world().get::<Transform>(clouds).unwrap().translation.x;
        // and on by the part of a tick elapsed since
        let tick = SPEED / TICKS_PER_SECOND as f32;
        assert!((5.0..=5. + tick).contains(&x), "{x}");
        // the camera is now over the cell west of the one it was over
        assert_ne!(mesh(&mut app), first);
    }

    /// The entities drawing the clouds and their materials, the depth first.
    fn drawings(app: &mut App) -> Vec<(Entity, CloudMaterial)> {
        let world = app.world_mut();
        let handles: Vec<_> = world
            .query::<(Entity, &MeshMaterial3d<CloudMaterial>)>()
            .iter(world)
            .map(|(entity, material)| (entity, material.0.clone()))
            .collect();
        let materials = world.resource::<Assets<CloudMaterial>>();
        let mut drawings: Vec<_> = handles
            .into_iter()
            .map(|(entity, handle)| (entity, materials.get(&handle).unwrap().clone()))
            .collect();
        drawings.sort_by_key(|(_, material)| !material.depth_only);
        drawings
    }

    #[test]
    fn the_depth_of_the_clouds_is_drawn_just_before_their_colour_before_what_is_near() {
        let mut app = app();
        let [(depth, depth_material), (colour, colour_material)] =
            drawings(&mut app).try_into().unwrap();
        assert!(depth_material.depth_only && !colour_material.depth_only);
        assert!(depth_material.depth_bias() < colour_material.depth_bias());
        // before the near transparent meshes, a floating label 300 blocks away among them, and
        // after the overcast of the sky
        assert!(colour_material.depth_bias() < -1e5);
        assert!(depth_material.depth_bias() > -5e5);
        // the same mesh at the same place, the drift included
        assert_eq!(app.world().get::<ChildOf>(depth).unwrap().parent(), colour);
        assert_eq!(
            app.world().get::<Transform>(depth),
            Some(&Transform::IDENTITY)
        );
        let mesh_of = |app: &App, entity| app.world().get::<Mesh3d>(entity).cloned();
        assert_eq!(mesh_of(&app, depth), mesh_of(&app, colour));
        move_camera(&mut app, Vec3::new(CELL as f32 + 1., 70., 1.));
        assert_eq!(mesh_of(&app, depth), mesh_of(&app, colour));
        // both fade out alike
        update(&mut app);
        let [(_, depth_material), (_, colour_material)] = drawings(&mut app).try_into().unwrap();
        assert_eq!(depth_material.params, colour_material.params);
        assert!(app.world().get::<NotShadowCaster>(depth).is_some());
    }

    #[test]
    fn the_smooth_drift_moves_on_between_two_ticks() {
        let tick = SPEED / TICKS_PER_SECOND as f32;
        assert_eq!(smooth_drift(20, 0.), drift(20));
        assert_eq!(smooth_drift(20, 0.5), drift(20) + tick / 2.);
    }

    fn params(app: &mut App) -> CloudParams {
        let clouds = clouds(app).unwrap();
        let handle = app
            .world()
            .get::<MeshMaterial3d<CloudMaterial>>(clouds)
            .unwrap()
            .0
            .clone();
        app.world()
            .resource::<Assets<CloudMaterial>>()
            .get(&handle)
            .unwrap()
            .params
    }

    #[test]
    fn the_uniforms_follow_the_reach_and_the_hour() {
        let mut app = app();
        app.insert_resource(ClientTime(NOON_IN_DAY));
        update(&mut app);
        let params = params(&mut app);
        let reach = reach(4, None);
        assert_eq!(params.fade_end, reach);
        assert_eq!(params.fade_start, FADE_START * reach);
        assert_eq!(params.opacity, OPACITY);
        assert_eq!(params.tint, cloud_tint(NOON_IN_DAY).to_linear().to_vec4());
        assert_eq!(params.threshold, CLEAR_THRESHOLD);
        assert_eq!(params.overcast.w, 0.);
    }

    fn meshes_of_the_drawings(app: &mut App) -> (Option<Mesh3d>, Option<Mesh3d>) {
        let [(depth, _), (colour, _)] = drawings(app).try_into().unwrap();
        let mesh_of = |entity| app.world().get::<Mesh3d>(entity).cloned();
        (mesh_of(depth), mesh_of(colour))
    }

    #[test]
    fn the_style_of_the_clouds_applies_at_once() {
        let mut app = app();
        let (depth, fancy) = meshes_of_the_drawings(&mut app);
        assert!(fancy.is_some() && depth == fancy);

        // a flat layer, drawn without its depth
        *app.world_mut().resource_mut::<CloudStyle>() = CloudStyle::Fast;
        update(&mut app);
        let (depth, fast) = meshes_of_the_drawings(&mut app);
        assert_eq!(depth, None);
        let fast = fast.unwrap();
        assert_ne!(Some(&fast), fancy.as_ref());
        let mesh = app.world().resource::<Assets<Mesh>>().get(&fast.0).unwrap();
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3();
        let middle = ALTITUDE as f32 + THICKNESS as f32 / 2.;
        assert!(positions.unwrap().iter().all(|p| p[1] == middle));

        *app.world_mut().resource_mut::<CloudStyle>() = CloudStyle::Off;
        update(&mut app);
        assert_eq!(meshes_of_the_drawings(&mut app), (None, None));

        *app.world_mut().resource_mut::<CloudStyle>() = CloudStyle::Fancy;
        update(&mut app);
        let (depth, fancy) = meshes_of_the_drawings(&mut app);
        assert!(fancy.is_some() && depth == fancy);
    }
}
