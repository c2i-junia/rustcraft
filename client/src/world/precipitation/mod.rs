//! The rain and the snow: where they fall (`occlusion.rs`, and the climate map, which tells
//! rain from snow), and how they are drawn (`render.rs`, `precipitation.wgsl`), with the
//! particles that float in the air of the biomes (`motes.rs`).

use bevy::prelude::*;

use crate::camera::eye_under_water;
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::weather::ClientWeather;
use crate::world::{ClientWorldMap, GraphicsSettings, MaterialResource, ShaderQuality};
use motes::{motes_system, Motes};
use occlusion::{forget_occlusion_map, update_occlusion_map_system, OcclusionMap};
use render::{
    precipitation_render_plugin, PrecipitationDraw, PrecipitationParams, PrecipitationSources,
    PrecipitationView, UnderWaterView,
};

pub mod motes;
pub mod occlusion;
pub mod render;

/// The rain and the snow, drawn while in game.
pub fn precipitation_plugin(app: &mut App) {
    app.add_plugins(precipitation_render_plugin)
        .init_resource::<OcclusionMap>()
        .add_systems(OnEnter(GameState::Game), forget_occlusion_map)
        .init_resource::<Motes>()
        .add_systems(OnExit(GameState::Game), stop_drawing_precipitation)
        .add_systems(
            Update,
            (
                update_occlusion_map_system,
                motes_system,
                precipitation_draw_system.after(motes_system),
                mark_views_under_water,
            )
                .run_if(in_state(GameState::Game)),
        );
}

/// The drops of rain, the flakes of snow, the splashes and the sheets of rain a quality of the
/// shaders draws at most: without the shaders, still enough rain to be seen, as fewer drops are
/// drawn more opaque.
pub fn counts(quality: ShaderQuality) -> PrecipitationParams {
    let (rain, snow, splashes, opacity, sheets) = match quality {
        ShaderQuality::Off => (2_500, 2_500, 160, 1.6, 3),
        ShaderQuality::Low => (3_500, 3_500, 220, 1.35, 3),
        ShaderQuality::Medium => (5_000, 5_000, 300, 1.15, 4),
        ShaderQuality::High => (6_500, 6_500, 400, 1., 4),
        ShaderQuality::Ultra => (8_000, 8_000, 500, 0.9, 5),
    };
    PrecipitationParams {
        rain,
        snow,
        splashes,
        opacity,
        sheets,
        ..default()
    }
}

/// Tells the pass of the rain and the snow what to draw: nothing while nothing falls, nor
/// floats in the air (`Motes`). Whether a view draws them is its own (`UnderWaterView`).
fn precipitation_draw_system(
    weather: Res<ClientWeather>,
    graphics: Res<GraphicsSettings>,
    materials: Res<MaterialResource>,
    occlusion: Res<OcclusionMap>,
    motes: Res<Motes>,
    mut draw: ResMut<PrecipitationDraw>,
) {
    let level = weather.precipitation();
    let ash = weather.local_ash * weather.open();
    let falls = level > 0. || ash > 0.;
    let floating = motes.shown();
    let sources = (falls || floating.is_some()).then(|| PrecipitationSources {
        weather: materials.weather.clone(),
        climate: materials.climate_map.clone(),
        occlusion: occlusion.image.clone(),
        ground: floating
            .map_or(&occlusion.image, |(ground, ..)| &ground.image)
            .clone(),
        params: PrecipitationParams {
            level,
            ash,
            motes: floating.map_or(0., |(_, _, count)| count),
            mote_kind: floating.map_or(0, |(_, kind, _)| kind as u32),
            ..if falls {
                counts(graphics.shaders)
            } else {
                default()
            }
        },
    });
    if draw.0 != sources {
        draw.0 = sources;
    }
}

/// Marks the view of the player's camera while its eye is under water: no drop falls for it.
/// The portal cameras are marked by the medium their twin opens into (`portal/weather.rs`).
fn mark_views_under_water(
    world_map: Res<ClientWorldMap>,
    cameras: Query<
        (Entity, &GlobalTransform, Has<UnderWaterView>),
        (With<PrecipitationView>, Without<PortalCamera>),
    >,
    mut commands: Commands,
) {
    for (camera, eye, marked) in &cameras {
        let under = eye_under_water(&world_map.blocks, eye.translation());
        if under && !marked {
            commands.entity(camera).insert(UnderWaterView);
        } else if !under && marked {
            commands.entity(camera).remove::<UnderWaterView>();
        }
    }
}

fn stop_drawing_precipitation(mut draw: ResMut<PrecipitationDraw>, mut motes: ResMut<Motes>) {
    draw.0 = None;
    *motes = Motes::default();
}

#[cfg(test)]
mod tests {
    use super::render::SHEET_SEGMENTS;
    use super::*;
    use shared::world::{BlockData, BlockDirection, BlockId, WeatherKind};

    #[test]
    fn each_quality_draws_more_drops_from_2500_without_the_shaders_to_8000_in_ultra() {
        assert_eq!(counts(ShaderQuality::Off).rain, 2_500);
        assert_eq!(counts(ShaderQuality::Ultra).rain, 8_000);
        for pair in ShaderQuality::ALL.windows(2) {
            let (less, more) = (counts(pair[0]), counts(pair[1]));
            assert!(less.rain < more.rain, "{pair:?}");
            assert!(less.snow < more.snow, "{pair:?}");
            assert!(less.splashes < more.splashes, "{pair:?}");
        }
    }

