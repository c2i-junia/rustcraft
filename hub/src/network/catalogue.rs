//! The games of the official network, and its seasons, from `network.toml`
//! (`--network-config`), or the built-in `network.example.toml`.

use std::path::Path;

use anyhow::{bail, Context};
use rustcraft_protocol::api::{is_game_id, GameResult};
use serde::{de::Error as _, Deserialize, Deserializer};
use time::{Date, Month, Weekday};

/// The most players a game may take.
pub const MAX_PLAYERS: u32 = 64;

/// The coins of a round, added up for each player (see `network.example.toml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rewards {
    pub participation: u32,
    pub win: u32,
    pub finish: u32,
    pub best_time: u32,
    /// Coins for each point of a positive `score`, at most `score_cap` of them.
    pub score: u32,
    pub score_cap: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub min_players: u32,
    pub max_players: u32,
    #[serde(default)]
    pub rewards: Rewards,
}

impl Game {
    /// The coins of each of `results`, in their order: `best_time` goes to every player who has
    /// the shortest time of the round, `score` to each point of a positive score, up to
    /// `score_cap`.
    pub fn coins(&self, results: &[GameResult]) -> Vec<u32> {
        let best = results.iter().filter_map(|result| result.time_ms).min();
        let rewards = &self.rewards;
        results
            .iter()
            .map(|result| {
                let mut coins = rewards.participation;
                if result.won {
                    coins += rewards.win;
                }
                if let Some(time) = result.time_ms {
                    coins += rewards.finish;
                    if Some(time) == best {
                        coins += rewards.best_time;
                    }
                }
                let points = u32::try_from(result.score.max(0)).unwrap_or(u32::MAX);
                coins += points.saturating_mul(rewards.score).min(rewards.score_cap);
                coins
            })
            .collect()
    }
}

/// The games of the network, by id, and its seasons, in their order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    pub games: Vec<Game>,
    #[serde(default)]
    pub seasons: Vec<Season>,
}

/// A season of the network (`super::seasons`): its number, from 1, and its first day, a Monday,
/// written `"2026-12-07"`; it lasts `rustcraft_protocol::season::WEEKS` weeks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Season {
    pub number: u32,
    #[serde(deserialize_with = "monday")]
    pub start: Date,
}

/// A day written `YYYY-MM-DD`, which must be a Monday.
fn monday<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Date, D::Error> {
    let text = String::deserialize(deserializer)?;
    let parts: Vec<&str> = text.split('-').collect();
    let date = match parts[..] {
        [year, month, day] => year
            .parse()
            .ok()
            .zip(
                month
                    .parse::<u8>()
                    .ok()
                    .and_then(|m| Month::try_from(m).ok()),
            )
            .zip(day.parse().ok())
            .and_then(|((year, month), day)| Date::from_calendar_date(year, month, day).ok()),
        _ => None,
    }
    .ok_or_else(|| D::Error::custom(format!("`{text}` is not a day written YYYY-MM-DD")))?;
    if date.weekday() != Weekday::Monday {
        return Err(D::Error::custom(format!(
            "a season begins on a Monday, and {text} is a {}",
            date.weekday()
        )));
    }
    Ok(date)
}

const EXAMPLE: &str = include_str!("../../network.example.toml");

impl Default for Catalogue {
    /// The games of `network.example.toml`.
    fn default() -> Self {
        Self::parse(EXAMPLE).expect("network.example.toml is a valid catalogue")
    }
}

impl Catalogue {
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let catalogue: Self = toml::from_str(text)?;
        for (index, game) in catalogue.games.iter().enumerate() {
            if !is_game_id(&game.id) {
                bail!(
                    "`{}` is not a game id: [a-z][a-z0-9_-]*, 32 at most",
                    game.id
                );
            }
            if catalogue.games[..index]
                .iter()
                .any(|other| other.id == game.id)
            {
                bail!("the game `{}` is there twice", game.id);
            }
            if game.name.trim().is_empty() {
                bail!("the game `{}` has no name", game.id);
            }
            if !(1..=game.max_players).contains(&game.min_players) || game.max_players > MAX_PLAYERS
            {
                bail!(
                    "the game `{}` must have 1 <= min_players <= max_players <= {MAX_PLAYERS}",
                    game.id
                );
            }
        }
        // the seasons follow one another, never at once
        for (index, season) in catalogue.seasons.iter().enumerate() {
            let Some(before) = index.checked_sub(1).map(|i| &catalogue.seasons[i]) else {
                continue;
            };
            if season.number <= before.number {
                bail!(
                    "the season {} comes after the season {}: their numbers must grow",
                    season.number,
                    before.number
                );
            }
            if season.start < super::seasons::end(before) {
                bail!(
                    "the season {} begins before the season {} ends",
                    season.number,
                    before.number
                );
            }
        }
        if catalogue.seasons.first().is_some_and(|s| s.number == 0) {
            bail!("the seasons are numbered from 1");
        }
        Ok(catalogue)
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|game| game.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn the_example_has_the_twelve_games_and_the_coins_of_the_plan() {
        let catalogue = Catalogue::default();
        let ids: Vec<&str> = catalogue
            .games
            .iter()
            .map(|game| game.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "floor",
                "course",
                "arena",
                "replica",
                "wall",
                "firebrand",
                "front",
                "pass",
                "rail",
                "trapline",
                "descent",
                "hearths"
            ]
        );
        // the default budget of the network runs a lobby and one of each game
        assert_eq!(
            usize::from(crate::realms::NETWORK_MAX_RUNNING),
            1 + catalogue.games.len()
        );
        let scored = |won, score, time_ms| GameResult {
            account: Uuid::new_v4(),
            placement: 1,
            won,
            score,
            time_ms,
            stats: Default::default(),
            skin: None,
        };
        let result = |won, time_ms| scored(won, 0, time_ms);
        let floor = catalogue.game("floor").unwrap();
        assert_eq!(
            floor.coins(&[result(true, None), result(false, None)]),
            [12, 2]
        );
        let course = catalogue.game("course").unwrap();
        assert_eq!(
            course.coins(&[
                result(false, Some(9000)),
                result(false, Some(7000)),
                result(false, None)
            ]),
            [7, 17, 2]
        );
        // the loot brought up from The Descent, up to its cap; none for a run lost
        let descent = catalogue.game("descent").unwrap();
        assert_eq!(
            descent.coins(&[
                scored(true, 23, None),
                scored(true, 80, None),
                scored(false, 0, None),
                scored(false, -4, None)
            ]),
            [30, 67, 2, 2]
        );
    }

    #[test]
    fn a_bad_catalogue_is_refused() {
        let game = |id: &str, min: u32, max: u32| {
            format!("[[games]]\nid = \"{id}\"\nname = \"N\"\nmin_players = {min}\nmax_players = {max}\n")
        };
        assert!(Catalogue::parse(&game("floor", 1, 2)).is_ok());
        assert!(Catalogue::parse(&game("../x", 1, 2)).is_err());
        assert!(Catalogue::parse(&game("floor", 0, 2)).is_err());
        assert!(Catalogue::parse(&game("floor", 3, 2)).is_err());
        assert!(Catalogue::parse(&game("floor", 1, 65)).is_err());
        assert!(Catalogue::parse(&format!("{}{}", game("a", 1, 2), game("a", 1, 2))).is_err());
        assert!(Catalogue::parse(
            "[[games]]\nid = \"a\"\nname = \"A\"\nmin_players = 1\nmax_players = 2\nbonus = 3\n"
        )
        .is_err());
    }
}
