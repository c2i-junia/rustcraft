//! The look of the Voûte and the Void (`docs/rfcs/space-rising.md`, section 3): as the camera
//! climbs through the vault of the world (`ChunkMap::vault`), the sky turns black, the stars
//! show by day, the clouds fade below, no rain nor snow falls, and the ground far under is
//! painted as a globe (`globe`). All of it follows one number, how far up the vault the camera
//! is (`VaultRise`): 0 up to `fade_bottom`, where the client draws exactly what it drew before
//! the vault, and without a vault; 1 from `void_bottom` up.

use bevy::light::Atmosphere;
use bevy::prelude::*;
use shared::world::solar::{Frame, Solar};
use shared::world::terrain::SEA_LEVEL;
use shared::world::Vault;

use crate::portal::PortalCamera;
use crate::state::{GameSet, GameState};
use crate::world::celestial::smoothstep;
use crate::world::lightning::Lightning;
use crate::world::solar::{Sight, SolarSight};
use crate::world::weather::ClientWeather;
use crate::world::ClientWorldMap;

pub mod far_bodies;
pub mod globe;
pub mod solar;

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

/// The radius of the planet of the physical sky as Bevy makes it (`Atmosphere::earth`), in
/// metres, and how thick its air is.
pub const EARTH: f32 = 6_360_000.;
const AIR: f32 = 100_000.;

/// How far under the camera's horizontal the ground of a planet of radius `planet` starts, as a
/// sine, seen from `lift` metres above it.
pub fn planet_dip(planet: f32, lift: f32) -> f32 {
    let ratio = planet / (planet + lift.max(0.));
    (1. - ratio * ratio).max(0.).sqrt()
}

/// How the physical sky is drawn for a camera of the world (`VaultSky`): as from `lift` metres
/// up its air (`sky_lift`), over a planet of radius `planet` around `centre` in the map, whose
/// ground starts `dip` under the camera's horizontal, as a sine (past 1, nowhere). Below the
/// fade, Bevy's own: `EARTH`, lifted by nothing.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct VaultSky {
    pub lift: f32,
    pub planet: f32,
    pub dip: f32,
    pub centre: Vec3,
    /// How thick its air is.
    pub air: f32,
}

impl Default for VaultSky {
    fn default() -> Self {
        Self {
            lift: 0.,
            planet: EARTH,
            dip: 0.,
            centre: Vec3::NEG_Y * EARTH,
            air: AIR,
        }
    }
}

impl VaultSky {
    /// The sky of a camera `height` blocks above the sea, `rise` up the vault, whose ground is
    /// bent by `curvature`. The globe (`globe::edge_dip`) bends away much faster than Bevy's planet of 6 360 km, whose air
    /// glow would then hang far above the globe's limb with black space between them: the
    /// planet of the sky is made as small as it takes for its horizon to lie as deep as the
    /// globe's limb, so that the blue of the air sits on it, while the lift keeps how dark the
    /// sky above is.
    pub fn at(rise: f32, height: f32, curvature: f32) -> Self {
        let limb = globe::edge_dip(height, curvature);
        Self::down_to(sky_lift(rise), limb * globe::presence(rise))
    }

    /// The sky lifted by `lift`, its horizon `wanted` under the camera's horizontal, as a sine.
    fn down_to(lift: f32, wanted: f32) -> Self {
        let earth = planet_dip(EARTH, lift);
        if lift <= 0. || wanted <= earth {
            return Self::over(EARTH, lift, earth);
        }
        // cos θ = planet / (planet + lift), without the loss of 1 - cos θ for small angles
        let cos = (1. - wanted * wanted).max(0.).sqrt();
        let planet = (lift * cos * (1. + cos) / (wanted * wanted)).min(EARTH);
        Self::over(planet, lift, planet_dip(planet, lift))
    }

    /// As Bevy puts it, the planet under y 0, lowered by the lift.
    fn over(planet: f32, lift: f32, dip: f32) -> Self {
        Self {
            lift,
            planet,
            dip,
            centre: Vec3::NEG_Y * (planet + lift),
            air: AIR,
        }
    }

