//! The seasons of the official network ([`rustcraft_protocol::season`]): six weeks of UTC each,
//! from the Monday the catalogue names (`[[seasons]]` of `network.toml`). While one runs:
//!
//! - its free track: the experience each round gives (`progression::credit_round`) climbs it too,
//!   kept by account and season (`network_seasons`); each tier passed gives its shards there, and
//!   the cosmetics of its tiers are owned as soon as they are reached (`workshop::owned`), for
//!   good, the season over or not;
//! - its featured mode: each week one game of the catalogue is on the poster, and its rounds give
//!   twice their experience. The games take their turns in the order of the catalogue, six a
//!   season: Season 1 puts its first six on the poster, Season 2 the next six, and so on round
//!   the catalogue, so that a small public plays the same mode together that week. It goes to the
//!   servers of the network in their realm's config (`RealmConfig::season`).
//!
//! Once a season is over, its track is frozen: the profile shows it as it ended until the next
//! one begins. With no season in the catalogue, nothing of it shows anywhere.

use std::collections::HashMap;

use rustcraft_protocol::{
    api::{SeasonPhase, SeasonStanding, SeasonWeek},
    season::WEEKS,
};
use sqlx::PgConnection;
use time::{Date, Duration};
use uuid::Uuid;

use super::catalogue::{Catalogue, Season};

/// The day after the last of `season`.
pub fn end(season: &Season) -> Date {
    season.start + Duration::weeks(i64::from(WEEKS))
}

/// A season as it stands on a day: its number, whether it is to come, running or over, its week
/// (from 1 while it runs, else 0), the days before it begins or ends (0 once over), and the
/// featured mode of the week while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub number: u32,
    pub phase: SeasonPhase,
    pub week: u32,
    pub days: u32,
    pub featured: Option<String>,
}

impl Now {
    /// Whether the season runs.
    pub fn running(&self) -> bool {
        self.phase == SeasonPhase::Running
    }

    /// Whether `game` is the featured mode of this week.
    pub fn features(&self, game: &str) -> bool {
        self.running() && self.featured.as_deref() == Some(game)
    }
}

/// The featured mode of the week `week` (from 1) of the season `number`: the games of the
/// catalogue take their turns in its order, six a season. A game turned off gives its turn to
/// the next one on, so that the other weeks keep theirs.
pub fn featured(catalogue: &Catalogue, number: u32, week: u32) -> Option<String> {
    let games = &catalogue.games;
    if games.is_empty() {
        return None;
    }
    let turn = u64::from(number.saturating_sub(1)) * u64::from(WEEKS) + u64::from(week.max(1) - 1);
    let first = (turn % games.len() as u64) as usize;
    (0..games.len())
        .map(|offset| &games[(first + offset) % games.len()])
        .find(|game| game.enabled)
        .map(|game| game.id.clone())
}

/// The season of the catalogue on `day`: the one running, else the last one over, else the next
/// one to come; none when the catalogue has no season.
pub fn on(catalogue: &Catalogue, day: Date) -> Option<Now> {
    let days = |from: Date, to: Date| u32::try_from((to - from).whole_days()).unwrap_or(0);
    let seasons = &catalogue.seasons;
    if let Some(season) = seasons
        .iter()
        .find(|season| season.start <= day && day < end(season))
    {
        let week = days(season.start, day) / 7 + 1;
        return Some(Now {
            number: season.number,
            phase: SeasonPhase::Running,
            week,
            days: days(day, end(season)),
            featured: featured(catalogue, season.number, week),
        });
    }
    if let Some(season) = seasons.iter().rev().find(|season| end(season) <= day) {
        return Some(Now {
            number: season.number,
            phase: SeasonPhase::Over,
            week: 0,
            days: 0,
            featured: None,
        });
    }
    let season = seasons.first()?;
    Some(Now {
        number: season.number,
        phase: SeasonPhase::Upcoming,
        week: 0,
        days: days(day, season.start),
        featured: None,
    })
}

/// The week of the season running on `day`, as the servers of the network get it.
pub fn week_on(catalogue: &Catalogue, day: Date) -> Option<SeasonWeek> {
    let now = on(catalogue, day).filter(Now::running)?;
    Some(SeasonWeek {
        number: now.number,
        week: now.week,
        featured: now.featured?,
    })
}

