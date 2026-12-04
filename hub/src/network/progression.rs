//! The progression of the players of the official network, all of it counted here from what the
//! game instances report, so that no client can make it up: the experience of each round, which
//! makes the Braise level ([`rustcraft_protocol::progression`]); the trophies, three tiers for
//! each game ([`TROPHIES`]); and the challenges, three a day for each player ([`DAILY`]) and one a
//! week for each two members of a group ([`DUO`]), which give experience and shards. Nothing of
//! it is bought: the shards buy only looks, later.
//!
//! A round ([`credit_round`]) gives experience for taking part, for its placement among several
//! players, for a finish and for a win ([`round_xp`]), as much again when its game is the
//! featured mode of the week of a season ([`super::seasons`]), then for the challenges it
//! completed; all of it climbs the track of the season running too. The trophies follow from the
//! round, from the records of the player and from its level. A Game Night ([`credit_night`])
//! gives its own when its podium shows. The days and the weeks of the
//! challenges are those of UTC, a week from its Monday; which ones a player gets is drawn from
//! its account and the day, the same for the whole day, so that nothing of it is stored until it
//! is completed.

use std::collections::{BTreeMap, HashMap, HashSet};

use rustcraft_protocol::{
    api::{Challenge, GameResult, RoundProgress, SeasonProgress, Trophy, TrophyTier, XpLine},
    progression::level_of,
    season::shards_between,
};
use sha2::{Digest, Sha256};
use sqlx::{types::Json, PgConnection};
use time::Date;
use uuid::Uuid;

use super::seasons::{self, Now};

/// The experience of a round: for taking part, for the placement (the first of several gets it
/// all, the last none, those between a share), for finishing a race, and for a win.
pub const PARTICIPATION_XP: u32 = 20;
pub const PLACEMENT_XP: u32 = 20;
pub const FINISH_XP: u32 = 10;
pub const WIN_XP: u32 = 30;
/// The experience of a Game Night for each player of its standings, and the more of its winner.
pub const NIGHT_XP: u32 = 75;
pub const NIGHT_WIN_XP: u32 = 75;
/// What a challenge of the day gives, and how many a player gets each day.
pub const DAILY_XP: u32 = 60;
pub const DAILY_SHARDS: u32 = 10;
pub const DAILY_CHALLENGES: usize = 3;
/// What the challenge of the week gives each of its two players.
pub const DUO_XP: u32 = 150;
pub const DUO_SHARDS: u32 = 30;

/// The `game` of the trophies of the network itself, and of those of the Game Night.
pub const NETWORK: &str = "network";
pub const NIGHT: &str = "night";

/// The experience of `lines`, all together.
fn total_xp(lines: &[XpLine]) -> u32 {
    lines.iter().map(|line| line.xp).sum()
}

fn line(reason: &str, xp: u32) -> XpLine {
    XpLine {
        reason: reason.to_string(),
        xp,
    }
}

/// The experience of `result` in a round of `players` players, by reason.
pub fn round_xp(result: &GameResult, players: usize) -> Vec<XpLine> {
    let mut lines = vec![line("progress.xp.participation", PARTICIPATION_XP)];
    if players >= 2 {
        let behind = players.saturating_sub(result.placement as usize) as u32;
        let xp = PLACEMENT_XP * behind / (players as u32 - 1);
        if xp > 0 {
            lines.push(line("progress.xp.placement", xp.min(PLACEMENT_XP)));
        }
    }
    if result.time_ms.is_some() {
        lines.push(line("progress.xp.finish", FINISH_XP));
    }
    if result.won {
        lines.push(line("progress.xp.win", WIN_XP));
    }
    lines
}

/// What earns a trophy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// This many wins of its game, all rounds together.
    Wins(u32),
    /// A round of its game finished (a race, with a time).
    Finish,
    /// A round of its game finished in less than this many milliseconds.
    FinishUnder(u64),
    /// A round of its game in which the game counted at least this much of the stat.
    Stat(&'static str, i64),
    /// This many rounds played, all games together.
    Rounds(u32),
    /// This many different games played.
    Games(u32),
    /// This Braise level reached.
    Level(u32),
    /// This many Game Nights played to their podium, and won.
    NightsPlayed(u32),
    NightsWon(u32),
    /// A challenge of the week completed with a member of the group.
    Duo,
}

/// A trophy: its id (the keys `trophy.<id>` and `trophy.<id>.desc` of the language files), its
/// game (an id of the catalogue, [`NIGHT`] or [`NETWORK`]), its tier, and what earns it.
#[derive(Clone, Copy, Debug)]
pub struct TrophyDef {
    pub id: &'static str,
    pub game: &'static str,
    pub tier: TrophyTier,
    pub rule: Rule,
}

const fn trophy(id: &'static str, game: &'static str, tier: TrophyTier, rule: Rule) -> TrophyDef {
    TrophyDef {
        id,
        game,
        tier,
        rule,
    }
}

use Rule::*;
use TrophyTier::{Bronze, Gold, Silver};

