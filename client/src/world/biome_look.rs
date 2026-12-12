//! The look v2 of the biomes (`shared::world::BiomeLook`): the tint of the water, of the fog
//! and of the sky, the thickness of the fog, the particles and the ambience.
//!
//! The tint of the water is drawn on each column: the water map beside the climate map
//! (`climate.rs`) holds the mean of the tints of the columns around each, as the colour maps
//! are blended, which `chunk.wgsl` reads on the faces of the water. The rest belongs to the
//! camera: the mean of the looks of the columns around it (`AirLook`), eased over time
//! (`BiomeAir`), which the fog (`underwater_fog_system`), the sky (`WeatherShading::sky_tint`,
//! the tint dome of `overcast.rs`), the particles (`precipitation/motes.rs`) and the ambience
//! (`play_biome_beds`) read.
//!
//! A tint adds up over columns as its linear colour times its strength, and its strength
//! (`tint_sum`): the mean of these is the mean colour of the tints, each weighing its strength,
//! and their mean strength, which a column without one lowers. Where the strength is 0 nothing
//! changes, exactly: a world whose biomes set none of these values, as the Classic one, draws as
//! before, with a water map of one texel and no work for the camera.

use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future};
use shared::world::{AmbientParticles, BiomeDef, BiomeLook, TerrainNoises, Tint};

use crate::frame_work::{self, Work};
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::vault_look::solar::sky::SolarSky;
use crate::world::WorldBiomes;

/// A tint as numbers that add up over columns: its colour in linear RGB times its strength, and
/// its strength in `w`; nothing for a column without one.
pub fn tint_sum(tint: Option<Tint>) -> Vec4 {
    let Some(tint) = tint else {
        return Vec4::ZERO;
    };
    let strength = tint.strength.clamp(0., 1.);
    let [r, g, b] = tint.colour;
    let linear = Color::srgb_u8(r, g, b).to_linear();
    Vec4::new(linear.red, linear.green, linear.blue, 1.) * strength
}

/// The colour, in linear RGB, and the strength of a mean of `tint_sum`s; `None` where it has no
/// strength.
pub fn tint_of(mean: Vec4) -> Option<(Vec3, f32)> {
    (mean.w > 0.).then(|| (mean.truncate() / mean.w, mean.w))
}

/// The texel of the water map for a mean of `tint_sum`s: its colour in sRGB and its strength;
/// all 0 where nothing tints the water.
pub fn water_texel(mean: Vec4) -> [u8; 4] {
    let Some((colour, strength)) = tint_of(mean) else {
        return [0; 4];
    };
    let [r, g, b, _] = Color::linear_rgb(colour.x, colour.y, colour.z)
        .to_srgba()
        .to_u8_array();
    let a = (strength.clamp(0., 1.) * 255.).round() as u8;
    if a == 0 {
        return [0; 4];
    }
    [r, g, b, a]
}

/// How far a tint of the sky or of the fog may brighten a channel: a deep blue keeps the
/// brightness of the sky without turning it into a glare.
const MAX_HUE_GAIN: f32 = 4.;

/// The factor a colour is multiplied by to take the hue of the tint `mean` (a mean of
/// `tint_sum`s) at its own brightness: exactly 1 without a tint.
fn hue_factor(mean: Vec4) -> Vec3 {
    let Some((colour, strength)) = tint_of(mean) else {
        return Vec3::ONE;
    };
    let luminance = colour.dot(Vec3::new(0.2126, 0.7152, 0.0722)).max(1e-4);
    let hue = (colour / luminance).min(Vec3::splat(MAX_HUE_GAIN));
    Vec3::ONE.lerp(hue, strength)
}

/// The look of the air of a place: the means of the looks of the columns around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirLook {
    /// Means of `tint_sum`s.
    pub water: Vec4,
    pub fog: Vec4,
    pub sky: Vec4,
    /// The mean of the factors of the thickness of the fog, 1 for a column without one.
    pub fog_density: f32,
}

