//! The Hall of Records of the official network (Le Hall des Records), and the Carnet des
//! rivalités of each player.
//!
//! The Hall shows a statue of the holder of the record of each game, wearing the skin it wore in
//! its last round (`network_profiles.skin`), and of the players crowned by a Game Night. The
//! record of a game is its shortest time, or else its best score, or else the most wins, read
//! from `network_stats`.
//!
//! The rivalries of a player are read from the rounds it played with others (`network_results`
//! of the same run): for each other player, the rounds together, those where it placed better
//! (wins) and worse (losses), the streak running now, and their bests in the games both played.
//! Its bête noire is the rival it lost to most, past what it won.

use std::collections::HashMap;

use rustcraft_protocol::api::{HallFigure, HallRecord, HallView, RecordValue, Rival, SharedBest};
use sqlx::PgConnection;
use uuid::Uuid;

/// The crowned players the Hall shows at most, the last crowned first.
pub const HALL_CROWNS: i64 = 3;
/// The rivals a profile shows at most, those of the most rounds together first.
pub const MAX_RIVALS: usize = 8;

/// A holder of a record: its game, account, name, skin and record.
type HolderRow = (String, Uuid, String, Option<String>, i64);

/// The Hall: the record of each game of `games` that has one, in their order, and the crowned.
pub async fn hall(db: &mut PgConnection, games: &[String]) -> Result<HallView, sqlx::Error> {
    // the first of each game, by the order given: the record, then the account for a tie
    let holders = |value: &str, order: &str, kept: &str| {
        format!(
            "SELECT DISTINCT ON (s.game) s.game, s.account_id, a.display_name, p.skin, {value} \
             FROM network_stats s \
             JOIN accounts a ON a.id = s.account_id AND a.status = 'active' \
             LEFT JOIN network_profiles p ON p.account_id = s.account_id \
             WHERE s.game = ANY($1) AND {kept} \
             ORDER BY s.game, {value} {order}, s.account_id"
        )
    };
    let mut records: HashMap<String, HallRecord> = HashMap::new();
    let kinds = [
        ("s.best_time_ms", "ASC", "s.best_time_ms IS NOT NULL"),
        ("s.best_score", "DESC", "s.best_score > 0"),
        ("s.wins::bigint", "DESC", "s.wins > 0"),
    ];
    for (kind, (value, order, kept)) in kinds.into_iter().enumerate() {
        let rows: Vec<HolderRow> = sqlx::query_as(&holders(value, order, kept))
            .bind(games)
            .fetch_all(&mut *db)
            .await?;
        for (game, account, name, skin, value) in rows {
            let value = match kind {
                0 => RecordValue::Time(u64::try_from(value).unwrap_or(0)),
                1 => RecordValue::Score(value),
                _ => RecordValue::Wins(u32::try_from(value).unwrap_or(0)),
            };
            records.entry(game.clone()).or_insert(HallRecord {
                game,
                holder: HallFigure {
                    account,
                    name,
                    skin,
                },
                value,
            });
        }
    }
    let crowns: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT c.account_id, a.display_name, p.skin FROM network_crowns c \
         JOIN accounts a ON a.id = c.account_id AND a.status = 'active' \
         LEFT JOIN network_profiles p ON p.account_id = c.account_id \
         WHERE c.expires_at > now() ORDER BY c.won_at DESC, c.account_id LIMIT $1",
    )
    .bind(HALL_CROWNS)
    .fetch_all(&mut *db)
    .await?;
    Ok(HallView {
        records: games
            .iter()
            .filter_map(|game| records.remove(game))
            .collect(),
        crowns: crowns
            .into_iter()
            .map(|(account, name, skin)| HallFigure {
                account,
                name,
                skin,
            })
            .collect(),
    })
}

/// A best of `network_stats` an admin takes out of the Hall, when a record is suspect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Best {
    Time,
    Score,
}

