//! The rounds of the network's games: the phase an instance is in, the results it reports once
//! per round, and the coins, wins and records they make in the players' profiles, with the
//! progression they bring (`super::progression`).

use std::collections::HashSet;

use rustcraft_protocol::api::{
    Credit, ErrorCode, GameResult, GameStats, NetworkPhase, NetworkProfile, ResultsRequest,
    ResultsResponse, RESULT_STATS,
};
use sha2::{Digest, Sha256};
use sqlx::{types::Json, PgPool};
use uuid::Uuid;

use super::progression::{self, TROPHIES};
use super::{hall, seasons, workshop, Catalogue};
use crate::{error::AppError, feed, AppState};

/// Records the phase of the game instance `realm`, its players and the most its round takes now
/// (none: the catalogue's). The queue sends players to an instance only while it is `waiting`
/// and not full (`super::room`).
pub async fn set_phase(
    db: &PgPool,
    realm: Uuid,
    phase: NetworkPhase,
    players: u32,
    max_players: Option<u32>,
) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "UPDATE realms SET phase = $2, players = $3, max_players = $4 \
         WHERE id = $1 AND kind = 'game'",
    )
    .bind(realm)
    .bind(phase.name())
    .bind(i32::try_from(players).unwrap_or(i32::MAX))
    .bind(max_players.map(|max| i32::try_from(max.max(1)).unwrap_or(i32::MAX)))
    .execute(&mut *tx)
    .await?;
    if phase.name() == "playing" {
        super::waits::round_began(&mut tx, realm).await?;
    }
    tx.commit().await?;
    Ok(())
}

fn invalid(message: &str) -> AppError {
    AppError::new(ErrorCode::InvalidRequest, message)
}

/// The key of the round `round` of the start of an instance whose token hashes to `start`: the
/// hash itself for the first round, as before an instance could play again, then the SHA-256 of
/// the hash and the round's number.
pub fn round_run(start: &[u8; 32], round: u32) -> [u8; 32] {
    if round == 0 {
        return *start;
    }
    let mut hasher = Sha256::new();
    hasher.update(start);
    hasher.update(round.to_be_bytes());
    hasher.finalize().into()
}