    #[test]
    fn a_drop_holds_six_vertices_a_splash_twelve_and_a_sheet_six_a_segment() {
        let params = PrecipitationParams {
            rain: 10,
            snow: 4,
            splashes: 3,
            level: 1.,
            opacity: 1.,
            sheets: 2,
            ..default()
        };
        assert_eq!(params.vertices(), 6 * 14 + 12 * 3 + 2 * 6 * SHEET_SEGMENTS);
    }

    #[test]
    fn each_quality_draws_from_three_sheets_of_rain_to_five() {
        assert_eq!(counts(ShaderQuality::Off).sheets, 3);
        assert_eq!(counts(ShaderQuality::Ultra).sheets, 5);
        for pair in ShaderQuality::ALL.windows(2) {
            assert!(counts(pair[0]).sheets <= counts(pair[1]).sheets, "{pair:?}");
        }
    }

    fn app(kind: WeatherKind, eye: Vec3) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(ClientWeather::settled(kind))
            .insert_resource(GraphicsSettings {
                shaders: ShaderQuality::Medium,
                ..default()
            })
            .init_resource::<MaterialResource>()
            .init_resource::<ClientWorldMap>()
            .init_resource::<OcclusionMap>()
            .init_resource::<PrecipitationDraw>()
            .init_resource::<Motes>()
            .add_systems(Update, (precipitation_draw_system, mark_views_under_water));
        let mut map = app.world_mut().resource_mut::<ClientWorldMap>();
        map.blocks
            .insert_chunk(IVec3::new(0, 3, 0), shared::world::Chunk::new());
        map.blocks.set_block(
            IVec3::new(0, 60, 0),
            BlockData::new(BlockId::Water, BlockDirection::Front),
        );
        app.world_mut()
            .spawn((PrecipitationView, GlobalTransform::from_translation(eye)));
        app.update();
        app
    }

    fn drawn(app: &App) -> Option<PrecipitationSources> {
        app.world().resource::<PrecipitationDraw>().0.clone()
    }

    #[test]
    fn the_pass_is_told_the_drops_of_the_quality_and_the_level_of_the_rain() {
        let mut app = app(WeatherKind::Rain, Vec3::new(3.5, 70., 0.5));
        let sources = drawn(&app).expect("rain drawn");
        assert_eq!(
            sources.params,
            PrecipitationParams {
                level: 1.,
                ..counts(ShaderQuality::Medium)
            }
        );
        assert_eq!(
            sources.occlusion,
            app.world().resource::<OcclusionMap>().image
        );
        // as the rain goes, the level follows, and once it is gone nothing is drawn
        let mut weather = ClientWeather::settled(WeatherKind::Rain);
        weather.rain = 0.625;
        app.insert_resource(weather);
        app.update();
        assert!((drawn(&app).unwrap().params.level - 0.5).abs() < 1e-5);
        app.insert_resource(ClientWeather::settled(WeatherKind::Clear));
        app.update();
        assert_eq!(drawn(&app), None);
    }

    #[test]
    fn an_eruptions_ash_falls_under_a_clear_sky_and_stops_with_it() {
        let mut app = app(WeatherKind::Clear, Vec3::new(3.5, 70., 0.5));
        assert_eq!(drawn(&app), None);
        let mut weather = ClientWeather::settled(WeatherKind::Clear);
        weather.local_ash = 0.8;
        app.insert_resource(weather);
        app.update();
        let params = drawn(&app).expect("ash drawn").params;
        assert!(params.ash > 0. && params.level == 0., "{params:?}");
        app.insert_resource(ClientWeather::settled(WeatherKind::Clear));
        app.update();
        assert_eq!(drawn(&app), None);
    }

    #[test]
    fn the_shaders_turn_the_rain_to_snow_at_the_snow_line_of_the_generation() {
        for source in [
            include_str!("precipitation.wgsl"),
            include_str!("../rendering/chunk.wgsl"),
        ] {
            assert_eq!(
                crate::world::wgsl_constant(source, "SNOW_LINE"),
                shared::world::SNOW_LINE as f32
            );
        }
    }

    #[test]
    fn the_shaders_know_a_column_not_known_as_the_occlusion_map_holds_it() {
        let source = include_str!("precipitation.wgsl");
        assert_eq!(
            crate::world::wgsl_constant(source, "UNKNOWN"),
            occlusion::UNKNOWN
        );
        assert_eq!(occlusion::OPEN, -occlusion::UNKNOWN);
    }

    fn under_water(app: &mut App) -> bool {
        let world = app.world_mut();
        world
            .query_filtered::<Has<UnderWaterView>, With<PrecipitationView>>()
            .single(world)
            .unwrap()
    }

    /// The view of an eye under water draws no drop, by itself: the others, a portal camera's
    /// whose twin opens in the air, still draw theirs.
    #[test]
    fn nothing_falls_for_an_eye_under_water() {
        let mut app = app(WeatherKind::Thunder, Vec3::new(0.5, 60.3, 0.5));
        assert!(drawn(&app).is_some());
        assert!(under_water(&mut app));
        let world = app.world_mut();
        let view = world
            .query_filtered::<Entity, With<PrecipitationView>>()
            .single(world)
            .unwrap();
        world
            .entity_mut(view)
            .insert(GlobalTransform::from_xyz(0.5, 61.3, 0.5));
        app.update();
        assert!(!under_water(&mut app));
    }
}
