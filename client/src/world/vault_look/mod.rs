//! The look of the Voûte and the Void (`docs/rfcs/space-rising.md`, section 3): as the camera
//! climbs through the vault of the world (`ChunkMap::vault`), the sky turns black, the stars
//! show by day, the clouds fade below, no rain nor snow falls, and the ground far under is
//! painted as a globe (`globe`). All of it follows one number, how far up the vault the camera
//! is (`VaultRise`): 0 up to `fade_bottom`, where the client draws exactly what it drew before
//! the vault, and without a vault; 1 from `void_bottom` up.

use bevy::light::Atmosphere;
use bevy::prelude::*;
use shared::world::Vault;

use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::celestial::smoothstep;
use crate::world::weather::ClientWeather;
use crate::world::ClientWorldMap;

pub mod globe;

/// How far up the vault the camera of the world is, from 0 up to `fade_bottom` (or without a
/// vault) to 1 from `void_bottom` up: how much of the look of space is drawn.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct VaultRise(pub f32);

/// How far up `vault` the height `y` is (`VaultRise`): what the world's weight lost there.
pub fn rise_at(vault: Option<Vault>, y: f32) -> f32 {
    vault.map_or(0., |vault| 1. - vault.weight_at(y))
}

/// How much higher than the camera the physical sky is drawn from, in metres, at `rise`: Bevy's
/// sky (`Atmosphere::earth`) holds 100 km of air, black above, and the Voûte is about a
/// kilometre, so the sky is drawn as from as high in its air as the camera is up the vault,
/// faster near the top, where the sky is already dark.
pub fn sky_lift(rise: f32) -> f32 {
    const AIR: f32 = 100_000.;
    AIR * rise * rise
}

/// How far under the camera's horizontal the ground of the planet of the physical sky starts
/// at `rise`, as a sine: the horizon seen from as high in its air as `sky_lift` draws it from.
/// The horizon skirt lowers its top as much (`shaders::follow_camera_with_horizon`).
pub fn sky_dip(rise: f32) -> f32 {
    // `Atmosphere::earth`'s planet
    const PLANET: f32 = 6_360_000.;
    let ratio = PLANET / (PLANET + sky_lift(rise));
    (1. - ratio * ratio).max(0.).sqrt()
}

/// How dark the sky without the shaders is at `rise`: the colour behind the world goes to black
/// as the physical sky does (`sky_lift`).
pub fn sky_darkness(rise: f32) -> f32 {
    let clear = 1. - rise.clamp(0., 1.);
    1. - clear * clear
}

/// `sky`, the colour of the sky of the hour without the shaders, darkened at `rise`.
pub fn vault_sky(sky: Color, rise: f32) -> Color {
    if rise <= 0. {
        return sky;
    }
    sky.mix(&Color::BLACK, sky_darkness(rise))
}

/// How visible the stars are at `rise`, `night` how visible the night makes them: as the
/// night says on the ground, all of them from the Void up, by day too. Never less higher.
pub fn star_visibility(night: f32, rise: f32) -> f32 {
    night.max(smoothstep(0.1, 0.9, rise))
}

/// How far under the camera's horizontal the sun, the moon and the stars still show at
/// `rise`, as a sine: the horizon one sees from up high lies lower, and the globe hides what is
/// behind it.
pub fn horizon_dip(rise: f32) -> f32 {
    1.1 * rise.clamp(0., 1.)
}

/// How much of the clouds is drawn at `rise`: all of them up to the fade, none once well above,
/// where the disc they are drawn in would show its edge.
pub fn cloud_presence(rise: f32) -> f32 {
    1. - smoothstep(0., 0.3, rise)
}

/// How far above the weather the camera is at `rise` (`ClientWeather::above_clouds`): none of
/// it reaches the camera once a little above the fade.
pub fn above_the_weather(rise: f32) -> f32 {
    smoothstep(0., 0.05, rise)
}

/// How much of the haze of the light shafts, the layer over the sea, is drawn at `rise`: seen
/// from high above, its box would show.
pub fn haze_presence(rise: f32) -> f32 {
    1. - smoothstep(0., 0.1, rise)
}