/// Takes the results of the round `request.round` of the instance `realm` of `game`, started
/// with the token whose hash is `start`, and credits the players: once per round, then 409
/// `already_reported`. A round after the first is taken only once the one before it was
/// (`invalid_request`), so that a start cannot skip ahead. Results of accounts the hub does not
/// know are dropped, the others credited, suspended or not.
pub async fn report(
    state: &AppState,
    realm: Uuid,
    game: &str,
    start: &[u8; 32],
    request: &ResultsRequest,
) -> Result<ResultsResponse, AppError> {
    let run = &round_run(start, request.round);
    let catalogue = state.realms.games.get();
    let catalogued = catalogue.game(game).ok_or_else(|| {
        AppError::new(
            ErrorCode::InvalidRequest,
            "This game is not in the network's catalogue.",
        )
    })?;
    let results = &request.results;
    if results.len() > catalogued.max_players as usize {
        return Err(invalid(
            "There are more results than players a round takes.",
        ));
    }
    let mut seen = HashSet::new();
    for result in results {
        if !seen.insert(result.account) {
            return Err(invalid("An account has two results."));
        }
        if result.placement == 0 || result.placement > i32::MAX as u32 {
            return Err(invalid("A placement is from 1."));
        }
        if result.time_ms.is_some_and(|time| time > i64::MAX as u64) {
            return Err(invalid("A time is out of range."));
        }
        if result.stats.len() > RESULT_STATS
            || !result.stats.keys().all(|name| stat_name_is_valid(name))
        {
            return Err(invalid(
                "A result has at most 8 stats, each named with 1 to 32 of a-z and _.",
            ));
        }
    }
    let coins = catalogued.coins(results);

    let mut tx = state.db.begin().await?;
    if let Some(before) = request.round.checked_sub(1) {
        let reported: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM network_rounds WHERE run = $1)")
                .bind(&round_run(start, before)[..])
                .fetch_one(&mut *tx)
                .await?;
        if !reported {
            return Err(invalid("The round before this one was not reported."));
        }
    }
    let new = sqlx::query(
        "INSERT INTO network_rounds (run, realm_id, game) VALUES ($1, $2, $3) \
         ON CONFLICT (run) DO NOTHING",
    )
    .bind(&run[..])
    .bind(realm)
    .bind(game)
    .execute(&mut *tx)
    .await?;
    if new.rows_affected() == 0 {
        return Err(AppError::new(
            ErrorCode::AlreadyReported,
            "The results of this round were reported already.",
        ));
    }
    let accounts: Vec<Uuid> = results.iter().map(|result| result.account).collect();
    let known: HashSet<Uuid> = sqlx::query_scalar("SELECT id FROM accounts WHERE id = ANY($1)")
        .bind(&accounts)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect();
    // the record of the game before the round, for the feed of the web admin
    let before: (Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT min(best_time_ms), max(best_score) FILTER (WHERE best_score > 0) \
         FROM network_stats WHERE game = $1",
    )
    .bind(game)
    .fetch_one(&mut *tx)
    .await?;
    let mut credited = Vec::new();
    for (result, coins) in results.iter().zip(coins) {
        if !known.contains(&result.account) {
            continue;
        }
        let time_ms = result.time_ms.map(|time| time as i64);
        sqlx::query(
            "INSERT INTO network_results \
                 (run, account_id, placement, won, score, time_ms, coins, stats) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(&run[..])
        .bind(result.account)
        .bind(result.placement as i32)
        .bind(result.won)
        .bind(result.score)
        .bind(time_ms)
        .bind(coins as i32)
        .bind(Json(&result.stats))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO network_profiles (account_id, coins, played, wins, skin) \
             VALUES ($1, $2, 1, $3::int, $4) \
             ON CONFLICT (account_id) DO UPDATE SET \
                 coins = network_profiles.coins + EXCLUDED.coins, \
                 played = network_profiles.played + 1, \
                 wins = network_profiles.wins + EXCLUDED.wins, \
                 skin = COALESCE(EXCLUDED.skin, network_profiles.skin), \
                 updated_at = now()",
        )
        .bind(result.account)
        .bind(i64::from(coins))
        .bind(result.won)
        .bind(skin_of(result))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO network_stats (account_id, game, played, wins, best_score, best_time_ms) \
             VALUES ($1, $2, 1, $3::int, $4, $5) \
             ON CONFLICT (account_id, game) DO UPDATE SET \
                 played = network_stats.played + 1, \
                 wins = network_stats.wins + EXCLUDED.wins, \
                 best_score = GREATEST(network_stats.best_score, EXCLUDED.best_score), \
                 best_time_ms = LEAST(network_stats.best_time_ms, EXCLUDED.best_time_ms)",
        )
        .bind(result.account)
        .bind(game)
        .bind(result.won)
        .bind(result.score)
        .bind(time_ms)
        .execute(&mut *tx)
        .await?;
        credited.push(Credit {
            account: result.account,
            coins,
            progress: None,
        });
    }
    // the experience, the challenges and the trophies, once the round is counted in the records
    let counted: Vec<&GameResult> = results
        .iter()
        .filter(|result| known.contains(&result.account))
        .collect();
    if let Some((holder, record)) = new_record(before, &counted) {
        let name: String = sqlx::query_scalar("SELECT display_name FROM accounts WHERE id = $1")
            .bind(holder)
            .fetch_one(&mut *tx)
            .await?;
        let value = match record {
            Record::Time(ms) => feed::record_time(ms),
            Record::Score(score) => format!("{score} points"),
        };
        let text = format!("New record in {}: {name}, {value}", catalogued.name);
        let data = serde_json::json!({ "game": game, "account": holder, "name": name });
        feed::push(&mut tx, "record", &text, data).await?;
    }
    let games = super::catalogue_ids(state);
    let season = seasons::on(&state.realms.games.get(), seasons::today(&mut tx).await?);
    let mut gains =
        progression::credit_round(&mut tx, &games, season.as_ref(), game, run, &counted).await?;
    for credit in &mut credited {
        let Some(gain) = gains.remove(&credit.account) else {
            continue;
        };
        if gain.shards > 0 {
            sqlx::query("UPDATE network_profiles SET coins = coins + $2 WHERE account_id = $1")
                .bind(credit.account)
                .bind(i64::from(gain.shards))
                .execute(&mut *tx)
                .await?;
            credit.coins += gain.shards;
        }
        credit.progress = Some(gain.progress);
    }
    tx.commit().await?;
    Ok(ResultsResponse { credited })
}

/// A record of a game, as the Hall reads it: its shortest time, or else its best score.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    Time(u64),
    Score(i64),
}

/// The record `results` beat, and who holds it now, when they beat the record of their game
/// `before` (its shortest time, its best positive score): a time beats the time, a score the
/// score of a game that has no time.
pub fn new_record(
    (time, score): (Option<i64>, Option<i64>),
    results: &[&GameResult],
) -> Option<(Uuid, Record)> {
    let fastest = results
        .iter()
        .filter_map(|result| Some((result.time_ms?, result.account)))
        .min();
    if let Some((ms, account)) = fastest {
        return time
            .is_none_or(|time| (ms as i64) < time)
            .then_some((account, Record::Time(ms)));
    }
    if time.is_some() {
        return None;
    }
    let best = results
        .iter()
        .filter(|result| result.score > 0)
        .map(|result| (result.score, std::cmp::Reverse(result.account)))
        .max()?;
    score
        .is_none_or(|score| best.0 > score)
        .then_some((best.1 .0, Record::Score(best.0)))
}

