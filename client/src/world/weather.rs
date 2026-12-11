//! The weather as the client shows it: the kind the server tells, and the rain and thunder
//! levels that ease towards it, which the effects of the weather read.

use bevy::prelude::*;
use shared::world::WeatherKind;

use crate::world::celestial::smoothstep;

/// Seconds for a level to go all the way from 0 to 1, or back.
const TRANSITION_SECS: f32 = 20.0;

/// Seconds of a full rain to soak the world, and of no rain to dry it.
const SOAK_SECS: f32 = 40.0;
const DRY_SECS: f32 = 120.0;

/// The weather of the world the player is in. Left clear outside of a world.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct ClientWeather {
    /// The weather the server last told.
    pub kind: WeatherKind,
    /// How much it rains, from 0 to 1: towards 1 in rain and in a thunderstorm.
    pub rain: f32,
    /// How stormy it is, from 0 to 1: towards 1 in a thunderstorm only.
    pub thunder: f32,
    /// How wet the world open to the rain is, from 0, dry, to 1, soaked: it rises while drops
    /// fall, the faster the more fall, and falls while none do.
    pub wetness: f32,
    /// How far under a veil the player's camera is (`UnderVeil`), from 0 to 1: none of the
    /// weather comes through its clouds, so as much of it is kept out of what is seen and heard
    /// (`precipitation`, `open`); `rain`, `thunder` and `wetness` stay the sky's over it.
    pub under_veil: f32,
    /// How much a disaster's own storm covers the camera, from 0 to 1 (`world::disasters`): the
    /// rain and the thunder of a tornado's supercell, whatever the world's weather.
    pub local: f32,
    /// How much the ash of an eruption darkens the sky over the camera, from 0 to 1: a dark
    /// overcast without rain (`Overcast::of`).
    pub local_ash: f32,
    /// How far above the weather of the vault the player's camera is (`VaultRise`), from 0 to 1:
    /// none of it reaches the camera up there, as under a veil.
    pub above_clouds: f32,
    /// What `rain` and `thunder` follow, on a smoothstep: they move linearly, at
    /// 1 / `TRANSITION_SECS` a second, so that a change turned back midway does not jump.
    rain_ramp: f32,
    thunder_ramp: f32,
}

impl ClientWeather {
    /// `kind`, its levels reached already: the weather a player joins in.
    pub fn settled(kind: WeatherKind) -> Self {
        let (rain_ramp, thunder_ramp) = targets(kind);
        let mut weather = Self {
            kind,
            rain_ramp,
            thunder_ramp,
            wetness: rain_ramp,
            ..default()
        };
        weather.advance(0.0);
        weather
    }

    /// `kind`, its levels the smoothstep of `ramp` of the way from clear: a weather caught as it
    /// rolls in, for the pictures.
    #[cfg(test)]
    pub fn part_way(kind: WeatherKind, ramp: f32) -> Self {
        let (rain, thunder) = targets(kind);
        let mut weather = Self {
            kind,
            rain_ramp: rain * ramp,
            thunder_ramp: thunder * ramp,
            ..default()
        };
        weather.advance(0.0);
        weather
    }

    /// How much rain or snow falls where the camera is, from 0 to 1: `smoothstep(0.25, 1,
    /// rain)`, so that the drops follow the sky, and start with a few; none under a veil nor
    /// above the clouds of the vault.
    pub fn precipitation(&self) -> f32 {
        self.falling() * self.open()
    }

    /// How much of the weather reaches the player's camera, from 0 under a veil or above the
    /// clouds of the vault to 1 out of every veil and under them (`under_veil`,
    /// `above_clouds`).
    pub fn open(&self) -> f32 {
        (1.0 - self.under_veil.clamp(0.0, 1.0)) * (1.0 - self.above_clouds.clamp(0.0, 1.0))
    }

    /// How much rain or snow falls from the sky, wherever the camera is.
    fn falling(&self) -> f32 {
        smoothstep(0.25, 1.0, self.rain)
    }