/// The trophies of the network: three tiers for each game, by game, then the Game Night's and the
/// network's own. A game added to the catalogue gets its three here, with the stats its pack
/// reports (`GameResult::stats`); those of a game out of the catalogue do not show.
pub const TROPHIES: &[TrophyDef] = &[
    trophy("replica_win", "replica", Bronze, Wins(1)),
    trophy("replica_perfect", "replica", Silver, Stat("perfect", 1)),
    trophy("replica_flawless", "replica", Gold, Stat("perfect", 5)),
    trophy("wall_ten", "wall", Bronze, Stat("walls", 10)),
    trophy("wall_duel", "wall", Silver, Wins(1)),
    trophy("wall_forty", "wall", Gold, Stat("walls", 40)),
    trophy("firebrand_win", "firebrand", Bronze, Wins(1)),
    trophy(
        "firebrand_flawless",
        "firebrand",
        Silver,
        Stat("flawless", 1),
    ),
    trophy("firebrand_veteran", "firebrand", Gold, Wins(10)),
    trophy("floor_win", "floor", Bronze, Wins(1)),
    trophy("floor_sweep", "floor", Silver, Stat("rounds_won", 3)),
    trophy("floor_veteran", "floor", Gold, Wins(10)),
    trophy("front_win", "front", Bronze, Wins(1)),
    trophy("front_five", "front", Silver, Wins(5)),
    trophy("front_veteran", "front", Gold, Wins(10)),
    trophy("course_finish", "course", Bronze, Finish),
    trophy("course_fast", "course", Silver, FinishUnder(120_000)),
    trophy("course_blazing", "course", Gold, FinishUnder(60_000)),
    trophy("arena_win", "arena", Bronze, Wins(1)),
    // a duel ends at 4 rounds won, with one knock out a round at most: 4 is within a pair's reach
    trophy("arena_five", "arena", Silver, Stat("kills", 4)),
    trophy("arena_veteran", "arena", Gold, Wins(10)),
    trophy("pass_win", "pass", Bronze, Wins(1)),
    trophy("pass_hat_trick", "pass", Silver, Stat("goals", 3)),
    trophy("pass_veteran", "pass", Gold, Wins(10)),
    trophy("rail_win", "rail", Bronze, Wins(1)),
    trophy("rail_daredevil", "rail", Silver, Stat("shortcuts", 3)),
    trophy("rail_veteran", "rail", Gold, Wins(10)),
    trophy("trapline_win", "trapline", Bronze, Wins(1)),
    trophy("trapline_clean", "trapline", Silver, Stat("clean_runs", 1)),
    trophy("trapline_hunter", "trapline", Gold, Stat("catches", 8)),
    trophy("descent_climb", "descent", Bronze, Wins(1)),
    trophy("descent_rich", "descent", Silver, Stat("banked", 25)),
    trophy("descent_heart", "descent", Gold, Stat("guardians", 5)),
    trophy("bedwars_win", "bedwars", Bronze, Wins(1)),
    // a bed stands until 9:00: five kills before it falls is a duel fought well
    trophy("bedwars_kills", "bedwars", Silver, Stat("kills", 5)),
    trophy("bedwars_veteran", "bedwars", Gold, Wins(10)),
    trophy("night_played", NIGHT, Bronze, NightsPlayed(1)),
    trophy("night_won", NIGHT, Silver, NightsWon(1)),
    trophy("night_dynasty", NIGHT, Gold, NightsWon(5)),
    trophy("first_round", NETWORK, Bronze, Rounds(1)),
    trophy("six_games", NETWORK, Silver, Games(6)),
    trophy("level_10", NETWORK, Silver, Level(10)),
    trophy("duo", NETWORK, Silver, Duo),
    trophy("rounds_100", NETWORK, Gold, Rounds(100)),
    trophy("level_25", NETWORK, Gold, Level(25)),
];

/// What a player has done, which the trophies are earned from: the round just played (`game`
/// and `result`, none for a Game Night) and its records after it.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    pub game: Option<&'a str>,
    pub result: Option<&'a GameResult>,
    /// Its wins of `game`, this round's included.
    pub game_wins: u32,
    pub rounds: u32,
    pub games: u32,
    pub level: u32,
    pub nights_played: u32,
    pub nights_won: u32,
    pub duo: bool,
}

impl TrophyDef {
    /// Whether the trophy shows with the catalogue `games`: that of a game out of it does not.
    pub fn shown(&self, games: &[String]) -> bool {
        self.game == NIGHT || self.game == NETWORK || games.iter().any(|game| game == self.game)
    }

    pub fn earned(&self, facts: &Facts) -> bool {
        let in_game = facts.game == Some(self.game);
        let round = facts.result.filter(|_| in_game);
        match self.rule {
            Wins(wins) => in_game && facts.game_wins >= wins,
            Finish => round.is_some_and(|result| result.time_ms.is_some()),
            FinishUnder(ms) => round.is_some_and(|result| result.time_ms.is_some_and(|t| t < ms)),
            Stat(name, least) => {
                round.is_some_and(|result| result.stats.get(name).is_some_and(|v| *v >= least))
            }
            Rounds(rounds) => facts.rounds >= rounds,
            Games(games) => facts.games >= games,
            Level(level) => facts.level >= level,
            NightsPlayed(nights) => facts.nights_played >= nights,
            NightsWon(nights) => facts.nights_won >= nights,
            Duo => facts.duo,
        }
    }

    pub fn view(&self, unlocked: bool) -> Trophy {
        Trophy {
            id: self.id.to_string(),
            game: self.game.to_string(),
            tier: self.tier,
            unlocked,
        }
    }
}

