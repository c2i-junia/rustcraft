//! The Game Night of a group (`/night`): a tournament its leader starts with one command, which
//! then runs alone. [`NIGHT_GAMES`] games are played in a row, each drawn among the games of the
//! catalogue that take as many players as the group has (the first at random, the next voted
//! among three); each game's placements become points, worth more and more ([`multiplier`]);
//! then the first two play the finale, [`FINALE`] (or the best duel there is), whose winner wins
//! the night and wears its crown for [`CROWN_DAYS`] days.
//!
//! The night is the hub's, kept by the group ([`Night`], in `network_nights`). It moves on when
//! the servers of the network tell who is connected ([`super::parties::presence`]): every few
//! seconds, the stage whose time is up ends; the group is placed in an instance of the next game
//! with the group's moves ([`place`]); the results of the round it plays there make the points
//! ([`results`]). The members see it through the answer to the presence ([`NightView`]); their
//! servers show it.

use std::collections::HashSet;

use rand::{seq::SliceRandom, Rng};
use rustcraft_protocol::api::{
    GameResult, NightOption, NightScore, NightStage, NightView, PartyNotice, PartyPlace, PartyText,
    RealmAddress, RealmKind, NIGHT_GAMES,
};
use serde::{Deserialize, Serialize};
use sqlx::{types::Json, Postgres, Transaction};
use uuid::Uuid;

use super::catalogue::Catalogue;
use super::parties::{self, Member};
use super::progression;
use crate::{error::AppError, realms, AppState};

/// The game of the finale.
pub const FINALE: &str = "arena";
/// The duels the finale is played in when [`FINALE`] is not in the catalogue, the best first.
pub const FINALE_FALLBACKS: &[&str] = &["floor", "wall", "replica"];
/// The options of a vote.
pub const OPTIONS: usize = 3;
/// How long a game's own results show before the standings.
pub const RESULTS_SECS: f64 = 8.0;
/// How long the vote lasts.
pub const VOTE_SECS: f64 = 25.0;
/// How long the vote lasts once every member voted.
pub const VOTED_SECS: f64 = 5.0;
/// How long the standings show before the finale.
pub const FINALE_SECS: f64 = 15.0;
/// How long the podium shows before the night ends.
pub const PODIUM_SECS: f64 = 30.0;
/// How long the hub tries to place the group before it gives the game up.
pub const MOVING_SECS: f64 = 120.0;
/// How long a game may go with none of the members placed in it there before they are placed
/// again; [`TRIES`] times, then the game is given up.
pub const ABSENT_SECS: f64 = 45.0;
pub const TRIES: u32 = 2;
/// How long the winner wears the crown.
pub const CROWN_DAYS: i64 = 7;
/// The points of the first of a game, and of the last; those between are spread evenly.
pub const FIRST_POINTS: u32 = 100;
pub const LAST_POINTS: u32 = 50;
/// The colours of the members, in the order they joined the night: Braise and Givre first, as
/// the kit of the mini-games.
pub const COLOURS: [u32; 6] = [0xFF6A1A, 0x5FE1FF, 0x4ED69A, 0xB07CFF, 0xD4874A, 0xF3E9DC];

/// The multiplier of the points of the game `number` (from 1), in hundredths: x1 for the first
/// two, x1.5 for the next two, x2 for the last, so that nothing is decided before the end.
pub fn multiplier(number: u32) -> u32 {
    match number {
        0..=2 => 100,
        3..=4 => 150,
        _ => 200,
    }
}

/// The points of the rank `rank` (from 1) of `players`, before the multiplier: [`FIRST_POINTS`]
/// for the first, [`LAST_POINTS`] for the last, evenly between.
pub fn base_points(rank: u32, players: u32) -> u32 {
    if players <= 1 {
        return FIRST_POINTS;
    }
    let rank = rank.clamp(1, players);
    let spread = FIRST_POINTS - LAST_POINTS;
    FIRST_POINTS - (spread * (rank - 1) + (players - 1) / 2) / (players - 1)
}

/// The rank of each of `results` among them, from their placements: 1 plus how many placed
/// better, so that a tie shares its rank.
pub fn ranks(results: &[(Uuid, u32)]) -> Vec<(Uuid, u32)> {
    results
        .iter()
        .map(|&(account, placement)| {
            let better = results
                .iter()
                .filter(|(_, other)| *other < placement)
                .count();
            (account, 1 + better as u32)
        })
        .collect()
}

/// The games of `catalogue` a night of `players` may play, the finale's and those turned off
/// aside.
pub fn eligible(catalogue: &Catalogue, players: u32) -> Vec<String> {
    catalogue
        .games
        .iter()
        .filter(|game| game.enabled && game.id != FINALE)
        .filter(|game| (game.min_players..=game.max_players).contains(&players))
        .map(|game| game.id.clone())
        .collect()
}

/// The game of the finale: [`FINALE`], or else the first of [`FINALE_FALLBACKS`], or else any
/// game for two, of `catalogue`, among those turned on. None when no game takes two players.
pub fn finale_game(catalogue: &Catalogue) -> Option<String> {
    let duel = |id: &str| {
        catalogue
            .enabled_game(id)
            .is_some_and(|game| (game.min_players..=game.max_players).contains(&2))
    };
    std::iter::once(FINALE)
        .chain(FINALE_FALLBACKS.iter().copied())
        .find(|id| duel(id))
        .map(str::to_owned)
        .or_else(|| {
            catalogue
                .games
                .iter()
                .find(|game| duel(&game.id))
                .map(|game| game.id.clone())
        })
}

/// The options of a vote among `eligible`, [`OPTIONS`] at most: the games not `played` yet
/// first, then those played the least, each set in a random order.
pub fn draw_options(eligible: &[String], played: &[String], rng: &mut impl Rng) -> Vec<String> {
    let times = |game: &String| played.iter().filter(|other| *other == game).count();
    let mut games = eligible.to_vec();
    games.shuffle(rng);
    // stable: the shuffled order stays among games played as often
    games.sort_by_key(times);
    games.truncate(OPTIONS);
    games
}