    /// Moves the levels `secs` seconds further towards those of `kind`.
    pub fn advance(&mut self, secs: f32) {
        let step = secs / TRANSITION_SECS;
        let (rain, thunder) = targets(self.kind);
        self.rain_ramp = approach(self.rain_ramp, rain, step);
        self.thunder_ramp = approach(self.thunder_ramp, thunder, step);
        let falling = self.falling();
        self.wetness = if falling > 0.0 {
            (self.wetness + secs * falling / SOAK_SECS).min(1.0)
        } else {
            (self.wetness - secs / DRY_SECS).max(0.0)
        };
        self.rain = smoothstep(0.0, 1.0, self.rain_ramp).max(self.local);
        self.thunder = smoothstep(0.0, 1.0, self.thunder_ramp).max(self.local);
    }
}

/// The rain and thunder levels of `kind` once reached.
fn targets(kind: WeatherKind) -> (f32, f32) {
    match kind {
        WeatherKind::Clear => (0.0, 0.0),
        WeatherKind::Rain => (1.0, 0.0),
        WeatherKind::Thunder => (1.0, 1.0),
    }
}

/// `from` moved by `step` towards `to`, without passing it.
fn approach(from: f32, to: f32, step: f32) -> f32 {
    if from < to {
        (from + step).min(to)
    } else {
        (from - step).max(to)
    }
}

