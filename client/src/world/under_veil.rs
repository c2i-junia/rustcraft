//! Under a veil (`SkyWell::veil`), the sky is its clouds: the light there is the clouds' light
//! of a clear noon, whatever the hour and the weather over them, and no rain, snow nor lightning
//! comes through. The light of the sky, of the sun and of the weather follows the camera: it
//! eases from the world's to the clouds' as the camera goes down through the veil (`UnderVeil`),
//! which hides all that is over it from all that is under it.

use bevy::prelude::*;
use shared::world::{SkyWell, SKY_WELL_STEP};
use shared::{DAY_DURATION_IN_TICKS, NOON_IN_DAY};

use crate::portal::PortalCamera;
use crate::world::celestial::smoothstep;
use crate::world::clouds::veil::sea_amount;
use crate::world::lightning::Lightning;
use crate::world::weather::ClientWeather;
use crate::world::WorldSkyWells;

/// How far under a veil the camera is, from 0, over its top or out of its sea, to 1, under its
/// bottom: how much of the clouds' noon the sky is drawn at (`sky_tick`), and how much of the
/// weather is kept out (`ClientWeather::under_veil`, `Lightning::under_veil`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct UnderVeil(pub f32);

/// The tick of the world clock the sky is drawn at, at the world clock `tick`, `under` (an
/// `UnderVeil`) under a veil: the world's tick over the veils, the nearest noon under one,
/// and between them a tick moved toward that noon the shorter way, by as much as the camera is
/// under it.
pub fn sky_tick(tick: u64, under: Option<&UnderVeil>) -> u64 {
    let under = under.map_or(0., |under| under.0.clamp(0., 1.));
    if under <= 0. {
        return tick;
    }
    let day = DAY_DURATION_IN_TICKS as i64;
    let in_day = (tick % DAY_DURATION_IN_TICKS) as i64;
    let to_noon = (NOON_IN_DAY as i64 - in_day + day / 2).rem_euclid(day) - day / 2;
    (tick as i64 + (to_noon as f64 * f64::from(under)).round() as i64).max(0) as u64
}

/// How far under the veils of `wells` the point `eye` is (`UnderVeil`): over the sea of a veil,
/// 0 at its top down to 1 at its bottom; 0 out of every sea.
pub fn under_the_veils(wells: &[SkyWell], eye: Vec3) -> f32 {
    let column = eye.xz().floor().as_ivec2();
    wells
        .iter()
        .filter_map(|well| {
            let veil = well.veil?;
            let cell = (column - well.min).div_euclid(IVec2::splat(SKY_WELL_STEP));
            let sea = sea_amount(well, &veil, cell);
            let (top, bottom) = (f32::from(veil.top), f32::from(veil.bottom));
            Some(sea * smoothstep(top, bottom, eye.y))
        })
        .fold(0., f32::max)
}

/// Finds how far under a veil the player's camera is, and keeps the weather out as much.
pub(crate) fn under_veil_system(
    wells: Option<Res<WorldSkyWells>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut under: ResMut<UnderVeil>,
    weather: Option<ResMut<ClientWeather>>,
    lightning: Option<ResMut<Lightning>>,
) {
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let amount = match (wells, eye) {
        (Some(wells), Some(eye)) => under_the_veils(&wells.0, eye),
        _ => 0.,
    };
    under.set_if_neq(UnderVeil(amount));
    if let Some(mut weather) = weather {
        if weather.under_veil != amount {
            weather.under_veil = amount;
        }
    }
    if let Some(mut lightning) = lightning {
        if lightning.under_veil != amount {
            lightning.under_veil = amount;
        }
    }
}