/// The trophies `facts` earn that are not in `unlocked`.
pub fn newly_earned(facts: &Facts, unlocked: &HashSet<String>) -> Vec<&'static TrophyDef> {
    TROPHIES
        .iter()
        .filter(|trophy| !unlocked.contains(trophy.id) && trophy.earned(facts))
        .collect()
}

/// What a challenge counts, over the rounds of its day, or of its week for a duo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// Rounds played, wins, and different games played.
    Rounds,
    Wins,
    Games,
    /// Rounds played, and won, of its game.
    GameRounds,
    GameWins,
    /// Races of its game finished.
    Finishes,
    /// The sum of a stat over the rounds of its game.
    Stat(&'static str),
    /// For a duo: the rounds the two played together, the different games of them, the wins of
    /// the one of the two who won the fewer of them, and those of its game both finished.
    Together,
    TogetherGames,
    EachWins,
    BothFinish,
}

/// A challenge: its id (the key `challenge.<id>` of the language files), its game when it is of
/// one (none for `play_game`, whose game is drawn), its goal, and what it counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChallengeDef {
    pub id: &'static str,
    pub game: Option<&'static str>,
    pub goal: u32,
    pub measure: Measure,
}

const fn challenge(
    id: &'static str,
    game: Option<&'static str>,
    goal: u32,
    measure: Measure,
) -> ChallengeDef {
    ChallengeDef {
        id,
        game,
        goal,
        measure,
    }
}

/// The challenge of the day whose game is drawn among those of the catalogue.
pub const PLAY_GAME: &str = "play_game";

/// The challenges of the day, [`DAILY_CHALLENGES`] of which each player gets: those of a game out
/// of the catalogue are left out.
pub const DAILY: &[ChallengeDef] = &[
    challenge("rounds", None, 3, Measure::Rounds),
    challenge("wins", None, 2, Measure::Wins),
    challenge("games", None, 3, Measure::Games),
    challenge(PLAY_GAME, None, 2, Measure::GameRounds),
    challenge("course_finish", Some("course"), 1, Measure::Finishes),
    challenge(
        "replica_perfect",
        Some("replica"),
        1,
        Measure::Stat("perfect"),
    ),
    challenge("wall_walls", Some("wall"), 25, Measure::Stat("walls")),
    challenge("arena_kills", Some("arena"), 5, Measure::Stat("kills")),
    challenge(
        "floor_rounds",
        Some("floor"),
        3,
        Measure::Stat("rounds_won"),
    ),
    challenge("firebrand_win", Some("firebrand"), 1, Measure::GameWins),
    challenge("pass_goals", Some("pass"), 3, Measure::Stat("goals")),
    challenge(
        "descent_guardians",
        Some("descent"),
        3,
        Measure::Stat("guardians"),
    ),
    challenge("bedwars_beds", Some("bedwars"), 3, Measure::Stat("beds")),
];

/// The challenges of the week of two members of a group, one of which they get.
pub const DUO: &[ChallengeDef] = &[
    challenge("duo_rounds", None, 10, Measure::Together),
    challenge("duo_games", None, 4, Measure::TogetherGames),
    challenge("duo_rivals", None, 3, Measure::EachWins),
    challenge("duo_course", Some("course"), 2, Measure::BothFinish),
];

/// A challenge drawn for a player, or for two, with its game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub def: &'static ChallengeDef,
    pub game: Option<String>,
}

/// A number drawn from `seed`, the same each time.
fn draw(seed: &[&[u8]]) -> u64 {
    let mut hasher = Sha256::new();
    for part in seed {
        hasher.update(part);
    }
    let hash = hasher.finalize();
    u64::from_be_bytes(hash[..8].try_into().expect("8 bytes"))
}

/// The challenges of `pool` a game of `games` allows, each with its game.
fn candidates(pool: &'static [ChallengeDef], games: &[String], seed: &[&[u8]]) -> Vec<Drawn> {
    pool.iter()
        .filter_map(|def| {
            let game = match def.game {
                Some(game) => Some(games.iter().find(|known| *known == game)?.clone()),
                None if def.measure == Measure::GameRounds => {
                    let index =
                        draw(&[seed, &[def.id.as_bytes()]].concat()) % games.len().max(1) as u64;
                    Some(games.get(index as usize)?.clone())
                }
                None => None,
            };
            Some(Drawn { def, game })
        })
        .collect()
}

/// The challenges of the day `day` (its Julian day) of `account`, the games of the catalogue
/// being `games`.
pub fn daily(account: Uuid, day: i32, games: &[String]) -> Vec<Drawn> {
    let day = day.to_be_bytes();
    let seed: [&[u8]; 2] = [account.as_bytes(), &day];
    let mut drawn = candidates(DAILY, games, &seed);
    drawn.sort_by_key(|drawn| draw(&[&seed[..], &[drawn.def.id.as_bytes()]].concat()));
    drawn.truncate(DAILY_CHALLENGES);
    drawn
}

/// The challenge of the week `week` (the Julian day of its Monday) of the accounts `a` and `b`.
pub fn weekly(a: Uuid, b: Uuid, week: i32, games: &[String]) -> Option<Drawn> {
    let (a, b) = if a < b { (a, b) } else { (b, a) };
    let week = week.to_be_bytes();
    let seed: [&[u8]; 3] = [a.as_bytes(), b.as_bytes(), &week];
    candidates(DUO, games, &seed)
        .into_iter()
        .min_by_key(|drawn| draw(&[&seed[..], &[drawn.def.id.as_bytes()]].concat()))
}

