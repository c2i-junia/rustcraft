//! The announcements of the network's admins: a short text, such as "Maintenance at 21:00", that
//! the servers of the network tell their players in the chat while it runs, from its start until
//! its end, or until an admin stops it. The servers read those running in their realm config
//! (`RealmConfig::announcements`) every minute: each tells one once to every player connected,
//! and again to each player who joins while it runs.

use rustcraft_protocol::api::{Announcement, ANNOUNCEMENT_LENGTH};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use crate::admin::{Actor, AdminError};

/// The most announcements running a realm's config carries, the oldest first.
pub const MAX_RUNNING: i64 = 5;
/// The announcements the web admin lists: those running or to come, then the latest over.
pub const LISTED: i64 = 50;
/// How far ahead an announcement may be scheduled, and how long it may run.
pub const FURTHEST: Duration = Duration::days(30);
pub const LONGEST: Duration = Duration::days(30);

/// The condition of an announcement running now.
const RUNS: &str = "starts_at <= now() AND (ends_at IS NULL OR ends_at > now())";

/// The announcements running now, for the config of the network's realms.
pub async fn running(db: &PgPool) -> Result<Vec<Announcement>, sqlx::Error> {
    let rows: Vec<(i64, String)> = sqlx::query_as(&format!(
        "SELECT id, text FROM network_announcements WHERE {RUNS} ORDER BY starts_at, id LIMIT $1"
    ))
    .bind(MAX_RUNNING)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, text)| Announcement { id, text })
        .collect())
}

/// An announcement, as the web admin lists it.
#[derive(Debug, Serialize)]
pub struct AnnouncementItem {
    pub id: i64,
    pub text: String,
    pub starts_at: i64,
    /// None: until an admin stops it.
    pub ends_at: Option<i64>,
    /// `scheduled`, `running` or `over`, by the database's clock.
    pub state: String,
    pub created_by: String,
    pub created_at: i64,
    /// Who stopped it before its end.
    pub stopped_by: Option<String>,
}

type Row = (
    i64,
    String,
    OffsetDateTime,
    Option<OffsetDateTime>,
    String,
    OffsetDateTime,
    Option<String>,
    String,
);

/// The columns of a [`Row`], its state last.
const COLUMNS: &str = "id, text, starts_at, ends_at, created_by, created_at, stopped_by, \
     CASE WHEN ends_at IS NOT NULL AND ends_at <= now() THEN 'over' \
         WHEN starts_at > now() THEN 'scheduled' ELSE 'running' END";

fn item(row: Row) -> AnnouncementItem {
    let (id, text, starts_at, ends_at, created_by, created_at, stopped_by, state) = row;
    AnnouncementItem {
        id,
        text,
        starts_at: starts_at.unix_timestamp(),
        ends_at: ends_at.map(OffsetDateTime::unix_timestamp),
        state,
        created_by,
        created_at: created_at.unix_timestamp(),
        stopped_by,
    }
}

/// Those running or to come, then those over, the latest to start first: [`LISTED`] at most.
pub async fn list(db: &PgPool) -> Result<Vec<AnnouncementItem>, sqlx::Error> {
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM network_announcements \
         ORDER BY (ends_at IS NULL OR ends_at > now()) DESC, starts_at DESC, id DESC LIMIT $1"
    ))
    .bind(LISTED)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(item).collect())
}

/// The text of an announcement as it is kept: trimmed, 1 to [`ANNOUNCEMENT_LENGTH`] characters,
/// with no control character.
fn clean_text(text: &str) -> Result<String, AdminError> {
    let text = text.trim();
    let length = text.chars().count();
    if length == 0 || length > ANNOUNCEMENT_LENGTH || text.chars().any(char::is_control) {
        return Err(AdminError::Invalid(format!(
            "An announcement has 1 to {ANNOUNCEMENT_LENGTH} characters, on one line."
        )));
    }
    Ok(text.to_owned())
}