    /// The sky of `sight`, in a solar system. Up the vault, its air thins down to nothing, the
    /// blue of it ever closer to the limb, as the halo of the ball of the Earth takes over
    /// (`solar::ball`); from then on the planet of the sky stays hidden behind the Earth wherever
    /// it is seen, and the sky is black all around.
    fn of(sight: &Sight, rise: f32) -> Self {
        let height = sight.eye.y - SEA_LEVEL as f32;
        if sight.frame != Frame::Earth {
            let to = sight.earth() - sight.eye;
            let seen = (sight.solar.earth / to.length()).min(1.).asin() - BEHIND_THE_LIMB;
            let away = EARTH / seen.max(1e-3).sin();
            return Self {
                lift: away - EARTH,
                planet: EARTH,
                dip: NO_GROUND,
                centre: sight.eye + to.normalize_or(Vec3::NEG_Y) * away,
                air: AIR * THINNEST,
            };
        }
        let curvature = curvature_in(&sight.solar, sight.eye.y);
        let shown = globe::presence_on_the_ball(rise);
        // up at once by a few kilometres: the horizon of the sky lies under a camera close to a
        // planet only if it is tiny
        let lift = sky_lift(rise).hypot(LIFTED_OVER_THE_BALL * shown);
        let sky = Self::down_to(lift, globe::edge_dip(height, curvature) * shown);
        // the skirt under the horizon would cover the glow over the limb
        let under = UNDER_THE_LIMB * globe::limb_shown(height, curvature) * shown;
        Self {
            air: AIR * THINNEST.powf(smoothstep(0.15, 1., rise)),
            dip: sky.dip + under + NO_GROUND * smoothstep(0.8, 1., rise),
            ..sky
        }
    }
}

/// How far behind the limb of the Earth that of the planet of the sky is hidden, in radians.
const BEHIND_THE_LIMB: f32 = 0.02;
/// The `VaultSky::dip` of a camera with no ground under it, and how much more it is than the
/// horizon's where the limb of the globe hides what is under it.
const NO_GROUND: f32 = 1.2;
const UNDER_THE_LIMB: f32 = 0.16;
/// How far up its air the sky is drawn from at least where the limb of the globe shows, in
/// metres.
const LIFTED_OVER_THE_BALL: f32 = 3_000.;
/// How thick the air of the sky is at its thinnest, against the Earth's.
const THINNEST: f32 = 0.002;