impl Default for AirLook {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

/// Seconds for the look of the air to go most of the way to that of a new place.
const EASE_SECS: f32 = 1.5;

impl AirLook {
    /// The look of a place whose biomes set none of its values: the look of today.
    pub const NEUTRAL: AirLook = AirLook {
        water: Vec4::ZERO,
        fog: Vec4::ZERO,
        sky: Vec4::ZERO,
        fog_density: 1.,
    };

    /// The mean of the looks of the columns `looks`, each column once; neutral without any.
    pub fn mean<'a>(looks: impl IntoIterator<Item = &'a BiomeLook>) -> Self {
        let mut sum = AirLook {
            fog_density: 0.,
            ..Self::NEUTRAL
        };
        let mut count = 0.;
        for look in looks {
            sum.water += tint_sum(look.water);
            sum.fog += tint_sum(look.fog);
            sum.sky += tint_sum(look.sky);
            sum.fog_density += look
                .fog_density
                .filter(|d| d.is_finite() && *d > 0.)
                .unwrap_or(1.);
            count += 1.;
        }
        if count == 0. {
            return Self::NEUTRAL;
        }
        AirLook {
            water: sum.water / count,
            fog: sum.fog / count,
            sky: sum.sky / count,
            fog_density: sum.fog_density / count,
        }
    }

    /// Whether it changes nothing of the look of today.
    #[cfg(test)]
    pub fn is_neutral(&self) -> bool {
        *self == Self::NEUTRAL
    }

    /// The look `secs` seconds later on the way to `target`: there once near enough, so that
    /// the way back to a neutral look ends on it exactly.
    pub fn eased_toward(self, target: AirLook, secs: f32) -> Self {
        let t = 1. - (-secs / EASE_SECS).exp();
        let near = |a: Vec4, b: Vec4| a.distance(b) < 1e-3;
        let ease = |a: Vec4, b: Vec4| if near(a, b) { b } else { a.lerp(b, t) };
        let density = if (self.fog_density - target.fog_density).abs() < 1e-3 {
            target.fog_density
        } else {
            self.fog_density.lerp(target.fog_density, t)
        };
        AirLook {
            water: ease(self.water, target.water),
            fog: ease(self.fog, target.fog),
            sky: ease(self.sky, target.sky),
            fog_density: density,
        }
    }

    /// What the sky is multiplied by up high: its tint, at its brightness.
    pub fn sky_factor(&self) -> Vec3 {
        hue_factor(self.sky)
    }

    /// What the sky is multiplied by toward the horizon, where the fog meets it: the tint of
    /// the sky and that of the fog.
    pub fn haze_factor(&self) -> Vec3 {
        hue_factor(self.sky) * hue_factor(self.fog)
    }

    /// The colour behind the world without the physical sky, `sky` tinted as at the horizon,
    /// which the fog takes: `sky` itself without a tint.
    pub fn tinted_sky(&self, sky: Color) -> Color {
        if self.sky.w <= 0. && self.fog.w <= 0. {
            return sky;
        }
        let linear = sky.to_linear();
        let tinted = Vec3::new(linear.red, linear.green, linear.blue) * self.haze_factor();
        Color::linear_rgba(tinted.x, tinted.y, tinted.z, linear.alpha)
    }

    /// Where the fog of the air starts and ends, from where it does without the biomes: as
    /// much nearer as it is thicker, never past `end`.
    pub fn fog_range(&self, start: f32, end: f32) -> (f32, f32) {
        if self.fog_density == 1. {
            return (start, end);
        }
        let density = self.fog_density.max(1e-3);
        let thick_end = (end / density).min(end);
        ((start / density).min(thick_end), thick_end)
    }

    /// The colour of the fog under water, from `clear`, that of clear water: the hue of the
    /// tint of the water at its brightness.
    pub fn under_water(&self, clear: Color) -> Color {
        if self.water.w <= 0. {
            return clear;
        }
        let linear = clear.to_linear();
        let tinted = Vec3::new(linear.red, linear.green, linear.blue) * hue_factor(self.water);
        let tinted = tinted.min(Vec3::ONE);
        Color::linear_rgba(tinted.x, tinted.y, tinted.z, linear.alpha)
    }
}