/// How much more of the ambient light of the physical sky there is at `rise`
/// (`scale_sky_light`): the sky that lit the faces turned from the sun with its blue (the
/// environment map) is black up there, and the ambient light takes over, so that the side and
/// the underside of a body stay readable.
pub fn ambient_gain(rise: f32) -> f32 {
    1. + VOID_AMBIENT * rise.clamp(0., 1.)
}

/// How much brighter the ambient light is in the Void than under the fade (`ambient_gain`).
const VOID_AMBIENT: f32 = 6.;

/// Finds how far up the vault the camera of the world is, and keeps the weather off it as
/// much.
fn vault_rise_system(
    world_map: Option<Res<ClientWorldMap>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut rise: ResMut<VaultRise>,
    weather: Option<ResMut<ClientWeather>>,
) {
    let vault = world_map.and_then(|map| map.blocks.vault());
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let now = eye.map_or(0., |eye| rise_at(vault, eye.y));
    rise.set_if_neq(VaultRise(now));
    if let Some(mut weather) = weather {
        let above = above_the_weather(now);
        if weather.above_clouds != above {
            weather.above_clouds = above;
        }
    }
}

/// Draws the physical sky as from higher in its air as the camera climbs the vault
/// (`sky_lift`): the planet of the atmosphere sinks under the world. Up to the fade, it stands
/// where Bevy puts it, its ground at y 0.
fn lift_the_sky(rise: Res<VaultRise>, mut atmospheres: Query<(&Atmosphere, &mut GlobalTransform)>) {
    for (atmosphere, mut at) in &mut atmospheres {
        let wanted = sky_transform(atmosphere, rise.0);
        if *at != wanted {
            *at = wanted;
        }
    }
}

/// Where the planet of `atmosphere` stands at `rise`: as Bevy puts it, `inner_radius` under
/// y 0, lowered by `sky_lift`.
fn sky_transform(atmosphere: &Atmosphere, rise: f32) -> GlobalTransform {
    GlobalTransform::from_translation(Vec3::NEG_Y * (atmosphere.inner_radius + sky_lift(rise)))
}