/// The game a vote chose: the option with the most `votes` (from 1), a tie drawn at random,
/// any option when no one voted.
pub fn tally(options: &[String], votes: &[(Uuid, u8)], rng: &mut impl Rng) -> Option<String> {
    let count = |at: usize| {
        votes
            .iter()
            .filter(|(_, choice)| usize::from(*choice) == at + 1)
            .count()
    };
    let most = (0..options.len()).map(count).max()?;
    let tied: Vec<usize> = (0..options.len()).filter(|&at| count(at) == most).collect();
    tied.choose(rng).map(|&at| options[at].clone())
}

/// A member's points in a night.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Score {
    pub account: Uuid,
    pub name: String,
    pub points: u32,
    /// The points of the last game.
    pub gained: u32,
}

/// The state of a Game Night, as the hub keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Night {
    pub stage: NightStage,
    /// The games played or being played, in order, the finale aside.
    pub played: Vec<String>,
    /// The game the group goes to or plays.
    pub current: Option<String>,
    /// Whether the current game is the finale.
    #[serde(default)]
    pub in_finale: bool,
    /// The members' points, in the order they joined the night: their colours.
    pub scores: Vec<Score>,
    /// The games of the vote, and the votes (from 1).
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub votes: Vec<(Uuid, u8)>,
    /// The members ready to go on from the standings (`/start`).
    #[serde(default)]
    pub ready: Vec<Uuid>,
    /// The seconds into the vote when every member online had voted.
    #[serde(default)]
    pub voted_at: Option<f64>,
    #[serde(default)]
    pub finale: Option<String>,
    #[serde(default)]
    pub finalists: Vec<Uuid>,
    #[serde(default)]
    pub winner: Option<Uuid>,
    /// The members placed in the instance of the current game, and how many times the group was.
    #[serde(default)]
    pub placed: Vec<Uuid>,
    #[serde(default)]
    pub tries: u32,
}

/// What a step of a night asks of the hub: lines for every member, the crown for its winner,
/// and whether the night ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub notices: Vec<PartyText>,
    pub crown: Option<Uuid>,
    /// The accounts of the night whose podium shows now, after a game played at least: the
    /// night counts in their progression.
    pub podium: Vec<Uuid>,
    pub ended: bool,
    /// Whether the stage changed, so that its clock starts again.
    pub restart: bool,
}

/// The key of the name of a game in the language files.
fn name_key(game: &str) -> String {
    format!("{game}.name")
}

/// The key of a multiplier in the language files, which the client translates: `x1.5` is
/// `game_night.x150`.
fn times(multiplier: u32) -> String {
    format!("game_night.x{multiplier}")
}

impl Night {
    /// A night of `members` (the leader first) that goes to `first`.
    pub fn new(members: &[Member], first: String) -> Self {
        Self {
            stage: NightStage::Moving,
            played: vec![first.clone()],
            current: Some(first),
            in_finale: false,
            scores: members
                .iter()
                .map(|member| Score {
                    account: member.account,
                    name: member.name.clone(),
                    points: 0,
                    gained: 0,
                })
                .collect(),
            options: Vec::new(),
            votes: Vec::new(),
            ready: Vec::new(),
            voted_at: None,
            finale: None,
            finalists: Vec::new(),
            winner: None,
            placed: Vec::new(),
            tries: 0,
        }
    }

    /// The number of the game played or just played, from 1; the finale's is past the last.
    pub fn number(&self) -> u32 {
        if self.in_finale {
            NIGHT_GAMES + 1
        } else {
            self.played.len() as u32
        }
    }

    /// Gives the members of the group who have no score yet one, of nothing.
    pub fn join(&mut self, members: &[Member]) {
        for member in members {
            if !self
                .scores
                .iter()
                .any(|score| score.account == member.account)
            {
                self.scores.push(Score {
                    account: member.account,
                    name: member.name.clone(),
                    points: 0,
                    gained: 0,
                });
            }
        }
    }

    /// The scores of `members`, by points, the most first (a tie in the order they joined).
    pub fn standings(&self, members: &[Uuid]) -> Vec<(usize, &Score)> {
        let mut standings: Vec<(usize, &Score)> = self
            .scores
            .iter()
            .enumerate()
            .filter(|(_, score)| members.contains(&score.account))
            .collect();
        standings.sort_by_key(|(_, score)| std::cmp::Reverse(score.points));
        standings
    }

    /// The results of the current game, `(account, placement)` of the members who played it, a
    /// finale's or not; the others are left out. Then the night shows them.
    pub fn score(
        &mut self,
        results: &[(Uuid, u32)],
        members: &[Uuid],
        catalogue: &Catalogue,
        rng: &mut impl Rng,
    ) -> Outcome {
        let ours: Vec<(Uuid, u32)> = results
            .iter()
            .copied()
            .filter(|(account, _)| self.scores.iter().any(|score| score.account == *account))
            .collect();
        self.realm_left();
        if self.in_finale {
            // the best placed finalist, then the most points
            let winner = ours
                .iter()
                .filter(|(account, _)| self.finalists.contains(account))
                .min_by_key(|(account, placement)| {
                    let points = self.points_of(*account);
                    (*placement, std::cmp::Reverse(points))
                })
                .map(|(account, _)| *account);
            return self.crown(winner.or_else(|| self.leader_of(members)));
        }
        let multiplier = multiplier(self.number());
        let players = ours.len() as u32;
        let ranks = ranks(&ours);
        for score in &mut self.scores {
            score.gained = ranks
                .iter()
                .find(|(account, _)| *account == score.account)
                .map_or(0, |(_, rank)| {
                    base_points(*rank, players) * multiplier / 100
                });
            score.points += score.gained;
        }
        self.after_game(members, catalogue, rng)
    }