/// Takes the best `best` of `account` in `game` out of `network_stats`, in `conn`, and for a
/// time the account's ghosts on the game's courses: the Hall then shows the next best (or the
/// next kind of record), and a later round of the account sets its best again. The value taken
/// and the ghosts thrown away; none when the account has no such best.
pub async fn remove_best(
    conn: &mut PgConnection,
    game: &str,
    account: Uuid,
    best: Best,
) -> Result<Option<(i64, u64)>, sqlx::Error> {
    let column = match best {
        Best::Time => "best_time_ms",
        Best::Score => "best_score",
    };
    let value: Option<i64> = sqlx::query_scalar(&format!(
        "SELECT {column} FROM network_stats \
         WHERE account_id = $1 AND game = $2 AND {column} IS NOT NULL FOR UPDATE"
    ))
    .bind(account)
    .bind(game)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(value) = value else {
        return Ok(None);
    };
    sqlx::query(&format!(
        "UPDATE network_stats SET {column} = NULL WHERE account_id = $1 AND game = $2"
    ))
    .bind(account)
    .bind(game)
    .execute(&mut *conn)
    .await?;
    let ghosts = match best {
        Best::Time => sqlx::query("DELETE FROM network_ghosts WHERE game = $1 AND account_id = $2")
            .bind(game)
            .bind(account)
            .execute(&mut *conn)
            .await?
            .rows_affected(),
        Best::Score => 0,
    };
    Ok(Some((value, ghosts)))
}

/// A rival as the rounds together count it, before its bests are read.
#[derive(Debug, Default, PartialEq, Eq)]
struct Tally {
    rounds: u32,
    wins: u32,
    losses: u32,
    streak: i32,
}

/// The tallies of the rounds together, from the placement of the player and of the other in each,
/// the oldest first: a better place is a win, a worse one a loss, the same one neither. The
/// streak is the wins (above 0) or the losses (below 0) running at the end.
fn tally(rounds: &[(Uuid, i32, i32)]) -> HashMap<Uuid, Tally> {
    let mut tallies: HashMap<Uuid, Tally> = HashMap::new();
    for &(other, mine, theirs) in rounds {
        let tally = tallies.entry(other).or_default();
        tally.rounds += 1;
        if mine < theirs {
            tally.wins += 1;
            tally.streak = tally.streak.max(0) + 1;
        } else if mine > theirs {
            tally.losses += 1;
            tally.streak = tally.streak.min(0) - 1;
        }
    }
    tallies
}

/// The bête noire among `tallies`: the rival lost to most past what was won against it, of the
/// most rounds for a tie; none when no rival won more than it lost.
fn nemesis(tallies: &[(Uuid, Tally)]) -> Option<Uuid> {
    tallies
        .iter()
        .filter(|(_, tally)| tally.losses > tally.wins)
        .max_by_key(|(account, tally)| {
            (
                tally.losses - tally.wins,
                tally.rounds,
                std::cmp::Reverse(*account),
            )
        })
        .map(|(account, _)| *account)
}

/// The best of a row of `network_stats` as both players' are compared: a time when both have one,
/// else a score.
fn shared_best(
    game: String,
    mine: (Option<i64>, Option<i64>),
    theirs: (Option<i64>, Option<i64>),
) -> Option<SharedBest> {
    let time = |ms: i64| RecordValue::Time(u64::try_from(ms).unwrap_or(0));
    match (mine, theirs) {
        ((_, Some(a)), (_, Some(b))) => Some(SharedBest {
            game,
            mine: time(a),
            theirs: time(b),
        }),
        ((Some(a), _), (Some(b), _)) => Some(SharedBest {
            game,
            mine: RecordValue::Score(a),
            theirs: RecordValue::Score(b),
        }),
        _ => None,
    }
}