/// The skin of a result as the Hall keeps it: a name of letters, of 1 to 32 (a skin of the game),
/// none for another.
fn skin_of(result: &GameResult) -> Option<&str> {
    result.skin.as_deref().filter(|skin| {
        (1..=32).contains(&skin.len()) && skin.bytes().all(|b| b.is_ascii_alphabetic())
    })
}

/// Whether `name` names a stat of a result: 1 to 32 of `a-z` and `_`.
fn stat_name_is_valid(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// A row of `network_stats`: game, played, wins, best score and best time.
type StatsRow = (String, i32, i32, Option<i64>, Option<i64>);

/// The coins, wins, records and progression of `account` on the network of `catalogue`: its
/// experience, its trophies, its challenges, its crown and its season. All zero before its first
/// round, but for the trophies to unlock, the challenges of the day and the season.
pub async fn profile(
    db: &PgPool,
    catalogue: &Catalogue,
    account: Uuid,
) -> Result<NetworkProfile, sqlx::Error> {
    let games: Vec<String> = catalogue.games.iter().map(|game| game.id.clone()).collect();
    let games = &games[..];
    let mut conn = db.acquire().await?;
    let season = seasons::standing(&mut conn, catalogue, account).await?;
    let unlocked = progression::unlocked(&mut conn, account).await?;
    let trophies = TROPHIES
        .iter()
        .filter(|trophy| trophy.shown(games))
        .map(|trophy| trophy.view(unlocked.contains(trophy.id)))
        .collect();
    let challenges = progression::challenges(&mut conn, games, account).await?;
    let crown: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM network_crowns WHERE account_id = $1 AND expires_at > now())",
    )
    .bind(account)
    .fetch_one(&mut *conn)
    .await?;
    let looks = workshop::looks(&mut conn, &[account])
        .await?
        .remove(&account)
        .unwrap_or_default();
    drop(conn);
    let totals: Option<(i64, i32, i32, i64)> = sqlx::query_as(
        "SELECT coins, played, wins, xp FROM network_profiles WHERE account_id = $1",
    )
    .bind(account)
    .fetch_optional(db)
    .await?;
    let Some((coins, played, wins, xp)) = totals else {
        return Ok(NetworkProfile {
            trophies,
            challenges,
            crown,
            looks,
            season,
            ..NetworkProfile::default()
        });
    };
    // the games of the catalogue only: those removed keep their rows (Trapline's), unshown
    let rows: Vec<StatsRow> = sqlx::query_as(
        "SELECT game, played, wins, best_score, best_time_ms FROM network_stats \
         WHERE account_id = $1 AND game = ANY($2) ORDER BY game",
    )
    .bind(account)
    .bind(games)
    .fetch_all(db)
    .await?;
    let mut conn = db.acquire().await?;
    let cosmetics = workshop::owned_by(&mut conn, account, u64::try_from(xp).unwrap_or(0)).await?;
    let rivals = hall::rivals(&mut conn, account, games).await?;
    drop(conn);
    let count = |n: i32| u32::try_from(n).unwrap_or(0);
    Ok(NetworkProfile {
        coins: u64::try_from(coins).unwrap_or(0),
        played: count(played),
        wins: count(wins),
        games: rows
            .into_iter()
            .map(|(game, played, wins, best_score, best_time_ms)| GameStats {
                game,
                played: count(played),
                wins: count(wins),
                best_score,
                best_time_ms: best_time_ms.and_then(|time| u64::try_from(time).ok()),
            })
            .collect(),
        xp: u64::try_from(xp).unwrap_or(0),
        trophies,
        challenges,
        crown,
        cosmetics,
        looks,
        rivals,
        season,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(account: u128, score: i64, time_ms: Option<u64>) -> GameResult {
        GameResult {
            account: Uuid::from_u128(account),
            placement: 1,
            won: false,
            score,
            time_ms,
            stats: Default::default(),
            skin: None,
        }
    }

    #[test]
    fn a_round_makes_a_record_when_it_beats_its_game_s() {
        let (fast, slow) = (result(1, 0, Some(9_000)), result(2, 0, Some(12_000)));
        let round = [&fast, &slow];
        let record = Some((Uuid::from_u128(1), Record::Time(9_000)));
        assert_eq!(new_record((None, None), &round), record);
        assert_eq!(new_record((Some(10_000), None), &round), record);
        assert_eq!(new_record((Some(9_000), None), &round), None);
        // a score counts only in a game without times
        let (high, low) = (result(3, 40, None), result(4, 12, None));
        let round = [&low, &high];
        let record = Some((Uuid::from_u128(3), Record::Score(40)));
        assert_eq!(new_record((None, Some(39)), &round), record);
        assert_eq!(new_record((None, None), &round), record);
        assert_eq!(new_record((None, Some(40)), &round), None);
        assert_eq!(new_record((Some(5_000), None), &round), None);
        let nothing = result(5, 0, None);
        assert_eq!(new_record((None, None), &[&nothing]), None);
    }
}