    fn points_of(&self, account: Uuid) -> u32 {
        self.scores
            .iter()
            .find(|score| score.account == account)
            .map_or(0, |score| score.points)
    }

    /// The first of the standings of `members`.
    fn leader_of(&self, members: &[Uuid]) -> Option<Uuid> {
        self.standings(members)
            .first()
            .map(|(_, score)| score.account)
    }

    fn realm_left(&mut self) {
        self.placed.clear();
        self.tries = 0;
    }

    /// Once a game is over (played or given up): the results show, then the vote for the next
    /// one, or, after the last, the finale between the first two of `members`.
    fn after_game(
        &mut self,
        members: &[Uuid],
        catalogue: &Catalogue,
        rng: &mut impl Rng,
    ) -> Outcome {
        self.stage = NightStage::Results;
        self.current = None;
        self.votes.clear();
        self.ready.clear();
        self.voted_at = None;
        self.options.clear();
        if (self.played.len() as u32) < NIGHT_GAMES {
            let eligible = eligible(catalogue, members.len() as u32);
            self.options = draw_options(&eligible, &self.played, rng);
        }
        if self.options.is_empty() {
            self.finale = finale_game(catalogue);
            let mut standings = self.standings(members);
            // a tie for the second place is drawn
            if let Some(&(_, second)) = standings.get(1) {
                let points = second.points;
                let tied: Vec<usize> = (1..standings.len())
                    .filter(|&at| standings[at].1.points == points)
                    .collect();
                if let Some(&chosen) = tied.choose(rng) {
                    standings.swap(1, chosen);
                }
            }
            self.finalists = standings
                .iter()
                .take(2)
                .map(|(_, score)| score.account)
                .collect();
        }
        Outcome {
            restart: true,
            ..Outcome::default()
        }
    }

    /// The night is won by `winner`, or by no one: its podium shows.
    fn crown(&mut self, winner: Option<Uuid>) -> Outcome {
        self.stage = NightStage::Podium;
        self.current = None;
        self.in_finale = false;
        self.ready.clear();
        self.winner = winner;
        let name = winner
            .and_then(|winner| self.scores.iter().find(|score| score.account == winner))
            .map(|score| score.name.clone());
        Outcome {
            notices: name
                .map(|name| PartyText::new("game_night.winner", &[&name]))
                .into_iter()
                .collect(),
            crown: winner,
            podium: if self.played.is_empty() {
                Vec::new()
            } else {
                self.scores.iter().map(|score| score.account).collect()
            },
            restart: true,
            ended: false,
        }
    }

    /// The group was placed: `placed` go to the instance.
    pub fn placed(&mut self, placed: Vec<Uuid>) {
        self.stage = NightStage::Playing;
        self.placed = placed;
        self.tries += 1;
    }

    /// The seconds the current stage lasts, `elapsed` into it.
    pub fn seconds_left(&self, elapsed: f64) -> f64 {
        let length = match self.stage {
            NightStage::Results => RESULTS_SECS,
            NightStage::Vote => match self.voted_at {
                Some(at) => VOTE_SECS.min(at + VOTED_SECS),
                None => VOTE_SECS,
            },
            NightStage::Finale => FINALE_SECS,
            NightStage::Podium => PODIUM_SECS,
            NightStage::Moving | NightStage::Playing => return 0.0,
        };
        (length - elapsed).max(0.0)
    }

    /// Moves the night on, `elapsed` seconds into its stage, with `online` the members on the
    /// network now and `present` whether one placed in the current game's instance is there.
    pub fn advance(
        &mut self,
        elapsed: f64,
        online: &[Uuid],
        present: bool,
        catalogue: &Catalogue,
        rng: &mut impl Rng,
    ) -> Outcome {
        let all =
            |of: &[Uuid]| !online.is_empty() && online.iter().all(|member| of.contains(member));
        let voters: Vec<Uuid> = self.votes.iter().map(|(account, _)| *account).collect();
        if self.stage == NightStage::Vote && self.voted_at.is_none() && all(&voters) {
            self.voted_at = Some(elapsed);
        }
        let over = self.seconds_left(elapsed) <= 0.0 || all(&self.ready);
        match self.stage {
            NightStage::Moving if elapsed >= MOVING_SECS => self.give_up(online, catalogue, rng),
            NightStage::Playing if !present && elapsed >= ABSENT_SECS => {
                if self.tries < TRIES {
                    self.stage = NightStage::Moving;
                    Outcome {
                        restart: true,
                        ..Outcome::default()
                    }
                } else {
                    self.give_up(online, catalogue, rng)
                }
            }
            NightStage::Results if over => {
                self.stage = if self.options.is_empty() {
                    NightStage::Finale
                } else {
                    NightStage::Vote
                };
                Outcome {
                    restart: true,
                    ..Outcome::default()
                }
            }
            NightStage::Vote if over => {
                let game = tally(&self.options, &self.votes, rng);
                self.next(game)
            }
            NightStage::Finale if over => {
                let finalists = self
                    .finalists
                    .iter()
                    .filter(|finalist| online.contains(finalist))
                    .count();
                match self.finale.clone() {
                    Some(finale) if finalists == 2 => {
                        self.in_finale = true;
                        self.ready.clear();
                        self.stage = NightStage::Moving;
                        self.current = Some(finale.clone());
                        let names: Vec<String> = self
                            .finalists
                            .iter()
                            .filter_map(|finalist| {
                                self.scores.iter().find(|score| score.account == *finalist)
                            })
                            .map(|score| score.name.clone())
                            .collect();
                        let (first, second) = (
                            names.first().cloned().unwrap_or_default(),
                            names.get(1).cloned().unwrap_or_default(),
                        );
                        Outcome {
                            notices: vec![PartyText::new(
                                "game_night.finale",
                                &[&first, &second, &name_key(&finale)],
                            )],
                            restart: true,
                            ..Outcome::default()
                        }
                    }
                    // no duel, or a finalist away: the first of the standings wins
                    _ => {
                        let winner = self.leader_of(online);
                        self.crown(winner)
                    }
                }
            }
            NightStage::Podium if over => Outcome {
                ended: true,
                ..Outcome::default()
            },
            _ => Outcome::default(),
        }
    }