/// The day of UTC, as the database sees it.
pub async fn today(db: &mut PgConnection) -> Result<Date, sqlx::Error> {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'utc')::date")
        .fetch_one(db)
        .await
}

/// The week of the season running now, if one runs.
pub async fn this_week(
    db: &mut PgConnection,
    catalogue: &Catalogue,
) -> Result<Option<SeasonWeek>, sqlx::Error> {
    Ok(week_on(catalogue, today(db).await?))
}

/// Adds `xp` to the experience of `account` in the season `number`: its experience in it before
/// and after.
pub async fn add_xp(
    db: &mut PgConnection,
    number: u32,
    account: Uuid,
    xp: u32,
) -> Result<(u64, u64), sqlx::Error> {
    let after: i64 = sqlx::query_scalar(
        "INSERT INTO network_seasons (account_id, season, xp) VALUES ($1, $2, $3) \
         ON CONFLICT (account_id, season) DO UPDATE SET \
             xp = network_seasons.xp + EXCLUDED.xp, updated_at = now() \
         RETURNING xp",
    )
    .bind(account)
    .bind(i32::try_from(number).unwrap_or(i32::MAX))
    .bind(i64::from(xp))
    .fetch_one(db)
    .await?;
    let after = u64::try_from(after).unwrap_or(0);
    Ok((after.saturating_sub(u64::from(xp)), after))
}

/// The experience of `account` in each season it played, by number.
pub async fn xp_by_season(
    db: &mut PgConnection,
    account: Uuid,
) -> Result<HashMap<u32, u64>, sqlx::Error> {
    let rows: Vec<(i32, i64)> =
        sqlx::query_as("SELECT season, xp FROM network_seasons WHERE account_id = $1")
            .bind(account)
            .fetch_all(db)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(season, xp)| Some((u32::try_from(season).ok()?, u64::try_from(xp).ok()?)))
        .collect())
}

/// The season as it stands now for `account`, with its experience in it.
pub async fn standing(
    db: &mut PgConnection,
    catalogue: &Catalogue,
    account: Uuid,
) -> Result<Option<SeasonStanding>, sqlx::Error> {
    let Some(now) = on(catalogue, today(&mut *db).await?) else {
        return Ok(None);
    };
    let xp = xp_by_season(db, account)
        .await?
        .get(&now.number)
        .copied()
        .unwrap_or(0);
    Ok(Some(SeasonStanding {
        number: now.number,
        phase: now.phase,
        week: now.week,
        days: now.days,
        featured: now.featured,
        xp,
    }))
}

#[cfg(test)]
mod tests {
    use time::Month;

    use super::*;

    fn day(month: Month, day: u8) -> Date {
        let year = if month == Month::December { 2026 } else { 2027 };
        Date::from_calendar_date(year, month, day).unwrap()
    }

    #[test]
    fn the_example_has_season_one_from_monday_the_7th_of_december() {
        let catalogue = Catalogue::default();
        assert_eq!(catalogue.seasons.len(), 1);
        assert_eq!(catalogue.seasons[0].number, 1);
        assert_eq!(catalogue.seasons[0].start, day(Month::December, 7));
        assert_eq!(end(&catalogue.seasons[0]), day(Month::January, 18));
    }

    #[test]
    fn a_season_is_to_come_then_runs_six_weeks_then_is_over() {
        let catalogue = Catalogue::default();
        let before = on(&catalogue, day(Month::December, 3)).unwrap();
        assert_eq!(
            before,
            Now {
                number: 1,
                phase: SeasonPhase::Upcoming,
                week: 0,
                days: 4,
                featured: None,
            }
        );
        assert_eq!(week_on(&catalogue, day(Month::December, 6)), None);

        let first = on(&catalogue, day(Month::December, 7)).unwrap();
        assert_eq!(
            (first.phase, first.week, first.days),
            (SeasonPhase::Running, 1, 42)
        );
        // a week from its Monday to its Sunday
        assert_eq!(on(&catalogue, day(Month::December, 13)).unwrap().week, 1);
        assert_eq!(on(&catalogue, day(Month::December, 14)).unwrap().week, 2);
        let last = on(&catalogue, day(Month::January, 17)).unwrap();
        assert_eq!(
            (last.phase, last.week, last.days),
            (SeasonPhase::Running, 6, 1)
        );

        let after = on(&catalogue, day(Month::January, 18)).unwrap();
        assert_eq!(
            (after.phase, after.week, after.days, after.featured.clone()),
            (SeasonPhase::Over, 0, 0, None)
        );
        assert_eq!(week_on(&catalogue, day(Month::January, 18)), None);
        assert!(!after.features("floor"));
    }