/// Keeps `VaultRise` up to date while in a world, before the frame's systems read it.
pub fn vault_look_plugin(app: &mut App) {
    app.init_resource::<VaultRise>()
        .add_systems(
            PreUpdate,
            vault_rise_system
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
        )
        .add_systems(Update, lift_the_sky)
        .add_systems(OnExit(GameState::Game), |mut rise: ResMut<VaultRise>| {
            *rise = VaultRise::default();
        })
        .add_plugins(globe::globe_plugin);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::WeatherKind;

    const VAULT: Vault = Vault {
        fade_bottom: 400,
        void_bottom: 1500,
    };

    /// Heights from under the ground to far above the Void, from the lowest.
    fn climb() -> impl Iterator<Item = f32> {
        (-100..=40).map(|step| step as f32 * 50.)
    }

    #[test]
    fn below_the_fade_and_without_a_vault_the_sky_the_clouds_and_the_stars_are_as_before() {
        let below = climb().filter(|y| *y <= VAULT.fade_bottom as f32);
        for (vault, y) in below
            .map(|y| (Some(VAULT), y))
            .chain(climb().map(|y| (None, y)))
        {
            let rise = rise_at(vault, y);
            assert_eq!(rise, 0., "{vault:?} {y}");
            assert_eq!(sky_lift(rise), 0.);
            assert_eq!(sky_dip(rise), 0.);
            assert_eq!(
                vault_sky(Color::srgb(0.4, 0.6, 0.7), rise),
                Color::srgb(0.4, 0.6, 0.7)
            );
            assert_eq!(cloud_presence(rise), 1.);
            assert_eq!(haze_presence(rise), 1.);
            assert_eq!(ambient_gain(rise), 1.);
            assert_eq!(above_the_weather(rise), 0.);
            assert_eq!(horizon_dip(rise), 0.);
            for night in [0., 0.3, 1.] {
                assert_eq!(star_visibility(night, rise), night);
            }
        }
    }

    #[test]
    fn up_in_the_void_the_sky_is_black_the_stars_shine_by_day_and_the_clouds_are_gone() {
        let rise = rise_at(Some(VAULT), VAULT.void_bottom as f32 + 10.);
        assert_eq!(rise, 1.);
        assert_eq!(
            vault_sky(Color::srgb(0.4, 0.6, 0.7), rise).to_linear(),
            LinearRgba::BLACK
        );
        assert_eq!(star_visibility(0., rise), 1.);
        assert_eq!(cloud_presence(rise), 0.);
        assert_eq!(above_the_weather(rise), 1.);
        // The black sky lights nothing: the ambient light makes up for it
        assert!(ambient_gain(rise) > 1.);
        // Bevy's sky holds this much air: lifted past it, its sky is black
        let earth = Atmosphere::earth(Handle::default());
        assert!(sky_lift(rise) >= earth.outer_radius - earth.inner_radius);
    }

    #[test]
    fn the_stars_never_dim_and_the_sky_never_brightens_as_one_climbs() {
        for night in [0., 0.25, 1.] {
            let mut last = (0., 0., f32::MAX, 0.);
            for y in climb() {
                let rise = rise_at(Some(VAULT), y);
                let sky = vault_sky(Color::srgb(0.4, 0.6, 0.7), rise).to_linear();
                let now = (
                    star_visibility(night, rise),
                    sky_lift(rise),
                    sky.red + sky.green + sky.blue,
                    horizon_dip(rise),
                );
                assert!(now.0 >= last.0, "stars at {y}: {now:?} after {last:?}");
                assert!(now.1 >= last.1, "lift at {y}: {now:?} after {last:?}");
                assert!(now.2 <= last.2, "sky at {y}: {now:?} after {last:?}");
                assert!(now.3 >= last.3, "horizon at {y}: {now:?} after {last:?}");
                last = now;
            }
        }
    }

    /// An app with the rise found for a camera at `y`, in a world of `vault`, under `weather`.
    fn app_at(vault: Option<Vault>, y: f32, weather: WeatherKind) -> App {
        let mut app = App::new();
        let mut map = ClientWorldMap::default();
        map.blocks.set_vault(vault);
        app.insert_resource(map)
            .insert_resource(ClientWeather::settled(weather))
            .init_resource::<VaultRise>();
        app.world_mut().spawn((
            Camera3d::default(),
            GlobalTransform::from_translation(Vec3::new(10., y, -4.)),
        ));
        app.world_mut().run_system_once(vault_rise_system).unwrap();
        app
    }

    #[test]
    fn no_rain_nor_snow_falls_above_the_clouds_of_the_vault() {
        for weather in [WeatherKind::Rain, WeatherKind::Thunder] {
            let falling = ClientWeather::settled(weather).precipitation();
            assert!(falling > 0.);
            // on the ground and up to the fade, with or without a vault, as before
            for (vault, y) in [
                (Some(VAULT), 70.),
                (Some(VAULT), VAULT.fade_bottom as f32),
                (None, 70.),
                (None, 3000.),
            ] {
                let app = app_at(vault, y, weather);
                let shown = app.world().resource::<ClientWeather>();
                assert_eq!(shown.precipitation(), falling, "{vault:?} {y}");
            }
            // above the clouds of the vault, none, and no overcast either
            for y in [VAULT.fade_bottom as f32 + 80., 1000., 5000.] {
                let app = app_at(Some(VAULT), y, weather);
                let shown = app.world().resource::<ClientWeather>();
                assert_eq!(shown.precipitation(), 0., "{y}");
                assert_eq!(crate::world::overcast::Overcast::of(shown).level, 0., "{y}");
            }
        }
    }

    #[test]
    fn the_physical_sky_stands_where_bevy_puts_it_below_the_fade_and_sinks_above() {
        let mut app = App::new();
        app.init_resource::<VaultRise>();
        let atmosphere = app
            .world_mut()
            .spawn(Atmosphere::earth(Handle::default()))
            .id();
        let placed = *app.world().get::<GlobalTransform>(atmosphere).unwrap();
        app.world_mut().run_system_once(lift_the_sky).unwrap();
        assert_eq!(
            *app.world().get::<GlobalTransform>(atmosphere).unwrap(),
            placed,
            "below the fade, Bevy's own place"
        );
        app.insert_resource(VaultRise(0.5));
        app.world_mut().run_system_once(lift_the_sky).unwrap();
        let lifted = app.world().get::<GlobalTransform>(atmosphere).unwrap();
        assert!(lifted.translation().y < placed.translation().y);
        assert_eq!(lifted.translation().xz(), placed.translation().xz());
    }
}