/// A round of a player, as the challenges read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Round {
    pub run: Vec<u8>,
    pub game: String,
    pub won: bool,
    pub finished: bool,
    pub stats: BTreeMap<String, i64>,
}

/// A round two players played together: the wins and the finishes of each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shared {
    pub run: Vec<u8>,
    pub game: String,
    pub won: [bool; 2],
    pub finished: [bool; 2],
}

/// How far `drawn` is over `rounds`, up to its goal.
pub fn daily_progress(drawn: &Drawn, rounds: &[Round]) -> u32 {
    let of_game = || {
        rounds
            .iter()
            .filter(|round| Some(&round.game) == drawn.game.as_ref())
    };
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let progress = match drawn.def.measure {
        Measure::Rounds => count(rounds.len()),
        Measure::Wins => count(rounds.iter().filter(|round| round.won).count()),
        Measure::Games => {
            let games: HashSet<&str> = rounds.iter().map(|round| round.game.as_str()).collect();
            count(games.len())
        }
        Measure::GameRounds => count(of_game().count()),
        Measure::GameWins => count(of_game().filter(|round| round.won).count()),
        Measure::Finishes => count(of_game().filter(|round| round.finished).count()),
        Measure::Stat(name) => {
            let sum: i64 = of_game()
                .filter_map(|round| round.stats.get(name))
                .map(|value| (*value).max(0))
                .sum();
            u32::try_from(sum).unwrap_or(u32::MAX)
        }
        Measure::Together | Measure::TogetherGames | Measure::EachWins | Measure::BothFinish => 0,
    };
    progress.min(drawn.def.goal)
}

/// How far the challenge of the week `drawn` of two players is over the rounds they shared.
pub fn duo_progress(drawn: &Drawn, rounds: &[Shared]) -> u32 {
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let progress = match drawn.def.measure {
        Measure::Together => count(rounds.len()),
        Measure::TogetherGames => {
            let games: HashSet<&str> = rounds.iter().map(|round| round.game.as_str()).collect();
            count(games.len())
        }
        Measure::EachWins => {
            let wins = |who: usize| rounds.iter().filter(|round| round.won[who]).count();
            count(wins(0).min(wins(1)))
        }
        Measure::BothFinish => count(
            rounds
                .iter()
                .filter(|round| Some(&round.game) == drawn.game.as_ref())
                .filter(|round| round.finished[0] && round.finished[1])
                .count(),
        ),
        _ => 0,
    };
    progress.min(drawn.def.goal)
}

impl Drawn {
    pub fn view(&self, progress: u32, partner: Option<&str>) -> Challenge {
        let duo = partner.is_some();
        Challenge {
            id: self.def.id.to_string(),
            game: self.game.clone(),
            progress,
            goal: self.def.goal,
            done: progress >= self.def.goal,
            xp: if duo { DUO_XP } else { DAILY_XP },
            shards: if duo { DUO_SHARDS } else { DAILY_SHARDS },
            partner: partner.map(str::to_string),
        }
    }
}

/// The day and the week (its Monday) of now, in UTC.
pub async fn periods(db: &mut PgConnection) -> Result<(Date, Date), sqlx::Error> {
    sqlx::query_as(
        "SELECT (now() AT TIME ZONE 'utc')::date, \
                date_trunc('week', now() AT TIME ZONE 'utc')::date",
    )
    .fetch_one(db)
    .await
}

/// The rounds of `account` since the start of `since` (UTC).
pub async fn rounds_since(
    db: &mut PgConnection,
    account: Uuid,
    since: Date,
) -> Result<Vec<Round>, sqlx::Error> {
    type Row = (Vec<u8>, String, bool, bool, Json<BTreeMap<String, i64>>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.run, n.game, r.won, r.time_ms IS NOT NULL, r.stats \
         FROM network_results r JOIN network_rounds n ON n.run = r.run \
         WHERE r.account_id = $1 AND r.reported_at >= $2::date::timestamp AT TIME ZONE 'utc' \
         ORDER BY r.id",
    )
    .bind(account)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(run, game, won, finished, stats)| Round {
            run,
            game,
            won,
            finished,
            stats: stats.0,
        })
        .collect())
}

/// The rounds `a` and `b` played together since the start of `since` (UTC).
pub async fn shared_since(
    db: &mut PgConnection,
    a: Uuid,
    b: Uuid,
    since: Date,
) -> Result<Vec<Shared>, sqlx::Error> {
    type Row = (Vec<u8>, String, bool, bool, bool, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT x.run, n.game, x.won, y.won, x.time_ms IS NOT NULL, y.time_ms IS NOT NULL \
         FROM network_results x \
         JOIN network_results y ON y.run = x.run AND y.account_id = $2 \
         JOIN network_rounds n ON n.run = x.run \
         WHERE x.account_id = $1 AND x.reported_at >= $3::date::timestamp AT TIME ZONE 'utc' \
         ORDER BY x.id",
    )
    .bind(a)
    .bind(b)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(run, game, won_a, won_b, finished_a, finished_b)| Shared {
            run,
            game,
            won: [won_a, won_b],
            finished: [finished_a, finished_b],
        })
        .collect())
}

