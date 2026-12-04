//! The games of the official network, its seasons and the whims forced on some weeks. The hub
//! keeps them in its database, versioned (`super::versions`); `network.toml`
//! (`--network-config`), or the built-in `network.example.toml`, is only the first version. The
//! one in use is a [`LiveCatalogue`], which a publication replaces without a restart.

use std::{
    path::Path,
    sync::{Arc, RwLock},
};

use anyhow::{bail, Context};
use rustcraft_protocol::api::{is_game_id, GameResult};
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use time::{Date, Month, Weekday};

/// The most players a game may take.
pub const MAX_PLAYERS: u32 = 64;

/// The most coins a reward of a round may give.
pub const MAX_REWARD: u32 = 1000;

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// The coins of a round, added up for each player (see `network.example.toml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rewards {
    #[serde(skip_serializing_if = "is_zero")]
    pub participation: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub win: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub finish: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub best_time: u32,
    /// Coins for each point of a positive `score`, at most `score_cap` of them.
    #[serde(skip_serializing_if = "is_zero")]
    pub score: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub score_cap: u32,
}

fn enabled() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub id: String,
    pub name: String,
    /// Whether the queue takes players to it, and the Game Nights and the poster of the seasons
    /// may choose it: its kill switch. Its instances running when it is turned off end their
    /// rounds as usual.
    #[serde(default = "enabled")]
    pub enabled: bool,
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

/// The games of the network, by id, its seasons, in their order, and the whims forced on some
/// weeks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    pub games: Vec<Game>,
    #[serde(default)]
    pub seasons: Vec<Season>,
    /// The weeks whose whim is not the one of their turn (`super::whims`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub whims: Vec<WhimWeek>,
}

/// A season of the network (`super::seasons`): its number, from 1, and its first day, a Monday,
/// written `"2026-12-07"`; it lasts `rustcraft_protocol::season::WEEKS` weeks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Season {
    pub number: u32,
    #[serde(deserialize_with = "day", serialize_with = "write_day")]
    pub start: Date,
}

/// The whim of one week, instead of the one of its turn: `week` is its Monday, written
/// `"2026-12-07"`, and `whim` the id of a whim of `super::whims::WHIMS`, or [`NO_WHIM`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WhimWeek {
    #[serde(deserialize_with = "day", serialize_with = "write_day")]
    pub week: Date,
    pub whim: String,
}

/// The `whim` of a [`WhimWeek`] without any whim.
pub const NO_WHIM: &str = "none";

/// A day written `YYYY-MM-DD`.
fn day<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Date, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_day(&text)
        .ok_or_else(|| D::Error::custom(format!("`{text}` is not a day written YYYY-MM-DD")))
}

/// A day written `YYYY-MM-DD`.
pub fn parse_day(text: &str) -> Option<Date> {
    let parts: Vec<&str> = text.split('-').collect();
    match parts[..] {
        [year, month, day] if year.len() == 4 => year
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
}

fn write_day<S: Serializer>(date: &Date, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(date)
}

/// What is wrong with a field of a catalogue: `field` names it as the admin's forms do,
/// `games[2].max_players`, `seasons[0].start`, `whims[1].whim`, or is empty for the whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub field: String,
    pub message: String,
}

impl Problem {
    fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

const EXAMPLE: &str = include_str!("../../network.example.toml");

impl Default for Catalogue {
    /// The games of `network.example.toml`.
    fn default() -> Self {
        Self::parse(EXAMPLE).expect("network.example.toml is a valid catalogue")
    }
}

/// The longest name of a game, in `char`s.
pub const NAME_LENGTH: usize = 40;

impl Catalogue {
    /// Reads a catalogue written in TOML, as `network.toml`, and checks it ([`Self::problems`]).
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let catalogue: Self = toml::from_str(text)?;
        if let Some(problem) = catalogue.problems().into_iter().next() {
            bail!("{}", problem.message);
        }
        Ok(catalogue)
    }

