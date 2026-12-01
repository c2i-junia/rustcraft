//! The world's clock, as the creatures read it: `now`, the server's tick, makes a day of 24 000
//! ticks, whose first half is the night (it starts at sunset, as the engine's
//! `shared::world::hostiles::is_night`), dawn at 12 000, noon at 18 000; dusk is its last two
//! minutes.

/// The ticks of a day.
pub const DAY: u64 = 24_000;
/// The time of the day the night ends.
pub const DAWN: u64 = 12_000;
/// The time of the day dusk starts: the last two minutes of the day.
pub const DUSK: u64 = 21_600;

/// The time of the day at `now`.
pub fn day_time(now: u64) -> u64 {
    now % DAY
}

/// Whether `now` falls in the night.
pub fn is_night(now: u64) -> bool {
    day_time(now) < DAWN
}

/// Whether `now` falls at dusk, the last two minutes of the day.
pub fn is_dusk(now: u64) -> bool {
    day_time(now) >= DUSK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_is_the_first_half_and_dusk_the_last_two_minutes() {
        let day = 5 * DAY;
        assert_eq!(day_time(day + 18_000), 18_000);
        assert!(is_night(day) && is_night(day + 11_999));
        assert!(!is_night(day + 12_000) && !is_night(day + 23_999));
        assert!(!is_dusk(day + 21_599) && !is_dusk(day));
        assert!(is_dusk(day + 21_600) && is_dusk(day + 23_999));
        // dusk is day
        assert!((21_600..24_000).all(|t| !is_night(day + t)));
    }
}