pub fn ease_weather_system(time: Res<Time>, mut weather: ResMut<ClientWeather>) {
    weather.advance(time.delta_secs());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `weather` after `secs` seconds, in steps of a frame at 60 FPS.
    fn after(mut weather: ClientWeather, secs: f32) -> ClientWeather {
        let frames = (secs * 60.0).round() as usize;
        for _ in 0..frames {
            weather.advance(1.0 / 60.0);
        }
        weather
    }

    fn levels(weather: &ClientWeather) -> (f32, f32) {
        (weather.rain, weather.thunder)
    }

    #[test]
    fn nothing_of_the_weather_comes_under_a_veil() {
        let mut storm = ClientWeather::settled(WeatherKind::Thunder);
        assert_eq!(storm.precipitation(), 1.0);
        storm.under_veil = 1.0;
        assert_eq!(storm.precipitation(), 0.0);
        assert_eq!(storm.open(), 0.0);
        let overcast = crate::world::overcast::Overcast::of(&storm);
        assert_eq!((overcast.level, overcast.storm), (0.0, 0.0));
        // the sky over the veil still rains, and soaks what is open to it
        let soaked = after(
            ClientWeather {
                under_veil: 1.0,
                ..ClientWeather::settled(WeatherKind::Rain)
            },
            10.0,
        );
        assert!(soaked.rain == 1.0 && soaked.wetness > 0.0);
        // half-way down through it, half of it
        storm.under_veil = 0.5;
        assert_eq!(storm.precipitation(), 0.5);
    }

    #[test]
    fn a_settled_weather_has_its_levels_at_once() {
        assert_eq!(
            levels(&ClientWeather::settled(WeatherKind::Clear)),
            (0.0, 0.0)
        );
        assert_eq!(
            levels(&ClientWeather::settled(WeatherKind::Rain)),
            (1.0, 0.0)
        );
        assert_eq!(
            levels(&ClientWeather::settled(WeatherKind::Thunder)),
            (1.0, 1.0)
        );
        assert_eq!(
            ClientWeather::default(),
            ClientWeather::settled(WeatherKind::Clear)
        );
    }

    #[test]
    fn rain_rolls_in_over_20_seconds_starting_gently() {
        let weather = ClientWeather {
            kind: WeatherKind::Rain,
            ..default()
        };
        let early = after(weather.clone(), 1.0);
        assert!(early.rain > 0.0 && early.rain < 0.02, "{}", early.rain);
        let half = after(weather.clone(), 10.0);
        assert!((half.rain - 0.5).abs() < 0.01, "{}", half.rain);
        let almost = after(weather.clone(), 19.0);
        assert!(almost.rain > 0.98 && almost.rain < 1.0, "{}", almost.rain);
        let done = after(weather, 20.5);
        assert_eq!(levels(&done), (1.0, 0.0));
    }

    #[test]
    fn a_thunderstorm_brings_rain_and_thunder_and_clear_weather_takes_both_away() {
        let weather = ClientWeather {
            kind: WeatherKind::Thunder,
            ..default()
        };
        let mut weather = after(weather, 21.0);
        assert_eq!(levels(&weather), (1.0, 1.0));

        // rain without thunder: the thunder goes, the rain stays
        weather.kind = WeatherKind::Rain;
        let mut weather = after(weather, 21.0);
        assert_eq!(levels(&weather), (1.0, 0.0));

        weather.kind = WeatherKind::Clear;
        assert_eq!(levels(&after(weather, 21.0)), (0.0, 0.0));
    }

    #[test]
    fn the_drops_follow_the_rain_once_it_is_a_quarter_in() {
        let at = |rain| {
            let mut weather = ClientWeather::settled(WeatherKind::Rain);
            weather.rain = rain;
            weather.precipitation()
        };
        assert_eq!(at(0.0), 0.0);
        assert_eq!(at(0.25), 0.0);
        assert!(at(0.3) > 0.0 && at(0.3) < 0.02, "{}", at(0.3));
        assert!((at(0.625) - 0.5).abs() < 1e-5);
        assert_eq!(at(1.0), 1.0);
    }

    #[test]
    fn a_full_rain_soaks_the_ground_in_40_seconds_and_it_dries_in_2_minutes() {
        let mut weather = ClientWeather::settled(WeatherKind::Rain);
        weather.wetness = 0.;
        let soaking = after(weather.clone(), 20.);
        assert!((soaking.wetness - 0.5).abs() < 0.01, "{}", soaking.wetness);
        let soaked = after(weather, 40.5);
        assert_eq!(soaked.wetness, 1.);

        // once the rain has gone, two minutes to dry
        let mut weather = ClientWeather::settled(WeatherKind::Clear);
        weather.wetness = 1.;
        let drying = after(weather.clone(), 60.);
        assert!((drying.wetness - 0.5).abs() < 0.01, "{}", drying.wetness);
        assert_eq!(after(weather, 120.5).wetness, 0.);
    }

    #[test]
    fn a_light_rain_soaks_the_ground_slower_and_the_ground_dries_once_nothing_falls() {
        let mut weather = ClientWeather::settled(WeatherKind::Rain);
        weather.wetness = 0.;
        let mut light = weather.clone();
        light.rain = 0.625;
        light.advance(1.);
        // `advance` moves `rain` too: it is at 1 here, so compare one second of each
        weather.advance(1.);
        assert!(
            light.wetness > 0. && light.wetness < weather.wetness,
            "{} {}",
            light.wetness,
            weather.wetness
        );

        // the rain going: the ground soaks while drops fall, then dries
        let mut weather = ClientWeather::settled(WeatherKind::Rain);
        weather.wetness = 0.9;
        weather.kind = WeatherKind::Clear;
        let mut peak = weather.wetness;
        for _ in 0..(40 * 60) {
            weather.advance(1. / 60.);
            peak = peak.max(weather.wetness);
        }
        assert!(
            peak > 0.9 && weather.wetness < peak,
            "{peak} {}",
            weather.wetness
        );
    }

    #[test]
    fn a_player_joining_in_rain_finds_the_world_soaked() {
        assert_eq!(ClientWeather::settled(WeatherKind::Clear).wetness, 0.);
        assert_eq!(ClientWeather::settled(WeatherKind::Rain).wetness, 1.);
        assert_eq!(ClientWeather::settled(WeatherKind::Thunder).wetness, 1.);
        // a rain rolling in for the pictures has not soaked anything yet
        assert_eq!(ClientWeather::part_way(WeatherKind::Rain, 0.5).wetness, 0.);
    }

    #[test]
    fn a_change_turned_back_midway_goes_back_without_a_jump() {
        let weather = ClientWeather {
            kind: WeatherKind::Rain,
            ..default()
        };
        let mut weather = after(weather, 8.0);
        let before = weather.rain;
        weather.kind = WeatherKind::Clear;
        weather.advance(1.0 / 60.0);
        assert!(weather.rain < before && before - weather.rain < 0.01);
        assert_eq!(after(weather, 8.0).rain, 0.0);
    }
}