/// What the records of `account` tell the trophies, its experience being `xp`.
async fn facts<'a>(
    db: &mut PgConnection,
    account: Uuid,
    xp: u64,
) -> Result<Facts<'a>, sqlx::Error> {
    let (rounds, nights_played, nights_won): (i32, i32, i32) = sqlx::query_as(
        "SELECT played, nights_played, nights_won FROM network_profiles WHERE account_id = $1",
    )
    .bind(account)
    .fetch_optional(&mut *db)
    .await?
    .unwrap_or_default();
    let games: i64 = sqlx::query_scalar("SELECT count(*) FROM network_stats WHERE account_id = $1")
        .bind(account)
        .fetch_one(&mut *db)
        .await?;
    let duo: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM network_duo_done WHERE account_id = $1)")
            .bind(account)
            .fetch_one(&mut *db)
            .await?;
    let count = |n: i32| u32::try_from(n).unwrap_or(0);
    Ok(Facts {
        rounds: count(rounds),
        games: u32::try_from(games).unwrap_or(0),
        level: level_of(xp),
        nights_played: count(nights_played),
        nights_won: count(nights_won),
        duo,
        ..Facts::default()
    })
}

/// The trophies `account` unlocked.
pub async fn unlocked(
    db: &mut PgConnection,
    account: Uuid,
) -> Result<HashSet<String>, sqlx::Error> {
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT trophy FROM network_trophies WHERE account_id = $1")
            .bind(account)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().collect())
}

/// Unlocks the trophies `facts` earn `account` that it had not: those unlocked now.
async fn unlock(
    db: &mut PgConnection,
    account: Uuid,
    facts: &Facts<'_>,
) -> Result<Vec<Trophy>, sqlx::Error> {
    let had = unlocked(&mut *db, account).await?;
    let mut new = Vec::new();
    for trophy in newly_earned(facts, &had) {
        sqlx::query(
            "INSERT INTO network_trophies (account_id, trophy) VALUES ($1, $2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(account)
        .bind(trophy.id)
        .execute(&mut *db)
        .await?;
        new.push(trophy.view(true));
    }
    Ok(new)
}

/// Adds `xp` to the experience of `account`: its experience after.
async fn add_xp(db: &mut PgConnection, account: Uuid, xp: u32) -> Result<u64, sqlx::Error> {
    let total: i64 = sqlx::query_scalar(
        "INSERT INTO network_profiles (account_id, xp) VALUES ($1, $2) \
         ON CONFLICT (account_id) DO UPDATE SET xp = network_profiles.xp + EXCLUDED.xp, \
             updated_at = now() \
         RETURNING xp",
    )
    .bind(account)
    .bind(i64::from(xp))
    .fetch_one(db)
    .await?;
    Ok(u64::try_from(total).unwrap_or(0))
}

/// The groups of `accounts`, by account.
async fn parties_of(
    db: &mut PgConnection,
    accounts: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, sqlx::Error> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT account_id, party_id FROM network_party_members WHERE account_id = ANY($1)",
    )
    .bind(accounts)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// How a round went for one player, as [`credit_round`] counts it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gain {
    pub progress: RoundProgress,
    /// The shards of the challenges it completed, which the round's coins do not count.
    pub shards: u32,
}