    /// The catalogue in TOML, as `network.toml` writes it.
    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("a catalogue is written in TOML")
    }

    /// What is wrong with it, field by field: the ids, names and players of the games, their
    /// rewards, the seasons (each on a Monday, after the one before) and the forced whims.
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        for (index, game) in self.games.iter().enumerate() {
            let field = |name: &str| format!("games[{index}].{name}");
            if !is_game_id(&game.id) {
                problems.push(Problem::new(
                    field("id"),
                    format!(
                        "`{}` is not a game id: [a-z][a-z0-9_-]*, 32 at most",
                        game.id
                    ),
                ));
            }
            if self.games[..index].iter().any(|other| other.id == game.id) {
                problems.push(Problem::new(
                    field("id"),
                    format!("the game `{}` is there twice", game.id),
                ));
            }
            if game.name.trim().is_empty() {
                problems.push(Problem::new(
                    field("name"),
                    format!("the game `{}` has no name", game.id),
                ));
            } else if game.name.chars().count() > NAME_LENGTH
                || game.name.chars().any(char::is_control)
            {
                problems.push(Problem::new(
                    field("name"),
                    format!(
                        "the name of `{}` has at most {NAME_LENGTH} characters, none of them a control",
                        game.id
                    ),
                ));
            }
            if !(1..=game.max_players).contains(&game.min_players) || game.max_players > MAX_PLAYERS
            {
                problems.push(Problem::new(
                    field(
                        if game.min_players == 0 || game.min_players > game.max_players {
                            "min_players"
                        } else {
                            "max_players"
                        },
                    ),
                    format!(
                        "the game `{}` must have 1 <= min_players <= max_players <= {MAX_PLAYERS}",
                        game.id
                    ),
                ));
            }
            let rewards = &game.rewards;
            for (name, coins) in [
                ("participation", rewards.participation),
                ("win", rewards.win),
                ("finish", rewards.finish),
                ("best_time", rewards.best_time),
                ("score", rewards.score),
                ("score_cap", rewards.score_cap),
            ] {
                if coins > MAX_REWARD {
                    problems.push(Problem::new(
                        field(&format!("rewards.{name}")),
                        format!(
                            "the reward `{name}` of `{}` is {MAX_REWARD} coins at most",
                            game.id
                        ),
                    ));
                }
            }
            if rewards.score > 0 && rewards.score_cap == 0 {
                problems.push(Problem::new(
                    field("rewards.score_cap"),
                    format!("the coins of the score of `{}` need a cap above 0", game.id),
                ));
            }
        }
        // the seasons follow one another, never at once
        for (index, season) in self.seasons.iter().enumerate() {
            let field = |name: &str| format!("seasons[{index}].{name}");
            if season.number == 0 {
                problems.push(Problem::new(
                    field("number"),
                    "the seasons are numbered from 1",
                ));
            }
            if season.start.weekday() != Weekday::Monday {
                problems.push(Problem::new(
                    field("start"),
                    format!(
                        "a season begins on a Monday, and {} is a {}",
                        season.start,
                        season.start.weekday()
                    ),
                ));
            }
            let Some(before) = index.checked_sub(1).map(|i| &self.seasons[i]) else {
                continue;
            };
            if season.number <= before.number {
                problems.push(Problem::new(
                    field("number"),
                    format!(
                        "the season {} comes after the season {}: their numbers must grow",
                        season.number, before.number
                    ),
                ));
            }
            if season.start < super::seasons::end(before) {
                problems.push(Problem::new(
                    field("start"),
                    format!(
                        "the season {} begins before the season {} ends ({})",
                        season.number,
                        before.number,
                        super::seasons::end(before)
                    ),
                ));
            }
        }
        for (index, forced) in self.whims.iter().enumerate() {
            let field = |name: &str| format!("whims[{index}].{name}");
            if forced.week.weekday() != Weekday::Monday {
                problems.push(Problem::new(
                    field("week"),
                    format!(
                        "a week is named by its Monday, and {} is a {}",
                        forced.week,
                        forced.week.weekday()
                    ),
                ));
            }
            if self.whims[..index]
                .iter()
                .any(|other| other.week == forced.week)
            {
                problems.push(Problem::new(
                    field("week"),
                    format!("the week of {} has two whims", forced.week),
                ));
            }
            if forced.whim != NO_WHIM && super::whims::def(&forced.whim).is_none() {
                let ids: Vec<&str> = super::whims::WHIMS.iter().map(|whim| whim.id).collect();
                problems.push(Problem::new(
                    field("whim"),
                    format!(
                        "`{}` is not a whim: {} or `{NO_WHIM}`",
                        forced.whim,
                        ids.join(", ")
                    ),
                ));
            }
        }
        problems
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|game| game.id == id)
    }

    /// The game `id` when it is enabled: one the queue takes players to.
    pub fn enabled_game(&self, id: &str) -> Option<&Game> {
        self.game(id).filter(|game| game.enabled)
    }
}

/// The catalogue in use, and the number of its version (0 before the database gave one): what
/// a publication replaces, for what starts or is read after it.
pub struct LiveCatalogue(RwLock<(i32, Arc<Catalogue>)>);

impl LiveCatalogue {
    pub fn new(catalogue: Catalogue) -> Self {
        Self(RwLock::new((0, Arc::new(catalogue))))
    }

    /// The catalogue in use now.
    pub fn get(&self) -> Arc<Catalogue> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).1.clone()
    }

    /// The number of its version, 0 before the database gave one.
    pub fn version(&self) -> i32 {
        self.0.read().unwrap_or_else(|e| e.into_inner()).0
    }

    /// Puts version `version` in use, unless a later one is already.
    pub fn set(&self, version: i32, catalogue: Catalogue) {
        let mut live = self.0.write().unwrap_or_else(|e| e.into_inner());
        if version >= live.0 {
            *live = (version, Arc::new(catalogue));
        }
    }

    /// The catalogue, to change before the hub serves (the tests' seasons, `--network-config`).
    pub fn edit(&mut self) -> &mut Catalogue {
        let live = self.0.get_mut().unwrap_or_else(|e| e.into_inner());
        Arc::make_mut(&mut live.1)
    }
}

impl Default for LiveCatalogue {
    fn default() -> Self {
        Self::new(Catalogue::default())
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
                "bedwars"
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