/// The value most of `values` (one per column) have, the first met of them on a tie, and the
/// share of the columns that have it; none where no column has any.
fn most_common<'a, T: PartialEq + Clone + 'a>(
    values: impl IntoIterator<Item = Option<&'a T>>,
) -> Option<(T, f32)> {
    let mut counts: Vec<(T, u32)> = Vec::new();
    let mut total = 0;
    for value in values {
        total += 1;
        let Some(value) = value else {
            continue;
        };
        match counts.iter_mut().find(|(known, _)| known == value) {
            Some((_, count)) => *count += 1,
            None => counts.push((value.clone(), 1)),
        }
    }
    // the first met of the most common
    let (value, count) = counts.into_iter().rev().max_by_key(|(_, count)| *count)?;
    Some((value, count as f32 / total as f32))
}

/// The look of the biomes around a place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaceLook {
    pub air: AirLook,
    /// The particles most columns have, and their share of the columns.
    pub particles: Option<(AmbientParticles, f32)>,
    /// The ambience most columns have, and their share of the columns.
    pub ambience: Option<(String, f32)>,
}

impl PlaceLook {
    /// The look of the columns of `defs`, one biome per column.
    pub fn of<'a>(defs: impl IntoIterator<Item = &'a BiomeDef>) -> Self {
        let looks: Vec<&BiomeLook> = defs.into_iter().map(|def| &def.look).collect();
        let particles = looks.iter().map(|look| {
            let kind = &look.particles;
            (*kind != AmbientParticles::None).then_some(kind)
        });
        Self {
            air: AirLook::mean(looks.iter().copied()),
            particles: most_common(particles),
            ambience: most_common(looks.iter().map(|look| look.ambience.as_ref())),
        }
    }
}

/// How far around the camera the columns its look is the mean of reach, in columns: a square
/// of `2 * AIR_RADIUS + 1` on a side.
const AIR_RADIUS: i32 = 8;

/// How many columns the camera moves before the look around it is computed again.
const AIR_STEP: i32 = 2;

/// The look of the columns around `(x, z)`.
fn place_look(noises: &TerrainNoises, centre: IVec2) -> PlaceLook {
    let side = 2 * AIR_RADIUS + 1;
    let corner = centre - AIR_RADIUS;
    let shapes = noises.column_shapes((corner.x, corner.y), side, side);
    let biomes = noises.biomes();
    PlaceLook::of(shapes.iter().map(|shape| biomes.get(shape.biome)))
}

/// Whether a biome of `noises` sets a value of the look the camera reads.
fn sets_place_look(noises: &TerrainNoises) -> bool {
    noises.biomes().defs().iter().any(|def| {
        let look = &def.look;
        look.water.is_some()
            || look.fog.is_some()
            || look.fog_density.is_some()
            || look.sky.is_some()
            || look.particles != AmbientParticles::None
            || look.ambience.is_some()
    })
}

/// The look of the biomes around the player's camera: `shown` eases toward `target`, the look
/// of the place it was last computed for.
#[derive(Resource, Default)]
pub struct BiomeAir {
    /// The look of the air drawn now.
    pub shown: AirLook,
    pub target: PlaceLook,
    /// Whether the biomes of the world set a value of it: nothing is computed else.
    active: bool,
    /// The column the target was last asked for.
    asked: Option<IVec2>,
    task: Option<Work<PlaceLook>>,
}

impl BiomeAir {
    /// The look of the air of the biomes of `noises`, a new world.
    fn of(noises: &TerrainNoises) -> Self {
        Self {
            active: sets_place_look(noises),
            ..default()
        }
    }

    /// Whether the camera, now over `column`, is far enough from where the look was last asked
    /// for to ask again.
    fn moved(&self, column: IVec2) -> bool {
        self.asked.is_none_or(|asked| {
            let step = (column - asked).abs();
            step.x.max(step.y) >= AIR_STEP
        })
    }
}