/// Counts the progression of the round `run` of `game` (`results`, of the accounts the hub knows,
/// already written with their stats; the profiles already counted the round): the experience of
/// each player, its challenges and its trophies. `games` are the ids of the catalogue. By
/// account.
pub async fn credit_round(
    db: &mut PgConnection,
    games: &[String],
    season: Option<&Now>,
    game: &str,
    run: &[u8],
    results: &[&GameResult],
) -> Result<HashMap<Uuid, Gain>, sqlx::Error> {
    let (day, week) = periods(&mut *db).await?;
    let season = season.filter(|season| season.running());
    let mut gains: HashMap<Uuid, Gain> = HashMap::new();
    for result in results {
        let gain = gains.entry(result.account).or_default();
        gain.progress.xp_lines = round_xp(result, results.len());
        // the featured mode of the week gives the round's experience twice
        if season.is_some_and(|season| season.features(game)) {
            let xp = total_xp(&gain.progress.xp_lines);
            gain.progress
                .xp_lines
                .push(line("progress.xp.featured", xp));
        }
        let rounds = rounds_since(&mut *db, result.account, day).await?;
        let before: Vec<Round> = rounds.iter().filter(|r| r.run != run).cloned().collect();
        for drawn in daily(result.account, day.to_julian_day(), games) {
            let (was, is) = (
                daily_progress(&drawn, &before),
                daily_progress(&drawn, &rounds),
            );
            if is <= was {
                continue;
            }
            if is >= drawn.def.goal {
                let done = sqlx::query(
                    "INSERT INTO network_daily_done (account_id, day, challenge) \
                     VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
                )
                .bind(result.account)
                .bind(day)
                .bind(drawn.def.id)
                .execute(&mut *db)
                .await?;
                if done.rows_affected() == 1 {
                    gain.progress
                        .xp_lines
                        .push(line("progress.xp.challenge", DAILY_XP));
                    gain.shards += DAILY_SHARDS;
                }
            }
            gain.progress.challenges.push(drawn.view(is, None));
        }
    }

    // the challenges of the week of the members of a group who played the round together
    let accounts: Vec<Uuid> = results.iter().map(|result| result.account).collect();
    let parties = parties_of(&mut *db, &accounts).await?;
    let names: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, username::text FROM accounts WHERE id = ANY($1)",
    )
    .bind(&accounts)
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .collect();
    for (i, &a) in accounts.iter().enumerate() {
        for &b in &accounts[i + 1..] {
            if !parties.contains_key(&a) || parties.get(&a) != parties.get(&b) {
                continue;
            }
            let Some(drawn) = weekly(a, b, week.to_julian_day(), games) else {
                continue;
            };
            let rounds = shared_since(&mut *db, a, b, week).await?;
            let before: Vec<Shared> = rounds.iter().filter(|r| r.run != run).cloned().collect();
            let (was, is) = (duo_progress(&drawn, &before), duo_progress(&drawn, &rounds));
            if is <= was {
                continue;
            }
            let mut completed = false;
            if is >= drawn.def.goal {
                for (one, other) in [(a, b), (b, a)] {
                    let done = sqlx::query(
                        "INSERT INTO network_duo_done (account_id, partner_id, week, challenge) \
                         VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
                    )
                    .bind(one)
                    .bind(other)
                    .bind(week)
                    .bind(drawn.def.id)
                    .execute(&mut *db)
                    .await?;
                    completed |= done.rows_affected() == 1;
                }
            }
            for (one, other) in [(a, b), (b, a)] {
                let partner = names.get(&other).map(String::as_str).unwrap_or_default();
                let gain = gains.entry(one).or_default();
                if completed {
                    gain.progress.xp_lines.push(line("progress.xp.duo", DUO_XP));
                    gain.shards += DUO_SHARDS;
                }
                gain.progress.challenges.push(drawn.view(is, Some(partner)));
            }
        }
    }

    for result in results {
        let gain = gains.entry(result.account).or_default();
        let xp = total_xp(&gain.progress.xp_lines);
        let after = add_xp(&mut *db, result.account, xp).await?;
        // all of it climbs the track of the season too, whose tiers give their shards
        if let Some(season) = season {
            let (before, now) =
                seasons::add_xp(&mut *db, season.number, result.account, xp).await?;
            gain.shards += shards_between(before, now);
            gain.progress.season = Some(SeasonProgress {
                number: season.number,
                xp_before: before,
                xp_after: now,
            });
        }
        sqlx::query("UPDATE network_results SET xp = $3 WHERE run = $1 AND account_id = $2")
            .bind(run)
            .bind(result.account)
            .bind(i32::try_from(xp).unwrap_or(i32::MAX))
            .execute(&mut *db)
            .await?;
        gain.progress.xp_before = after.saturating_sub(u64::from(xp));
        gain.progress.xp_after = after;
        let game_wins: i32 = sqlx::query_scalar(
            "SELECT wins FROM network_stats WHERE account_id = $1 AND game = $2",
        )
        .bind(result.account)
        .bind(game)
        .fetch_optional(&mut *db)
        .await?
        .unwrap_or(0);
        let facts = Facts {
            game: Some(game),
            result: Some(result),
            game_wins: u32::try_from(game_wins).unwrap_or(0),
            ..facts(&mut *db, result.account, after).await?
        };
        gain.progress.trophies = unlock(&mut *db, result.account, &facts).await?;
    }
    Ok(gains)
}

/// What a Game Night gave one of its players.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NightGain {
    pub account: Uuid,
    pub xp: u32,
    pub trophies: Vec<Trophy>,
}

/// Counts the Game Night of `players` whose podium shows, won by `winner`: each played it, gets
/// [`NIGHT_XP`] (and its winner [`NIGHT_WIN_XP`] more), and the trophies it earns.
pub async fn credit_night(
    db: &mut PgConnection,
    players: &[Uuid],
    winner: Option<Uuid>,
) -> Result<Vec<NightGain>, sqlx::Error> {
    let mut gains = Vec::new();
    for &account in players {
        let won = winner == Some(account);
        let xp = NIGHT_XP + if won { NIGHT_WIN_XP } else { 0 };
        let total: i64 = sqlx::query_scalar(
            "INSERT INTO network_profiles (account_id, xp, nights_played, nights_won) \
             VALUES ($1, $2, 1, $3::int) \
             ON CONFLICT (account_id) DO UPDATE SET \
                 xp = network_profiles.xp + EXCLUDED.xp, \
                 nights_played = network_profiles.nights_played + 1, \
                 nights_won = network_profiles.nights_won + EXCLUDED.nights_won, \
                 updated_at = now() \
             RETURNING xp",
        )
        .bind(account)
        .bind(i64::from(xp))
        .bind(won)
        .fetch_one(&mut *db)
        .await?;
        let facts = facts(&mut *db, account, u64::try_from(total).unwrap_or(0)).await?;
        let trophies = unlock(&mut *db, account, &facts).await?;
        gains.push(NightGain {
            account,
            xp,
            trophies,
        });
    }
    Ok(gains)
}