    /// The group goes to `game`, the next of the night, or to the finale when none.
    fn next(&mut self, game: Option<String>) -> Outcome {
        self.votes.clear();
        self.ready.clear();
        self.voted_at = None;
        self.options.clear();
        let Some(game) = game else {
            self.stage = NightStage::Finale;
            return Outcome {
                restart: true,
                ..Outcome::default()
            };
        };
        self.played.push(game.clone());
        self.current = Some(game.clone());
        self.stage = NightStage::Moving;
        let number = self.number();
        Outcome {
            notices: vec![PartyText::new(
                "game_night.game",
                &[
                    &number.to_string(),
                    &name_key(&game),
                    &times(multiplier(number)),
                ],
            )],
            restart: true,
            ..Outcome::default()
        }
    }

    /// The current game could not be played: no points, the night goes on (a finale given up
    /// crowns the first of the standings).
    fn give_up(&mut self, online: &[Uuid], catalogue: &Catalogue, rng: &mut impl Rng) -> Outcome {
        self.realm_left();
        if self.in_finale {
            let winner = self.leader_of(online);
            return self.crown(winner);
        }
        for score in &mut self.scores {
            score.gained = 0;
        }
        self.after_game(online, catalogue, rng)
    }

    /// What `account`, one of `online`, sees of the night, `elapsed` seconds into its stage.
    pub fn view(
        &self,
        account: Uuid,
        members: &[Uuid],
        online: &[Uuid],
        elapsed: f64,
    ) -> NightView {
        let name_of = |account: &Uuid| {
            self.scores
                .iter()
                .find(|score| score.account == *account)
                .map(|score| score.name.clone())
        };
        let multiplier = match self.stage {
            _ if self.in_finale => 0,
            NightStage::Moving | NightStage::Playing => multiplier(self.number()),
            NightStage::Results | NightStage::Vote if !self.options.is_empty() => {
                multiplier(self.number() + 1)
            }
            _ => 0,
        };
        NightView {
            stage: self.stage,
            game: self.number(),
            current: self.current.clone(),
            multiplier,
            standings: self
                .standings(members)
                .into_iter()
                .map(|(at, score)| NightScore {
                    account: score.account,
                    name: score.name.clone(),
                    points: score.points,
                    gained: score.gained,
                    color: COLOURS[at % COLOURS.len()],
                })
                .collect(),
            options: self
                .options
                .iter()
                .enumerate()
                .map(|(at, game)| NightOption {
                    game: game.clone(),
                    votes: self
                        .votes
                        .iter()
                        .filter(|(_, choice)| usize::from(*choice) == at + 1)
                        .count() as u32,
                })
                .collect(),
            vote: self
                .votes
                .iter()
                .find(|(voter, _)| *voter == account)
                .map(|(_, choice)| *choice),
            ready: self.ready.contains(&account),
            players: online.len() as u32,
            seconds: self.seconds_left(elapsed).ceil() as u32,
            finale: self
                .finale
                .clone()
                .filter(|_| matches!(self.stage, NightStage::Finale) || self.in_finale),
            finalists: if matches!(self.stage, NightStage::Finale) || self.in_finale {
                self.finalists.iter().filter_map(name_of).collect()
            } else {
                Vec::new()
            },
            winner: self.winner.as_ref().and_then(name_of),
        }
    }
}

/// A night as the hub keeps it: its state, the instance it plays in, and how long its stage
/// has lasted.
struct Stored {
    night: Night,
    realm: Option<Uuid>,
    elapsed: f64,
}

async fn load(
    tx: &mut Transaction<'_, Postgres>,
    party: Uuid,
) -> Result<Option<Stored>, sqlx::Error> {
    let row: Option<(Json<Night>, Option<Uuid>, f64)> = sqlx::query_as(
        "SELECT state, realm_id, extract(epoch FROM now() - stage_at)::float8 \
         FROM network_nights WHERE party_id = $1",
    )
    .bind(party)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(night, realm, elapsed)| Stored {
        night: night.0,
        realm,
        elapsed,
    }))
}

async fn save(
    tx: &mut Transaction<'_, Postgres>,
    party: Uuid,
    stored: &Stored,
    restart: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE network_nights SET state = $2, realm_id = $3, \
             stage_at = CASE WHEN $4 THEN now() ELSE stage_at END \
         WHERE party_id = $1",
    )
    .bind(party)
    .bind(Json(&stored.night))
    .bind(stored.realm)
    .bind(restart)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Tells every member of `members` of `outcome`, crowns its winner, and ends the night when it