/// When an announcement runs, from the unix seconds given: its start, none for now (when no
/// start is given, or a past one), and its end; refused when it ends before it starts, starts more
/// than [`FURTHEST`] ahead or runs longer than [`LONGEST`].
fn schedule(
    now: OffsetDateTime,
    starts_at: Option<i64>,
    ends_at: Option<i64>,
) -> Result<(Option<OffsetDateTime>, Option<OffsetDateTime>), AdminError> {
    let at = |seconds: i64| {
        OffsetDateTime::from_unix_timestamp(seconds)
            .map_err(|_| AdminError::Invalid("That is not a time.".to_owned()))
    };
    let later = match starts_at {
        Some(seconds) => Some(at(seconds)?).filter(|starts| *starts > now),
        None => None,
    };
    let starts = later.unwrap_or(now);
    if starts > now + FURTHEST {
        return Err(AdminError::Invalid(
            "An announcement starts within 30 days.".to_owned(),
        ));
    }
    let ends = ends_at.map(at).transpose()?;
    if let Some(ends) = ends {
        if ends <= starts {
            return Err(AdminError::Invalid(
                "An announcement ends after it starts.".to_owned(),
            ));
        }
        if ends - starts > LONGEST {
            return Err(AdminError::Invalid(
                "An announcement runs 30 days at most.".to_owned(),
            ));
        }
    }
    Ok((later, ends))
}

/// Makes an announcement of `text`, from `starts_at` (now when none) until `ends_at` (until
/// stopped when none), in unix seconds. Writes `network_announcement_created`.
pub async fn create(
    db: &PgPool,
    actor: &Actor,
    text: &str,
    starts_at: Option<i64>,
    ends_at: Option<i64>,
) -> Result<AnnouncementItem, AdminError> {
    let text = clean_text(text)?;
    let (starts, ends) = schedule(OffsetDateTime::now_utc(), starts_at, ends_at)?;
    let mut tx = db.begin().await?;
    // a start of now is the database's, as the realms' config reads it
    let row: Row = sqlx::query_as(&format!(
        "INSERT INTO network_announcements (text, starts_at, ends_at, created_by) \
         VALUES ($1, COALESCE($2, now()), $3, $4) RETURNING {COLUMNS}"
    ))
    .bind(&text)
    .bind(starts)
    .bind(ends)
    .bind(actor.name())
    .fetch_one(&mut *tx)
    .await?;
    actor
        .record(
            &mut tx,
            "network_announcement_created",
            None,
            json!({
                "announcement_id": row.0,
                "text": text,
                "starts_at": row.2.unix_timestamp(),
                "ends_at": ends.map(OffsetDateTime::unix_timestamp),
            }),
        )
        .await?;
    tx.commit().await?;
    Ok(item(row))
}

/// Ends the announcement `id` now, running or to come; 404 when it is over or does not exist.
/// Writes `network_announcement_stopped`.
pub async fn stop(db: &PgPool, actor: &Actor, id: i64) -> Result<(), AdminError> {
    let mut tx = db.begin().await?;
    let text: Option<String> = sqlx::query_scalar(
        "UPDATE network_announcements \
         SET starts_at = LEAST(starts_at, now()), ends_at = now(), stopped_by = $2 \
         WHERE id = $1 AND (ends_at IS NULL OR ends_at > now()) RETURNING text",
    )
    .bind(id)
    .bind(actor.name())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(text) = text else {
        return Err(AdminError::NotFound(
            "No announcement running or to come has that id.".to_owned(),
        ));
    };
    actor
        .record(
            &mut tx,
            "network_announcement_stopped",
            None,
            json!({"announcement_id": id, "text": text}),
        )
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_announcement_has_a_short_text_on_one_line() {
        assert_eq!(
            clean_text("  Maintenance at 21:00 ").unwrap(),
            "Maintenance at 21:00"
        );
        assert!(clean_text("   ").is_err());
        assert!(clean_text("Two\nlines").is_err());
        assert!(clean_text(&"é".repeat(ANNOUNCEMENT_LENGTH)).is_ok());
        assert!(clean_text(&"é".repeat(ANNOUNCEMENT_LENGTH + 1)).is_err());
    }

    #[test]
    fn an_announcement_runs_from_now_at_the_earliest_and_ends_after_it_starts() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let unix = now.unix_timestamp();
        assert_eq!(schedule(now, None, None).unwrap(), (None, None));
        // a start in the past is now
        assert_eq!(schedule(now, Some(unix - 600), None).unwrap().0, None);
        let (starts, ends) = schedule(now, Some(unix + 3600), Some(unix + 7200)).unwrap();
        assert_eq!(
            starts.map(OffsetDateTime::unix_timestamp),
            Some(unix + 3600)
        );
        assert_eq!(ends.map(OffsetDateTime::unix_timestamp), Some(unix + 7200));
        assert!(schedule(now, None, Some(unix)).is_err());
        assert!(schedule(now, Some(unix + 3600), Some(unix + 60)).is_err());
        assert!(schedule(now, Some(unix + 31 * 86_400), None).is_err());
        assert!(schedule(now, None, Some(unix + 31 * 86_400)).is_err());
    }
}
