//! The options of the rules of a round, chosen in the waiting room ([`GameOption`]), and the
//! series of rounds of the option every game has, Match ([`Series`]).

use rustcraft_modapi::PlayerId;
use serde::{Deserialize, Serialize};

/// The id of the option every game has unless it says otherwise ([`Game::has_series`]): a single
/// round, or the best of 3 or of 5.
///
/// [`Game::has_series`]: crate::Game::has_series
pub const MATCH: &str = "match";

/// An option of the rules of a game, which the players of its waiting room choose
/// (`/option <id>`, a click on it): its id, what it is and its choices, each a key of the
/// language files or the text itself. The game reads the value chosen with
/// [`Ctx::option`](crate::Ctx::option).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameOption {
    pub id: String,
    pub label: String,
    /// Each choice: its id, what [`Ctx::option`](crate::Ctx::option) returns, and its label.
    pub choices: Vec<(String, String)>,
    /// The choice of a new waiting room, an index of `choices`.
    pub default: usize,
}

impl GameOption {
    /// The option `id`, `label`, whose first choice is the default.
    pub fn new(id: &str, label: &str, choices: &[(&str, &str)]) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            choices: choices
                .iter()
                .map(|&(id, label)| (id.to_string(), label.to_string()))
                .collect(),
            default: 0,
        }
    }

    /// The option with `choice` its default, when it is one.
    pub fn with_default(mut self, choice: &str) -> Self {
        if let Some(index) = self.index_of(choice) {
            self.default = index;
        }
        self
    }

    /// The index of the choice `choice`.
    pub fn index_of(&self, choice: &str) -> Option<usize> {
        self.choices.iter().position(|(id, _)| id == choice)
    }

    /// The id of its default choice.
    pub fn default_choice(&self) -> &str {
        self.choices
            .get(self.default)
            .or(self.choices.first())
            .map_or("", |(id, _)| id.as_str())
    }

    /// The label of the choice `choice`.
    pub fn label_of<'a>(&'a self, choice: &'a str) -> &'a str {
        self.choices
            .iter()
            .find(|(id, _)| id == choice)
            .map_or(choice, |(_, label)| label.as_str())
    }

    /// The choice after `choice`, back to the first after the last.
    pub fn next(&self, choice: &str) -> &str {
        let next = self.index_of(choice).map_or(0, |index| index + 1) % self.choices.len().max(1);
        self.choices.get(next).map_or("", |(id, _)| id.as_str())
    }
}

/// The option every game has, first in its waiting room, unless it is played in single rounds
/// only ([`Game::has_series`](crate::Game::has_series)): a single round, the best of 3 or the
/// best of 5.
pub fn match_option() -> GameOption {
    GameOption::new(
        MATCH,
        "minigame.option.match",
        &[
            ("single", "minigame.option.match.single"),
            ("bo3", "minigame.option.match.bo3"),
            ("bo5", "minigame.option.match.bo5"),
        ],
    )
}

/// The choice of the option `id` among `choices` (each option's id and its choice, as the
/// waiting room set them): an empty text for an option they do not have.
pub fn choice<'a>(choices: &'a [(String, String)], id: &str) -> &'a str {
    choices
        .iter()
        .find(|(option, _)| option == id)
        .map_or("", |(_, value)| value.as_str())
}

/// The rounds of a series of the choice `choice` of Match: 1 for a single round.
pub fn best_of(choice: &str) -> u32 {
    match choice {
        "bo3" => 3,
        "bo5" => 5,
        _ => 1,
    }
}

/// Who wins the rounds of a series: a team, or a player when there are none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SideKey {
    Team(usize),
    Player(PlayerId),
}

/// A side of a series: who it is, its name and colour as the first round dealt them, its
/// players, and the rounds it won.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeriesSide {
    pub key: SideKey,
    pub label: String,
    pub colour: u32,
    pub players: Vec<PlayerId>,
    pub wins: u32,
}

/// A series of rounds played one after the other by the same players: the first side to win
/// more than half of `best_of` takes it. A round nobody won counts for no side, and the series
/// is played again for it, up to twice `best_of` rounds: past them the most wins take it. A side
/// gone (its players left) ends it at once, the sides still there taking it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub best_of: u32,
    /// The rounds played, the one running included.
    pub round: u32,
    pub sides: Vec<SeriesSide>,
    /// Once it is over: the sides that took it, indexes of `sides`; none for a draw.
    pub winners: Option<Vec<usize>>,
}

impl Series {
    /// A series of `best_of` rounds between `sides`, its first round running.
    pub fn new(best_of: u32, sides: Vec<SeriesSide>) -> Self {
        Self {
            best_of,
            round: 1,
            sides,
            winners: None,
        }
    }

    /// The wins that take the series.
    pub fn needed(&self) -> u32 {
        self.best_of / 2 + 1
    }

    pub fn is_over(&self) -> bool {
        self.winners.is_some()
    }

    /// The side of `player`.
    pub fn side_of(&self, player: PlayerId) -> Option<usize> {
        self.sides
            .iter()
            .position(|side| side.players.contains(&player))
    }

    /// The round is over, won by `winners` (the players its standings say won): their sides
    /// score, and the series is over when one of them has enough wins, or when its rounds are
    /// all played.
    pub fn score(&mut self, winners: &[PlayerId]) {
        if self.is_over() {
            return;
        }
        for side in &mut self.sides {
            if side.players.iter().any(|player| winners.contains(player)) {
                side.wins += 1;
            }
        }
        let taken = self.sides.iter().any(|side| side.wins >= self.needed());
        if taken || self.round >= 2 * self.best_of {
            self.decide();
        }
    }

    /// Ends the series: the sides with the most wins take it, or none when they all have as
    /// many (a draw).
    fn decide(&mut self) {
        let most = self.sides.iter().map(|side| side.wins).max().unwrap_or(0);
        let best: Vec<usize> = (0..self.sides.len())
            .filter(|&index| self.sides[index].wins == most)
            .collect();
        let winners = if best.len() == self.sides.len() && self.sides.len() > 1 {
            Vec::new()
        } else {
            best
        };
        self.winners = Some(winners);
    }

    /// Ends the series once a side is gone, when it began with more than one: the sides still
    /// there (`present` tells whether a player is) take it. True when it ended now.
    pub fn end_if_deserted(&mut self, present: impl Fn(PlayerId) -> bool) -> bool {
        if self.is_over() || self.sides.len() < 2 {
            return false;
        }
        let left: Vec<usize> = (0..self.sides.len())
            .filter(|&index| self.sides[index].players.iter().any(|&p| present(p)))
            .collect();
        if left.len() == self.sides.len() {
            return false;
        }
        self.winners = Some(left);
        true
    }

    /// Whether `player` is on a side that took the series.
    pub fn won_by(&self, player: PlayerId) -> bool {
        let side = self.side_of(player);
        self.winners
            .as_ref()
            .is_some_and(|winners| side.is_some_and(|side| winners.contains(&side)))
    }
}