/// ended.
async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    party: Uuid,
    members: &[Member],
    stored: &Stored,
    outcome: &Outcome,
) -> Result<(), sqlx::Error> {
    for text in &outcome.notices {
        let notice = PartyNotice {
            chat: text.clone(),
            action_bar: None,
        };
        for member in members {
            parties::notify(tx, member.account, &notice).await?;
        }
    }
    if let Some(winner) = outcome.crown {
        sqlx::query(
            "INSERT INTO network_crowns (account_id, expires_at) \
             VALUES ($1, now() + $2 * interval '1 day') \
             ON CONFLICT (account_id) DO UPDATE SET won_at = now(), \
                 expires_at = EXCLUDED.expires_at",
        )
        .bind(winner)
        .bind(CROWN_DAYS as f64)
        .execute(&mut **tx)
        .await?;
    }
    // the experience of the night, and its trophies, told to each of its players
    let gains = progression::credit_night(tx, &outcome.podium, outcome.crown).await?;
    for gain in gains {
        let xp = gain.xp.to_string();
        let mut lines = vec![PartyText::new("progress.night_xp", &[&xp])];
        for trophy in &gain.trophies {
            let name = format!("trophy.{}", trophy.id);
            lines.push(PartyText::new("progress.trophy", &[&name]));
        }
        for chat in lines {
            let notice = PartyNotice {
                chat,
                action_bar: None,
            };
            parties::notify(tx, gain.account, &notice).await?;
        }
    }
    if outcome.ended {
        // told on the web admin's feed, with the size of the group
        let winner: Option<String> = match outcome.crown {
            Some(winner) => {
                sqlx::query_scalar("SELECT display_name FROM accounts WHERE id = $1")
                    .bind(winner)
                    .fetch_optional(&mut **tx)
                    .await?
            }
            None => None,
        };
        let text = match &winner {
            Some(name) => format!(
                "Game Night over: {name} wins the crown, among {} players",
                members.len()
            ),
            None => format!("Game Night over, among {} players", members.len()),
        };
        let data = serde_json::json!({ "party": party, "winner": outcome.crown, "players": members.len() });
        crate::feed::push(tx, "night", &text, data).await?;
        sqlx::query("DELETE FROM network_nights WHERE party_id = $1")
            .bind(party)
            .execute(&mut **tx)
            .await?;
    } else {
        save(tx, party, stored, outcome.restart).await?;
    }
    Ok(())
}

fn online(members: &[Member]) -> Vec<Uuid> {
    members
        .iter()
        .filter(|member| member.place != PartyPlace::Offline)
        .map(|member| member.account)
        .collect()
}

fn accounts(members: &[Member]) -> Vec<Uuid> {
    members.iter().map(|member| member.account).collect()
}

/// Moves the night of `party`, of `members`, on, in `tx` which holds the groups' lock: what
/// each member sees of it, by account, and whether the group must be placed in a game. None
/// without a night.
pub(super) async fn tick(
    tx: &mut Transaction<'_, Postgres>,
    catalogue: &Catalogue,
    party: Uuid,
    members: &[Member],
) -> Result<Option<(Vec<(Uuid, NightView)>, bool)>, sqlx::Error> {
    let Some(mut stored) = load(tx, party).await? else {
        return Ok(None);
    };
    let online = online(members);
    let present = stored.night.placed.iter().any(|placed| {
        members.iter().any(|member| {
            member.account == *placed && member.realm.is_some() && member.realm == stored.realm
        })
    });
    stored.night.join(members);
    let outcome = {
        let mut rng = rand::thread_rng();
        stored
            .night
            .advance(stored.elapsed, &online, present, catalogue, &mut rng)
    };
    if stored.night.stage != NightStage::Playing {
        stored.realm = None;
    }
    apply(tx, party, members, &stored, &outcome).await?;
    if outcome.ended {
        return Ok(None);
    }
    let elapsed = if outcome.restart { 0.0 } else { stored.elapsed };
    let everyone = accounts(members);
    let views = members
        .iter()
        .map(|member| {
            let view = stored
                .night
                .view(member.account, &everyone, &online, elapsed);
            (member.account, view)
        })
        .collect();
    Ok(Some((views, stored.night.stage == NightStage::Moving)))
}

fn line(key: &str, args: &[&str]) -> Vec<PartyText> {
    vec![PartyText::new(key, args)]
}

/// Runs a `/night` of `account` (`command` is one of the night's), in `tx` which holds the
/// groups' lock, from a lobby when `in_lobby`: the lines told to it.
pub(super) async fn command(
    tx: &mut Transaction<'_, Postgres>,
    catalogue: &Catalogue,
    account: Uuid,
    in_lobby: bool,
    command: NightCommand,
) -> Result<Vec<PartyText>, sqlx::Error> {
    let Some(party) = parties::party_of(tx, account).await? else {
        return Ok(line("game_night.no_group", &[]));
    };
    let members = parties::members(tx, party).await?;
    let leader = members.iter().find(|member| member.leader);
    let stored = load(tx, party).await?;
    match (command, stored) {
        (NightCommand::Start, Some(_)) => Ok(line("game_night.already", &[])),
        (NightCommand::Start, None) => {
            let Some(leader) = leader.filter(|leader| leader.account == account) else {
                let name = leader.map_or("", |leader| leader.name.as_str());
                return Ok(line("game_night.not_leader", &[name]));
            };
            if !in_lobby {
                return Ok(line("game_night.not_lobby", &[]));
            }
            let online = online(&members);
            if online.len() < 2 {
                return Ok(line("game_night.alone", &[]));
            }
            let eligible = eligible(catalogue, online.len() as u32);
            let Some(first) = eligible.choose(&mut rand::thread_rng()).cloned() else {
                return Ok(line("game_night.no_games", &[]));
            };
            // the leader first: Braise
            let mut ordered: Vec<Member> = vec![leader.clone()];
            ordered.extend(members.iter().filter(|member| !member.leader).cloned());
            let night = Night::new(&ordered, first.clone());
            sqlx::query("INSERT INTO network_nights (party_id, state) VALUES ($1, $2)")
                .bind(party)
                .bind(Json(&night))
                .execute(&mut **tx)
                .await?;
            let started = PartyText::new("game_night.started", &[&leader.name]);
            let game = PartyText::new(
                "game_night.game",
                &["1", &name_key(&first), &times(multiplier(1))],
            );
            for member in &members {
                for text in [&started, &game] {
                    let notice = PartyNotice {
                        chat: text.clone(),
                        action_bar: None,
                    };
                    parties::notify(tx, member.account, &notice).await?;
                }
            }
            Ok(Vec::new())
        }
        (_, None) => Ok(line("game_night.none", &[])),
        (NightCommand::Stop, Some(_)) => {
            let Some(leader) = leader.filter(|leader| leader.account == account) else {
                let name = leader.map_or("", |leader| leader.name.as_str());
                return Ok(line("game_night.not_leader", &[name]));
            };
            sqlx::query("DELETE FROM network_nights WHERE party_id = $1")
                .bind(party)
                .execute(&mut **tx)
                .await?;
            let notice = PartyNotice {
                chat: PartyText::new("game_night.stopped", &[&leader.name]),
                action_bar: None,
            };
            for member in &members {
                parties::notify(tx, member.account, &notice).await?;
            }
            Ok(Vec::new())
        }
        (NightCommand::Vote(choice), Some(mut stored)) => {
            if stored.night.stage != NightStage::Vote {
                return Ok(line("game_night.no_vote", &[]));
            }
            let Some(game) = usize::from(choice)
                .checked_sub(1)
                .and_then(|at| stored.night.options.get(at))
                .cloned()
            else {
                let count = stored.night.options.len().to_string();
                return Ok(line("game_night.vote.bad", &[&count]));
            };
            stored.night.votes.retain(|(voter, _)| *voter != account);
            stored.night.votes.push((account, choice));
            save(tx, party, &stored, false).await?;
            Ok(line("game_night.voted", &[&name_key(&game)]))
        }
        (NightCommand::Ready, Some(mut stored)) => {
            if !stored.night.stage.shows_standings() {
                return Ok(line("game_night.not_now", &[]));
            }
            if !stored.night.ready.contains(&account) {
                stored.night.ready.push(account);
                save(tx, party, &stored, false).await?;
            }
            Ok(Vec::new())
        }
    }
}