/// 1 / the radius the ground is bent onto at the height `y` of the world of `solar`: flat up to
/// its sky, the ball of the Earth from well under its ceiling.
pub fn curvature_in(solar: &Solar, y: f32) -> f32 {
    let (low, high) = (solar.sky as f32, solar.ceiling as f32);
    let climbed = ((y - low) / (0.6 * (high - low))).clamp(0., 1.);
    // soon enough for the limb to come nearer than where the globe ends
    smoothstep(0., 1., climbed.powf(0.6)) / solar.earth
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

/// Finds how far up the vault the camera of the world is, and how the sky is drawn from there,
/// and keeps the weather and the flashes of lightning off it as much.
fn vault_rise_system(
    world_map: Option<Res<ClientWorldMap>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    (mut rise, mut sky): (ResMut<VaultRise>, ResMut<VaultSky>),
    weather: Option<ResMut<ClientWeather>>,
    lightning: Option<ResMut<Lightning>>,
) {
    let vault = world_map.and_then(|map| map.blocks.vault());
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let now = eye.map_or(0., |eye| rise_at(vault, eye.y));
    rise.set_if_neq(VaultRise(now));
    let height = eye.map_or(0., |eye| eye.y - SEA_LEVEL as f32);
    sky.set_if_neq(VaultSky::at(now, height, globe::curvature(now)));
    let above = above_the_weather(now);
    if let Some(mut weather) = weather {
        if weather.above_clouds != above {
            weather.above_clouds = above;
        }
    }
    if let Some(mut lightning) = lightning {
        if lightning.above_clouds != above {
            lightning.above_clouds = above;
        }
    }
}

/// In a solar system, finds how the physical sky is drawn from where the camera was just put:
/// over a crossing, the Earth is not where it was a frame before.
fn solar_vault_sky(
    sight: Option<Res<SolarSight>>,
    rise: Res<VaultRise>,
    mut sky: ResMut<VaultSky>,
) {
    if let Some(sight) = sight.as_ref().and_then(|sight| sight.0.as_ref()) {
        sky.set_if_neq(VaultSky::of(sight, rise.0));
    }
}

/// Draws the physical sky as from higher in its air as the camera climbs the vault
/// (`VaultSky`): the planet of the atmosphere sinks under the world, and shrinks for its
/// horizon to lie on the globe's limb. Up to the fade, it stands where Bevy puts it, its ground
/// at y 0.
fn lift_the_sky(
    sky: Res<VaultSky>,
    mut atmospheres: Query<(&mut Atmosphere, &mut GlobalTransform)>,
) {
    for (mut atmosphere, mut at) in &mut atmospheres {
        let (inner, outer) = (sky.planet, sky.planet + sky.air);
        if (atmosphere.inner_radius, atmosphere.outer_radius) != (inner, outer) {
            atmosphere.inner_radius = inner;
            atmosphere.outer_radius = outer;
        }
        let wanted = GlobalTransform::from_translation(sky.centre);
        if *at != wanted {
            *at = wanted;
        }
    }
}

/// Keeps `VaultRise` up to date while in a world, before the frame's systems read it.
pub fn vault_look_plugin(app: &mut App) {
    app.init_resource::<VaultRise>()
        .init_resource::<VaultSky>()
        .add_systems(
            PreUpdate,
            vault_rise_system
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
        )
        .add_systems(
            Update,
            (solar_vault_sky, lift_the_sky)
                .chain()
                .after(GameSet::Camera),
        )
        .add_systems(
            OnExit(GameState::Game),
            |mut rise: ResMut<VaultRise>, mut sky: ResMut<VaultSky>| {
                *rise = VaultRise::default();
                *sky = VaultSky::default();
            },
        )
        .add_plugins((
            globe::globe_plugin,
            far_bodies::far_bodies_plugin,
            solar::solar_look_plugin,
        ));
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
            assert_eq!(
                VaultSky::at(rise, y, globe::curvature(rise)),
                VaultSky::default()
            );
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
            .init_resource::<VaultRise>()
            .init_resource::<VaultSky>();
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
        app.init_resource::<VaultSky>();
        let earth = Atmosphere::earth(Handle::default());
        let atmosphere = app.world_mut().spawn(earth.clone()).id();
        let placed = *app.world().get::<GlobalTransform>(atmosphere).unwrap();
        app.world_mut().run_system_once(lift_the_sky).unwrap();
        assert_eq!(
            *app.world().get::<GlobalTransform>(atmosphere).unwrap(),
            placed,
            "below the fade, Bevy's own place"
        );
        assert_eq!(
            app.world()
                .get::<Atmosphere>(atmosphere)
                .unwrap()
                .inner_radius,
            earth.inner_radius
        );
        let wanted = VaultSky::at(0.5, 900., globe::curvature(0.5));
        app.insert_resource(wanted);
        app.world_mut().run_system_once(lift_the_sky).unwrap();
        let lifted = *app.world().get::<GlobalTransform>(atmosphere).unwrap();
        assert_eq!(lifted.translation().xz(), placed.translation().xz());
        let sky = app.world().get::<Atmosphere>(atmosphere).unwrap();
        // the world's y 0 stands as high above the ground of its planet as the lift says
        let above = -lifted.translation().y - sky.inner_radius;
        assert!(
            above > 0. && (above - wanted.lift).abs() < 1.,
            "{above} {wanted:?}"
        );
        // the air keeps its thickness
        let thickness = |sky: &Atmosphere| sky.outer_radius - sky.inner_radius;
        assert!((thickness(sky) - thickness(&earth)).abs() < 1.);
    }

    #[test]
    fn up_the_vault_the_horizon_of_the_sky_lies_on_the_limb_of_the_globe() {
        let mut last = VaultSky::default();
        for y in (400..=6000).step_by(50) {
            let y = y as f32;
            let rise = rise_at(Some(VAULT), y);
            let height = y - SEA_LEVEL as f32;
            let bend = globe::curvature(rise);
            let sky = VaultSky::at(rise, height, bend);
            // never under the limb, where the globe would hide its glow
            let limb = globe::edge_dip(height, bend);
            assert!(sky.dip <= limb + 1e-3, "{y}: {sky:?} under the limb {limb}");
            // the horizon only sinks, the planet only shrinks, as one climbs
            assert!(sky.dip >= last.dip - 1e-4, "{y}: {sky:?} after {last:?}");
            assert!(sky.planet <= last.planet, "{y}: {sky:?} after {last:?}");
            assert!(sky.planet > 0. && sky.planet <= EARTH);
            last = sky;
        }
        // once the globe is drawn whole, the horizon of the sky is its limb
        for y in [1200., 1500., 3000.] {
            let rise = rise_at(Some(VAULT), y);
            let height = y - SEA_LEVEL as f32;
            let bend = globe::curvature(rise);
            let sky = VaultSky::at(rise, height, bend);
            let limb = globe::edge_dip(height, bend);
            assert!((sky.dip - limb).abs() < 1e-3, "{y}: {sky:?} {limb}");
            assert_eq!(sky.lift, sky_lift(rise), "the lift keeps the sky as dark");
        }
    }

    #[test]
    fn no_flash_of_lightning_lights_the_sky_above_the_clouds_of_the_vault() {
        use crate::world::lightning::{LiveStrike, Strike};
        let strike = Strike {
            at: IVec3::new(0, 70, 0),
            seed: 5,
        };
        let mut flashing = LiveStrike::new(strike, Vec3::new(0., 75., 0.), 128.);
        flashing.age = (0..300)
            .map(|step| step as f32 * 0.01)
            .find(|t| flashing.strokes.channel(*t) > 0.)
            .expect("a strike flashes");
        let flash = |y: f32| {
            let mut app = app_at(Some(VAULT), y, WeatherKind::Thunder);
            app.insert_resource(Lightning {
                strikes: vec![flashing.clone()],
                ..default()
            });
            app.world_mut().run_system_once(vault_rise_system).unwrap();
            app.world().resource::<Lightning>().flash()
        };
        assert!(flash(70.) > 0., "on the ground, as before");
        assert_eq!(flash(VAULT.fade_bottom as f32 + 80.), 0.);
        assert_eq!(flash(3000.), 0.);
    }
}
