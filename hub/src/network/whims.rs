//! The whims of the week of the official network (`Caprices de la semaine`): each week of UTC,
//! from its Monday, one variant of the rules plays in every game that takes it. The hub only
//! names it: it goes to the servers of the network in their realm's config
//! (`RealmConfig::whim`), and the mods read it with `network.whim()`. The minigame kit applies
//! it to the rounds of a game it names, the lobby announces it. The whims turn in the order of
//! [`WHIMS`], so that every player sees the same one in the same week.

use rustcraft_protocol::api::Whim;
use sqlx::PgPool;
use time::Date;

use super::catalogue::Catalogue;

/// A whim, and the games it plays in: those whose rules it keeps fair and fun.
pub struct WhimDef {
    /// Its id, which the mods know it by: `whim.<id>.name` in `data/lang/*.ron`.
    pub id: &'static str,
    /// Its English name and rule, as the public status of the hub tells them (`GET /v1/status`);
    /// the game reads its own from `data/lang/*.ron`.
    pub name: &'static str,
    pub text: &'static str,
    pub games: &'static [&'static str],
}

/// Every whim, in the order of their weeks. The Maze takes only the night: its records are
/// times, which faster feet or higher jumps over its walls would spoil. Replica builds by its
/// colours, which the night hides; The Wall's holes come too fast to be seen in the dark, and
/// the walls are jumped over with great leaps. Rail Rush and Trapline take none: their riders sit
/// in minecarts and their runners race the clock, and both are read by the colours of their
/// signals and lights, which the night hides (and great leaps clear Trapline's flames and pits).
/// The Descent's rooms are closed under its camp, which the night does not reach.
pub const WHIMS: [WhimDef; 3] = [
    // Pitch-black night: the round is played at midnight
    WhimDef {
        id: "night",
        name: "Pitch-black night",
        text: "Every round at midnight",
        games: &[
            "floor",
            "course",
            "arena",
            "firebrand",
            "front",
            "pass",
            "hearths",
        ],
    },
    // Light feet: everyone runs faster (Swiftness II)
    WhimDef {
        id: "swift",
        name: "Light feet",
        text: "Everyone runs faster",
        games: &[
            "floor",
            "arena",
            "replica",
            "wall",
            "firebrand",
            "front",
            "pass",
            "descent",
            "hearths",
        ],
    },
    // Great leaps: everyone jumps higher (Jump Boost II)
    WhimDef {
        id: "leap",
        name: "Great leaps",
        text: "Everyone jumps higher",
        games: &[
            "floor",
            "arena",
            "replica",
            "firebrand",
            "front",
            "pass",
            "descent",
            "hearths",
        ],
    },
];

/// The whim of the week whose Monday is `monday`.
pub fn def_of_week(monday: Date) -> &'static WhimDef {
    // a Julian day of a Monday is a multiple of 7
    let week = monday.to_julian_day().div_euclid(7);
    &WHIMS[week.rem_euclid(WHIMS.len() as i32) as usize]
}

/// The whim of the week whose Monday is `monday`, with the games of `catalogue` it plays in.
pub fn of_week(monday: Date, catalogue: &Catalogue) -> Whim {
    let whim = def_of_week(monday);
    Whim {
        id: whim.id.to_string(),
        games: catalogue
            .games
            .iter()
            .filter(|game| whim.games.contains(&game.id.as_str()))
            .map(|game| game.id.clone())
            .collect(),
    }
}

/// The Monday of this week of UTC, as the database sees it.
pub async fn this_monday(db: &PgPool) -> Result<Date, sqlx::Error> {
    sqlx::query_scalar("SELECT date_trunc('week', now() AT TIME ZONE 'utc')::date")
        .fetch_one(db)
        .await
}

/// The whim of this week of UTC.
pub async fn this_week(db: &PgPool, catalogue: &Catalogue) -> Result<Whim, sqlx::Error> {
    Ok(of_week(this_monday(db).await?, catalogue))
}

#[cfg(test)]
mod tests {
    use time::Month;

    use super::*;

    /// A Monday of 2026.
    fn monday() -> Date {
        Date::from_calendar_date(2026, Month::November, 30).unwrap()
    }

    #[test]
    fn a_whim_turns_each_monday_and_comes_back_after_the_others() {
        let catalogue = Catalogue::default();
        let monday = monday();
        assert_eq!(monday.weekday(), time::Weekday::Monday);
        let ids: Vec<_> = (0..4)
            .map(|week| of_week(monday + time::Duration::weeks(week), &catalogue).id)
            .collect();
        assert_ne!(ids[0], ids[1]);
        assert_ne!(ids[1], ids[2]);
        assert_ne!(ids[0], ids[2]);
        assert_eq!(ids[0], ids[3]);
    }

    #[test]
    fn a_whim_names_only_the_games_of_the_catalogue_that_take_it() {
        let catalogue = Catalogue::default();
        for def in &WHIMS {
            for game in def.games {
                assert!(
                    catalogue.game(game).is_some(),
                    "{game} of the whim {} is not a game of the network",
                    def.id
                );
            }
        }
        let monday = monday();
        let whims: Vec<_> = (0..3)
            .map(|week| of_week(monday + time::Duration::weeks(week), &catalogue))
            .collect();
        let night = whims.iter().find(|whim| whim.id == "night").unwrap();
        assert!(night.games.contains(&"course".to_string()));
        assert!(!night.games.contains(&"replica".to_string()));
        let swift = whims.iter().find(|whim| whim.id == "swift").unwrap();
        assert!(!swift.games.contains(&"course".to_string()));
        let mut small = Catalogue::default();
        small.games.retain(|game| game.id == "course");
        let leap = of_week(
            monday
                + time::Duration::weeks(whims.iter().position(|w| w.id == "leap").unwrap() as i64),
            &small,
        );
        assert_eq!(leap.id, "leap");
        assert!(leap.games.is_empty());
    }
}
