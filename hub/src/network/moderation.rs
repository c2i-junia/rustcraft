//! The moderation of the official network: the accounts muted, whose chat its servers refuse
//! (they read them in their realm config, every minute), and the reports its players send with
//! `/report`, which the servers pass on with their realm token and the admins read on the
//! web admin's Network page.

use rustcraft_protocol::api::{ErrorCode, ReportRequest, REPORT_REASON_LENGTH};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    admin::{Actor, AdminError},
    error::AppError,
};

/// How many reports one account may send in an hour.
pub const REPORTS_PER_HOUR: i64 = 10;
/// The longest reason of a mute, in `char`s.
pub const MUTE_REASON_LENGTH: usize = 200;

/// The accounts muted on the network, for the config of its realms.
pub async fn muted(db: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT account_id FROM network_mutes ORDER BY account_id")
        .fetch_all(db)
        .await
}

/// A reason as a report or a mute keeps it: trimmed, with no control character, at most `max`
/// characters; `None` when it is not.
fn clean_reason(reason: &str, max: usize) -> Option<String> {
    let reason = reason.trim();
    let length = reason.chars().count();
    (length >= 1 && length <= max && !reason.chars().any(char::is_control))
        .then(|| reason.to_owned())
}

/// Writes the report of `request`, sent by the server of `realm`. The reporter is an active
/// account, the reported any account but the reporter, and the reason 1 to
/// [`REPORT_REASON_LENGTH`] characters; an account sends [`REPORTS_PER_HOUR`] reports at most.
pub async fn report(db: &PgPool, realm: Uuid, request: &ReportRequest) -> Result<i64, AppError> {
    let reason = clean_reason(&request.reason, REPORT_REASON_LENGTH).ok_or_else(|| {
        AppError::new(
            ErrorCode::InvalidRequest,
            format!(
                "The reason has 1 to {REPORT_REASON_LENGTH} characters, none of them a control character."
            ),
        )
    })?;
    if request.reporter == request.reported {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            "A player cannot report themselves.",
        ));
    }
    super::check_account(db, request.reporter).await?;
    let reported: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1)")
        .bind(request.reported)
        .fetch_one(db)
        .await?;
    if !reported {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "No account has that id.",
        ));
    }
    let mut tx = db.begin().await?;
    // one report at a time per reporter, so that the count holds
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 7))")
        .bind(request.reporter)
        .execute(&mut *tx)
        .await?;
    let recent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_reports \
         WHERE reporter_id = $1 AND created_at > now() - interval '1 hour'",
    )
    .bind(request.reporter)
    .fetch_one(&mut *tx)
    .await?;
    if recent >= REPORTS_PER_HOUR {
        return Err(AppError::new(
            ErrorCode::RateLimited,
            "This player has sent too many reports. Try again later.",
        )
        .retry_after(3600));
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO network_reports (reporter_id, reported_id, realm_id, reason) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(request.reporter)
    .bind(request.reported)
    .bind(realm)
    .bind(&reason)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

#[derive(Debug, Serialize)]
pub struct AccountRef {
    pub id: Uuid,
    pub username: String,
}

/// A report, as the web admin lists it.
#[derive(Debug, Serialize)]
pub struct ReportItem {
    pub id: i64,
    pub reporter: AccountRef,
    pub reported: AccountRef,
    /// Whether the reported account is muted now.
    pub reported_muted: bool,
    /// The realm of the network where it was sent, `lobby` or the game's id; none once gone.
    pub realm_id: Option<Uuid>,
    pub place: Option<String>,
    pub reason: String,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
    pub resolved_by: Option<String>,
}

type ReportRow = (
    i64,
    Uuid,
    String,
    Uuid,
    String,
    bool,
    Option<Uuid>,
    Option<String>,
    String,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Option<String>,
);

/// The reports, newest first: the open ones only unless `all`, `limit` at most.
pub async fn reports(db: &PgPool, all: bool, limit: i64) -> Result<Vec<ReportItem>, sqlx::Error> {
    let rows: Vec<ReportRow> = sqlx::query_as(
        "SELECT n.id, n.reporter_id, a.username::text, n.reported_id, b.username::text, \
             EXISTS (SELECT 1 FROM network_mutes m WHERE m.account_id = n.reported_id), \
             n.realm_id, COALESCE(r.game, r.kind), n.reason, n.created_at, n.resolved_at, \
             n.resolved_by \
         FROM network_reports n \
         JOIN accounts a ON a.id = n.reporter_id \
         JOIN accounts b ON b.id = n.reported_id \
         LEFT JOIN realms r ON r.id = n.realm_id \
         WHERE $1 OR n.resolved_at IS NULL \
         ORDER BY n.id DESC LIMIT $2",
    )
    .bind(all)
    .bind(limit)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                reporter_id,
                reporter,
                reported_id,
                reported,
                reported_muted,
                realm_id,
                place,
                reason,
                created_at,
                resolved_at,
                resolved_by,
            )| ReportItem {
                id,
                reporter: AccountRef {
                    id: reporter_id,
                    username: reporter,
                },
                reported: AccountRef {
                    id: reported_id,
                    username: reported,
                },
                reported_muted,
                realm_id,
                place,
                reason,
                created_at: created_at.unix_timestamp(),
                resolved_at: resolved_at.map(OffsetDateTime::unix_timestamp),
                resolved_by,
            },
        )
        .collect())
}