/// The rivals of `account`: those it played the most rounds with, at most [`MAX_RIVALS`], with
/// the bests both have of the games of `games` (a game removed from the catalogue keeps its rows,
/// unshown).
pub async fn rivals(
    db: &mut PgConnection,
    account: Uuid,
    games: &[String],
) -> Result<Vec<Rival>, sqlx::Error> {
    let rounds: Vec<(Uuid, i32, i32)> = sqlx::query_as(
        "SELECT o.account_id, m.placement, o.placement FROM network_results m \
         JOIN network_results o ON o.run = m.run AND o.account_id <> m.account_id \
         WHERE m.account_id = $1 ORDER BY m.id",
    )
    .bind(account)
    .fetch_all(&mut *db)
    .await?;
    let mut tallies: Vec<(Uuid, Tally)> = tally(&rounds).into_iter().collect();
    tallies.sort_by(|(a, x), (b, y)| y.rounds.cmp(&x.rounds).then(a.cmp(b)));
    tallies.truncate(MAX_RIVALS);
    let nemesis = nemesis(&tallies);
    let others: Vec<Uuid> = tallies.iter().map(|(other, _)| *other).collect();
    let names: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, display_name FROM accounts WHERE id = ANY($1)",
    )
    .bind(&others)
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .collect();
    type BestRow = (
        Uuid,
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
    );
    let bests: Vec<BestRow> = sqlx::query_as(
        "SELECT o.account_id, m.game, m.best_score, m.best_time_ms, o.best_score, o.best_time_ms \
         FROM network_stats m JOIN network_stats o ON o.game = m.game AND o.account_id = ANY($2) \
         WHERE m.account_id = $1 AND m.game = ANY($3) ORDER BY m.game",
    )
    .bind(account)
    .bind(&others)
    .bind(games)
    .fetch_all(&mut *db)
    .await?;
    let mut shared: HashMap<Uuid, Vec<SharedBest>> = HashMap::new();
    for (other, game, my_score, my_time, their_score, their_time) in bests {
        if let Some(best) = shared_best(game, (my_score, my_time), (their_score, their_time)) {
            shared.entry(other).or_default().push(best);
        }
    }
    Ok(tallies
        .into_iter()
        .filter_map(|(other, tally)| {
            Some(Rival {
                account: other,
                name: names.get(&other)?.clone(),
                rounds: tally.rounds,
                wins: tally.wins,
                losses: tally.losses,
                streak: tally.streak,
                nemesis: nemesis == Some(other),
                bests: shared.remove(&other).unwrap_or_default(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_together_count_wins_losses_and_the_streak_running() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let tallies = tally(&[
            (a, 1, 2),
            (a, 2, 1),
            (b, 2, 1),
            (a, 1, 3),
            (a, 2, 2),
            (a, 1, 2),
        ]);
        assert_eq!(
            tallies[&a],
            Tally {
                rounds: 5,
                wins: 3,
                losses: 1,
                streak: 2
            }
        );
        assert_eq!(tallies[&b].streak, -1);
        let tallies = tally(&[(a, 2, 1), (a, 2, 1), (a, 1, 2), (a, 3, 1), (a, 2, 1)]);
        assert_eq!(
            (tallies[&a].wins, tallies[&a].losses, tallies[&a].streak),
            (1, 4, -2)
        );
    }

    #[test]
    fn the_bete_noire_is_the_rival_lost_to_most() {
        let (a, b, c) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let of = |rounds, wins, losses| Tally {
            rounds,
            wins,
            losses,
            streak: 0,
        };
        assert_eq!(
            nemesis(&[(a, of(4, 3, 1)), (b, of(5, 1, 4)), (c, of(9, 3, 6))]),
            Some(c)
        );
        assert_eq!(nemesis(&[(a, of(4, 2, 2)), (b, of(1, 1, 0))]), None);
    }

    #[test]
    fn shared_bests_compare_times_first_then_scores() {
        let best = shared_best(
            "course".into(),
            (Some(0), Some(61_000)),
            (Some(5), Some(58_000)),
        );
        assert_eq!(
            best.map(|best| (best.mine, best.theirs)),
            Some((RecordValue::Time(61_000), RecordValue::Time(58_000)))
        );
        let best = shared_best("wall".into(), (Some(12), None), (Some(9), Some(1)));
        assert_eq!(
            best.map(|best| (best.mine, best.theirs)),
            Some((RecordValue::Score(12), RecordValue::Score(9)))
        );
        assert_eq!(shared_best("x".into(), (None, None), (Some(1), None)), None);
    }
}