/// What a player asks of its group's night.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NightCommand {
    Start,
    Vote(u8),
    Ready,
    Stop,
}

/// The accounts of `accounts` that wear a crown now.
pub(super) async fn crowned(
    tx: &mut Transaction<'_, Postgres>,
    accounts: &[Uuid],
) -> Result<HashSet<Uuid>, sqlx::Error> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT account_id FROM network_crowns WHERE account_id = ANY($1) AND expires_at > now()",
    )
    .bind(accounts)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Places the group of `party` in an instance of the current game of its night, as the queue
/// of a group does but for every member who can go, the leader too: each gets its place through
/// its server (`network_party_moves`). When no instance has room, one starts, and the next call
/// places the group there.
pub async fn place(state: &AppState, party: Uuid) -> Result<(), AppError> {
    let hosting = &state.realms;
    let mut tx = state.db.begin().await?;
    parties::lock_parties(&mut tx).await?;
    let Some(mut stored) = load(&mut tx, party).await? else {
        return Ok(());
    };
    let (NightStage::Moving, Some(game)) = (stored.night.stage, stored.night.current.clone())
    else {
        return Ok(());
    };
    let Some(max_players) = hosting.games.get().game(&game).map(|game| game.max_players) else {
        return Ok(());
    };
    let members = parties::members(&mut tx, party).await?;
    let in_finale = stored.night.in_finale;
    let movers: Vec<&Member> = members
        .iter()
        .filter(|member| member.place != PartyPlace::Offline && !member.playing)
        .filter(|member| !in_finale || stored.night.finalists.contains(&member.account))
        .collect();
    if movers.is_empty() {
        return Ok(());
    }
    let size = (movers.len() as u32).min(max_players);
    let movers = &movers[..size as usize];
    super::lock_slots(&mut tx).await?;
    let instances: Vec<super::InstanceRow> = sqlx::query_as(
        "SELECT r.id, r.state, r.slot, \
             r.players + (SELECT count(*) FROM network_party_moves m WHERE m.realm_id = r.id)::int, \
             r.phase, r.token_hash, r.max_players FROM realms r \
         WHERE r.kind = 'game' AND r.game = $1 AND r.state IN ('starting', 'running') \
             AND r.slot IS NOT NULL AND r.token_hash IS NOT NULL",
    )
    .bind(&game)
    .fetch_all(&mut *tx)
    .await?;
    let waiting = |phase: &Option<String>| phase.as_deref().is_none_or(|phase| phase == "waiting");
    let candidates: Vec<parties::Candidate> = instances
        .iter()
        .map(
            |(id, state, slot, players, phase, _, told)| parties::Candidate {
                open: state == "running" && waiting(phase),
                players: u32::try_from(*players).unwrap_or(u32::MAX),
                members_there: movers
                    .iter()
                    .filter(|member| member.realm == Some(*id))
                    .count() as u32,
                slot: *slot,
                max_players: told.and_then(|told| u32::try_from(told).ok()),
            },
        )
        .collect();
    if let Some((id, _, slot, _, _, token_hash, _)) =
        parties::choose_instance(&candidates, size, max_players).map(|at| &instances[at])
    {
        for member in movers.iter().filter(|member| member.realm != Some(*id)) {
            let address = RealmAddress {
                host: hosting.host.clone(),
                port: hosting.game_port(*slot),
                connect_token: super::netcode::token(hosting, token_hash, *slot, member.account),
            };
            parties::move_to(&mut tx, member.account, *id, &address).await?;
        }
        stored
            .night
            .placed(movers.iter().map(|member| member.account).collect());
        stored.realm = Some(*id);
        save(&mut tx, party, &stored, true).await?;
        tx.commit().await?;
        return Ok(());
    }
    if instances
        .iter()
        .any(|(_, state, _, _, phase, _, _)| state == "starting" && waiting(phase))
    {
        return Ok(());
    }
    if state
        .updates
        .as_deref()
        .is_some_and(crate::update::Updates::busy)
    {
        return Ok(());
    }
    let claim = super::claim_instance(&mut tx, hosting, RealmKind::Game, Some(&game))
        .await
        .map_err(super::full_when_no_slot)?;
    tx.commit().await?;
    let state = state.clone();
    tokio::spawn(async move { realms::launch(&state, claim).await })
        .await
        .map_err(|_| realms::internal())??;
    Ok(())
}