    #[test]
    fn the_featured_mode_takes_the_games_in_the_order_of_the_catalogue() {
        let catalogue = Catalogue::default();
        let weeks: Vec<String> = (0..6)
            .map(|week| {
                week_on(&catalogue, day(Month::December, 7) + Duration::weeks(week))
                    .unwrap()
                    .featured
            })
            .collect();
        assert_eq!(
            weeks,
            ["floor", "course", "arena", "replica", "wall", "pass"]
        );
        let week = week_on(&catalogue, day(Month::December, 16)).unwrap();
        assert_eq!(
            week,
            SeasonWeek {
                number: 1,
                week: 2,
                featured: "course".into()
            }
        );
        assert!(on(&catalogue, day(Month::December, 16))
            .unwrap()
            .features("course"));
        // the next seasons the next games, a week each in the catalogue's order, then round it:
        // every game has its week
        let ids: Vec<&str> = catalogue.games.iter().map(|g| g.id.as_str()).collect();
        let turns = (1..=3).flat_map(|number| (1..=WEEKS).map(move |week| (number, week)));
        for (turn, (number, week)) in turns.enumerate() {
            assert_eq!(
                featured(&catalogue, number, week).as_deref(),
                Some(ids[turn % ids.len()]),
                "season {number}, week {week}"
            );
        }
        assert!(ids.len() <= 3 * WEEKS as usize, "three seasons go round");
        let mut small = Catalogue::default();
        small.games.truncate(4);
        assert_eq!(featured(&small, 1, 5).as_deref(), Some("floor"));
        // a game turned off gives its week to the next one on, the others keep theirs
        small.games[0].enabled = false;
        assert_eq!(featured(&small, 1, 5).as_deref(), Some("course"));
        assert_eq!(featured(&small, 1, 3).as_deref(), Some("arena"));
        small.games.iter_mut().for_each(|game| game.enabled = false);
        assert_eq!(featured(&small, 1, 1), None);
        small.games.clear();
        assert_eq!(featured(&small, 1, 1), None);
    }

    #[test]
    fn between_two_seasons_the_last_one_shows_frozen_and_without_any_nothing() {
        let mut catalogue = Catalogue::default();
        catalogue.seasons.push(Season {
            number: 2,
            start: day(Month::March, 1),
        });
        let between = on(&catalogue, day(Month::February, 1)).unwrap();
        assert_eq!((between.number, between.phase), (1, SeasonPhase::Over));
        let second = on(&catalogue, day(Month::March, 2)).unwrap();
        assert_eq!((second.number, second.phase), (2, SeasonPhase::Running));
        catalogue.seasons.clear();
        assert_eq!(on(&catalogue, day(Month::December, 8)), None);
        assert_eq!(week_on(&catalogue, day(Month::December, 8)), None);
    }

    #[test]
    fn seasons_begin_on_a_monday_one_after_the_other() {
        let game = "[[games]]\nid = \"floor\"\nname = \"N\"\nmin_players = 1\nmax_players = 2\n";
        let season = |number: u32, start: &str| {
            format!("[[seasons]]\nnumber = {number}\nstart = \"{start}\"\n")
        };
        let parse = |seasons: &[String]| Catalogue::parse(&format!("{game}{}", seasons.concat()));
        assert!(parse(&[season(1, "2026-12-07")]).is_ok());
        assert!(parse(&[]).unwrap().seasons.is_empty());
        // a Thursday, a day that is not, the number 0
        assert!(parse(&[season(1, "2026-12-03")]).is_err());
        assert!(parse(&[season(1, "2026-13-07")]).is_err());
        assert!(parse(&[season(0, "2026-12-07")]).is_err());
        // the second before the first ends, or numbered back
        assert!(parse(&[season(1, "2026-12-07"), season(2, "2027-01-11")]).is_err());
        assert!(parse(&[season(2, "2026-12-07"), season(1, "2027-01-18")]).is_err());
        assert!(parse(&[season(1, "2026-12-07"), season(2, "2027-01-18")]).is_ok());
    }
}