/// Keeps `BiomeAir` up to date: computes the look of the columns around the camera, on the task
/// pool, as it moves, and eases the look shown toward it. Out of the air of the Earth, in the
/// open space or on another planet, no biome has any.
pub fn biome_air_system(
    biomes: Option<Res<WorldBiomes>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    time: Res<Time>,
    solar: Option<Res<SolarSky>>,
    mut air: ResMut<BiomeAir>,
) {
    let Some(biomes) = biomes else {
        return;
    };
    if biomes.is_changed() {
        *air = BiomeAir::of(&biomes.0);
    }
    if !air.active {
        return;
    }
    let out_of_the_air = solar.and_then(|s| s.0).is_some_and(|sky| sky.open > 0.5);
    if out_of_the_air {
        // asked for again on the way back
        (air.asked, air.task) = (None, None);
        if air.target != PlaceLook::default() {
            air.target = default();
        }
    }
    if let Some(task) = air.task.as_mut() {
        if let Some(look) = block_on(future::poll_once(task)) {
            air.target = look;
            air.task = None;
        }
    }
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    if let Some(eye) = eye.filter(|_| !out_of_the_air) {
        let column = eye.xz().floor().as_ivec2();
        if air.task.is_none() && air.moved(column) {
            let noises = Arc::clone(&biomes.0);
            air.asked = Some(column);
            air.task = Some(frame_work::spawn(
                async move { place_look(&noises, column) },
            ));
        }
    }
    let shown = air.shown.eased_toward(air.target.air, time.delta_secs());
    if shown != air.shown {
        air.shown = shown;
    }
}