/// The results of a round of `game` played in the instance `realm`: the points of the nights
/// whose group played it there.
pub async fn results(
    state: &AppState,
    realm: Uuid,
    game: &str,
    results: &[GameResult],
) -> Result<(), AppError> {
    let mut tx = state.db.begin().await?;
    parties::lock_parties(&mut tx).await?;
    let playing: Vec<Uuid> =
        sqlx::query_scalar("SELECT party_id FROM network_nights WHERE realm_id = $1")
            .bind(realm)
            .fetch_all(&mut *tx)
            .await?;
    for party in playing {
        let Some(mut stored) = load(&mut tx, party).await? else {
            continue;
        };
        if stored.night.stage != NightStage::Playing
            || stored.night.current.as_deref() != Some(game)
        {
            continue;
        }
        let members = parties::members(&mut tx, party).await?;
        let placements: Vec<(Uuid, u32)> = results
            .iter()
            .map(|result| (result.account, result.placement))
            .collect();
        // the next games are drawn for, and the finale played by, those online
        let mut playing = online(&members);
        if playing.is_empty() {
            playing = accounts(&members);
        }
        let outcome = {
            let mut rng = rand::thread_rng();
            stored
                .night
                .score(&placements, &playing, &state.realms.games.get(), &mut rng)
        };
        stored.realm = None;
        apply(&mut tx, party, &members, &stored, &outcome).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use rand::{rngs::StdRng, SeedableRng};

    use super::*;

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn member(n: u128) -> Member {
        Member {
            account: id(n),
            name: format!("P{n}"),
            leader: n == 1,
            place: PartyPlace::Lobby,
            realm: None,
            playing: false,
        }
    }

    fn catalogue(games: &[(&str, u32, u32)]) -> Catalogue {
        let text: String = games
            .iter()
            .map(|(id, min, max)| {
                format!("[[games]]\nid = \"{id}\"\nname = \"N\"\nmin_players = {min}\nmax_players = {max}\n")
            })
            .collect();
        Catalogue::parse(&text).unwrap()
    }

    #[test]
    fn the_multiplier_rises_from_x1_to_x2() {
        let multipliers: Vec<u32> = (1..=NIGHT_GAMES).map(multiplier).collect();
        assert_eq!(multipliers, [100, 100, 150, 150, 200]);
        assert_eq!(times(150), "game_night.x150");
    }

    #[test]
    fn the_points_go_from_the_first_to_the_last_and_a_tie_shares_its_rank() {
        assert_eq!(base_points(1, 2), 100);
        assert_eq!(base_points(2, 2), 50);
        let four: Vec<u32> = (1..=4).map(|rank| base_points(rank, 4)).collect();
        assert_eq!(four, [100, 83, 67, 50]);
        assert_eq!(base_points(1, 1), 100);
        // placements among strangers: the members' own ranks
        let ranked = ranks(&[(id(1), 5), (id(2), 2), (id(3), 2)]);
        assert_eq!(ranked, [(id(1), 3), (id(2), 1), (id(3), 1)]);
    }

    #[test]
    fn the_games_are_drawn_for_the_size_of_the_group() {
        let catalogue = catalogue(&[
            ("floor", 2, 12),
            ("course", 1, 16),
            ("wall", 4, 16),
            ("arena", 2, 8),
        ]);
        // at two, the wall (four at least here) and the finale's game are left out
        assert_eq!(eligible(&catalogue, 2), ["floor", "course"]);
        assert_eq!(eligible(&catalogue, 4), ["floor", "course", "wall"]);
        assert_eq!(eligible(&catalogue, 1), ["course"]);
        // the games not played yet first, three at most
        let many = ["a", "b", "c", "d"].map(String::from);
        let played = ["a", "b"].map(String::from);
        let options = draw_options(&many, &played, &mut rng());
        assert_eq!(options.len(), OPTIONS);
        assert!(options.contains(&"c".to_string()) && options.contains(&"d".to_string()));
        // fewer games than options: each once
        let two = draw_options(&many[..2], &[], &mut rng());
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn the_finale_is_the_cage_or_the_best_duel_there_is() {
        let with = catalogue(&[("floor", 2, 12), ("arena", 2, 8)]);
        assert_eq!(finale_game(&with).as_deref(), Some("arena"));
        let without = catalogue(&[("course", 1, 16), ("wall", 1, 8), ("floor", 2, 12)]);
        assert_eq!(finale_game(&without).as_deref(), Some("floor"));
        let other = catalogue(&[("arena", 4, 16), ("course", 1, 16)]);
        assert_eq!(finale_game(&other).as_deref(), Some("course"));
        assert_eq!(finale_game(&catalogue(&[("arena", 4, 16)])), None);
    }

    #[test]
    fn a_vote_takes_the_most_votes_and_draws_a_tie() {
        let options = ["a", "b", "c"].map(String::from);
        let votes = [(id(1), 2), (id(2), 2), (id(3), 1)];
        assert_eq!(tally(&options, &votes, &mut rng()).as_deref(), Some("b"));
        let tied = [(id(1), 1), (id(2), 3)];
        let mut drawn = HashSet::new();
        let mut rng = rng();
        for _ in 0..40 {
            drawn.insert(tally(&options, &tied, &mut rng).unwrap());
        }
        assert_eq!(drawn, HashSet::from(["a".to_string(), "c".to_string()]));
        assert_eq!(tally(&[], &votes, &mut rng), None);
    }

    /// Plays a whole night of two, `wins` the account that wins each game: the standings, the
    /// finalists and the winner.
    #[test]
    fn a_night_of_two_plays_five_games_then_a_finale_whose_winner_is_crowned() {
        let catalogue = catalogue(&[
            ("floor", 2, 12),
            ("course", 1, 16),
            ("arena", 4, 16),
            ("replica", 1, 8),
            ("wall", 1, 8),
        ]);
        let mut rng = rng();
        let members = [member(1), member(2)];
        let everyone = [id(1), id(2)];
        let mut night = Night::new(&members, "floor".to_string());
        assert_eq!(night.stage, NightStage::Moving);
        // the first game: P1 wins it
        night.placed(everyone.to_vec());
        let outcome = night.score(&[(id(1), 1), (id(2), 2)], &everyone, &catalogue, &mut rng);
        assert!(outcome.restart);
        assert_eq!(night.stage, NightStage::Results);
        assert_eq!(
            night.scores.iter().map(|s| s.points).collect::<Vec<_>>(),
            [100, 50]
        );
        // three options for two, the arena left out
        assert_eq!(night.options.len(), 3);
        assert!(!night.options.contains(&"arena".to_string()));
        // the results show, then the vote
        assert_eq!(
            night.advance(1.0, &everyone, false, &catalogue, &mut rng),
            Outcome::default()
        );
        night.advance(RESULTS_SECS, &everyone, false, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Vote);
        let view = night.view(id(1), &everyone, &everyone, 0.0);
        assert_eq!((view.game, view.multiplier, view.seconds), (1, 100, 25));
        // both vote for the second option: the vote closes 5 s later
        let chosen = night.options[1].clone();
        night.votes = vec![(id(1), 2), (id(2), 2)];
        night.advance(3.0, &everyone, false, &catalogue, &mut rng);
        assert_eq!(night.voted_at, Some(3.0));
        assert_eq!(night.seconds_left(3.0), VOTED_SECS);
        let outcome = night.advance(8.0, &everyone, false, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Moving);
        assert_eq!(night.current.as_ref(), Some(&chosen));
        assert_eq!(
            outcome.notices,
            [PartyText::new(
                "game_night.game",
                &["2", &format!("{chosen}.name"), "game_night.x100"]
            )]
        );
        // games 2 to 5: P2 wins them all, at x1, x1.5, x1.5, x2
        for number in 2..=NIGHT_GAMES {
            night.placed(everyone.to_vec());
            night.score(&[(id(2), 1), (id(1), 2)], &everyone, &catalogue, &mut rng);
            if number < NIGHT_GAMES {
                night.advance(RESULTS_SECS, &everyone, false, &catalogue, &mut rng);
                // every one ready: the vote closes at once
                night.ready = everyone.to_vec();
                night.advance(0.0, &everyone, false, &catalogue, &mut rng);
                assert_eq!(night.stage, NightStage::Moving);
            }
        }
        // P2: 50 + 100 + 150 + 150 + 200; P1: 100 + 50 + 75 + 75 + 100
        assert_eq!(
            night.scores.iter().map(|s| s.points).collect::<Vec<_>>(),
            [400, 650]
        );
        assert!(night.options.is_empty());
        assert_eq!(night.finalists, [id(2), id(1)]);
        assert_eq!(
            night.finale.as_deref(),
            Some("floor"),
            "no arena for two: the best duel"
        );
        night.advance(RESULTS_SECS, &everyone, false, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Finale);
        let view = night.view(id(1), &everyone, &everyone, 0.0);
        assert_eq!(view.finalists, ["P2", "P1"]);
        let outcome = night.advance(FINALE_SECS, &everyone, false, &catalogue, &mut rng);
        assert_eq!((night.stage, night.in_finale), (NightStage::Moving, true));
        assert_eq!(
            outcome.notices,
            [PartyText::new(
                "game_night.finale",
                &["P2", "P1", "floor.name"]
            )]
        );
        // the finale: P1 wins it, and the night, though behind
        night.placed(everyone.to_vec());
        let outcome = night.score(&[(id(1), 1), (id(2), 2)], &everyone, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Podium);
        assert_eq!(outcome.crown, Some(id(1)));
        assert_eq!(
            outcome.notices,
            [PartyText::new("game_night.winner", &["P1"])]
        );
        assert_eq!(
            night
                .view(id(2), &everyone, &everyone, 0.0)
                .winner
                .as_deref(),
            Some("P1")
        );
        let outcome = night.advance(PODIUM_SECS, &everyone, false, &catalogue, &mut rng);
        assert!(outcome.ended);
    }

    #[test]
    fn a_game_no_one_reaches_is_placed_again_then_given_up() {
        let catalogue = catalogue(&[("floor", 2, 12), ("course", 1, 16)]);
        let mut rng = rng();
        let everyone = [id(1), id(2)];
        let mut night = Night::new(&[member(1), member(2)], "floor".to_string());
        night.placed(everyone.to_vec());
        // someone there: it waits
        night.advance(ABSENT_SECS, &everyone, true, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Playing);
        night.advance(ABSENT_SECS, &everyone, false, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Moving, "placed again");
        night.placed(everyone.to_vec());
        night.advance(ABSENT_SECS, &everyone, false, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Results, "given up: no points");
        assert!(night.scores.iter().all(|score| score.points == 0));
        assert_eq!(night.played, ["floor"]);
    }

    #[test]
    fn a_finalist_away_leaves_the_night_to_the_first_of_the_standings() {
        let catalogue = catalogue(&[("floor", 2, 12)]);
        let mut rng = rng();
        let mut night = Night::new(&[member(1), member(2), member(3)], "floor".to_string());
        night.played = vec!["floor".to_string(); NIGHT_GAMES as usize];
        night.placed(vec![id(1), id(2), id(3)]);
        night.score(
            &[(id(3), 1), (id(1), 2), (id(2), 3)],
            &[id(1), id(2), id(3)],
            &catalogue,
            &mut rng,
        );
        assert_eq!(night.finalists, [id(3), id(1)]);
        night.advance(RESULTS_SECS, &[id(1), id(2)], false, &catalogue, &mut rng);
        // P3 left: P1 and P2 are online, P3 led
        let outcome = night.advance(FINALE_SECS, &[id(1), id(2)], false, &catalogue, &mut rng);
        assert_eq!(night.stage, NightStage::Podium);
        assert_eq!(outcome.crown, Some(id(1)), "the first of those online");
    }
}