/// Marks the open report `id` as dealt with. Writes `network_report_resolved` on the reported.
pub async fn resolve_report(db: &PgPool, actor: &Actor, id: i64) -> Result<(), AdminError> {
    let mut tx = db.begin().await?;
    let reported: Option<Uuid> = sqlx::query_scalar(
        "UPDATE network_reports SET resolved_at = now(), resolved_by = $2 \
         WHERE id = $1 AND resolved_at IS NULL RETURNING reported_id",
    )
    .bind(id)
    .bind(actor.name())
    .fetch_optional(&mut *tx)
    .await?;
    let Some(reported) = reported else {
        return Err(AdminError::NotFound(
            "No open report has that id.".to_owned(),
        ));
    };
    actor
        .record(
            &mut tx,
            "network_report_resolved",
            Some(reported),
            json!({"report_id": id}),
        )
        .await?;
    tx.commit().await?;
    Ok(())
}

/// A muted account, as the web admin lists it.
#[derive(Debug, Serialize)]
pub struct MuteItem {
    pub account: AccountRef,
    pub reason: Option<String>,
    pub muted_by: String,
    pub created_at: i64,
}

/// The muted accounts, the latest first.
pub async fn mutes(db: &PgPool) -> Result<Vec<MuteItem>, sqlx::Error> {
    let rows: Vec<(Uuid, String, Option<String>, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT m.account_id, a.username::text, m.reason, m.muted_by, m.created_at \
         FROM network_mutes m JOIN accounts a ON a.id = m.account_id \
         ORDER BY m.created_at DESC, a.username",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, username, reason, muted_by, created_at)| MuteItem {
            account: AccountRef { id, username },
            reason,
            muted_by,
            created_at: created_at.unix_timestamp(),
        })
        .collect())
}

/// Mutes `account` on the network, with an optional reason: its servers refuse its chat within
/// a minute. Writes `network_muted`.
pub async fn mute(
    db: &PgPool,
    actor: &Actor,
    account: Uuid,
    reason: Option<&str>,
) -> Result<(), AdminError> {
    let reason = match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(reason) => Some(clean_reason(reason, MUTE_REASON_LENGTH).ok_or_else(|| {
            AdminError::Invalid(format!(
                "The reason has at most {MUTE_REASON_LENGTH} characters, none of them a control character."
            ))
        })?),
        None => None,
    };
    let mut tx = db.begin().await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1 AND status <> 'deleted')",
    )
    .bind(account)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(AdminError::NotFound("No account has that id.".to_owned()));
    }
    let inserted = sqlx::query(
        "INSERT INTO network_mutes (account_id, reason, muted_by) VALUES ($1, $2, $3) \
         ON CONFLICT (account_id) DO NOTHING",
    )
    .bind(account)
    .bind(&reason)
    .bind(actor.name())
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Err(AdminError::Invalid(
            "The account is muted already.".to_owned(),
        ));
    }
    actor
        .record(
            &mut tx,
            "network_muted",
            Some(account),
            json!({"reason": reason}),
        )
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Lets `account` chat on the network again. Writes `network_unmuted`.
pub async fn unmute(db: &PgPool, actor: &Actor, account: Uuid) -> Result<(), AdminError> {
    let mut tx = db.begin().await?;
    let removed = sqlx::query("DELETE FROM network_mutes WHERE account_id = $1")
        .bind(account)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(AdminError::NotFound("The account is not muted.".to_owned()));
    }
    actor
        .record(&mut tx, "network_unmuted", Some(account), json!({}))
        .await?;
    tx.commit().await?;
    Ok(())
}

/// A realm of the network, as the web admin lists it.
#[derive(Debug, Serialize)]
pub struct InstanceItem {
    pub id: Uuid,
    /// `lobby` or `game`.
    pub kind: String,
    pub game: Option<String>,
    pub state: String,
    /// Where a game is in its round: `waiting`, `playing` or `ending`.
    pub phase: Option<String>,
    pub slot: Option<i16>,
    pub port: Option<u16>,
    pub players: i32,
    pub failed_reason: Option<String>,
    pub state_changed_at: i64,
}

type InstanceRow = (
    Uuid,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<i16>,
    i32,
    Option<String>,
    OffsetDateTime,
);

/// The realms of the network that are not stopped (all of them when `all`), lobbies first.
pub async fn instances(
    db: &PgPool,
    port_of: impl Fn(i16) -> u16,
    all: bool,
) -> Result<Vec<InstanceItem>, sqlx::Error> {
    let rows: Vec<InstanceRow> = sqlx::query_as(
        "SELECT id, kind, game, state, phase, slot, players, failed_reason, state_changed_at \
         FROM realms \
         WHERE kind <> 'hosted' AND state <> 'archived' \
             AND ($1 OR state IN ('starting', 'running', 'stopping', 'failed')) \
         ORDER BY kind DESC, game, created_at, id",
    )
    .bind(all)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, kind, game, state, phase, slot, players, failed_reason, changed)| InstanceItem {
                id,
                kind,
                game,
                state,
                phase,
                slot,
                port: slot.map(&port_of),
                players,
                failed_reason,
                state_changed_at: changed.unix_timestamp(),
            },
        )
        .collect())
}