/// The challenges of `account` now: its three of the day, then the one of the week with each
/// member of its group, with how far each is.
pub async fn challenges(
    db: &mut PgConnection,
    games: &[String],
    account: Uuid,
) -> Result<Vec<Challenge>, sqlx::Error> {
    let (day, week) = periods(&mut *db).await?;
    let rounds = rounds_since(&mut *db, account, day).await?;
    let mut challenges: Vec<Challenge> = daily(account, day.to_julian_day(), games)
        .iter()
        .map(|drawn| drawn.view(daily_progress(drawn, &rounds), None))
        .collect();
    let partners: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT m.account_id, a.username::text FROM network_party_members m \
         JOIN accounts a ON a.id = m.account_id \
         WHERE m.party_id = (SELECT party_id FROM network_party_members WHERE account_id = $1) \
             AND m.account_id <> $1 \
         ORDER BY m.joined_at",
    )
    .bind(account)
    .fetch_all(&mut *db)
    .await?;
    for (partner, name) in partners {
        let Some(drawn) = weekly(account, partner, week.to_julian_day(), games) else {
            continue;
        };
        let rounds = shared_since(&mut *db, account, partner, week).await?;
        challenges.push(drawn.view(duo_progress(&drawn, &rounds), Some(&name)));
    }
    Ok(challenges)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(placement: u32, won: bool, time_ms: Option<u64>) -> GameResult {
        GameResult {
            account: Uuid::nil(),
            placement,
            won,
            score: 0,
            time_ms,
            stats: BTreeMap::new(),
            skin: None,
        }
    }

    fn total(lines: &[XpLine]) -> u32 {
        lines.iter().map(|line| line.xp).sum()
    }

    fn games() -> Vec<String> {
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
            "bedwars",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn a_round_gives_xp_for_taking_part_its_placement_a_finish_and_a_win() {
        // the winner of a duel: all of it but the finish
        assert_eq!(total(&round_xp(&result(1, true, None), 2)), 20 + 20 + 30);
        // the second of a duel: taking part only
        let second = round_xp(&result(2, false, None), 2);
        assert_eq!(second, [line("progress.xp.participation", 20)]);
        // the second of five gets three quarters of the placement
        assert_eq!(total(&round_xp(&result(2, false, None), 5)), 20 + 15);
        // alone, a race finished: no placement, nor a win of a practice
        assert_eq!(total(&round_xp(&result(1, false, Some(9_000)), 1)), 20 + 10);
    }

    #[test]
    fn the_trophies_are_three_tiers_for_each_game_and_their_ids_are_unique() {
        let ids: HashSet<&str> = TROPHIES.iter().map(|trophy| trophy.id).collect();
        assert_eq!(ids.len(), TROPHIES.len());
        for game in games().iter().map(String::as_str).chain([NIGHT]) {
            let tiers: Vec<TrophyTier> = TROPHIES
                .iter()
                .filter(|trophy| trophy.game == game)
                .map(|trophy| trophy.tier)
                .collect();
            assert_eq!(tiers, [Bronze, Silver, Gold], "{game}");
        }
    }

    #[test]
    fn the_trophies_of_a_game_out_of_the_catalogue_do_not_show() {
        let without_front: Vec<String> = games().into_iter().filter(|g| g != "front").collect();
        let shown: Vec<&str> = TROPHIES
            .iter()
            .filter(|trophy| trophy.shown(&without_front))
            .map(|trophy| trophy.game)
            .collect();
        assert!(!shown.contains(&"front"));
        assert!(shown.contains(&NIGHT) && shown.contains(&NETWORK) && shown.contains(&"wall"));
        let all = TROPHIES.iter().filter(|trophy| trophy.shown(&games()));
        assert_eq!(all.count(), TROPHIES.len());
    }

    /// The owners play as a pair: The Cage's silver is within a duel's reach, a duel won 4 to 0
    /// with a knock out a round.
    #[test]
    fn the_silver_of_the_cage_is_earned_in_a_duel() {
        let mut sweep = result(1, true, None);
        sweep.stats.insert("kills".to_string(), 4);
        let facts = Facts {
            game: Some("arena"),
            result: Some(&sweep),
            game_wins: 1,
            ..Facts::default()
        };
        let earned: Vec<&str> = newly_earned(&facts, &HashSet::new())
            .iter()
            .map(|trophy| trophy.id)
            .collect();
        assert!(earned.contains(&"arena_five"), "{earned:?}");
    }

    #[test]
    fn a_trophy_is_earned_by_its_own_game_s_round_and_once() {
        let mut perfect = result(1, true, None);
        perfect.stats.insert("perfect".to_string(), 1);
        let facts = Facts {
            game: Some("replica"),
            result: Some(&perfect),
            game_wins: 1,
            rounds: 1,
            games: 1,
            level: 1,
            ..Facts::default()
        };
        let earned: Vec<&str> = newly_earned(&facts, &HashSet::new())
            .iter()
            .map(|trophy| trophy.id)
            .collect();
        assert_eq!(earned, ["replica_win", "replica_perfect", "first_round"]);
        // the same stat in another game earns nothing of the Replica
        let elsewhere = Facts {
            game: Some("wall"),
            game_wins: 0,
            ..facts.clone()
        };
        let had: HashSet<String> = ["first_round".to_string()].into();
        assert!(newly_earned(&elsewhere, &had).is_empty());
        // unlocked already: not again
        let had: HashSet<String> = earned.iter().map(|id| id.to_string()).collect();
        assert!(newly_earned(&facts, &had).is_empty());
        // a race under a minute earns its three at once
        let fast = result(1, true, Some(59_000));
        let race = Facts {
            game: Some("course"),
            result: Some(&fast),
            game_wins: 1,
            ..Facts::default()
        };
        let earned: Vec<&str> = newly_earned(&race, &HashSet::new())
            .iter()
            .map(|trophy| trophy.id)
            .collect();
        assert_eq!(earned, ["course_finish", "course_fast", "course_blazing"]);
        // the network's own: from the records and the level
        let records = Facts {
            rounds: 100,
            games: 6,
            level: 10,
            nights_won: 1,
            nights_played: 1,
            duo: true,
            ..Facts::default()
        };
        let earned: Vec<&str> = newly_earned(&records, &HashSet::new())
            .iter()
            .map(|trophy| trophy.id)
            .collect();
        assert_eq!(
            earned,
            [
                "night_played",
                "night_won",
                "first_round",
                "six_games",
                "level_10",
                "duo",
                "rounds_100"
            ]
        );
    }

    #[test]
    fn three_challenges_a_day_drawn_the_same_all_day_and_only_of_the_catalogue() {
        let account = Uuid::from_u128(7);
        let today = daily(account, 2_461_000, &games());
        assert_eq!(today.len(), DAILY_CHALLENGES);
        assert_eq!(today, daily(account, 2_461_000, &games()));
        let ids: HashSet<&str> = today.iter().map(|drawn| drawn.def.id).collect();
        assert_eq!(ids.len(), DAILY_CHALLENGES, "three different ones");
        // the days differ: over a month, every challenge comes
        let mut seen = HashSet::new();
        for day in 2_461_000..2_461_030 {
            for drawn in daily(account, day, &games()) {
                if drawn.def.id == PLAY_GAME {
                    assert!(games().contains(drawn.game.as_ref().unwrap()));
                }
                seen.insert(drawn.def.id);
            }
        }
        assert_eq!(seen.len(), DAILY.len());
        // a game out of the catalogue has no challenge
        let only_floor = vec!["floor".to_string()];
        for day in 2_461_000..2_461_030 {
            for drawn in daily(account, day, &only_floor) {
                assert!(drawn.game.as_deref().is_none_or(|game| game == "floor"));
            }
        }
    }

    #[test]
    fn a_challenge_counts_the_rounds_of_its_day_up_to_its_goal() {
        let round = |game: &str, won: bool, stats: &[(&str, i64)]| Round {
            run: Vec::new(),
            game: game.to_string(),
            won,
            finished: false,
            stats: stats.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        };
        let def = |id: &str| DAILY.iter().find(|def| def.id == id).unwrap();
        let drawn = |id: &str, game: Option<&str>| Drawn {
            def: def(id),
            game: game.map(String::from),
        };
        let rounds = [
            round("wall", false, &[("walls", 12)]),
            round("wall", true, &[("walls", 20)]),
            round("floor", true, &[]),
        ];
        assert_eq!(daily_progress(&drawn("rounds", None), &rounds), 3);
        assert_eq!(daily_progress(&drawn("wins", None), &rounds), 2);
        assert_eq!(daily_progress(&drawn("games", None), &rounds), 2);
        assert_eq!(daily_progress(&drawn(PLAY_GAME, Some("wall")), &rounds), 2);
        // the sum of the walls, up to the goal
        assert_eq!(
            daily_progress(&drawn("wall_walls", Some("wall")), &rounds),
            25
        );
        assert_eq!(
            daily_progress(&drawn("wall_walls", Some("wall")), &rounds[..1]),
            12
        );
        let view = drawn("wall_walls", Some("wall")).view(25, None);
        assert!(view.done);
        assert_eq!((view.xp, view.shards), (DAILY_XP, DAILY_SHARDS));
    }

    #[test]
    fn the_challenge_of_a_week_is_the_pair_s_whoever_asks() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let drawn = weekly(a, b, 2_461_003, &games()).unwrap();
        assert_eq!(Some(drawn.clone()), weekly(b, a, 2_461_003, &games()));
        let shared = |won: [bool; 2], finished: [bool; 2], game: &str| Shared {
            run: Vec::new(),
            game: game.to_string(),
            won,
            finished,
        };
        let rounds = [
            shared([true, false], [true, true], "course"),
            shared([false, true], [true, false], "course"),
            shared([true, false], [false, false], "floor"),
        ];
        let duo = |id: &str| Drawn {
            def: DUO.iter().find(|def| def.id == id).unwrap(),
            game: DUO
                .iter()
                .find(|def| def.id == id)
                .unwrap()
                .game
                .map(String::from),
        };
        assert_eq!(duo_progress(&duo("duo_rounds"), &rounds), 3);
        assert_eq!(duo_progress(&duo("duo_games"), &rounds), 2);
        // the one who won the fewer won once
        assert_eq!(duo_progress(&duo("duo_rivals"), &rounds), 1);
        assert_eq!(duo_progress(&duo("duo_course"), &rounds), 1);
        let view = duo("duo_course").view(1, Some("Bob"));
        assert_eq!(view.partner.as_deref(), Some("Bob"));
        assert_eq!(
            (view.xp, view.shards, view.done),
            (DUO_XP, DUO_SHARDS, false)
        );
    }
}
