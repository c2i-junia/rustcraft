use bevy::prelude::*;
use shared::world::{liquid::eye_liquid, BlockId};
use shared::CHUNK_SIZE;

use crate::world::celestial::{smoothstep, sun_height, CelestialBody};
use crate::world::clouds::veil::{in_veil, white_out_color};
use crate::world::lightning::Lightning;
use crate::world::overcast::Overcast;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::{
    granted_render_distance, ClientWorldMap, GraphicsSettings, RenderDistance,
    ServerRenderDistanceLimit, WorldSkyWells,
};

use super::{sky_fog_color, CameraController, ToneCurve};

/// The colour behind the world by day.
pub const SKY_COLOR: Color = Color::srgb_u8(117, 159, 183);
/// The colour of the sky at midnight.
const NIGHT_SKY_COLOR: Color = Color::srgb_u8(10, 13, 26);
/// The colour the sky warms to while the sun is on the horizon.
const WARM_SKY_COLOR: Color = Color::srgb_u8(235, 140, 80);
const UNDERWATER_COLOR: Color = Color::srgb_u8(30, 62, 130);
/// The colour of the fog with the eyes in lava, which hides all but what is at arm's length.
pub(crate) const LAVA_FOG_COLOR: Color = Color::srgb_u8(210, 70, 10);

/// The colour of the sky at the world clock `tick`, after the height of the sun: dark at
/// night, `SKY_COLOR` by day, warm while the sun is near the horizon.
pub fn sky_color(tick: u64) -> Color {
    let height = sun_height(tick);
    let day = smoothstep(-0.25, 0.25, height);
    // the most warmth at the horizon, none once the sun is a third of the way up or down
    let warmth = 0.75 * (1. - height.abs() / 0.35).max(0.);
    let srgb = |color: Color| Vec3::from_array(color.to_srgba().to_f32_array_no_alpha());
    let sky = srgb(NIGHT_SKY_COLOR)
        .lerp(srgb(SKY_COLOR), day)
        .lerp(srgb(WARM_SKY_COLOR), warmth);
    Color::srgb(sky.x, sky.y, sky.z)
}

/// The colour behind the world at the world clock `tick` under `overcast`: the colour of the
/// sky of the hour, greyed by the clouds of the rain.
pub fn weather_sky_color(tick: u64, overcast: Overcast) -> Color {
    let sky = sky_color(tick);
    if overcast.level == 0. {
        return sky;
    }
    let (grey, _) = overcast.colors(sun_height(tick), false);
    sky.mix(&Color::linear_rgb(grey.x, grey.y, grey.z), overcast.level)
}

/// How much a flash of lightning at its brightest adds to the colour behind the world, in
/// linear RGB: the overcast lit from within.
const FLASH_SKY: Vec3 = Vec3::new(0.12, 0.125, 0.15);

/// `sky`, lit by a flash of lightning as bright as `flash`.
pub fn flashed_sky_color(sky: Color, flash: f32) -> Color {
    if flash <= 0. {
        return sky;
    }
    let linear = sky.to_linear();
    let lit = Vec3::new(linear.red, linear.green, linear.blue) + FLASH_SKY * flash;
    Color::linear_rgb(lit.x, lit.y, lit.z)
}

/// Whether an eye at `eye` is under the surface of a liquid, as the server reads it for the air.
pub use shared::world::liquid::eye_in_liquid as eye_under_water;

