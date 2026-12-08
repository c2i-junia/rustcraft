//! The time of the habitants: the hour of the week in Paris, where the players of the official
//! server live, summer time included (the European rule: from the last Sunday of March to the
//! last Sunday of October, at 01:00 UTC).

/// Seconds in a day.
pub const DAY: u64 = 86_400;
/// Seconds in a week.
pub const WEEK: u64 = 7 * DAY;
/// Hours in a week: the length of a schedule.
pub const HOURS_IN_WEEK: usize = 168;

/// The civil date (year, month 1–12, day 1–31) of the day `days` after 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The days from 1970-01-01 to the date `year-month-day`.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The unix time of 01:00 UTC on the last Sunday of `month` of `year`.
fn last_sunday_1h(year: i64, month: u32) -> i64 {
    let next = if month == 12 {
        days_from_civil(year + 1, 1, 1)
    } else {
        days_from_civil(year, month + 1, 1)
    };
    let last = next - 1;
    // 1970-01-01 was a Thursday: weekday 0 = Monday.
    let weekday = (last + 3).rem_euclid(7);
    let sunday = last - (weekday - 6).rem_euclid(7);
    sunday * DAY as i64 + 3600
}

/// The offset of Paris to UTC at `unix_time`, in seconds: 3600, or 7200 in summer.
pub fn paris_offset(unix_time: u64) -> u64 {
    let t = unix_time as i64;
    let (year, _, _) = civil_from_days(t.div_euclid(DAY as i64));
    if t >= last_sunday_1h(year, 3) && t < last_sunday_1h(year, 10) {
        7200
    } else {
        3600
    }
}

/// The hour of the week in Paris at `unix_time`: 0 is Monday 00:00–00:59, 167 Sunday 23:00.
pub fn paris_hour_of_week(unix_time: u64) -> usize {
    let local = unix_time + paris_offset(unix_time);
    let days = local / DAY;
    // 1970-01-01 was a Thursday, the fourth day of the week.
    let weekday = (days + 3) % 7;
    (weekday * 24 + (local % DAY) / 3600) as usize
}

/// The hour of the day in Paris at `unix_time`, 0–23.
pub fn paris_hour(unix_time: u64) -> usize {
    paris_hour_of_week(unix_time) % 24
}

/// The weeks since the habitants' epoch ([`EPOCH`]), counted from 0 (0 before it).
pub fn week_index(unix_time: u64) -> u64 {
    unix_time.saturating_sub(EPOCH) / WEEK
}

/// The habitants' epoch: Monday 2026-12-07 00:00 UTC, the week the first habitants were born.
/// Their displayed level and their skill grow from it.
pub const EPOCH: u64 = 1_796_601_600;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_a_monday() {
        assert_eq!(civil_from_days((EPOCH / DAY) as i64), (2026, 12, 7));
        assert_eq!(paris_hour_of_week(EPOCH), 1); // 01:00 in Paris, Monday
    }

    #[test]
    fn summer_time_starts_and_ends_on_the_last_sundays() {
        // 2026-03-29 01:00 UTC and 2026-10-25 01:00 UTC.
        let start = days_from_civil(2026, 3, 29) as u64 * DAY + 3600;
        let end = days_from_civil(2026, 10, 25) as u64 * DAY + 3600;
        assert_eq!(paris_offset(start - 1), 3600);
        assert_eq!(paris_offset(start), 7200);
        assert_eq!(paris_offset(end - 1), 7200);
        assert_eq!(paris_offset(end), 3600);
        // 2026-07-15 18:30 UTC is 20:30 in Paris, a Wednesday.
        let july = days_from_civil(2026, 7, 15) as u64 * DAY + 18 * 3600 + 1800;
        assert_eq!(paris_hour_of_week(july), 2 * 24 + 20);
    }

    #[test]
    fn dates_go_there_and_back() {
        for days in [-1000i64, 0, 365, 10_957, 20_794, 30_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }
}
