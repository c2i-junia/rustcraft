//! The ghosts of the races: a game instance keeps the best run of each account on each course of
//! its game, with the way it ran, and reads it back, or the course's record, to play it to the
//! players of a later race. The hub holds them, as the instances of a game share nothing else
//! and come and go; the bytes are the game server's and the hub only bounds them.

use rustcraft_protocol::api::{
    ghost_bytes, ghost_data, is_course_id, ErrorCode, GhostRun, GhostSaved, GhostUpload,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

fn not_found() -> AppError {
    AppError::new(ErrorCode::NotFound, "No ghost on that course.")
}

/// Keeps the run of `account` on `course` of `game` when it is the account's best: whether it is
/// its best now, and the course's record.
pub async fn save(
    db: &PgPool,
    game: &str,
    course: &str,
    account: Uuid,
    upload: &GhostUpload,
) -> Result<GhostSaved, AppError> {
    if !is_course_id(course) {
        return Err(AppError::new(ErrorCode::InvalidRequest, "Not a course."));
    }
    let data = ghost_bytes(&upload.data)
        .ok_or_else(|| AppError::new(ErrorCode::InvalidRequest, "Not a ghost."))?;
    let time_ms = i64::try_from(upload.time_ms)
        .map_err(|_| AppError::new(ErrorCode::InvalidRequest, "Not a time."))?;
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1)")
        .bind(account)
        .fetch_one(db)
        .await?;
    if !known {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "No account has that id.",
        ));
    }
    // a run as fast as the best kept does not replace it
    let best = sqlx::query(
        "INSERT INTO network_ghosts (game, course, account_id, time_ms, data) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (game, course, account_id) DO UPDATE \
         SET time_ms = EXCLUDED.time_ms, data = EXCLUDED.data, recorded_at = now() \
         WHERE network_ghosts.time_ms > EXCLUDED.time_ms",
    )
    .bind(game)
    .bind(course)
    .bind(account)
    .bind(time_ms)
    .bind(&data)
    .execute(db)
    .await?
    .rows_affected()
        == 1;
    let record = best && record_holder(db, game, course).await? == Some(account);
    Ok(GhostSaved { best, record })
}

/// The account of the record of `course`: the shortest time, the earliest of equal ones.
async fn record_holder(db: &PgPool, game: &str, course: &str) -> Result<Option<Uuid>, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT account_id FROM network_ghosts WHERE game = $1 AND course = $2 \
         ORDER BY time_ms, recorded_at LIMIT 1",
    )
    .bind(game)
    .bind(course)
    .fetch_optional(db)
    .await?)
}

/// The best run of `account` on `course` of `game`, or the course's record for none; 404 when
/// there is none.
pub async fn load(
    db: &PgPool,
    game: &str,
    course: &str,
    account: Option<Uuid>,
) -> Result<GhostRun, AppError> {
    if !is_course_id(course) {
        return Err(not_found());
    }
    let account = match account {
        Some(account) => account,
        None => record_holder(db, game, course)
            .await?
            .ok_or_else(not_found)?,
    };
    let found: Option<(String, i64, Vec<u8>)> = sqlx::query_as(
        "SELECT a.username::text, g.time_ms, g.data FROM network_ghosts g \
         JOIN accounts a ON a.id = g.account_id \
         WHERE g.game = $1 AND g.course = $2 AND g.account_id = $3",
    )
    .bind(game)
    .bind(course)
    .bind(account)
    .fetch_optional(db)
    .await?;
    let (name, time_ms, data) = found.ok_or_else(not_found)?;
    Ok(GhostRun {
        account,
        name,
        time_ms: time_ms.unsigned_abs(),
        data: ghost_data(&data),
    })
}