/// Under water, a fog the colour of the water hides what is more than a few blocks away; in
/// lava, an orange one all but what is within two blocks; inside the sea of clouds of a veil
/// (`in_veil`), out of any liquid, one of the colour of its clouds (`white_out_color`: white by
/// day, dark at night) all but what is within ten. In each, the sun and
/// the moon, which no fog hides, are hidden. Out of them, a fog the colour of the sky of the
/// hour hides the edge of the chunks shown: it thickens over the last part of the render
/// distance, and the world fades into the sky at its end: its colour is the one that shows as
/// the sky once tonemapped (`sky_fog_color`). In rain, it closes in, and a flash of lightning
/// lights it up. The fog is changed in place, as the sky changes every tick.
pub fn underwater_fog_system(
    world_map: Res<ClientWorldMap>,
    time: Res<ClientTime>,
    weather: Option<Res<ClientWeather>>,
    lightning: Option<Res<Lightning>>,
    curve: Option<Res<ToneCurve>>,
    render_distance: Res<RenderDistance>,
    server_limit: Option<Res<ServerRenderDistanceLimit>>,
    wells: Option<Res<WorldSkyWells>>,
    graphics: Option<Res<GraphicsSettings>>,
    mut cameras: Query<
        (Entity, &Transform, &mut Camera, Option<&mut DistanceFog>),
        With<CameraController>,
    >,
    mut bodies: Query<&mut Visibility, With<CelestialBody>>,
    mut commands: Commands,
) {
    let distance = granted_render_distance(Some(&render_distance), server_limit.as_deref());
    for (entity, transform, mut camera, fog) in &mut cameras {
        let liquid = eye_liquid(&world_map.blocks, transform.translation);
        let veiled = liquid.is_none()
            && wells
                .as_deref()
                .is_some_and(|wells| in_veil(wells, transform.translation));
        let shown = if liquid.is_some() || veiled {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        for mut visibility in &mut bodies {
            visibility.set_if_neq(shown);
        }
        let (color, clear, start, end) = match liquid {
            Some(BlockId::Lava) => (LAVA_FOG_COLOR, LAVA_FOG_COLOR, 0.0, 2.0),
            Some(_) => (UNDERWATER_COLOR, UNDERWATER_COLOR, 2.0, 16.0),
            None if veiled => {
                let overcast = Overcast::current(weather.as_deref());
                let white = white_out_color(time.0, overcast, graphics.as_deref());
                (white, white, 0.5, 10.0)
            }
            None => {
                // Every chunk within the render distance of the chunk of the player is shown: the
                // edge is at least this far from the player along x and z
                let edge = (distance * CHUNK_SIZE as u32) as f32;
                let overcast = Overcast::current(weather.as_deref());
                let (start, end) = overcast.fog_range(edge);
                let flash = lightning.as_ref().map_or(0., |lightning| lightning.flash());
                let sky = flashed_sky_color(weather_sky_color(time.0, overcast), flash);
                (sky_fog_color(sky, curve.as_deref()), sky, start, end)
            }
        };
        let falloff = FogFalloff::Linear { start, end };
        match fog {
            Some(mut fog) => {
                let same = fog.color == color
                    && matches!(fog.falloff, FogFalloff::Linear { start: s, end: e } if s == start && e == end);
                if !same {
                    fog.color = color;
                    fog.falloff = falloff;
                }
            }
            None => {
                commands.entity(entity).insert(DistanceFog {
                    color,
                    falloff,
                    ..default()
                });
            }
        }
        if !matches!(camera.clear_color, ClearColorConfig::Custom(c) if c == clear) {
            camera.clear_color = ClearColorConfig::Custom(clear);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::sky_fog::tests::tony_mc_mapface;
    use shared::world::{BlockId, ChunkMap, WeatherKind};
    use shared::{DAY_DURATION_IN_TICKS, MIDNIGHT_IN_DAY, NOON_IN_DAY};

    fn srgb(color: Color) -> Vec3 {
        let color = color.to_srgba();
        Vec3::new(color.red, color.green, color.blue)
    }

    #[test]
    fn the_sky_is_blue_at_noon_and_dark_at_midnight() {
        let noon = srgb(sky_color(4 * DAY_DURATION_IN_TICKS + NOON_IN_DAY));
        assert!(noon.abs_diff_eq(srgb(SKY_COLOR), 1e-4), "{noon}");
        let midnight = srgb(sky_color(4 * DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY));
        assert!(
            midnight.abs_diff_eq(srgb(NIGHT_SKY_COLOR), 1e-4),
            "{midnight}"
        );
        assert!(midnight.max_element() < 0.15, "{midnight}");
    }

    #[test]
    fn the_sky_is_warm_at_sunrise_and_sunset() {
        // a cycle starts at sunset; the sun rises half a cycle later
        for tick in [0, DAY_DURATION_IN_TICKS / 2] {
            let sky = srgb(sky_color(tick));
            assert!(sky.x > sky.z + 0.15, "{tick}: {sky}");
            assert!(sky.x > srgb(SKY_COLOR).x, "{tick}: {sky}");
        }
    }

    #[test]
    fn a_flash_of_lightning_lights_up_the_sky_behind_the_world() {
        let grey = Color::linear_rgb(0.01, 0.012, 0.015);
        assert_eq!(flashed_sky_color(grey, 0.), grey);
        let lit = flashed_sky_color(grey, 1.).to_linear();
        assert!(lit.blue > lit.red && lit.red > 0.1, "{lit:?}");
        let half = flashed_sky_color(grey, 0.5).to_linear();
        assert!(half.red < lit.red && half.red > grey.to_linear().red);
    }

    #[test]
    fn the_sky_changes_without_jumps() {
        let step = DAY_DURATION_IN_TICKS / 400;
        for tick in (0..DAY_DURATION_IN_TICKS).step_by(step as usize) {
            let (now, next) = (srgb(sky_color(tick)), srgb(sky_color(tick + step)));
            assert!(now.distance(next) < 0.05, "{tick}: {now} then {next}");
        }
    }

    fn fog_of(app: &App, camera: Entity) -> (Color, f32) {
        let fog = app.world().get::<DistanceFog>(camera).unwrap();
        let FogFalloff::Linear { end, .. } = fog.falloff else {
            panic!("a linear fog");
        };
        (fog.color, end)
    }

    #[test]
    fn under_water_the_fog_is_near_and_out_of_it_at_the_end_of_the_render_distance() {
        let mut blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        blocks.fill_box(IVec3::ZERO, IVec3::new(15, 3, 15), BlockId::Water);
        let mut app = App::new();
        app.insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .insert_resource(ClientTime(NOON_IN_DAY))
        .insert_resource(RenderDistance { distance: 24 })
        .add_systems(Update, underwater_fog_system);
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                Transform::from_xyz(5.5, 2.5, 5.5),
                CameraController::default(),
            ))
            .id();
        let sun = app
            .world_mut()
            .spawn((CelestialBody, Visibility::Inherited))
            .id();
        let sun_visibility = |app: &App| *app.world().get::<Visibility>(sun).unwrap();

        app.update();
        assert_eq!(fog_of(&app, camera), (UNDERWATER_COLOR, 16.0));
        // The sun and the moon, beyond any fog, are not seen through the water
        assert_eq!(sun_visibility(&app), Visibility::Hidden);

        // In the top cell of the water, above its surface
        app.world_mut()
            .get_mut::<Transform>(camera)
            .unwrap()
            .translation
            .y = 3.95;
        app.update();
        assert_eq!(fog_of(&app, camera), (SKY_COLOR, 24.0 * 16.0));
        assert_eq!(sun_visibility(&app), Visibility::Inherited);
        assert!(matches!(
            app.world().get::<Camera>(camera).unwrap().clear_color,
            ClearColorConfig::Custom(color) if color == SKY_COLOR
        ));

        // A server that allows less brings the fog nearer
        app.insert_resource(ServerRenderDistanceLimit(8));
        app.update();
        assert_eq!(fog_of(&app, camera), (SKY_COLOR, 8.0 * 16.0));
    }

    #[test]
    fn in_lava_the_fog_is_orange_and_hides_all_but_two_blocks() {
        let mut blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        blocks.fill_box(IVec3::ZERO, IVec3::new(15, 3, 15), BlockId::Lava);
        let mut app = App::new();
        app.insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .insert_resource(ClientTime(NOON_IN_DAY))
        .insert_resource(RenderDistance { distance: 24 })
        .add_systems(Update, underwater_fog_system);
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                Transform::from_xyz(5.5, 2.5, 5.5),
                CameraController::default(),
            ))
            .id();
        app.update();
        assert_eq!(fog_of(&app, camera), (LAVA_FOG_COLOR, 2.0));
        let orange = srgb(LAVA_FOG_COLOR);
        assert!(orange.x > 0.6 && orange.x > 2.0 * orange.y && orange.y > orange.z);
    }

    /// A well of one cell from `(0, 0)` lowered to -100, with a veil from -90 up to -40: inside
    /// it, the fog is of the colour of its clouds, near white at noon and dark at midnight, the
    /// water's wins over it, and the sky's comes back out of it.
    #[test]
    fn inside_a_veil_the_fog_is_of_its_clouds_and_the_sky_comes_back_out_of_it() {
        use crate::world::clouds::veil::WHITE_OUT;
        use shared::world::{SkyWell, Veil};
        use std::sync::Arc;

        let mut blocks =
            ChunkMap::with_loaded_region(IVec3::new(0, -96, 0), IVec3::new(15, -65, 15));
        blocks.fill_box(IVec3::new(0, -80, 0), IVec3::new(7, -76, 7), BlockId::Water);
        let mut app = App::new();
        app.insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .insert_resource(ClientTime(NOON_IN_DAY))
        .insert_resource(RenderDistance { distance: 16 })
        .insert_resource(WorldSkyWells(Arc::from(vec![SkyWell {
            min: IVec2::ZERO,
            size: IVec2::ONE,
            surfaces: vec![-100],
            veil: Some(Veil {
                top: -40,
                bottom: -90,
                flock: 0,
            }),
        }])))
        .add_systems(Update, underwater_fog_system);
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                Transform::from_xyz(4.5, 10.5, 4.5),
                CameraController::default(),
            ))
            .id();
        let sun = app
            .world_mut()
            .spawn((CelestialBody, Visibility::Inherited))
            .id();
        let at = |app: &mut App, y: f32| {
            app.world_mut()
                .get_mut::<Transform>(camera)
                .unwrap()
                .translation
                .y = y;
            app.update();
            let fog = app.world().get::<DistanceFog>(camera).unwrap();
            let FogFalloff::Linear { start, end } = fog.falloff else {
                panic!("a linear fog");
            };
            let sun = *app.world().get::<Visibility>(sun).unwrap();
            (fog.color, start, end, sun)
        };
        let linear = |color: Color| {
            let color = color.to_linear();
            Vec3::new(color.red, color.green, color.blue)
        };
        let sky = at(&mut app, 10.5);

        // at noon, near #e9eef2
        let noon = at(&mut app, -60.5);
        assert!(linear(noon.0).abs_diff_eq(WHITE_OUT, 1e-3), "{:?}", noon.0);
        assert_eq!((noon.1, noon.2, noon.3), (0.5, 10.0, Visibility::Hidden));
        assert_eq!(clear_color_of(&app, camera), noon.0);
        // under the water held in the veil, the water's fog
        assert_eq!(
            at(&mut app, -78.5),
            (UNDERWATER_COLOR, 2.0, 16.0, Visibility::Hidden)
        );
        assert_eq!(at(&mut app, -67.5), noon);
        // under the highest of the underside of the clouds, in the air under them, under the
        // veil and over it, the sky's fog as it was
        assert_eq!(at(&mut app, -68.5), sky);
        assert_eq!(at(&mut app, -89.5), sky);
        assert_eq!(at(&mut app, -95.5), sky);
        assert_eq!(at(&mut app, 10.5), sky);
        assert_eq!(clear_color_of(&app, camera), sky.0);

        // at midnight, as dark as the clouds, with no glare
        app.insert_resource(ClientTime(MIDNIGHT_IN_DAY));
        let night = at(&mut app, -60.5);
        assert!(linear(night.0).max_element() < 0.1, "{:?}", night.0);
        // in rain, greyer than under the clear noon sky
        app.insert_resource(ClientTime(NOON_IN_DAY))
            .insert_resource(ClientWeather::settled(WeatherKind::Rain));
        let rain = at(&mut app, -60.5);
        assert!(
            linear(rain.0).max_element() < 0.9 * WHITE_OUT.min_element(),
            "{:?}",
            rain.0
        );
        // and with the physical sky, as bright as the sea's tint
        app.insert_resource(ClientWeather::settled(WeatherKind::Clear))
            .insert_resource(GraphicsSettings::default());
        let bright = at(&mut app, -60.5);
        let brightness =
            crate::world::shaders::cloud_brightness(Some(&GraphicsSettings::default()));
        assert!(brightness > 1.);
        assert!(
            linear(bright.0).abs_diff_eq(WHITE_OUT * brightness, 1e-3),
            "{:?}",
            bright.0
        );
    }

    fn clear_color_of(app: &App, camera: Entity) -> Color {
        match app.world().get::<Camera>(camera).unwrap().clear_color {
            ClearColorConfig::Custom(color) => color,
            other => panic!("a custom clear colour, not {other:?}"),
        }
    }

    /// The fog of the sky, tonemapped as the shaders do, shows as the clear colour, by night as
    /// by day.
    #[test]
    fn the_fog_closes_in_and_greys_under_rain() {
        let mut blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        blocks.fill_box(IVec3::ZERO, IVec3::new(15, 3, 15), BlockId::Water);
        let mut app = App::new();
        app.insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .insert_resource(ClientTime(NOON_IN_DAY))
        .insert_resource(ClientWeather::settled(WeatherKind::Rain))
        .insert_resource(RenderDistance { distance: 16 })
        .add_systems(Update, underwater_fog_system);
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                Transform::from_xyz(5.5, 10.5, 5.5),
                CameraController::default(),
            ))
            .id();
        app.update();
        let overcast = Overcast::of(&ClientWeather::settled(WeatherKind::Rain));
        let (horizon, _) = overcast.colors(sun_height(NOON_IN_DAY), false);
        let grey = Color::linear_rgb(horizon.x, horizon.y, horizon.z);
        let fog = app.world().get::<DistanceFog>(camera).unwrap();
        assert!(matches!(
            fog.falloff,
            FogFalloff::Linear { start, end } if (start, end) == overcast.fog_range(256.)
        ));
        assert!(
            srgb(fog.color).abs_diff_eq(srgb(grey), 1e-4),
            "{:?}",
            fog.color
        );
        assert_eq!(clear_color_of(&app, camera), fog.color);

        // under water, as under a clear sky
        app.world_mut()
            .get_mut::<Transform>(camera)
            .unwrap()
            .translation
            .y = 2.5;
        app.update();
        assert_eq!(fog_of(&app, camera), (UNDERWATER_COLOR, 16.0));
    }

    #[test]
    fn the_sky_follows_the_hour_out_of_the_water_and_not_in_it() {
        let mut blocks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        blocks.fill_box(IVec3::ZERO, IVec3::new(15, 3, 15), BlockId::Water);
        let mut app = App::new();
        app.insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .insert_resource(ClientTime(NOON_IN_DAY))
        .insert_resource(RenderDistance { distance: 8 })
        .insert_resource(tony_mc_mapface())
        .add_systems(Update, underwater_fog_system);
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                Transform::from_xyz(5.5, 10.5, 5.5),
                CameraController::default(),
            ))
            .id();
        app.update();
        // a part of the fog this system does not set, to see that it is changed in place
        let sun_glow = Color::srgb(1., 0.5, 0.);
        app.world_mut()
            .get_mut::<DistanceFog>(camera)
            .unwrap()
            .directional_light_color = sun_glow;

        for tick in [MIDNIGHT_IN_DAY, 0, NOON_IN_DAY] {
            app.insert_resource(ClientTime(tick));
            app.update();
            let (fog, end) = fog_of(&app, camera);
            assert_eq!(end, 8.0 * 16.0);
            let clear = clear_color_of(&app, camera);
            assert_eq!(clear, sky_color(tick));
            let curve = app.world().resource::<ToneCurve>();
            let shown = curve.apply(Vec3::from_array(fog.to_linear().to_f32_array_no_alpha()));
            let shown = srgb(Color::linear_rgb(shown.x, shown.y, shown.z)) * 255.0;
            let off = shown - srgb(clear) * 255.0;
            assert!(off.abs().max_element() < 0.5, "at {tick}: {off}");
        }
        let fog = app.world().get::<DistanceFog>(camera).unwrap();
        assert_eq!(fog.directional_light_color, sun_glow);

        // under water, whatever the hour
        app.world_mut()
            .get_mut::<Transform>(camera)
            .unwrap()
            .translation
            .y = 2.5;
        for tick in [MIDNIGHT_IN_DAY, NOON_IN_DAY] {
            app.insert_resource(ClientTime(tick));
            app.update();
            assert_eq!(fog_of(&app, camera), (UNDERWATER_COLOR, 16.0));
            assert_eq!(clear_color_of(&app, camera), UNDERWATER_COLOR);
        }
    }
}