/// The look of the air of the biomes around the camera, while in a world.
pub fn biome_look_plugin(app: &mut App) {
    app.init_resource::<BiomeAir>()
        .add_systems(
            PreUpdate,
            biome_air_system
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading))),
        )
        .add_systems(OnExit(GameState::Game), |mut air: ResMut<BiomeAir>| {
            *air = BiomeAir::default();
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{Biomes, WorldGenSettings};

    fn look(water: Option<Tint>) -> BiomeLook {
        BiomeLook {
            water,
            ..BiomeLook::new([0.5, 0.5], [0, 0, 0])
        }
    }

    #[test]
    fn looks_without_values_blend_into_the_look_of_today() {
        let biomes = Biomes::classic();
        let place = PlaceLook::of(biomes.defs());
        assert!(place.air.is_neutral());
        assert_eq!(place.particles, None);
        assert_eq!(place.ambience, None);
        let air = AirLook::NEUTRAL;
        let sky = Color::srgb_u8(117, 159, 183);
        assert_eq!(air.tinted_sky(sky), sky);
        assert_eq!(air.under_water(sky), sky);
        assert_eq!(air.fog_range(12., 340.), (12., 340.));
        assert_eq!(air.sky_factor(), Vec3::ONE);
        assert_eq!(air.haze_factor(), Vec3::ONE);
        assert_eq!(water_texel(air.water), [0; 4]);
    }

    #[test]
    fn across_a_border_a_tint_is_the_weighted_mean_of_the_columns() {
        let red = Some(Tint::new([255, 0, 0], 1.));
        let blue = Some(Tint::new([0, 0, 255], 0.5));
        // three red columns, one half-strength blue, and one untinted
        let looks = [look(red), look(red), look(red), look(blue), look(None)];
        let air = AirLook::mean(&looks);
        let (colour, strength) = tint_of(air.water).unwrap();
        // the strengths averaged over every column, the untinted one counting 0
        assert!((strength - 3.5 / 5.).abs() < 1e-6, "{strength}");
        // the colours weighed by their strength: red 3, blue 0.5
        assert!((colour.x - 3. / 3.5).abs() < 1e-6, "{colour}");
        assert!((colour.z - 0.5 / 3.5).abs() < 1e-6, "{colour}");
        assert_eq!(colour.y, 0.);
    }

    #[test]
    fn the_fog_thickens_by_the_mean_of_the_factors_of_the_columns() {
        let thick = BiomeLook {
            fog_density: Some(3.),
            ..look(None)
        };
        let air = AirLook::mean([&thick, &look(None)]);
        assert_eq!(air.fog_density, 2.);
        let (start, end) = air.fog_range(100., 300.);
        assert!(end < 300. && start < 100. && start <= end, "{start} {end}");
        // a thinner fog never ends past the edge of the chunks shown
        let thin = AirLook {
            fog_density: 0.5,
            ..AirLook::NEUTRAL
        };
        assert_eq!(thin.fog_range(100., 300.).1, 300.);
    }

    #[test]
    fn the_sky_takes_the_hue_of_its_tint_at_its_brightness() {
        let green = BiomeLook {
            sky: Some(Tint::new([60, 200, 60], 1.)),
            ..look(None)
        };
        let air = AirLook::mean([&green]);
        let grey = Color::linear_rgb(0.2, 0.2, 0.2);
        let tinted = air.tinted_sky(grey).to_linear();
        assert!(tinted.green > tinted.red && tinted.green > tinted.blue);
        // as bright, but for the rounding of the colour
        let luminance = |c: LinearRgba| 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue;
        assert!((luminance(tinted) - 0.2).abs() < 0.01, "{tinted:?}");
    }

    #[test]
    fn the_look_eases_to_the_new_place_and_ends_on_it() {
        let target = AirLook {
            fog: Vec4::new(0.5, 0.2, 0.1, 1.),
            ..AirLook::NEUTRAL
        };
        let mut shown = AirLook::NEUTRAL;
        shown = shown.eased_toward(target, 0.1);
        assert!(shown.fog.w > 0. && shown.fog.w < 1.);
        for _ in 0..600 {
            shown = shown.eased_toward(AirLook::NEUTRAL, 1. / 60.);
        }
        assert!(shown.is_neutral());
    }

    #[test]
    fn the_most_common_ambience_is_heard_by_its_share_of_the_columns() {
        let with = |sound: Option<&str>| BiomeLook {
            ambience: sound.map(String::from),
            ..look(None)
        };
        let looks = [
            with(Some("a")),
            with(Some("b")),
            with(Some("b")),
            with(None),
        ];
        let place = most_common(looks.iter().map(|look| look.ambience.as_ref()));
        assert_eq!(place, Some(("b".to_string(), 0.5)));
        assert_eq!(most_common([None::<&String>, None]), None);
    }

    #[test]
    fn a_world_of_the_classic_biomes_computes_nothing_for_the_camera() {
        let noises = TerrainNoises::with(42, &WorldGenSettings::legacy(), Biomes::classic());
        assert!(!sets_place_look(&noises));
    }

    #[test]
    fn no_biome_has_air_out_of_that_of_the_earth() {
        use crate::world::vault_look::solar::sky::Sky;
        let noises = TerrainNoises::with(42, &WorldGenSettings::legacy(), Biomes::classic());
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(WorldBiomes(Arc::new(noises)))
            .init_resource::<SolarSky>()
            .init_resource::<BiomeAir>()
            .add_systems(Update, biome_air_system);
        app.update();
        let birds = PlaceLook {
            ambience: Some(("birds".to_string(), 1.)),
            ..default()
        };
        let mut air = app.world_mut().resource_mut::<BiomeAir>();
        air.active = true;
        air.target = birds.clone();
        for (open, target) in [(0., birds), (1., PlaceLook::default())] {
            app.insert_resource(SolarSky(Some(Sky {
                turn: Quat::IDENTITY,
                sun: Vec3::Y,
                height: 1.,
                open,
                night: Vec3::Y,
                night_light: 1.,
                dust: 0.,
                up: Vec3::Y,
                ground: Vec4::ZERO,
            })));
            app.update();
            assert_eq!(app.world().resource::<BiomeAir>().target, target, "{open}");
        }
    }
}