/// Keeps `UnderVeil` up to date while in a world, before the frame's systems read it.
pub fn under_veil_plugin(app: &mut App) {
    use crate::state::GameState;
    app.init_resource::<UnderVeil>()
        .add_systems(
            PreUpdate,
            under_veil_system
                .run_if(in_state(GameState::Game).or_else(in_state(GameState::PreGameLoading)))
                .run_if(crate::features::feature_enabled(
                    shared::features::ids::ABYSS,
                )),
        )
        .add_systems(OnExit(GameState::Game), |mut under: ResMut<UnderVeil>| {
            *under = UnderVeil::default();
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::Veil;
    use shared::MIDNIGHT_IN_DAY;

    const VEIL: Veil = Veil {
        top: -30,
        bottom: -90,
        flock: 0,
    };

    /// A well of 20 by 20 cells from (0, 0), all lowered to -200 under `VEIL` but the column of
    /// cells from x 19, at 80.
    fn well() -> SkyWell {
        let size = IVec2::new(20, 20);
        let surfaces = (0..size.x)
            .flat_map(|x| (0..size.y).map(move |_| if x == 19 { 80 } else { -200 }))
            .collect();
        SkyWell {
            zones: Vec::new(),
            min: IVec2::ZERO,
            size,
            surfaces,
            veil: Some(VEIL),
        }
    }

    #[test]
    fn the_sky_under_a_veil_is_at_noon_whatever_the_hour() {
        let day = 7 * DAY_DURATION_IN_TICKS;
        let under = UnderVeil(1.);
        for in_day in [
            0,
            MIDNIGHT_IN_DAY,
            NOON_IN_DAY - 5,
            NOON_IN_DAY + 900,
            23_999,
        ] {
            let tick = sky_tick(day + in_day, Some(&under));
            assert_eq!(tick % DAY_DURATION_IN_TICKS, NOON_IN_DAY, "{in_day}");
            assert!(
                tick.abs_diff(day + in_day) <= DAY_DURATION_IN_TICKS / 2,
                "{in_day}"
            );
        }
        // over the veils, and without them, the world's clock
        let tick = day + MIDNIGHT_IN_DAY;
        assert_eq!(sky_tick(tick, Some(&UnderVeil(0.))), tick);
        assert_eq!(sky_tick(tick, None), tick);
    }

    #[test]
    fn the_sky_goes_to_noon_the_shorter_way_as_the_camera_goes_down() {
        let day = 3 * DAY_DURATION_IN_TICKS;
        // an hour (1000 ticks) after noon: half-way down, half an hour after it
        let hour = DAY_DURATION_IN_TICKS / 24;
        let after = day + NOON_IN_DAY + hour;
        assert_eq!(sky_tick(after, Some(&UnderVeil(0.5))), after - hour / 2);
        // an hour before noon, toward it
        let before = day + NOON_IN_DAY - hour;
        assert_eq!(sky_tick(before, Some(&UnderVeil(0.5))), before + hour / 2);
        // at midnight half-way down, the morning or the evening, a quarter day off noon
        let midnight = day + MIDNIGHT_IN_DAY;
        let half = sky_tick(midnight, Some(&UnderVeil(0.5)));
        let off = (half % DAY_DURATION_IN_TICKS).abs_diff(NOON_IN_DAY);
        assert_eq!(
            off.min(DAY_DURATION_IN_TICKS - off),
            DAY_DURATION_IN_TICKS / 4
        );
    }

    #[test]
    fn the_camera_is_under_a_veil_from_its_top_down_over_its_sea_only() {
        let wells = [well()];
        let at = |y: f32| under_the_veils(&wells, Vec3::new(40., y, 40.));
        assert_eq!(at(10.), 0.);
        assert_eq!(at(-30.), 0.);
        assert!(at(-60.) > 0.4 && at(-60.) < 0.6, "{}", at(-60.));
        assert_eq!(at(-90.), 1.);
        assert_eq!(at(-180.), 1.);
        // out of the well, in a cave as deep, the sky is the world's
        assert_eq!(under_the_veils(&wells, Vec3::new(-400., -180., 40.)), 0.);
        // a well without a veil keeps it too
        let bare = [SkyWell {
            veil: None,
            ..well()
        }];
        assert_eq!(under_the_veils(&bare, Vec3::new(40., -180., 40.)), 0.);
    }
}
